use std::cell::RefCell;
use std::rc::Rc;

use mikui_runtime::reconcile::Facts;
pub use mikui_runtime::TextFieldKind;
use mikui_runtime::{ActionValue, AppTree, ClassParseError, NodeId, RuntimeCtx, StyleClass};

use super::{Component, LowerToTree, LoweringRegistry, Mikui};
use crate::views;

/// Cross-platform `TextField` component — a single-line editable text
/// input, promoted from `mikui-graphics`'s wgpu-local `text_field`/
/// `TextEditState` (#185) into the shared contract, following the same
/// promotion process `Card` proved (#270/#301, ADR 0015).
///
/// [`on_change`](Self::on_change) reports each change the user makes, with
/// the new text. Moving the caret or the selection reports nothing, and
/// neither does a write by the program. An input method composition reports
/// once, when it ends, if it changed the text.
///
/// A program's write during a composition
/// ([`AppTree::set_text_field_value`] or a decided [`value`](Self::value)) is
/// held: it shows when the composition ends with the text it started with, and
/// is dropped when the text changed. See
/// [`AppTree::begin_text_composition`].
///
/// [`new`](Self::new) gives the start value. With [`value`](Self::value) the
/// application decides the text instead.
///
/// The current value also lives in the tree (`NodeKind::TextField`), so code
/// holding a `NodeId` and the tree can read it back.
pub struct TextField {
    value: String,
    /// The text is the application's.
    decided: bool,
    placeholder: String,
    class: String,
    disabled: bool,
    invalid: bool,
    kind: TextFieldKind,
    required: bool,
    read_only: bool,
    id: Option<String>,
    accessible_name: Option<String>,
    on_change: Option<Rc<dyn Fn(String)>>,
    origin: crate::origin::Origin,
}

/// The value is a start value: the field then owns its text and selection.
const FACTS: Facts = Facts {
    own_text: true,
    ..Facts::NONE
};

/// The view gives the text.
const DECIDED_FACTS: Facts = Facts::NONE;

impl TextField {
    /// A field that starts with `value` and owns its text afterwards.
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(value: impl Into<String>) -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            value: value.into(),
            decided: false,
            placeholder: String::new(),
            class: String::new(),
            disabled: false,
            invalid: false,
            kind: TextFieldKind::Text,
            required: false,
            read_only: false,
            id: None,
            accessible_name: None,
            on_change: None,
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

    /// Name the editor for assistive technology when it has no visible label.
    pub fn accessible_name(mut self, name: impl Into<String>) -> Self {
        self.accessible_name = Some(name.into());
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    /// Keep the value selectable while suppressing user edits.
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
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

    pub fn kind(mut self, kind: TextFieldKind) -> Self {
        self.kind = kind;
        self
    }

    pub fn required(mut self, required: bool) -> Self {
        self.required = required;
        self
    }

    /// Call `handler` with the new text after each change the user makes.
    /// See the type's documentation for what counts as one.
    pub fn on_change(mut self, handler: impl Fn(String) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    /// The text, decided by the application. It takes the place of the start
    /// value of [`new`](Self::new).
    ///
    /// In a view, what the user types stays until the view has run again. The
    /// run shows what it gives: the typed text when
    /// [`on_change`](Self::on_change) took it over, and otherwise the text
    /// from before. The caret and the selection stay where the new text allows
    /// it. A text that arrives during an input method composition shows when
    /// the composition ends without changing the text; otherwise the change is
    /// reported and the next run decides.
    ///
    /// Outside a view there is no run that could put a text back, so what the
    /// user types stays.
    pub fn value(mut self, text: impl Into<String>) -> Self {
        self.value = text.into();
        self.decided = true;
        self
    }

    /// The start value of [`new`](Self::new), or the decided
    /// [`value`](Self::value).
    pub fn value_text(&self) -> &str {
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
        let _origin = self.origin.enter();
        let value = std::mem::take(&mut self.value);
        let placeholder = std::mem::take(&mut self.placeholder);
        let mut class = std::mem::take(&mut self.class);
        if self.read_only && !class.split_whitespace().any(|token| token == "readonly") {
            if !class.is_empty() {
                class.push(' ');
            }
            class.push_str("readonly");
        }
        let disabled = self.disabled;
        let invalid = self.invalid;
        let id = self.id.take();
        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        let node = tree.push_text_field_unchecked(
            parent,
            value,
            placeholder,
            style,
            disabled,
            invalid,
            id,
        );
        let facts = if self.decided { &DECIDED_FACTS } else { &FACTS };
        tree.set_facts(node, facts);
        if let Some(mikui_runtime::NodeKind::TextField(props)) =
            tree.get_mut(node).map(|node| &mut node.kind)
        {
            props.kind = self.kind;
            props.required = self.required;
        }
        if let Some(name) = self
            .accessible_name
            .take()
            .filter(|name| !name.trim().is_empty())
        {
            tree.set_presentation(
                node,
                mikui_runtime::view_geometry::ElementAttributes(vec![("aria-label", name)]),
            );
        }
        let handler = self.on_change.take();
        // A decided field has an action also without a handler: the view has
        // to run again to put its text back.
        if handler.is_some() || self.decided {
            let view = self.decided.then(views::running_view).flatten();
            let action = tree.actions_mut().register_local(move |ctx| {
                if let Some(ActionValue::Text(text)) = ctx.take_value() {
                    if let Some(handler) = &handler {
                        handler(text);
                        ctx.mark_dirty();
                    }
                    if let Some(view) = view {
                        views::request_run(view);
                    }
                }
            });
            tree.set_text_change_action(node, action);
        }
        Ok(node)
    }
}

/// For hosts: fire the queued change reports of `core`'s tree. No borrow of
/// `core` is held while a handler runs.
#[doc(hidden)]
pub fn fire_action_reports(core: &RefCell<Mikui>) {
    loop {
        let Some((id, value)) = core.borrow_mut().tree_mut().take_action_report() else {
            break;
        };
        let action = core.borrow().tree().actions().get(id).cloned();
        let mut ctx = RuntimeCtx::with_value(value);
        if let Some(action) = action {
            if let Ok(mut handler) = action.try_borrow_mut() {
                handler(&mut ctx);
            }
        }
        if ctx.is_dirty() {
            core.borrow_mut().tree_mut().mark_dirty();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Mikui;
    use mikui_runtime::NodeKind;

    #[test]
    fn password_display_preserves_utf8_selection_boundaries() {
        let app = Mikui::new().child(
            TextField::new("a🦀é")
                .kind(TextFieldKind::Password)
                .required(true),
        );
        let field = app
            .tree()
            .nodes()
            .find_map(|node| match &node.kind {
                NodeKind::TextField(field) => Some(field),
                _ => None,
            })
            .unwrap();
        assert_eq!(field.display_value(), "•••");
        assert_eq!(field.display_offset(5), 6);
        assert_eq!(field.source_offset(6), 5);
        assert_eq!(field.source_offset(9), 7);
        assert_eq!(field.value, "a🦀é");
        assert!(field.required);
    }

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
    fn read_only_field_accepts_selection_after_setting_classes() {
        let mut app = Mikui::new().child(TextField::new("share").read_only(true).class("w-full"));
        let tree = app.tree_mut();
        let field = tree.get(tree.root()).unwrap().children[0];

        assert!(tree.set_text_field_value(field, "share", 2, Some(0)));
        assert!(!tree.set_text_field_value(field, "edit", 4, None));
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
    fn on_change_receives_the_text_alone_and_inside_the_wrappers() {
        use crate::components::{ButtonGroup, Field, InputGroup};

        let seen: Rc<RefCell<Vec<(usize, String)>>> = Rc::default();
        let field = |index: usize| {
            let seen = seen.clone();
            TextField::new("").on_change(move |text| seen.borrow_mut().push((index, text)))
        };
        let core = RefCell::new(
            Mikui::new()
                .child(field(0))
                .child(Field::new("Name", field(1)))
                .child(InputGroup::new(field(2)))
                .child(ButtonGroup::new().input(field(3))),
        );
        let ids: Vec<_> = {
            let core = core.borrow();
            let tree = core.tree();
            let mut ids: Vec<_> = tree
                .nodes()
                .filter(|node| matches!(node.kind, NodeKind::TextField(_)))
                .map(|node| node.id)
                .collect();
            ids.sort_by_key(|id| id.index());
            ids
        };
        assert_eq!(ids.len(), 4);
        core.borrow_mut().tree_mut().clear_dirty();
        for &id in &ids {
            core.borrow_mut()
                .tree_mut()
                .edit_text_field(id, "typed", 5, None);
        }
        core.borrow_mut().tree_mut().clear_dirty();
        fire_action_reports(&core);
        let mut seen = seen.borrow().clone();
        seen.sort();
        let expected: Vec<_> = (0..4).map(|index| (index, "typed".to_string())).collect();
        assert_eq!(seen, expected);
        assert!(core.borrow().tree().is_dirty());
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
