use mikui_runtime::{AppTree, ClassParseError, NodeId, StyleClass};

use super::{Component, LowerToTree, LoweringRegistry};

/// Cross-platform `TextField` component — a single-line editable text
/// input, promoted from `mikui-wgpu`'s wgpu-local `text_field`/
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
    html_id: Option<String>,
    name: Option<String>,
}

impl TextField {
    pub fn new(value: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            placeholder: String::new(),
            class: String::new(),
            disabled: false,
            invalid: false,
            html_id: None,
            name: None,
        }
    }

    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// Set the rendered `<input>`'s HTML `id` attribute (#405) — how a
    /// `<label for="...">` associates with this field, and how
    /// autofill/test automation targets it reliably. Named `html_id`
    /// rather than `id` to avoid colliding with [`Component::id`]'s
    /// existing, unrelated backend-diffing/focus-tracking concept.
    /// `mikui-web` sets the real HTML attribute; `mikui-wgpu`/
    /// `mikui-console` carry the value but have no DOM to attach it to, so
    /// it's a documented no-op there.
    pub fn html_id(mut self, id: impl Into<String>) -> Self {
        self.html_id = Some(id.into());
        self
    }

    /// Set the rendered `<input>`'s HTML `name` attribute (#405) — the
    /// form-submission/autofill key. Same `mikui-wgpu`/`mikui-console`
    /// no-op as [`TextField::html_id`].
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    /// Mark this field disabled: backends suppress focus/edit (`mikui-web`
    /// sets the native `disabled` attribute; `mikui-wgpu`/`mikui-console`
    /// refuse to focus it and dim its chrome).
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Mark this field invalid — the shadcn `aria-invalid` convention
    /// (#312): `mikui-web` sets the real `aria-invalid` attribute;
    /// `mikui-wgpu`/`mikui-console` give it their own documented visual cue.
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

    pub fn html_id_text(&self) -> Option<&str> {
        self.html_id.as_deref()
    }

    pub fn name_text(&self) -> Option<&str> {
        self.name.as_deref()
    }
}

impl Component for TextField {}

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
        let html_id = self.html_id.take();
        let name = self.name.take();
        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        Ok(tree.push_text_field_unchecked(
            parent,
            value,
            placeholder,
            style,
            disabled,
            invalid,
            html_id,
            name,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Mikui;
    use mikui_runtime::NodeKind;

    #[test]
    fn text_field_html_id_and_name_default_to_none() {
        let app = Mikui::new().child(TextField::new("hi"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        let NodeKind::TextField(props) = &node.kind else {
            panic!("expected a TextField node")
        };
        assert_eq!(props.id, None);
        assert_eq!(props.name, None);
    }

    #[test]
    fn text_field_html_id_and_name_lower_into_the_tree() {
        // #405: `.html_id(...)`/`.name(...)` are the builder-level API for
        // the HTML `id`/`name` attributes `mikui-web` sets on the rendered
        // `<input>` — exercised through the same lowering path
        // `render_tree` consumes.
        let app = Mikui::new().child(TextField::new("hi").html_id("email-field").name("email"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        let NodeKind::TextField(props) = &node.kind else {
            panic!("expected a TextField node")
        };
        assert_eq!(props.id.as_deref(), Some("email-field"));
        assert_eq!(props.name.as_deref(), Some("email"));
    }
}
