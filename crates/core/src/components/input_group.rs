//! Input Group is a composition. Each requested block gets a row around
//! the inline editor row. Both stacked and inline slots can contain text or buttons.

use super::{
    field::{disable_content, FieldTarget},
    Button, Component, Icon, Kbd, LowerToTree, LoweringRegistry, Text, TextField, Textarea,
};
use mikui_runtime::{
    tree::Retired,
    view_geometry::{DisabledScope, ViewGeometry},
    AppTree, ClassParseError, Node, NodeId, NodeKind, TextVariant,
};
use mikui_style::input_group::{input_group, InputGroupRecipe, NOVA_CLASS};

/// Slot positions in visual and keyboard traversal order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputGroupAlign {
    BlockStart,
    InlineStart,
    InlineEnd,
    BlockEnd,
}

enum Slot {
    Addon(String),
    Icon(Icon),
    Key(Kbd),
    Action(Box<Button>, bool),
    Content(Box<dyn Component>),
}

enum Editor {
    Field(TextField),
    Area(Textarea),
}

/// One editor with plain add-ons and independent actions. Supply the
/// editor's own accessible name (placeholder or associated DOM label).
/// Plain add-ons are never focus stops and never rename the editor.
///
/// ```
/// use mikui_core::components::{Button, InputGroup, InputGroupAlign::*, TextField};
/// let domain = InputGroup::new(TextField::new("").placeholder("Domain"))
///     .addon(InlineStart, "https://")
///     .action(InlineEnd, Button::new("Visit").on_press(|| {}));
/// ```
pub struct InputGroup {
    editor: Editor,
    slots: [Vec<Slot>; 4],
    class: String,
    disabled: bool,
    rounded: bool,
    nova: bool,
    retired: Retired,
    origin: crate::origin::Origin,
}

impl InputGroup {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(field: TextField) -> Self {
        Self::with_editor(Editor::Field(field))
    }

    #[cfg_attr(debug_assertions, track_caller)]
    pub fn textarea(area: Textarea) -> Self {
        Self::with_editor(Editor::Area(area))
    }

    #[cfg_attr(debug_assertions, track_caller)]
    fn with_editor(editor: Editor) -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            editor,
            slots: Default::default(),
            class: String::new(),
            disabled: false,
            rounded: false,
            nova: false,
            retired: Retired::default(),
        }
    }

    pub fn addon(mut self, align: InputGroupAlign, text: impl Into<String>) -> Self {
        self.slots[align as usize].push(Slot::Addon(text.into()));
        self
    }

    /// Add a passive icon alongside the editor.
    pub fn addon_icon(mut self, align: InputGroupAlign, icon: Icon) -> Self {
        self.slots[align as usize].push(Slot::Icon(icon));
        self
    }

    /// A passive shortcut hint, with no keyboard binding or extra tab stop.
    pub fn addon_kbd(mut self, align: InputGroupAlign, key: Kbd) -> Self {
        self.slots[align as usize].push(Slot::Key(key));
        self
    }

    pub fn action(mut self, align: InputGroupAlign, button: Button) -> Self {
        self.slots[align as usize].push(Slot::Action(Box::new(button), false));
        self
    }

    /// Add a button at the inline end of its row, after any supporting content.
    pub fn addon_end_action(mut self, align: InputGroupAlign, button: Button) -> Self {
        self.slots[align as usize].push(Slot::Action(Box::new(button), true));
        self
    }

    /// Add ordinary component content, retaining its own interaction and focus.
    pub fn addon_content(
        mut self,
        align: InputGroupAlign,
        component: impl Component + 'static,
    ) -> Self {
        self.slots[align as usize].push(Slot::Content(Box::new(component)));
        self
    }

    /// Disable the whole group. Leaving this off preserves each control's
    /// individual disabled state.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Round the outer editor surface to a pill shape.
    pub fn rounded(mut self, rounded: bool) -> Self {
        self.rounded = rounded;
        self
    }

    /// Use the Nova recipe: 32px high, the large corner radius, and its insets
    /// for the editor and for a button at either end. Text, icon and key
    /// add-ons and block rows keep their spacing.
    pub fn nova(mut self) -> Self {
        self.nova = true;
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }
}

impl Component for InputGroup {
    fn id(&self) -> Option<&str> {
        match &self.editor {
            Editor::Field(field) => field.id(),
            Editor::Area(area) => area.id(),
        }
    }
}

impl LowerToTree for InputGroup {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let staged = self
            .slots
            .iter()
            .flatten()
            .any(|slot| matches!(slot, Slot::Content(_)));
        let Self {
            editor,
            slots,
            class,
            disabled,
            rounded,
            nova,
            retired,
            origin: _,
        } = self;
        let recipe = input_group();
        let disabled = *disabled;
        let mut lower = |tree: &mut AppTree| {
            let group = tree.push_view(
                parent,
                format!(
                    "{} {} {} {}",
                    recipe.group,
                    if disabled { recipe.disabled } else { "" },
                    if *nova { NOVA_CLASS } else { "" },
                    class
                ),
            )?;
            if disabled {
                tree.set_presentation(group, DisabledScope);
            }
            if *rounded {
                tree.set_presentation(group, recipe.rounded_radius);
            }
            let [top, leading, trailing, bottom] = &mut *slots;
            if !top.is_empty() {
                let start = tree.push_view(group, recipe.block_start)?;
                lower_slots(tree, start, top, &recipe, registry)?;
            }
            let row = tree.push_view(group, recipe.row)?;
            lower_slots(tree, row, leading, &recipe, registry)?;
            let editor = match editor {
                Editor::Field(field) => field.lower_to_tree(tree, row, registry)?,
                Editor::Area(area) => area.lower_to_tree(tree, row, registry)?,
            };
            if let NodeKind::Custom { props, .. } =
                &mut tree.get_mut(editor).expect("just lowered editor").kind
            {
                let disabled = disabled || props["disabled"] == true;
                // The editor's accessible name stays independent of add-ons and value.
                props["a11y"] = serde_json::json!({
                    "role": "text_field",
                    "name": props["placeholder"].as_str().filter(|s| !s.is_empty()),
                    "disabled": disabled,
                    "focusable": !disabled,
                });
            }
            prepend_class(tree, editor, recipe.editor)?;
            tree.set_binding(group, FieldTarget(editor));
            tree.declare_ids::<FieldTarget>(group);
            lower_slots(tree, row, trailing, &recipe, registry)?;
            if !bottom.is_empty() {
                let end = tree.push_view(group, recipe.block_end)?;
                lower_slots(tree, end, bottom, &recipe, registry)?;
            }
            if disabled {
                disable_content(tree, group);
            }
            bind_editor_labels(tree, group, editor);
            tree.retire(std::mem::take(slots));
            Ok(group)
        };
        if staged {
            retired.edit(tree, lower)
        } else {
            lower(&mut retired.scope(tree))
        }
    }
}

fn lower_slots(
    tree: &mut AppTree,
    parent: NodeId,
    slots: &mut [Slot],
    recipe: &InputGroupRecipe,
    registry: &LoweringRegistry,
) -> Result<(), ClassParseError> {
    for slot in slots {
        match slot {
            Slot::Addon(text) => {
                Text::new(std::mem::take(text))
                    .variant(TextVariant::Caption)
                    .class(recipe.text)
                    .lower_to_tree(tree, parent, registry)?;
            }
            Slot::Icon(icon) => {
                let id = icon.lower_to_tree(tree, parent, registry)?;
                prepend_class(tree, id, recipe.icon)?;
            }
            Slot::Key(key) => {
                let id = key.lower_to_tree(tree, parent, registry)?;
                prepend_class(tree, id, recipe.shortcut)?;
            }
            Slot::Action(button, end) => {
                if *end {
                    let spacer = tree.push_view(parent, "")?;
                    tree.set_presentation(
                        spacer,
                        ViewGeometry {
                            fill: true,
                            ..Default::default()
                        },
                    );
                }
                let id = button.lower_to_tree(tree, parent, registry)?;
                prepend_class(tree, id, recipe.action)?;
                action_hover(tree, id);
                action_icons(tree, id);
            }
            Slot::Content(component) => {
                let id = registry.lower(&mut **component, tree, parent)?;
                prepend_class(tree, id, recipe.content)?;
                action_hover(tree, id);
                action_icons(tree, id);
            }
        }
    }
    Ok(())
}

/// The icon size of the `icon-xs` buttons at or under an action slot.
fn action_icons(tree: &mut AppTree, id: NodeId) {
    use mikui_style::element::ButtonIconSize;
    let Some(node) = tree.get(id) else { return };
    let children = node.children.clone();
    if matches!(&node.kind, NodeKind::Button(button) if button.details.as_ref()
        .is_some_and(|details| details.size == Some(mikui_runtime::ButtonSize::IconXs)))
    {
        tree.set_presentation(
            id,
            ButtonIconSize(mikui_style::input_group::ICON_ACTION_ICON),
        );
    }
    for child in children {
        action_icons(tree, child);
    }
}

/// The hover colours of the buttons at or under an action slot.
pub(crate) fn action_hover(tree: &mut AppTree, id: NodeId) {
    use mikui_style::element::{Foreground, HoverFill, HoverForeground, Paint, GHOST_HOVER_FILL};
    let Some(node) = tree.get(id) else { return };
    let children = node.children.clone();
    if let NodeKind::Button(button) = &node.kind {
        match button.variant {
            mikui_runtime::ButtonVariant::Ghost | mikui_runtime::ButtonVariant::Outline => {
                if button.variant == mikui_runtime::ButtonVariant::Ghost {
                    tree.set_presentation(id, HoverFill(GHOST_HOVER_FILL));
                }
                tree.set_presentation(id, Foreground(Paint::MutedForeground));
                tree.set_presentation(id, HoverForeground(Paint::Foreground));
            }
            mikui_runtime::ButtonVariant::Primary => tree.set_presentation(
                id,
                HoverFill(mikui_style::input_group::PRIMARY_ACTION_HOVER_FILL),
            ),
            _ => {}
        }
    }
    for child in children {
        action_hover(tree, child);
    }
}

fn prepend_class(tree: &mut AppTree, node: NodeId, prefix: &str) -> Result<(), ClassParseError> {
    let class = format!(
        "{prefix} {}",
        tree.get(node).expect("just lowered component").class.raw()
    );
    tree.set_class(node, &class)?;
    Ok(())
}

/// Identify the wrapper without assigning container semantics to ordinary Views.
pub fn is_group(node: &Node) -> bool {
    matches!(node.kind, NodeKind::View(_))
        && node
            .class
            .raw()
            .split_whitespace()
            .any(|token| token == "input-group")
}

/// The containing group and whether this slot is in its inline row.
pub fn slot_parent<'a>(tree: &'a AppTree, node: &Node) -> Option<(&'a Node, bool)> {
    let parent = tree.get(node.parent?)?;
    if is_group(parent) {
        return Some((parent, false));
    }
    let group = tree.get(parent.parent?)?;
    (matches!(parent.kind, NodeKind::View(_)) && is_group(group))
        .then_some((group, parent.class.raw().starts_with("input-group-row ")))
}

fn bind_editor_labels(tree: &mut AppTree, group: NodeId, editor: NodeId) {
    use mikui_runtime::{access_semantics, AccessRole};
    let labels: Vec<_> = tree
        .get(group)
        .unwrap()
        .children
        .iter()
        .filter_map(|&id| tree.get(id))
        .flat_map(|row| row.children.iter())
        .filter_map(|&id| tree.get(id))
        .filter(|node| {
            node.id != editor
                && match &node.kind {
                    NodeKind::Text(_) | NodeKind::Icon(_) => true,
                    NodeKind::View(_) => tree
                        .presentation::<super::view_input::Passive>(node.id)
                        .is_some(),
                    NodeKind::Custom { .. } => {
                        let semantics = access_semantics(node);
                        matches!(semantics.role, AccessRole::StaticText | AccessRole::Status)
                            && !semantics.focusable
                            && semantics.actions.is_empty()
                    }
                    _ => false,
                }
        })
        .map(|node| node.id)
        .collect();
    for label in labels {
        tree.set_binding(label, super::view_input::EditorLabel(editor));
        tree.declare_ids::<super::view_input::EditorLabel>(label);
    }
}

/// Passive labels focus the editor. Buttons and interactive content keep their hits.
pub fn addon_target(tree: &AppTree, node: &Node) -> Option<NodeId> {
    super::view_input::editor_target(tree, node.id)
}

/// Both block and inline add-ons address the same retained editor.
pub fn editor_id(tree: &AppTree, group: &Node) -> Option<NodeId> {
    if let Some(FieldTarget(editor)) = tree.binding::<FieldTarget>(group.id) {
        return tree.get(*editor).map(|node| node.id);
    }
    let row = group
        .children
        .iter()
        .filter_map(|&id| tree.get(id))
        .find(|child| child.class.raw().starts_with("input-group-row "))?;
    row.children.iter().copied().find(|&id| {
        tree.get(id).is_some_and(|node| matches!(node.kind, NodeKind::TextField(_))
            || matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == "textarea"))
    })
}

#[cfg(test)]
mod tests {
    use super::InputGroupAlign::*;
    use super::*;
    use crate::components::{textarea, Mikui};
    use mikui_runtime::{access_semantics, AccessRole};
    use std::{cell::Cell, rc::Rc};

    #[test]
    fn live_editor_state_cannot_unlock_a_disabled_group() {
        for disabled in [false, true] {
            let mut app = Mikui::new()
                .child(InputGroup::new(TextField::new("Before").disabled(true)).disabled(disabled));
            let tree = app.tree_mut();
            let group = tree.get(tree.root()).unwrap().children[0];
            let editor = editor_id(tree, tree.get(group).unwrap()).unwrap();

            assert!(tree.set_text_field_state(editor, "After", 5, None, "Value", false));
            let NodeKind::TextField(props) = &tree.get(editor).unwrap().kind else {
                panic!()
            };
            assert_eq!(props.value, "After");
            assert_eq!(props.placeholder, "Value");
            assert_eq!(props.disabled, disabled);
            assert_eq!(tree.focus_text_field(editor), !disabled);
        }
    }

    #[test]
    fn interactive_addons_keep_actions_and_end_actions_follow_a_flexible_spacer() {
        use crate::components::View;

        let app = Mikui::new().child(
            InputGroup::new(TextField::new("").id("filter"))
                .addon(BlockEnd, "0 results")
                .addon_end_action(BlockEnd, Button::new("Search").on_press(|| {}))
                .addon_content(
                    InlineEnd,
                    View::new().child(Button::new("Options").on_press(|| {})),
                )
                .disabled(true),
        );
        let tree = app.tree();
        let buttons = tree
            .nodes()
            .filter_map(|node| match &node.kind {
                NodeKind::Button(props) => Some((node, props)),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(buttons.len(), 2);
        assert!(buttons
            .iter()
            .all(|(_, props)| props.disabled && props.on_press.is_some()));
        let (search, _) = buttons
            .iter()
            .copied()
            .find(|(_, props)| props.label == "Search")
            .unwrap();
        let row = tree.get(search.parent.unwrap()).unwrap();
        let spacer = row.children[row.children.len() - 2];
        assert!(tree.presentation::<ViewGeometry>(spacer).unwrap().fill);
    }

    #[test]
    fn a_failed_addon_rolls_back_nodes_and_leaves_unvisited_addons_owned() {
        struct FailingAddon;
        impl Component for FailingAddon {}
        impl LowerToTree for FailingAddon {
            fn lower_to_tree(
                &mut self,
                tree: &mut AppTree,
                parent: NodeId,
                registry: &LoweringRegistry,
            ) -> Result<NodeId, ClassParseError> {
                Button::new("Hidden")
                    .on_press(|| {})
                    .lower_to_tree(tree, parent, registry)?;
                Err(ClassParseError::UnknownToken("test failure".into()))
            }
        }
        let mut registry = LoweringRegistry::with_defaults();
        registry.register::<FailingAddon>();
        let mut tree = AppTree::new();
        let root = tree.root();
        let mut group = InputGroup::new(TextField::new(""))
            .addon_content(InlineEnd, FailingAddon)
            .addon_content(InlineEnd, Button::new("Unvisited"));
        assert!(group.lower_to_tree(&mut tree, root, &registry).is_err());
        assert!(tree.get(root).unwrap().children.is_empty());
        assert_eq!(group.slots[InlineEnd as usize].len(), 2);
    }

    #[test]
    fn positions_preserve_control_identity_names_and_action_order() {
        let calls = Rc::new(Cell::new(0));
        let button = |label, value| {
            let calls = calls.clone();
            Button::new(label).on_press(move || calls.set(calls.get() * 10 + value))
        };
        let app = Mikui::new().child(
            InputGroup::new(
                TextField::new("edited")
                    .placeholder("Name")
                    .id("project")
                    .invalid(true)
                    .class("text-sm"),
            )
            .class("p-4")
            .addon(BlockEnd, "Footer")
            .action(InlineEnd, button("Last", 2))
            .addon(InlineStart, "@")
            .action(InlineStart, button("First", 1))
            .addon(BlockStart, "Heading"),
        );
        let tree = app.tree();
        let group = tree
            .get(tree.get(tree.root()).unwrap().children[0])
            .unwrap();
        assert!(is_group(group));
        assert_eq!(group.resolved.padding, Some(4));
        assert!(tree.nodes().all(|node| node.resolved.unknown_count == 0));
        let [top, row, bottom] = group.children[..] else {
            panic!()
        };
        let [prefix, first, editor, last] = tree.get(row).unwrap().children[..] else {
            panic!()
        };
        let node = tree.get(editor).unwrap();
        let NodeKind::TextField(field) = &node.kind else {
            panic!()
        };
        assert_eq!(field.id.as_deref(), Some("project"));
        assert!(field.invalid && node.resolved.flex_grow && node.class.raw().contains("text-sm"));
        assert_eq!(access_semantics(node).name.as_deref(), Some("Name"));
        for id in [
            tree.get(top).unwrap().children[0],
            prefix,
            tree.get(bottom).unwrap().children[0],
        ] {
            let addon = tree.get(id).unwrap();
            assert_eq!(addon_target(tree, addon), Some(editor));
            assert!(!access_semantics(addon).focusable);
        }
        for (id, name) in [(first, "First"), (last, "Last")] {
            let node = tree.get(id).unwrap();
            assert_eq!(addon_target(tree, node), None);
            assert_eq!(access_semantics(node).name.as_deref(), Some(name));
            let NodeKind::Button(button) = &node.kind else {
                panic!()
            };
            tree.actions().fire(button.on_press.unwrap());
        }
        assert_eq!(calls.get(), 12);
    }

    #[test]
    fn textarea_edits_keep_name_and_disabled_controls_stay_inert() {
        let mut app = Mikui::new()
            .child(
                InputGroup::textarea(Textarea::new("draft").placeholder("Message").rows(2)).action(
                    BlockEnd,
                    Button::new("Later").disabled(true).on_press(|| panic!()),
                ),
            )
            .child(
                InputGroup::textarea(Textarea::new("locked").placeholder("Archive"))
                    .action(InlineEnd, Button::new("Edit").on_press(|| panic!()))
                    .disabled(true),
            )
            .child(
                InputGroup::new(TextField::new("").disabled(true))
                    .action(InlineStart, Button::new("Help").on_press(|| {})),
            );
        let tree = app.tree_mut();
        let controls: Vec<_> = tree
            .nodes()
            .filter(|n| !matches!(n.kind, NodeKind::Root | NodeKind::View(_)))
            .map(|n| n.id)
            .collect();
        let [area, later, locked, edit, help, field] = controls[..] else {
            panic!()
        };
        for id in [later, locked, edit, field] {
            let semantics = access_semantics(tree.get(id).unwrap());
            assert!(semantics.disabled && !semantics.focusable && semantics.actions.is_empty());
        }
        assert!(access_semantics(tree.get(help).unwrap()).focusable);
        assert!(!textarea::edit(tree, locked, |_| panic!()));
        assert!(textarea::edit(tree, area, |state| state.insert_newline()));
        let node = tree.get(area).unwrap();
        let semantics = access_semantics(node);
        assert_eq!(semantics.role, AccessRole::TextField);
        assert_eq!(semantics.name.as_deref(), Some("Message"));
        assert!(semantics.focusable);
        assert!(
            matches!(&node.kind, NodeKind::Custom {props, ..} if props["rows"] == 2 && props["value"] == "draft\n")
        );
    }
}
