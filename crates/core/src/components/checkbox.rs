use std::rc::Rc;

use mikui_runtime::{ActionId, AppTree, ClassParseError, NodeId, NodeKind};
use serde_json::json;

use super::{Component, LowerToTree, LoweringRegistry};
use crate::headless::Checkbox as HeadlessCheckbox;

/// Cross-platform `Checkbox` component (#581).
///
/// Lowers through the [`NodeKind::Custom`] extension slot (`type_name =
/// "checkbox"`) — see [`super::MenuList`]'s doc for why. Structurally
/// identical to [`super::Toggle`]'s own builder (same two-fixed-action
/// `on_change` trick, same "every backend drives the live state through
/// [`activate`]" contract) — the only new data is `indeterminate`, a
/// display-only tri-state flag independent of `checked` (see
/// [`crate::headless::Checkbox`]'s own doc).
///
/// Unlike `Toggle`, a checkbox is normally paired with a separate
/// [`super::Label`] rather than carrying its own inline label text, so
/// this builder has no `.label(...)` — matching shadcn's own `Checkbox`
/// (no built-in label prop) rather than `Toggle`'s console-driven
/// exception.
pub struct Checkbox {
    checked: bool,
    indeterminate: bool,
    disabled: bool,
    class: String,
    on_change: Option<Rc<dyn Fn(bool)>>,
}

impl Checkbox {
    pub fn new() -> Self {
        Self {
            checked: false,
            indeterminate: false,
            disabled: false,
            class: String::new(),
            on_change: None,
        }
    }

    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    /// Display-only tri-state flag (e.g. a "select all" checkbox whose
    /// children are only partly checked) — see
    /// [`crate::headless::Checkbox`]'s own doc for why it is independent
    /// of `checked` and why activating the checkbox always clears it.
    pub fn indeterminate(mut self, indeterminate: bool) -> Self {
        self.indeterminate = indeterminate;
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

    /// Fires with the checkbox's new value every time [`activate`]
    /// actually flips it — same no-op-when-disabled contract
    /// [`crate::headless::Checkbox::set_checked`] already has.
    pub fn on_change<F>(mut self, handler: F) -> Self
    where
        F: Fn(bool) + 'static,
    {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl Default for Checkbox {
    fn default() -> Self {
        Self::new()
    }
}

impl Component for Checkbox {}

impl LowerToTree for Checkbox {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let class = std::mem::take(&mut self.class);
        let checked = self.checked;
        let indeterminate = self.indeterminate;
        let disabled = self.disabled;
        let on_change = self.on_change.take();

        let on_check_action: Option<ActionId> = on_change.as_ref().map(|handler| {
            let handler = Rc::clone(handler);
            tree.actions_mut().register_local(move |ctx| {
                handler(true);
                ctx.mark_dirty();
            })
        });
        let on_uncheck_action: Option<ActionId> = on_change.map(|handler| {
            tree.actions_mut().register_local(move |ctx| {
                handler(false);
                ctx.mark_dirty();
            })
        });

        let props = json!({
            "checked": checked,
            "indeterminate": indeterminate,
            "disabled": disabled,
            "on_check_action": on_check_action,
            "on_uncheck_action": on_uncheck_action,
        });
        tree.push_custom(parent, "checkbox", props, class)
    }
}

/// Flip a `"checkbox"` node's `checked` prop (clearing `indeterminate`)
/// through a transient [`crate::headless::Checkbox`], write the result
/// back via [`AppTree::set_custom_props`], and return whichever of
/// `on_check_action`/`on_uncheck_action` matches the new value — mirrors
/// [`super::toggle::activate`] exactly; see that function's own doc for
/// the full contract every backend's activation path relies on.
///
/// Returns `None` if `id` isn't a `"checkbox"` node, or the node is
/// disabled.
pub fn activate(tree: &mut AppTree, id: NodeId) -> Option<ActionId> {
    let node = tree.get(id)?;
    let NodeKind::Custom { type_name, props } = &node.kind else {
        return None;
    };
    if type_name != "checkbox" {
        return None;
    }

    let checked = props
        .get("checked")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let indeterminate = props
        .get("indeterminate")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let disabled = props
        .get("disabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let on_check: Option<ActionId> = props
        .get("on_check_action")
        .and_then(|v| serde_json::from_value(v.clone()).ok());
    let on_uncheck: Option<ActionId> = props
        .get("on_uncheck_action")
        .and_then(|v| serde_json::from_value(v.clone()).ok());

    if disabled {
        return None;
    }

    let mut headless = HeadlessCheckbox::builder()
        .checked(checked)
        .indeterminate(indeterminate)
        .build();
    headless.toggle();
    let new_checked = headless.is_checked();

    let mut new_props = props.clone();
    new_props["checked"] = json!(new_checked);
    new_props["indeterminate"] = json!(headless.is_indeterminate());
    tree.set_custom_props(id, &new_props);

    if new_checked {
        on_check
    } else {
        on_uncheck
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Mikui;
    use std::cell::RefCell;

    fn props_of(tree: &AppTree, id: NodeId) -> serde_json::Value {
        let NodeKind::Custom { props, .. } = &tree.get(id).unwrap().kind else {
            panic!("expected a Custom node")
        };
        props.clone()
    }

    #[test]
    fn checkbox_lowers_to_a_custom_node_with_its_construction_time_state() {
        let app = Mikui::new().child(
            Checkbox::new()
                .checked(true)
                .indeterminate(false)
                .disabled(false),
        );

        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Custom { type_name, props } = &node.kind else {
            panic!("expected a Custom node")
        };
        assert_eq!(type_name, "checkbox");
        assert_eq!(props["checked"], serde_json::json!(true));
        assert_eq!(props["indeterminate"], serde_json::json!(false));
        assert_eq!(props["disabled"], serde_json::json!(false));
    }

    #[test]
    fn activate_flips_checked_and_writes_it_back_to_the_tree() {
        let mut app = Mikui::new().child(Checkbox::new().checked(false));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        let fired = activate(app.tree_mut(), id);
        assert!(fired.is_none(), "no on_change was registered");
        assert_eq!(props_of(app.tree(), id)["checked"], serde_json::json!(true));

        activate(app.tree_mut(), id);
        assert_eq!(
            props_of(app.tree(), id)["checked"],
            serde_json::json!(false)
        );
    }

    #[test]
    fn activate_on_an_indeterminate_checkbox_clears_it() {
        let mut app = Mikui::new().child(Checkbox::new().checked(false).indeterminate(true));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        activate(app.tree_mut(), id);
        let props = props_of(app.tree(), id);
        assert_eq!(props["checked"], serde_json::json!(true));
        assert_eq!(props["indeterminate"], serde_json::json!(false));
    }

    #[test]
    fn activate_preserves_props_it_does_not_own() {
        let mut app = Mikui::new();
        let root = app.tree().root();
        let id = app
            .tree_mut()
            .push_custom(
                root,
                "checkbox",
                json!({"checked": false, "x": 5.0, "width": 18.0}),
                "",
            )
            .unwrap();

        activate(app.tree_mut(), id);

        let props = props_of(app.tree(), id);
        assert_eq!(props["checked"], serde_json::json!(true));
        assert_eq!(props["x"], serde_json::json!(5.0));
        assert_eq!(props["width"], serde_json::json!(18.0));
    }

    #[test]
    fn activate_fires_on_change_with_the_new_value() {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let seen_in = Rc::clone(&seen);
        let mut app = Mikui::new().child(
            Checkbox::new()
                .checked(false)
                .on_change(move |checked| seen_in.borrow_mut().push(checked)),
        );
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        let action = activate(app.tree_mut(), id).expect("on_change registers an action");
        app.tree().actions().fire(action);
        assert_eq!(*seen.borrow(), vec![true]);
    }

    #[test]
    fn activate_on_a_disabled_checkbox_is_a_no_op() {
        let mut app = Mikui::new().child(Checkbox::new().checked(false).disabled(true));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        assert!(activate(app.tree_mut(), id).is_none());
        assert_eq!(
            props_of(app.tree(), id)["checked"],
            serde_json::json!(false)
        );
    }

    #[test]
    fn activate_on_a_non_checkbox_node_is_a_no_op() {
        let mut app = Mikui::new().child(super::super::Badge::new("x"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        assert!(activate(app.tree_mut(), id).is_none());
    }
}
