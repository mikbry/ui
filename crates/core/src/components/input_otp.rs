use std::rc::Rc;

pub mod slots;
pub use crate::headless::InputOtpPattern;

use mikui_runtime::reconcile::Facts;
use mikui_runtime::{ActionId, AppTree, ClassParseError, NodeId, NodeKind};
use serde_json::json;

use super::{Component, LowerToTree, LoweringRegistry};
use crate::headless::InputOtp as HeadlessInputOtp;

/// A key [`apply_key`] applies to a focused `"input_otp"` node — the same
/// "dynamically activated Custom node" shape `toggle::activate`/
/// `segmented_select::select` use, except keyed by keystroke rather than
/// click: no `HitTestEntry`/click position can carry "the user typed
/// '7'", so each backend's own keyboard-input path (`mikui-graphics`'s
/// `apply_focused_input_otp_key`, `mikui-console`'s `edit_selected`, a
/// `<input>`'s native `oninput` on `mikui-web`) resolves this itself and
/// calls through here, the one place the actual mutation happens.
#[derive(Debug, Clone, Copy)]
pub enum InputOtpKey {
    Insert(char),
    Backspace,
}

/// `value` is a start value, which the component then owns.
const FACTS: Facts = Facts {
    own_props: &["value"],
    action_props: &["on_complete_action"],
    ..Facts::NONE
};

/// Cross-platform `InputOtp` (#582) — a fixed-length one-time-code field,
/// shadcn's `input-otp.tsx` (itself a thin wrapper around the `input-otp`
/// library). Lowers through `NodeKind::Custom` (`type_name =
/// "input_otp"`, see [`super::Badge`]'s own doc for why): unlike
/// [`super::TextField`], which has no action hook at all to notify a host
/// of a change (see that type's own doc), this needs one — a filled code
/// should be able to auto-submit — so `on_complete` is a fixed, zero-arg
/// action (Pattern A, same shape [`super::Toggle`]'s `on_check`/
/// `on_uncheck` use), fired by [`apply_key`] the moment [`HeadlessInputOtp::
/// is_complete`] transitions from `false` to `true`.
pub struct InputOtp {
    value: String,
    length: usize,
    disabled: bool,
    class: String,
    on_complete: Option<Rc<dyn Fn()>>,
    slots: Option<slots::Options>,
    origin: crate::origin::Origin,
}

impl InputOtp {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(length: usize) -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            value: String::new(),
            length,
            disabled: false,
            class: String::new(),
            on_complete: None,
            slots: None,
        }
    }

    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.value = value.into();
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// With projected slots, supplying a class delegates the container width
    /// to the host stylesheet. The bundled defaults supply the slot width
    /// until an application rule overrides it.
    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    pub fn on_complete<F>(mut self, handler: F) -> Self
    where
        F: Fn() + 'static,
    {
        self.on_complete = Some(Rc::new(handler));
        self
    }
}

impl Component for InputOtp {
    fn id(&self) -> Option<&str> {
        self.slots.as_ref()?.id.as_deref()
    }
}

impl LowerToTree for InputOtp {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        if let Some(options) = self.slots.take() {
            return slots::lower(self, options, tree, parent, _registry);
        }
        // `HeadlessInputOtp::from_value` truncates an overlong initial
        // value to `length` — routed through here so a caller passing
        // `.value("too many digits")` can't desync the tree's `value`
        // from what `apply_key` would ever let it reach on its own.
        let otp = HeadlessInputOtp::from_value(std::mem::take(&mut self.value), self.length);
        let class = std::mem::take(&mut self.class);
        let on_complete_action = self.on_complete.take().map(|handler| {
            tree.actions_mut().register_local(move |ctx| {
                handler();
                ctx.mark_dirty();
            })
        });

        let props = json!({
            "value": otp.value(),
            "length": otp.length(),
            "disabled": self.disabled,
            "on_complete_action": on_complete_action,
        });
        let id = tree.push_custom(parent, "input_otp", props, class)?;
        tree.set_facts(id, &FACTS);
        // The view may have shortened the code.
        tree.set_before_compare(id, |_, _, kind| {
            if let NodeKind::Custom { props, .. } = kind {
                let length = props["length"].as_u64().unwrap_or_default() as usize;
                let value = props["value"].as_str().unwrap_or_default();
                props["value"] = json!(HeadlessInputOtp::from_value(value, length).value());
            }
        });
        tree.own_actions(id, on_complete_action);
        Ok(id)
    }
}

/// Apply `key` to the `"input_otp"` node at `id`. Mirrors `mikui_graphics`'s
/// own `pointer`-module-style dispatch functions' shape (not literally
/// shared code, since this crate has no `pointer` module of its own):
/// `None` means `id` isn't (or is no longer) an `"input_otp"` node at
/// all — the caller's cue to try some other handler; `Some(None)` means
/// the key was recognized and applied (or legitimately rejected, e.g. a
/// letter against the digits-only default) with nothing to fire yet;
/// `Some(Some(action))` means the value just became complete and
/// `on_complete` must fire.
pub fn apply_key(tree: &mut AppTree, id: NodeId, key: InputOtpKey) -> Option<Option<ActionId>> {
    let node = tree.get(id)?;
    let NodeKind::Custom { type_name, props } = &node.kind else {
        return None;
    };
    if type_name != "input_otp" {
        return None;
    }

    let disabled = props
        .get("disabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if disabled {
        return Some(None);
    }

    let value = props
        .get("value")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let length = props.get("length").and_then(|v| v.as_u64()).unwrap_or(6) as usize;
    let on_complete: Option<ActionId> = props
        .get("on_complete_action")
        .and_then(|v| serde_json::from_value(v.clone()).ok());

    let mut otp = HeadlessInputOtp::from_value(value, length);
    let was_complete = otp.is_complete();
    let changed = match key {
        InputOtpKey::Insert(ch) => otp.insert(ch),
        InputOtpKey::Backspace => otp.backspace(),
    };
    if !changed {
        return Some(None);
    }

    // Clone the whole props bag and overwrite only `value` — not rebuilt
    // from a fixed key list — same reason `toggle::activate`'s own
    // identical comment gives.
    let mut new_props = props.clone();
    new_props["value"] = json!(otp.value());
    tree.set_custom_props(id, &new_props);

    if otp.is_complete() && !was_complete {
        Some(on_complete)
    } else {
        Some(None)
    }
}

/// Replace the `"input_otp"` node at `id`'s whole value with `raw_value`,
/// filtered down to accepted characters and truncated to `length` —
/// `mikui-web`'s own write-back path, called from a real `<input>`'s
/// `oninput` the same way [`apply_key`] is called from a keystroke-by-
/// keystroke backend (`mikui-graphics`, `mikui-console`). A native `<input>`
/// already resolved typing, backspacing, selection-replace and paste
/// into one final string before `oninput` ever fires — there is no
/// keystroke left to replay through [`apply_key`], only the resulting
/// value to accept or reject wholesale, so this takes a `&str` instead
/// of an [`InputOtpKey`]. Built on [`crate::headless::InputOtp::paste`]
/// rather than `from_value` for the same reason `apply_key`'s own
/// `InputOtpKey::Insert` arm can't just push a raw char onto `value`
/// uncounted: `raw_value` comes from a plain `<input type="text">`
/// (`inputmode="numeric"` is only a soft mobile-keyboard hint, not an
/// enforcement), so it may still contain characters the digits-only
/// default rejects
/// and needs the exact same accept/truncate pass a paste does — starting
/// from an empty value each time (not `raw_value`'s predecessor) so a
/// shrink (the user backspaced inside the native field) is honored
/// too, not just a grow.
pub fn replace_value(tree: &mut AppTree, id: NodeId, raw_value: &str) -> Option<Option<ActionId>> {
    replace(tree, id, raw_value, None)
}

/// [`replace_value`] for the text that an input method confirmed. `start` is
/// the value when the composition began. The confirmed text is compared with
/// it, not with what a program wrote meanwhile: if it reads as `start` again,
/// the user changed nothing and the program's value stays.
pub fn replace_composed_value(
    tree: &mut AppTree,
    id: NodeId,
    raw_value: &str,
    start: &str,
) -> Option<Option<ActionId>> {
    replace(tree, id, raw_value, Some(start))
}

fn replace(
    tree: &mut AppTree,
    id: NodeId,
    raw_value: &str,
    start: Option<&str>,
) -> Option<Option<ActionId>> {
    let node = tree.get(id)?;
    let NodeKind::Custom { type_name, props } = &node.kind else {
        return None;
    };
    if type_name != "input_otp" {
        return None;
    }

    let disabled = props
        .get("disabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if disabled {
        return Some(None);
    }

    let length = props.get("length").and_then(|v| v.as_u64()).unwrap_or(6) as usize;
    let on_complete: Option<ActionId> = props
        .get("on_complete_action")
        .and_then(|v| serde_json::from_value(v.clone()).ok());
    let current = props.get("value").and_then(|v| v.as_str()).unwrap_or("");
    let before = start.unwrap_or(current);
    let was_complete = props.get("value").is_some() && before.chars().count() >= length;

    let mut otp = HeadlessInputOtp::new(length);
    otp.paste(raw_value);
    if start == Some(otp.value()) {
        return Some(None);
    }
    let completed = otp.value() != before && otp.is_complete() && !was_complete;
    if otp.value() != current {
        let mut new_props = props.clone();
        new_props["value"] = json!(otp.value());
        tree.set_custom_props(id, &new_props);
    }

    if completed {
        Some(on_complete)
    } else {
        Some(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{Badge, Mikui};
    use std::cell::Cell;

    fn props_of(tree: &AppTree, id: NodeId) -> serde_json::Value {
        let NodeKind::Custom { props, .. } = &tree.get(id).unwrap().kind else {
            panic!("expected a Custom node")
        };
        props.clone()
    }

    #[test]
    fn lowers_to_a_custom_node_with_value_and_length() {
        let app = Mikui::new().child(InputOtp::new(4).value("12"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let props = props_of(app.tree(), root.children[0]);
        assert_eq!(props["value"], serde_json::json!("12"));
        assert_eq!(props["length"], serde_json::json!(4));
    }

    #[test]
    fn apply_key_insert_appends_a_digit() {
        let mut app = Mikui::new().child(InputOtp::new(4));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        let outcome = apply_key(app.tree_mut(), id, InputOtpKey::Insert('1'));
        assert_eq!(outcome, Some(None));
        assert_eq!(props_of(app.tree(), id)["value"], serde_json::json!("1"));
    }

    #[test]
    fn apply_key_fires_on_complete_exactly_once_when_the_value_fills() {
        let fired = Rc::new(Cell::new(0u32));
        let fired_in = Rc::clone(&fired);
        let mut app = Mikui::new().child(InputOtp::new(2).on_complete(move || {
            fired_in.set(fired_in.get() + 1);
        }));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        let first = apply_key(app.tree_mut(), id, InputOtpKey::Insert('1'));
        assert_eq!(first, Some(None), "not complete yet, no action to fire");

        let second = apply_key(app.tree_mut(), id, InputOtpKey::Insert('2'));
        let Some(Some(action)) = second else {
            panic!("expected an on_complete action once the value fills")
        };
        app.tree().actions().fire(action);
        assert_eq!(fired.get(), 1);

        // A rejected character against an already-complete value changes
        // nothing, so it must not refire.
        let rejected = apply_key(app.tree_mut(), id, InputOtpKey::Insert('x'));
        assert_eq!(rejected, Some(None));
    }

    #[test]
    fn composed_text_that_reads_as_the_start_keeps_the_programs_code() {
        for (raw, program) in [("12-", "56"), ("12あ", "5678")] {
            let mut app = Mikui::new().child(InputOtp::new(4).value("12").on_complete(|| {}));
            let id = app.tree().get(app.tree().root()).unwrap().children[0];
            replace_value(app.tree_mut(), id, program);
            let outcome = replace_composed_value(app.tree_mut(), id, raw, "12");
            assert_eq!(outcome, Some(None), "{raw}");
            assert_eq!(props_of(app.tree(), id)["value"], json!(program), "{raw}");
        }
    }

    #[test]
    fn apply_key_on_a_non_input_otp_node_returns_none() {
        let mut app = Mikui::new().child(Badge::new("v1"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];
        assert_eq!(apply_key(app.tree_mut(), id, InputOtpKey::Backspace), None);
    }

    #[test]
    fn apply_key_rejects_input_on_a_disabled_field() {
        let mut app = Mikui::new().child(InputOtp::new(4).disabled(true));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];
        let outcome = apply_key(app.tree_mut(), id, InputOtpKey::Insert('1'));
        assert_eq!(outcome, Some(None));
        assert_eq!(props_of(app.tree(), id)["value"], serde_json::json!(""));
    }

    #[test]
    fn replace_value_filters_non_digits_and_truncates_to_length() {
        let mut app = Mikui::new().child(InputOtp::new(4));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        let outcome = replace_value(app.tree_mut(), id, "1a2-3456");
        assert_eq!(outcome, Some(None), "not yet complete when this call lands");
        assert_eq!(props_of(app.tree(), id)["value"], serde_json::json!("1234"));
    }

    #[test]
    fn replace_value_honors_a_shrink_not_just_a_grow() {
        let mut app = Mikui::new().child(InputOtp::new(4).value("1234"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        // The native `<input>` reports its own post-backspace value, not
        // a delta — `replace_value` must replace, not append.
        replace_value(app.tree_mut(), id, "12");
        assert_eq!(props_of(app.tree(), id)["value"], serde_json::json!("12"));
    }

    #[test]
    fn replace_value_fires_on_complete_exactly_once_when_the_value_fills() {
        let fired = Rc::new(Cell::new(0u32));
        let fired_in = Rc::clone(&fired);
        let mut app = Mikui::new().child(InputOtp::new(2).on_complete(move || {
            fired_in.set(fired_in.get() + 1);
        }));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];

        let first = replace_value(app.tree_mut(), id, "1");
        assert_eq!(first, Some(None));

        let Some(Some(action)) = replace_value(app.tree_mut(), id, "12") else {
            panic!("expected an on_complete action once the value fills")
        };
        app.tree().actions().fire(action);
        assert_eq!(fired.get(), 1);

        // Re-reporting the same already-complete value is a no-op, not a
        // refire — the native `<input>`'s `oninput` can fire again with
        // an unchanged value (e.g. a no-op keypress).
        let unchanged = replace_value(app.tree_mut(), id, "12");
        assert_eq!(unchanged, Some(None));
    }

    #[test]
    fn replace_value_on_a_non_input_otp_node_returns_none() {
        let mut app = Mikui::new().child(Badge::new("v1"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];
        assert_eq!(replace_value(app.tree_mut(), id, "12"), None);
    }

    #[test]
    fn replace_value_rejects_input_on_a_disabled_field() {
        let mut app = Mikui::new().child(InputOtp::new(4).disabled(true));
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];
        let outcome = replace_value(app.tree_mut(), id, "12");
        assert_eq!(outcome, Some(None));
        assert_eq!(props_of(app.tree(), id)["value"], serde_json::json!(""));
    }
}
