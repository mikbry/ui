use mikui_runtime::{AppTree, ClassParseError, NodeId, StyleClass};

use super::{Component, LowerToTree, LoweringRegistry};

/// Cross-platform `TextField` component — a single-line editable text
/// input, promoted from `mikui-graphics`'s wgpu-local `text_field`/
/// `TextEditState` (#185) into the shared contract, following the same
/// promotion process `Card` proved (#270/#301, ADR 0015).
///
/// `on_change`/a payload-carrying callback is deliberately absent:
/// `mikui_runtime::ActionRegistry` actions are `FnMut(&mut RuntimeCtx)` with
/// no argument slot for the new value, so there's no existing mechanism to
/// hang one on without inventing a new, payload-carrying action shape.
/// The current value lives in the tree itself (`NodeKind::TextField`) —
/// any code holding a `NodeId` and the tree can read it back directly, the
/// same way an app reads back any other node's state. Scope decision:
/// deferred to a follow-up issue if a reactive callback turns out to be
/// needed.
pub struct TextField {
    value: String,
    placeholder: String,
    class: String,
    disabled: bool,
    invalid: bool,
    id: Option<String>,
}

impl TextField {
    pub fn new(value: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            placeholder: String::new(),
            class: String::new(),
            disabled: false,
            invalid: false,
            id: None,
        }
    }

    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// Set the rendered `<input>`'s HTML `id` attribute (#405) — how a
    /// `<label for="...">` associates with this field, and how
    /// autofill/test automation targets it reliably. This is also what
    /// [`Component::id`] returns for this field (#564). `mikui-web` sets
    /// the real HTML attribute. The retained accessibility tree matches
    /// this token to [`super::Label::for_id`] before falling back to the
    /// placeholder.
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.id = Some(id.into());
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    /// Mark this field disabled: backends suppress focus/edit (`mikui-web`
    /// sets the native `disabled` attribute; `mikui-graphics`/`mikui-console`
    /// refuse to focus it and dim its chrome).
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Mark this field invalid — the shadcn `aria-invalid` convention
    /// (#312): `mikui-web` sets the real `aria-invalid` attribute;
    /// `mikui-graphics`/`mikui-console` give it their own documented visual cue.
    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }

    pub fn value(&self) -> &str {
        &self.value
    }

    pub fn placeholder_text(&self) -> &str {
        &self.placeholder
    }

    pub fn class_name(&self) -> &str {
        &self.class
    }

    pub fn is_disabled(&self) -> bool {
        self.disabled
    }

    pub fn is_invalid(&self) -> bool {
        self.invalid
    }
}

impl Component for TextField {
    fn id(&self) -> Option<&str> {
        self.id.as_deref()
    }
}

impl LowerToTree for TextField {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let value = std::mem::take(&mut self.value);
        let placeholder = std::mem::take(&mut self.placeholder);
        let class = std::mem::take(&mut self.class);
        let disabled = self.disabled;
        let invalid = self.invalid;
        let id = self.id.take();
        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        Ok(
            tree.push_text_field_unchecked(
                parent,
                value,
                placeholder,
                style,
                disabled,
                invalid,
                id,
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Mikui;
    use mikui_runtime::NodeKind;

    #[test]
    fn text_field_id_defaults_to_none() {
        let app = Mikui::new().child(TextField::new("hi"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        let NodeKind::TextField(props) = &node.kind else {
            panic!("expected a TextField node")
        };
        assert_eq!(props.id, None);
    }

    #[test]
    fn text_field_id_lowers_into_the_tree() {
        // #405/#564: `.id(...)` is the builder-level API for the HTML `id`
        // attribute `mikui-web` sets on the rendered `<input>` —
        // exercised through the same lowering path `render_tree` consumes.
        let app = Mikui::new().child(TextField::new("hi").id("email-field"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        let NodeKind::TextField(props) = &node.kind else {
            panic!("expected a TextField node")
        };
        assert_eq!(props.id.as_deref(), Some("email-field"));
    }

    #[test]
    fn text_field_component_id_returns_the_builder_set_value() {
        // #564: `Component::id()` is no longer dead code for `TextField` —
        // it returns whatever `.id(...)` set, rather than the trait
        // default.
        let field = TextField::new("hi").id("email-field");
        assert_eq!(Component::id(&field), Some("email-field"));
    }
}
