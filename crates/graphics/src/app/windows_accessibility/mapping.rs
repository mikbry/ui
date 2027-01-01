//! The AccessKit tree of one frame, translated from what
//! [`elements`](super::super::retained_accessibility::elements) decided.
use super::super::retained_accessibility::elements::{element, Announce, Control, Element};
use super::{NativeAction, NativeNodeId, NativeSnapshot, Providers, Surface, WalkSnapshot};
use accesskit::{Action, Live, Node, NodeId, Rect, Role, Toggled, Tree, TreeId, TreeUpdate};
use mikui_runtime::NodeId as SourceId;

fn role_of(control: Control) -> Role {
    match control {
        Control::Window => Role::Window,
        Control::Text => Role::Label,
        Control::Heading(_) => Role::Heading,
        Control::Image => Role::Image,
        Control::Button => Role::Button,
        Control::Hyperlink => Role::Link,
        Control::ProgressBar => Role::ProgressIndicator,
        Control::Slider => Role::Slider,
        Control::Group => Role::Group,
        Control::Menu => Role::Menu,
        Control::MenuBar => Role::MenuBar,
        Control::MenuItem => Role::MenuItem,
        Control::CheckBoxItem => Role::MenuItemCheckBox,
        Control::RadioItem => Role::MenuItemRadio,
        Control::List => Role::ListBox,
        Control::ListItem => Role::ListBoxOption,
        Control::TabList => Role::TabList,
        Control::Tab => Role::Tab,
        Control::TabPanel => Role::TabPanel,
        Control::ComboBox => Role::ComboBox,
        // UIA Edit, for several lines too.
        Control::Edit => Role::TextInput,
        Control::Dialog => Role::Dialog,
        Control::AlertDialog => Role::AlertDialog,
        Control::ToolTip => Role::Tooltip,
        Control::Alert => Role::Alert,
        Control::Status => Role::Status,
        Control::Navigation => Role::Navigation,
        Control::Other => Role::GenericContainer,
    }
}

/// The patterns, states and relations of an element. Every ID named here is
/// one of this frame: the consumer requires it.
fn describe(node: &mut Node, element: &Element, providers: &Providers) {
    let id = |id: NativeNodeId| NodeId(providers.ids[&id]);
    if let Some(open) = element.expanded {
        node.set_expanded(open);
    }
    // Which of the two a press does. Both change nothing but what `Click`
    // runs; they tell the provider where a press cannot close. A press that
    // does neither has neither.
    match element.expanded {
        _ if element.press_apart => {}
        Some(false) if element.press => node.add_action(Action::Expand),
        Some(true) if element.press && !element.stays_open => node.add_action(Action::Collapse),
        _ => {}
    }
    if let Some(on) = element.toggled.or(match element.control {
        Control::RadioItem => element.selected,
        _ => None,
    }) {
        node.set_toggled(Toggled::from(on));
    }
    if matches!(element.control, Control::ListItem | Control::Tab) {
        if let Some(chosen) = element.selected {
            node.set_selected(chosen);
        }
    }
    if let Some(list) = element.selection {
        if list.multiple {
            node.set_multiselectable();
        }
        if list.required {
            node.set_required();
        }
    }
    if let Some(value) = &element.value {
        node.set_value(value.as_str());
        if element
            .editor
            .as_ref()
            .is_none_or(|editor| !editor.writable)
        {
            node.set_read_only();
        }
    }
    // Every editor, and nothing else: its text can be selected. What it holds
    // goes beside the tree.
    if element.editor.is_some() {
        node.add_action(Action::SetTextSelection);
    }
    if let Some(popup) = element.controls {
        node.set_controls(vec![id(popup)]);
    }
    if !element.described_by.is_empty() {
        node.set_described_by(
            element
                .described_by
                .iter()
                .copied()
                .map(id)
                .collect::<Vec<_>>(),
        );
    }
    if let Some(label) = element.labelled_by {
        node.set_labelled_by(vec![id(label)]);
    }
    if let Some(option) = element.active {
        node.set_active_descendant(id(option));
    }
}

pub(super) fn update(
    snapshot: &NativeSnapshot,
    walk: &WalkSnapshot,
    surface: Surface,
    live: Option<SourceId>,
    providers: &Providers,
) -> TreeUpdate {
    let mut nodes = Vec::new();
    for projected in snapshot.iter() {
        let element = element(snapshot, &providers.details, projected);
        let role = match &element.editor {
            Some(editor) if editor.password && element.control == Control::Edit => {
                Role::PasswordInput
            }
            _ => role_of(element.control),
        };
        let mut node = Node::new(role);
        if let Control::Heading(level) = element.control {
            node.set_level(usize::from(level));
        }
        describe(&mut node, &element, providers);
        match element.announce {
            Announce::Off => {}
            Announce::Polite => node.set_live(Live::Polite),
            Announce::Assertive => node.set_live(Live::Assertive),
        }
        // UIA takes the window title from the HWND. AccessKit labels
        // expose their value as the accessible name.
        if let Some(name) = &projected.name {
            if role == Role::Label {
                node.set_value(name.as_str());
            } else if role != Role::Window {
                node.set_label(name.as_str());
            }
            // A part shares its owner's source and is never the live Text.
            if matches!(role, Role::Label | Role::Heading)
                && projected.source == live
                && snapshot.part(projected.id).is_none()
            {
                node.set_live(Live::Polite);
            }
        }
        if let Some(help) = &projected.description {
            node.set_description(help.as_str());
        }
        if let Some(range) = snapshot.range(projected.id) {
            node.set_read_only();
            if let Some(value) = range.value {
                node.set_numeric_value(value.into());
                node.set_min_numeric_value(range.min.into());
                node.set_max_numeric_value(range.max.into());
            }
        }
        if projected.disabled {
            node.set_disabled();
        }
        for action in &projected.actions {
            node.add_action(match action {
                NativeAction::Focus => Action::Focus,
                NativeAction::Press => Action::Click,
            });
        }
        let [x0, y0, x1, y1] = surface.node_bounds(walk, projected);
        node.set_bounds(Rect { x0, y0, x1, y1 });
        for child in &projected.children {
            node.push_child(NodeId(providers.ids[child]));
        }
        nodes.push((NodeId(providers.ids[&projected.id]), node));
    }
    TreeUpdate {
        nodes,
        tree: Some(Tree::new(NodeId(NativeNodeId::WINDOW.value()))),
        tree_id: TreeId::ROOT,
        focus: NodeId(providers.ids[&snapshot.focus]),
    }
}

pub(super) fn empty() -> TreeUpdate {
    let root = NodeId(NativeNodeId::WINDOW.value());
    TreeUpdate {
        nodes: vec![(root, Node::new(Role::Window))],
        tree: Some(Tree::new(root)),
        tree_id: TreeId::ROOT,
        focus: root,
    }
}
