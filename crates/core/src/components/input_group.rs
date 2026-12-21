//! Input Group is a composition. Each requested block gets a row around
//! the inline editor row. Both stacked and inline slots can contain text or buttons.

use super::{
    Button, Component, Icon, Kbd, LowerToTree, LoweringRegistry, Text, TextField, Textarea,
};
use mikui_runtime::{AppTree, ClassParseError, Node, NodeId, NodeKind, TextVariant};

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
    Action(Box<Button>),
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
}

impl InputGroup {
    pub fn new(field: TextField) -> Self {
        Self::with_editor(Editor::Field(field))
    }

    pub fn textarea(area: Textarea) -> Self {
        Self::with_editor(Editor::Area(area))
    }

    fn with_editor(editor: Editor) -> Self {
        Self {
            editor,
            slots: Default::default(),
            class: String::new(),
            disabled: false,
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
        self.slots[align as usize].push(Slot::Action(Box::new(button)));
        self
    }

    /// Disable the whole group. Leaving this off preserves each control's
    /// individual disabled state.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }
}

impl Component for InputGroup {}

impl LowerToTree for InputGroup {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let group = tree.push_view(
            parent,
            format!(
                "input-group flex flex-col {} {}",
                if self.disabled {
                    "input-group-disabled"
                } else {
                    ""
                },
                self.class
            ),
        )?;
        let [top, leading, trailing, bottom] = std::mem::take(&mut self.slots);
        let lower = |tree: &mut AppTree, parent, slots: Vec<Slot>| -> Result<(), ClassParseError> {
            for slot in slots {
                match slot {
                    Slot::Addon(text) => {
                        Text::new(text)
                            .variant(TextVariant::Caption)
                            .class("text-sm font-medium text-muted-foreground shrink-0")
                            .lower_to_tree(tree, parent, registry)?;
                    }
                    Slot::Icon(icon) => {
                        let class =
                            format!("input-group-addon-icon shrink-0 {}", icon.class_name());
                        icon.class(class).lower_to_tree(tree, parent, registry)?;
                    }
                    Slot::Key(mut key) => {
                        let id = key.lower_to_tree(tree, parent, registry)?;
                        let class = format!(
                            "shrink-0 {}",
                            tree.get(id).expect("just lowered key").class.raw()
                        );
                        tree.set_class(id, &class)?;
                    }
                    Slot::Action(button) => {
                        let button = *button;
                        let button = if self.disabled {
                            button.disabled(true)
                        } else {
                            button
                        };
                        let class = format!("text-sm font-medium shrink-0 {}", button.class_name());
                        button.class(class).lower_to_tree(tree, parent, registry)?;
                    }
                }
            }
            Ok(())
        };
        if !top.is_empty() {
            let start = tree.push_view(group, "input-group-start flex items-center gap-2")?;
            lower(tree, start, top)?;
        }
        let row = tree.push_view(group, "input-group-row flex items-center")?;
        lower(tree, row, leading)?;
        let editor = match &mut self.editor {
            Editor::Field(field) => field.lower_to_tree(tree, row, registry)?,
            Editor::Area(area) => area.lower_to_tree(tree, row, registry)?,
        };
        let node = tree.get_mut(editor).expect("just lowered editor");
        let class = format!("flex-1 {}", node.class.raw());
        match &mut node.kind {
            NodeKind::TextField(field) => field.disabled |= self.disabled,
            NodeKind::Custom { props, .. } => {
                let disabled = self.disabled || props["disabled"] == true;
                props["disabled"] = disabled.into();
                // Use the existing custom accessibility hint. Like TextField,
                // the name stays independent of the live value and add-ons.
                props["a11y"] = serde_json::json!({
                    "role": "text_field",
                    "name": props["placeholder"].as_str().filter(|s| !s.is_empty()),
                    "disabled": disabled,
                    "focusable": !disabled,
                });
            }
            _ => unreachable!(),
        }
        tree.set_class(editor, &class)?;
        lower(tree, row, trailing)?;
        if !bottom.is_empty() {
            let end = tree.push_view(group, "input-group-end flex items-center gap-2")?;
            lower(tree, end, bottom)?;
        }
        Ok(group)
    }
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

/// Only plain text proxies a click to the editor. Buttons always own their hit.
pub fn addon_target(tree: &AppTree, node: &Node) -> Option<NodeId> {
    if !matches!(node.kind, NodeKind::Text(_)) {
        return None;
    }
    let (group, _) = slot_parent(tree, node)?;
    editor_id(tree, group)
}

/// Both block and inline add-ons address the same retained editor.
pub fn editor_id(tree: &AppTree, group: &Node) -> Option<NodeId> {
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
