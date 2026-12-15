use std::rc::Rc;

use mikui_runtime::{ActionId, AppTree, ClassParseError, NodeId, NodeKind};
use serde_json::json;

use super::{Component, LowerToTree, LoweringRegistry};
use crate::headless::Toggle as HeadlessToggle;

/// Cross-platform `Toggle`/`Switch` component (#580).
///
/// Like [`super::MenuList`]/[`super::Badge`], `Toggle` lowers through the
/// [`NodeKind::Custom`] extension slot (`type_name = "toggle"`) rather than
/// a dedicated `NodeKind` variant — see [`super::MenuList`]'s doc for why
/// (`NodeKind` is not `#[non_exhaustive]`). Unlike `Badge`, this is a new
/// schema: `mikui-wgpu`'s `components::toggle`/`crate::headless::Toggle`
/// predate this issue but, before #580, had no `AppTree` wiring on *any*
/// backend — a host had to paint the scene primitive and drive the
/// headless state machine by hand. This builder is `mikui-core`'s
/// declarative front door onto that same headless logic.
///
/// The interaction logic itself — the checked/disabled state machine — is
/// [`crate::headless::Toggle`]; this builder only lowers construction-time
/// data (the node's starting `checked`/`disabled`, plus the user's
/// `on_change` handler) into the tree. Every backend's activation path
/// (console Space/Enter, wgpu click, …) drives the live state through
/// [`activate`] below, which is the single place a transient
/// `crate::headless::Toggle` actually runs — not reimplemented per
/// backend. `mikui-web` is the one exception, and deliberately so: it
/// renders a real `<input type="checkbox" role="switch">` and lets the
/// browser own the click-to-flip semantics *natively* (the same "lean on a
/// native primitive" choice this crate already makes for `TextField`'s
/// typing and `ScrollArea`'s scrolling) — but still calls [`activate`]
/// from its `onchange` handler to keep the tree's own `checked` prop (and
/// the `on_change` firing) in lockstep, rather than hand-rolling that part
/// a fourth time.
pub struct Toggle {
    label: String,
    checked: bool,
    disabled: bool,
    class: String,
    on_change: Option<Rc<dyn Fn(bool)>>,
}

impl Toggle {
    pub fn new() -> Self {
        Self {
            label: String::new(),
            checked: false,
            disabled: false,
            class: String::new(),
            on_change: None,
        }
    }

    /// Visible text alongside the switch — shadcn's own `Switch` has none
    /// (it is normally paired with a separate `<Label>`), but
    /// `mikui-console` has no sibling-label composition story (ADR 0015's
    /// "flat, no-nested-box-model" console rule), so this builder carries
    /// an optional label directly. `mikui-console` renders it as `[x]
    /// label`/`[ ] label`; `mikui-web` renders it in a `<span
    /// class="toggle-label">` next to the `<input>`; `mikui-wgpu`'s
    /// `bridge::builtins::ToggleRenderer` paints it via
    /// `components::toggle_with_label` to the right of the track, and
    /// widens the hit rect to cover it too.
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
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

    /// Fires with the toggle's new value every time [`activate`] actually
    /// flips it (never on a disabled node — same no-op-when-disabled
    /// contract [`crate::headless::Toggle::set_checked`] already has).
    pub fn on_change<F>(mut self, handler: F) -> Self
    where
        F: Fn(bool) + 'static,
    {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl Default for Toggle {
    fn default() -> Self {
        Self::new()
    }
}

impl Component for Toggle {}

impl LowerToTree for Toggle {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let label = std::mem::take(&mut self.label);
        let class = std::mem::take(&mut self.class);
        let checked = self.checked;
        let disabled = self.disabled;
        let on_change = self.on_change.take();

        // Two fixed-value actions (one per possible new value), the same
        // "bake the outcome into the registered closure" trick
        // `MenuList::on_select` uses per item — `ActionRegistry`'s fired
        // closure takes no live value (`FnMut(&mut RuntimeCtx)`, see
        // `Button::on_press`), so there is no way to thread `activate`'s
        // freshly-computed `bool` through a *single* registered action.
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
            "label": label,
            "checked": checked,
            "disabled": disabled,
            "on_check_action": on_check_action,
            "on_uncheck_action": on_uncheck_action,
        });
        let id = tree.push_custom(parent, "toggle", props, class)?;
        tree.own_actions(id, on_check_action.into_iter().chain(on_uncheck_action));
        Ok(id)
    }
}

/// Flip a `"toggle"` node's `checked` prop through a transient
/// [`crate::headless::Toggle`], write the result back via
/// [`AppTree::set_custom_props`], and return whichever of
/// `on_check_action`/`on_uncheck_action` matches the new value — the
/// caller fires it exactly like a `Button`'s `on_press` (`tree.actions().
/// fire(id)`).
///
/// Every backend's activation path calls only this — the console run
/// loop's Space/Enter handler, `mikui-wgpu`'s click dispatch, and
/// `mikui-web`'s `onchange` handler alike — so the checked/disabled state
/// transition is written once, here, rather than three times. Returns
/// `None` if `id` isn't a `"toggle"` node, or the node is disabled (the
/// same no-op [`crate::headless::Toggle::set_checked`] already enforces;
/// checked here too, redundantly, for a backend that calls this without
/// first checking a `disabled` DOM/scene attribute itself).
pub fn activate(tree: &mut AppTree, id: NodeId) -> Option<ActionId> {
    let node = tree.get(id)?;
    let NodeKind::Custom { type_name, props } = &node.kind else {
        return None;
    };
    if type_name != "toggle" {
        return None;
    }

    let checked = props
        .get("checked")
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

    // `disabled` is always `false` past the guard above, so the headless
    // builder only needs `checked` — `toggle()` flips it unconditionally.
    let mut headless = HeadlessToggle::builder().checked(checked).build();
    headless.toggle();
    let new_checked = headless.is_checked();

    // Clone the whole props bag and overwrite only `checked` — not
    // rebuilt from a fixed key list — so a node constructed with
    // `mikui-wgpu`'s `ToggleRenderer`-documented `x`/`y`/`width`/`height`
    // overrides (the same escape hatch `Badge`'s schema has) doesn't lose
    // them on its very first click.
    let mut new_props = props.clone();
    new_props["checked"] = json!(new_checked);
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
    fn toggle_lowers_to_a_custom_node_with_its_construction_time_state() {
        let app = Mikui::new().child(
            Toggle::new()
                .label("Airplane mode")
                .checked(true)
                .disabled(false),
        );

        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Custom { type_name, props } = &node.kind else {
            panic!("expected a Custom node")
        };
        assert_eq!(type_name, "toggle");
        assert_eq!(props["label"], serde_json::json!("Airplane mode"));
        assert_eq!(props["checked"], serde_json::json!(true));
        assert_eq!(props["disabled"], serde_json::json!(false));
    }

    #[test]
    fn activate_flips_checked_and_writes_it_back_to_the_tree() {
        let mut app = Mikui::new().child(Toggle::new().checked(false));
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
    fn activate_preserves_props_it_does_not_own() {
        // #580 (advisor round): a node built directly via
        // `tree.push_custom` (bypassing the `Toggle` builder) can carry
        // `mikui-wgpu`'s `ToggleRenderer`-documented `x`/`y`/`width`/
        // `height` overrides, the same escape hatch `Badge`'s schema has.
        // `activate` must not silently drop them on the first click by
        // rebuilding `new_props` from a fixed key list.
        let mut app = Mikui::new();
        let root = app.tree().root();
        let id = app
            .tree_mut()
            .push_custom(
                root,
                "toggle",
                json!({"checked": false, "x": 5.0, "width": 44.0}),
                "",
            )
            .unwrap();

        activate(app.tree_mut(), id);

        let props = props_of(app.tree(), id);
        assert_eq!(props["checked"], serde_json::json!(true));
        assert_eq!(props["x"], serde_json::json!(5.0));
        assert_eq!(props["width"], serde_json::json!(44.0));
    }

    #[test]
    fn activate_fires_on_change_with_the_new_value() {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let seen_in = Rc::clone(&seen);
        let mut app = Mikui::new().child(
            Toggle::new()
                .checked(false)
                .on_change(move |checked| seen_in.borrow_mut().push(checked)),
        );
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        let action = activate(app.tree_mut(), id).expect("on_change registers an action");
        app.tree().actions().fire(action);
        assert_eq!(*seen.borrow(), vec![true]);

        let action = activate(app.tree_mut(), id).expect("on_change registers an action");
        app.tree().actions().fire(action);
        assert_eq!(*seen.borrow(), vec![true, false]);
    }

    #[test]
    fn activate_on_a_disabled_toggle_is_a_no_op() {
        let mut app = Mikui::new().child(Toggle::new().checked(false).disabled(true));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        assert!(activate(app.tree_mut(), id).is_none());
        assert_eq!(
            props_of(app.tree(), id)["checked"],
            serde_json::json!(false),
            "a disabled toggle must not flip"
        );
    }

    #[test]
    fn activate_uses_live_checked_disabled_and_action_props() {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let seen_in = Rc::clone(&seen);
        let mut app = Mikui::new()
            .child(Toggle::new().on_change(move |checked| seen_in.borrow_mut().push(checked)));
        let id = app.tree().get(app.tree().root()).unwrap().children[0];
        let mut props = props_of(app.tree(), id);
        props["checked"] = json!(true);
        props["disabled"] = json!(true);
        app.tree_mut().set_custom_props(id, &props);

        assert!(activate(app.tree_mut(), id).is_none());
        assert_eq!(props_of(app.tree(), id), props);
        assert!(seen.borrow().is_empty());

        props["disabled"] = json!(false);
        app.tree_mut().set_custom_props(id, &props);
        let action = activate(app.tree_mut(), id).unwrap();
        assert_eq!(props_of(app.tree(), id)["checked"], json!(false));
        assert!(seen.borrow().is_empty(), "the caller owns action dispatch");
        app.tree().actions().fire(action);
        assert_eq!(*seen.borrow(), vec![false]);

        let mut props = props_of(app.tree(), id);
        props["on_check_action"] = json!(null);
        app.tree_mut().set_custom_props(id, &props);
        assert!(activate(app.tree_mut(), id).is_none());
        assert_eq!(props_of(app.tree(), id)["checked"], json!(true));
        assert_eq!(*seen.borrow(), vec![false]);
    }

    #[test]
    fn activate_on_a_non_toggle_node_is_a_no_op() {
        let mut app = Mikui::new().child(super::super::Badge::new("x"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        assert!(activate(app.tree_mut(), id).is_none());
    }
}
