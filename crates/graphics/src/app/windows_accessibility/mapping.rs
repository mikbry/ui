use super::{NativeAction, NativeNodeId, NativeSnapshot, Providers, Surface, WalkSnapshot};
use accesskit::{Action, Live, Node, NodeId, Rect, Role, Tree, TreeId, TreeUpdate};
use mikui_runtime::{AccessRole, NodeId as SourceId};

pub(super) fn update(
    snapshot: &NativeSnapshot,
    walk: &WalkSnapshot,
    surface: Surface,
    live: Option<SourceId>,
    providers: &Providers,
) -> TreeUpdate {
    let mut nodes = Vec::new();
    for projected in snapshot.iter() {
        let role = match projected.role {
            AccessRole::Window => Role::Window,
            AccessRole::StaticText => Role::Label,
            AccessRole::Heading(_) => Role::Heading,
            AccessRole::Image => Role::Image,
            // Fallbacks until these have their own roles here. Keep their
            // names readable: a generic container is skipped.
            AccessRole::Button
            | AccessRole::Link
            | AccessRole::ComboBox
            | AccessRole::ToggleButton(_)
            | AccessRole::Radio(_)
            | AccessRole::Checkbox(_) => Role::Button,
            AccessRole::ProgressBar => Role::ProgressIndicator,
            AccessRole::Generic | AccessRole::ScrollView | AccessRole::Group => Role::Group,
            // None of these announces by itself as a group.
            AccessRole::Menu
            | AccessRole::MenuBar
            | AccessRole::ListBox
            | AccessRole::Dialog
            | AccessRole::AlertDialog
            | AccessRole::Status
            | AccessRole::Alert
            | AccessRole::Navigation => Role::Group,
            AccessRole::MenuItem
            | AccessRole::MenuItemCheckbox(_)
            | AccessRole::MenuItemRadio(_)
            | AccessRole::ListBoxOption(_)
            | AccessRole::Tooltip => Role::Label,
            _ => Role::GenericContainer,
        };
        let mut node = Node::new(role);
        if let AccessRole::Heading(level) = projected.role {
            node.set_level(usize::from(level));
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
