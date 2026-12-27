use std::rc::Rc;

use mikui_runtime::reconcile::Facts;
use mikui_runtime::{ActionValue, AppTree, ClassParseError, NodeId, NodeKind};
use serde_json::json;

use super::{Component, LowerToTree, LoweringRegistry};
use crate::headless::TextareaEditState;

/// The value is a start value: the area then owns its text and selection.
const FACTS: Facts = Facts {
    own_props: &["value", "caret", "anchor", "preferred_column"],
    ..Facts::NONE
};

/// Cross-platform `Textarea` component (#581) — a multi-line editable text
/// area.
///
/// Lowers through the [`NodeKind::Custom`] extension slot (`type_name =
/// "textarea"`), **not** [`NodeKind::TextField`]: that node kind is
/// single-line by design at multiple layers (see
/// [`crate::headless::textarea`]'s own module doc), so a genuinely
/// multi-line field gets its own node kind rather than retrofitting that
/// one. The live `value`/`caret`/`anchor`/`preferred_column` all live in
/// this node's props, the same way [`super::Checkbox`]'s `checked` does —
/// every backend drives them through [`edit`], the one write-back path,
/// rather than each backend reimplementing caret/selection logic.
///
/// [`on_change`](Self::on_change) reports each change the user makes, as on
/// [`super::TextField`]. The current value also lives in the tree, so code
/// holding a `NodeId` and the tree can read it back.
///
/// An input method composition reports once, when it ends, if it changed the
/// text. A program's write during it
/// ([`AppTree::set_custom_props`]) is held until the end and dropped if the
/// text changed, as described by
/// [`AppTree::begin_text_composition`].
pub struct Textarea {
    value: String,
    placeholder: String,
    rows: u32,
    autosize: bool,
    disabled: bool,
    html_id: Option<String>,
    accessible_name: Option<String>,
    class: String,
    on_change: Option<Rc<dyn Fn(String)>>,
    origin: crate::origin::Origin,
}

impl Textarea {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(value: impl Into<String>) -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            value: value.into(),
            placeholder: String::new(),
            rows: 3,
            autosize: false,
            disabled: false,
            html_id: None,
            accessible_name: None,
            class: String::new(),
            on_change: None,
        }
    }

    /// Call `handler` with the new text after each change the user makes.
    /// Moving the caret or the selection, and a write by the program, report
    /// nothing.
    pub fn on_change(mut self, handler: impl Fn(String) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// Visible row count — `mikui-web` sets the real `<textarea rows="…">`
    /// attribute; `mikui-graphics`/`mikui-console` use it to size the field's
    /// painted/printed height. Default `3`, matching shadcn's own
    /// `Textarea` default.
    pub fn rows(mut self, rows: u32) -> Self {
        self.rows = rows;
        self
    }

    /// Grow with the text, starting at the recipe's minimum height.
    /// An explicit height class takes precedence.
    pub fn autosize(mut self, autosize: bool) -> Self {
        self.autosize = autosize;
        self
    }

    /// Stable DOM id for the textarea.
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.html_id = Some(id.into());
        self
    }

    /// Name the editor for assistive technology when it has no visible label.
    pub fn accessible_name(mut self, name: impl Into<String>) -> Self {
        self.accessible_name = Some(name.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }
}

impl Default for Textarea {
    #[cfg_attr(debug_assertions, track_caller)]
    fn default() -> Self {
        Self::new("")
    }
}

impl Component for Textarea {
    fn id(&self) -> Option<&str> {
        self.html_id.as_deref()
    }
}

impl LowerToTree for Textarea {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let value = std::mem::take(&mut self.value);
        let placeholder = std::mem::take(&mut self.placeholder);
        let class = std::mem::take(&mut self.class);
        let caret = value.len();

        let mut props = json!({
            "value": value,
            "placeholder": placeholder,
            "rows": self.rows,
            "disabled": self.disabled,
            "caret": caret,
            "anchor": null,
            "preferred_column": null,
        });
        if let Some(id) = self.html_id.take() {
            props["id"] = id.into();
        }
        let id = tree.push_custom(parent, "textarea", props, class)?;
        tree.set_facts(id, &FACTS);
        if let Some(handler) = self.on_change.take() {
            let action = tree.actions_mut().register_local(move |ctx| {
                if let Some(ActionValue::Text(text)) = ctx.take_value() {
                    handler(text);
                    ctx.mark_dirty();
                }
            });
            tree.set_text_change_action(id, action);
        }
        if self.autosize {
            tree.set_presentation(
                id,
                mikui_runtime::view_geometry::TextContentHeight {
                    minimum: mikui_style::textarea::textarea().min_autosized_height,
                },
            );
        }
        if let Some(name) = self
            .accessible_name
            .take()
            .filter(|name| !name.trim().is_empty())
        {
            tree.set_presentation(
                id,
                mikui_runtime::view_geometry::ElementAttributes(vec![("aria-label", name)]),
            );
        }
        Ok(id)
    }
}

/// Read a `"textarea"` node's live `value`/`caret`/`anchor`/
/// `preferred_column` props into a transient [`TextareaEditState`], run
/// `f` against it, and write the result back via
/// [`AppTree::set_custom_props`] — the one write-back path every backend's
/// activation path drives, mirrors [`super::checkbox::activate`]'s own
/// contract (clone the whole props bag, overwrite only the keys this type
/// owns, never rebuild from a fixed key list — so a backend-specific extra
/// prop like `x`/`y`/`width`/`height` round-trips untouched).
///
/// `preferred_column` is the one prop with no visible-state meaning of its
/// own: it exists purely so a chain of `move_up`/`move_down` calls, each
/// arriving as its own fresh [`TextareaEditState`] (same per-edit rebuild
/// every backend already does for [`super::TextField`]), still lands on
/// the *original* column rather than narrowing to whatever a too-short
/// line in between clamped it to — see
/// [`TextareaEditState::with_preferred_column`]'s own doc.
///
/// This is the user's path: a changed text is queued for the change handler,
/// except during a composition (see [`AppTree::edit_textarea`]). Hosts then
/// fire what [`AppTree::take_action_report`] returns.
///
/// Returns `false` (and does not call `f`) if `id` isn't a `"textarea"`
/// node, or the node is disabled and not composing. Also `false` if `f`
/// changed the text of a read-only node, which keeps what it had.
pub fn edit(tree: &mut AppTree, id: NodeId, f: impl FnOnce(&mut TextareaEditState)) -> bool {
    let Some(node) = tree.get(id) else {
        return false;
    };
    let NodeKind::Custom { type_name, props } = &node.kind else {
        return false;
    };
    if type_name != "textarea" {
        return false;
    }
    let disabled = props
        .get("disabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    // A field disabled during a composition still takes the final text.
    if disabled && !tree.is_composing(id) {
        return false;
    }

    let value = props.get("value").and_then(|v| v.as_str()).unwrap_or("");
    let caret = props.get("caret").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let anchor = props
        .get("anchor")
        .and_then(|v| v.as_u64())
        .map(|v| v as usize);
    let preferred_column = props
        .get("preferred_column")
        .and_then(|v| v.as_u64())
        .map(|v| v as usize);

    let mut state =
        TextareaEditState::from_parts(value, caret, anchor).with_preferred_column(preferred_column);
    f(&mut state);

    let mut new_props = props.clone();
    new_props["value"] = json!(state.text());
    new_props["caret"] = json!(state.caret());
    new_props["anchor"] = json!(state.anchor());
    new_props["preferred_column"] = json!(state.preferred_column());
    tree.edit_textarea(id, &new_props);
    // A read-only area refuses a new text.
    matches!(tree.get(id).map(|node| &node.kind),
        Some(NodeKind::Custom { props, .. }) if props["value"] == new_props["value"])
}

/// Before a write that changes something else: leave the text of a composing
/// textarea out, so that it does not count as a write of it.
pub(crate) fn leave_text(tree: &AppTree, id: NodeId, props: &mut serde_json::Value) {
    if let (true, Some(props)) = (tree.is_composing(id), props.as_object_mut()) {
        for key in FACTS.own_props {
            props.remove(*key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Mikui;

    fn props_of(tree: &AppTree, id: NodeId) -> serde_json::Value {
        let NodeKind::Custom { props, .. } = &tree.get(id).unwrap().kind else {
            panic!("expected a Custom node")
        };
        props.clone()
    }

    #[test]
    fn textarea_lowers_to_a_custom_node_with_its_construction_time_state() {
        let app = Mikui::new().child(Textarea::new("hello\nworld").rows(5).disabled(false));
        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Custom { type_name, props } = &node.kind else {
            panic!("expected a Custom node")
        };
        assert_eq!(type_name, "textarea");
        assert_eq!(props["value"], json!("hello\nworld"));
        assert_eq!(props["rows"], json!(5));
        assert_eq!(props["disabled"], json!(false));
        assert_eq!(props["caret"], json!("hello\nworld".len()));
        assert_eq!(props["anchor"], json!(null));
    }

    #[test]
    fn autosize_is_presentation_and_survives_editor_changes() {
        use mikui_runtime::view_geometry::TextContentHeight;

        let mut app = Mikui::new().child(Textarea::new("").autosize(true));
        let id = app.tree().get(app.tree().root()).unwrap().children[0];
        assert_eq!(
            app.tree()
                .presentation::<TextContentHeight>(id)
                .unwrap()
                .minimum,
            64
        );
        assert!(edit(app.tree_mut(), id, |state| state.insert_newline()));
        assert_eq!(
            app.tree()
                .presentation::<TextContentHeight>(id)
                .unwrap()
                .minimum,
            64
        );
        assert!(props_of(app.tree(), id).get("autosize").is_none());
    }

    #[test]
    fn edit_inserts_a_character_and_writes_the_new_caret_back() {
        let mut app = Mikui::new().child(Textarea::new("ab"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        let changed = edit(app.tree_mut(), id, |state| {
            state.move_left(false);
            state.insert_char('x');
        });
        assert!(changed);
        let props = props_of(app.tree(), id);
        assert_eq!(props["value"], json!("axb"));
        assert_eq!(props["caret"], json!(2));
    }

    #[test]
    fn edit_inserts_a_newline() {
        let mut app = Mikui::new().child(Textarea::new("ab"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        edit(app.tree_mut(), id, |state| {
            state.move_left(false);
            state.insert_newline();
        });
        assert_eq!(props_of(app.tree(), id)["value"], json!("a\nb"));
    }

    #[test]
    fn edit_persists_preferred_column_across_separate_calls() {
        let mut app = Mikui::new().child(Textarea::new("abcd\nxy\nefgh"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        // Land at column 3 of line 1 first.
        edit(app.tree_mut(), id, |state| {
            *state = TextareaEditState::from_parts("abcd\nxy\nefgh", 3, None);
        });
        edit(app.tree_mut(), id, |state| state.move_down(false));
        assert_eq!(
            props_of(app.tree(), id)["caret"],
            json!(7),
            "clamped to the end of the short line"
        );
        assert_eq!(props_of(app.tree(), id)["preferred_column"], json!(3));

        // A brand-new `edit` call (its own fresh `TextareaEditState`,
        // same as every real backend's write-back cycle) still lands on
        // the original column 3 of line 3, not the clamped 2.
        edit(app.tree_mut(), id, |state| state.move_down(false));
        assert_eq!(props_of(app.tree(), id)["caret"], json!(11));
    }

    #[test]
    fn edit_on_a_disabled_textarea_is_a_no_op() {
        let mut app = Mikui::new().child(Textarea::new("ab").disabled(true));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        let changed = edit(app.tree_mut(), id, |state| state.insert_char('x'));
        assert!(!changed);
        assert_eq!(props_of(app.tree(), id)["value"], json!("ab"));
    }

    #[test]
    fn edit_on_a_non_textarea_node_is_a_no_op() {
        let mut app = Mikui::new().child(super::super::Badge::new("x"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        assert!(!edit(app.tree_mut(), id, |state| state.insert_char('x')));
    }

    #[test]
    fn edit_preserves_props_it_does_not_own() {
        let mut app = Mikui::new();
        let root = app.tree().root();
        let id = app
            .tree_mut()
            .push_custom(
                root,
                "textarea",
                json!({"value": "ab", "caret": 2, "anchor": null, "x": 5.0, "width": 100.0}),
                "",
            )
            .unwrap();

        edit(app.tree_mut(), id, |state| state.insert_char('c'));

        let props = props_of(app.tree(), id);
        assert_eq!(props["value"], json!("abc"));
        assert_eq!(props["x"], json!(5.0));
        assert_eq!(props["width"], json!(100.0));
    }
}
