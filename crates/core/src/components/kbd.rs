//! Informational keyboard labels. Neither builder registers a shortcut or action.

use mikui_runtime::{AppTree, ClassParseError, NodeId};
use serde_json::{json, Value};

use super::{Component, LowerToTree, LoweringRegistry};

/// A single keycap, such as `Kbd::new("Enter")`.
pub struct Kbd {
    label: String,
    class: String,
}

impl Kbd {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            class: String::new(),
        }
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }
}

impl Component for Kbd {}

impl LowerToTree for Kbd {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let props = json!({
            "label": self.label,
            "a11y": {"role": "static_text", "name": self.label},
        });
        tree.push_custom(parent, "kbd", props, std::mem::take(&mut self.class))
    }
}

/// A chord of ordered keycaps. By default the caps sit side by side.
///
/// ```
/// use mikui_core::components::KbdGroup;
/// let copy = KbdGroup::new().key("Ctrl").key("C").separator("+");
/// ```
#[derive(Default)]
pub struct KbdGroup {
    keys: Vec<String>,
    separator: Option<String>,
    class: String,
}

impl KbdGroup {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn key(mut self, label: impl Into<String>) -> Self {
        self.keys.push(label.into());
        self
    }

    /// Plain text between adjacent caps, outside the cap backgrounds.
    pub fn separator(mut self, text: impl Into<String>) -> Self {
        self.separator = Some(text.into());
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }
}

impl Component for KbdGroup {}

impl LowerToTree for KbdGroup {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let separator = self.separator.as_deref().filter(|s| !s.is_empty());
        let name = self.keys.join(&format!(" {} ", separator.unwrap_or("+")));
        let props = json!({
            "keys": self.keys,
            "separator": separator,
            "a11y": {"role": "static_text", "name": name},
        });
        tree.push_custom(parent, "kbd_group", props, std::mem::take(&mut self.class))
    }
}

/// Read the labels in either keycap schema without interpreting key names.
pub fn labels(props: &Value) -> impl Iterator<Item = &str> {
    props
        .get("label")
        .and_then(Value::as_str)
        .into_iter()
        .chain(
            props
                .get("keys")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str),
        )
}

pub fn separator(props: &Value) -> Option<&str> {
    props
        .get("separator")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prelude::*;
    use mikui_runtime::{access_semantics, AccessRole, NodeKind};

    #[test]
    fn keycaps_are_static_text_with_literal_ordered_labels() {
        let app = Mikui::new().child(
            View::new()
                .child(Kbd::new("<Enter>").class("text-sm"))
                .child(KbdGroup::new().key("⌘").key("⇧").key("B").class("gap-1"))
                .child(KbdGroup::new().key("Ctrl").key("+").separator("then")),
        );
        let caps: Vec<_> = app
            .tree()
            .nodes()
            .filter_map(|node| {
                let NodeKind::Custom { type_name, props } = &node.kind else {
                    return None;
                };
                let semantics = access_semantics(node);
                assert_eq!(semantics.role, AccessRole::StaticText);
                assert!(!semantics.focusable && semantics.actions.is_empty());
                Some((
                    type_name.as_str(),
                    node.class.raw(),
                    labels(props).collect::<Vec<_>>(),
                    separator(props),
                    semantics.name.unwrap(),
                ))
            })
            .collect();
        assert_eq!(
            caps,
            [
                ("kbd", "text-sm", vec!["<Enter>"], None, "<Enter>".into()),
                (
                    "kbd_group",
                    "gap-1",
                    vec!["⌘", "⇧", "B"],
                    None,
                    "⌘ + ⇧ + B".into()
                ),
                (
                    "kbd_group",
                    "",
                    vec!["Ctrl", "+"],
                    Some("then"),
                    "Ctrl then +".into()
                ),
            ]
        );
    }
}
