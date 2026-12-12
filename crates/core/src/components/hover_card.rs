use std::time::Duration;

use mikui_runtime::{AppTree, ClassParseError, NodeId, NodeKind, StyleClass};
use serde_json::json;

use super::{Component, LowerToTree, LoweringRegistry, Text};

/// shadcn's default `openDelay`/`closeDelay` (`hover-card.tsx` wraps
/// Radix's own `HoverCardPrimitive.Root`, which defaults to `700`/`300`).
pub const DEFAULT_OPEN_DELAY_MS: u64 = 700;
pub const DEFAULT_CLOSE_DELAY_MS: u64 = 300;

/// Cross-platform `Hover Card` (#582) — shadcn's `hover-card.tsx`.
///
/// ## Why a label-only trigger, same reasoning as `ContextMenu`
///
/// A hover card's trigger needs the same thing a context menu's trigger
/// needs: its own [`mikui_runtime::NodeKind::Custom`] leaf, not arbitrary
/// wrapped content, because hover detection on `mikui-wgpu` (like its
/// right-click detection) is driven entirely by hit-testing
/// (`WalkOptions::hovered_node`, populated from the same `HitTestEntry`
/// list a right-click's own hit-test reads) — a plain `View`/`Text`
/// pushes no `HitTestEntry` at all. See `ContextMenu`'s own doc for the
/// fuller argument; it applies here verbatim.
///
/// ## Why the delay state machine takes an injected `elapsed`, never
/// reads a clock itself
///
/// `std::time::Instant::now()` is unavailable in a plain
/// `wasm32-unknown-unknown` build with no further shim — `mikui-web`'s
/// own `crates/web/src/canvas.rs` already works around this today for
/// its hand-rolled caret-blink port (`caret_blink_anchor_ms: f64`, not
/// `std::time::Instant`), and `mikui-runtime::{advance, caret_visible}`
/// (the shared caret-blink primitive every backend's *own* timer anchor
/// feeds) takes a plain `Duration`, never a clock, for the same reason.
/// [`should_be_open`]/[`pending_deadline`] below follow that exact
/// precedent: pure functions over a caller-supplied `elapsed: Duration`
/// (time since the hover/focus state last flipped), never calling a
/// clock internally. Each backend owns its own anchor:
/// `mikui-wgpu`'s `WgpuApp` anchors with `std::time::Instant` (its own
/// event-loop tick already computes `elapsed` this way for caret blink);
/// `mikui-web`'s DOM backend doesn't call these functions at all — a
/// real `<button>`'s own `mouseenter`/`mouseleave`/`focusin`/`focusout`
/// plus `window.setTimeout` is simpler and more idiomatic there than
/// polling an elapsed-time function, the same reason `mikui-web`'s own
/// text-field caret relies on the browser's native `caret-color`
/// blinking instead of calling `caret_visible` itself.
///
/// ## Scope decisions
///
/// - No cursor-anchored/floating position, same as `ContextMenu`: the
///   open content renders as an ordinary sibling in normal flow, not an
///   overlay. Does not touch `crates/core/src/overlay.rs`/the #271/#652
///   shared overlay contract.
/// - `mikui-console` shows the content the instant the trigger row is
///   selected and hides it the instant selection moves away — no
///   open/close delay at all on that backend (a terminal has no
///   "hovering" concept to delay against; the delays exist purely to
///   avoid a flicker on pointer/focus movement, which doesn't apply to
///   discrete row selection).
/// - Content is a single text block, not arbitrary child content (same
///   "approximate, not pixel-matched" exemption every other #582
///   component already carries — see `Command`'s own doc on this).
pub struct HoverCard {
    trigger_label: String,
    content: String,
    class: String,
    disabled: bool,
    open_delay: Duration,
    close_delay: Duration,
}

impl HoverCard {
    pub fn new(trigger_label: impl Into<String>) -> Self {
        Self {
            trigger_label: trigger_label.into(),
            content: String::new(),
            class: String::new(),
            disabled: false,
            open_delay: Duration::from_millis(DEFAULT_OPEN_DELAY_MS),
            close_delay: Duration::from_millis(DEFAULT_CLOSE_DELAY_MS),
        }
    }

    pub fn content(mut self, content: impl Into<String>) -> Self {
        self.content = content.into();
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn open_delay(mut self, delay: Duration) -> Self {
        self.open_delay = delay;
        self
    }

    pub fn close_delay(mut self, delay: Duration) -> Self {
        self.close_delay = delay;
        self
    }
}

impl Component for HoverCard {}

impl LowerToTree for HoverCard {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let class = std::mem::take(&mut self.class);
        let trigger_label = std::mem::take(&mut self.trigger_label);
        let content = std::mem::take(&mut self.content);
        let disabled = self.disabled;

        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        let wrapper_id = tree.push_view_unchecked(parent, style);

        let trigger_props = json!({
            "label": trigger_label,
            "open": false,
            "disabled": disabled,
            "open_delay_ms": self.open_delay.as_millis() as u64,
            "close_delay_ms": self.close_delay.as_millis() as u64,
        });
        tree.push_custom(
            wrapper_id,
            "hover_card_trigger",
            trigger_props,
            "hover-card-trigger",
        )?;

        let content_style = StyleClass::from_str("hidden".to_string());
        let _ = content_style.parse()?;
        let content_id = tree.push_view_unchecked(wrapper_id, content_style);
        registry.lower_boxed(Box::new(Text::new(content)), tree, content_id)?;

        Ok(wrapper_id)
    }
}

struct TriggerState {
    open: bool,
    disabled: bool,
    open_delay_ms: u64,
    close_delay_ms: u64,
}

fn read_trigger_state(tree: &AppTree, id: NodeId) -> Option<TriggerState> {
    let node = tree.get(id)?;
    let NodeKind::Custom { type_name, props } = &node.kind else {
        return None;
    };
    if type_name != "hover_card_trigger" {
        return None;
    }
    Some(TriggerState {
        open: props.get("open").and_then(|v| v.as_bool()).unwrap_or(false),
        disabled: props
            .get("disabled")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        open_delay_ms: props
            .get("open_delay_ms")
            .and_then(|v| v.as_u64())
            .unwrap_or(DEFAULT_OPEN_DELAY_MS),
        close_delay_ms: props
            .get("close_delay_ms")
            .and_then(|v| v.as_u64())
            .unwrap_or(DEFAULT_CLOSE_DELAY_MS),
    })
}

/// `trigger_id`'s content `View` — its only child, pushed right after it
/// in [`HoverCard`]'s own `lower_to_tree`.
fn content_id_of(tree: &AppTree, trigger_id: NodeId) -> Option<NodeId> {
    let wrapper_id = tree.get(trigger_id)?.parent?;
    let children = tree.get(wrapper_id)?.children.clone();
    let trigger_index = children.iter().position(|&c| c == trigger_id)?;
    children.get(trigger_index + 1).copied()
}

fn write_open(tree: &mut AppTree, id: NodeId, open: bool) -> bool {
    let Some(node) = tree.get(id) else {
        return false;
    };
    let NodeKind::Custom { props, .. } = &node.kind else {
        return false;
    };
    let mut new_props = props.clone();
    new_props["open"] = json!(open);
    tree.set_custom_props(id, &new_props)
}

/// Opens `trigger_id`'s card. `false` if `trigger_id` isn't a
/// `"hover_card_trigger"` node, is disabled, or is already open.
pub fn open_hover_card(tree: &mut AppTree, trigger_id: NodeId) -> bool {
    let Some(state) = read_trigger_state(tree, trigger_id) else {
        return false;
    };
    if state.disabled || state.open {
        return false;
    }
    let changed = write_open(tree, trigger_id, true);
    if changed {
        if let Some(content_id) = content_id_of(tree, trigger_id) {
            let _ = tree.set_class(content_id, "");
        }
    }
    changed
}

/// Closes `trigger_id`'s card. `false` if it isn't a
/// `"hover_card_trigger"` node or is already closed — safe to call
/// unconditionally.
pub fn close_hover_card(tree: &mut AppTree, trigger_id: NodeId) -> bool {
    let Some(state) = read_trigger_state(tree, trigger_id) else {
        return false;
    };
    if !state.open {
        return false;
    }
    let changed = write_open(tree, trigger_id, false);
    if changed {
        if let Some(content_id) = content_id_of(tree, trigger_id) {
            let _ = tree.set_class(content_id, "hidden");
        }
    }
    changed
}

pub fn is_hover_card_open(tree: &AppTree, trigger_id: NodeId) -> bool {
    read_trigger_state(tree, trigger_id).is_some_and(|s| s.open)
}

pub fn hover_card_open_delay(tree: &AppTree, trigger_id: NodeId) -> Option<Duration> {
    read_trigger_state(tree, trigger_id).map(|s| Duration::from_millis(s.open_delay_ms))
}

pub fn hover_card_close_delay(tree: &AppTree, trigger_id: NodeId) -> Option<Duration> {
    read_trigger_state(tree, trigger_id).map(|s| Duration::from_millis(s.close_delay_ms))
}

/// Every `"hover_card_trigger"` node in the tree, open or closed — unlike
/// `ContextMenu::open_trigger_ids`, a backend's own per-trigger hover
/// anchor needs to track a *closed* trigger too (to detect the hover
/// starting in the first place), so this returns all of them rather than
/// only the open ones.
pub fn all_trigger_ids(tree: &AppTree) -> Vec<NodeId> {
    tree.nodes()
        .filter(|n| matches!(&n.kind, NodeKind::Custom { type_name, .. } if type_name == "hover_card_trigger"))
        .map(|n| n.id)
        .collect()
}

/// Given either the content `View` (or anything inside it) or the
/// trigger leaf itself, returns the `"hover_card_trigger"` node id — same
/// fixed-depth-walk shape as `ContextMenu::trigger_for`, for the same
/// reason (this exact tree shape is the only one `HoverCard::
/// lower_to_tree` ever builds).
pub fn trigger_for(tree: &AppTree, node: NodeId) -> Option<NodeId> {
    if read_trigger_state(tree, node).is_some() {
        return Some(node);
    }
    let mut current = node;
    for _ in 0..2 {
        let parent = tree.get(current)?.parent?;
        let siblings = &tree.get(parent)?.children;
        if let Some(&first) = siblings.first() {
            if read_trigger_state(tree, first).is_some() {
                return Some(first);
            }
        }
        current = parent;
    }
    None
}

/// Pure decision, no clock access: given whether the pointer/focus is
/// currently over the trigger-or-content region (`hovering`), how long
/// it has been continuously in that state (`elapsed_since_hover_changed`
/// — time since `hovering` last flipped, not since the card opened), and
/// the configured delays, returns whether the card should be open right
/// now. A backend calls this on every tick/event where `hovering` might
/// have changed, then writes the result through
/// [`open_hover_card`]/[`close_hover_card`] if it differs from the
/// tree's current [`is_hover_card_open`].
pub fn should_be_open(
    currently_open: bool,
    hovering: bool,
    elapsed_since_hover_changed: Duration,
    open_delay: Duration,
    close_delay: Duration,
) -> bool {
    if hovering {
        currently_open || elapsed_since_hover_changed >= open_delay
    } else {
        currently_open && elapsed_since_hover_changed < close_delay
    }
}

/// Companion to [`should_be_open`]: `Some(remaining)` when a state flip
/// is still pending (hovering-but-not-yet-open, or open-but-no-longer-
/// hovering) — the time left until `should_be_open` would flip, so a
/// frame-driven backend (`mikui-wgpu`) can schedule its next wakeup no
/// later than that instead of polling every frame. `None` once stable
/// (nothing pending either way).
pub fn pending_deadline(
    currently_open: bool,
    hovering: bool,
    elapsed_since_hover_changed: Duration,
    open_delay: Duration,
    close_delay: Duration,
) -> Option<Duration> {
    if hovering && !currently_open {
        open_delay.checked_sub(elapsed_since_hover_changed)
    } else if !hovering && currently_open {
        close_delay.checked_sub(elapsed_since_hover_changed)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Mikui;

    fn trigger_id(app: &Mikui) -> NodeId {
        let wrapper = app.tree().get(app.tree().root()).unwrap().children[0];
        app.tree().get(wrapper).unwrap().children[0]
    }

    #[test]
    fn lowers_to_a_trigger_leaf_and_a_hidden_content_view() {
        let app = Mikui::new().child(HoverCard::new("Hover me").content("Details here"));
        let wrapper = app.tree().get(app.tree().root()).unwrap().children[0];
        let children = &app.tree().get(wrapper).unwrap().children;
        assert_eq!(children.len(), 2);
        let trigger = app.tree().get(children[0]).unwrap();
        assert!(
            matches!(&trigger.kind, NodeKind::Custom { type_name, .. } if type_name == "hover_card_trigger")
        );
        let content = app.tree().get(children[1]).unwrap();
        assert!(content.resolved.hidden);
        assert_eq!(content.children.len(), 1);
    }

    #[test]
    fn open_then_close_toggles_state_and_content_visibility() {
        let mut app = Mikui::new().child(HoverCard::new("Hover me").content("Details"));
        let id = trigger_id(&app);
        assert!(!is_hover_card_open(app.tree(), id));

        assert!(open_hover_card(app.tree_mut(), id));
        assert!(is_hover_card_open(app.tree(), id));
        let content_id = content_id_of(app.tree(), id).unwrap();
        assert!(!app.tree().get(content_id).unwrap().resolved.hidden);

        assert!(close_hover_card(app.tree_mut(), id));
        assert!(!is_hover_card_open(app.tree(), id));
        assert!(app.tree().get(content_id).unwrap().resolved.hidden);
    }

    #[test]
    fn opening_an_already_open_card_is_a_no_op() {
        let mut app = Mikui::new().child(HoverCard::new("Hover me"));
        let id = trigger_id(&app);
        assert!(open_hover_card(app.tree_mut(), id));
        assert!(!open_hover_card(app.tree_mut(), id));
    }

    #[test]
    fn closing_an_already_closed_card_is_a_no_op() {
        let mut app = Mikui::new().child(HoverCard::new("Hover me"));
        let id = trigger_id(&app);
        assert!(!close_hover_card(app.tree_mut(), id));
    }

    #[test]
    fn disabled_trigger_ignores_open() {
        let mut app = Mikui::new().child(HoverCard::new("Hover me").disabled(true));
        let id = trigger_id(&app);
        assert!(!open_hover_card(app.tree_mut(), id));
        assert!(!is_hover_card_open(app.tree(), id));
    }

    #[test]
    fn trigger_for_resolves_from_the_content_view_or_the_trigger_itself() {
        let app = Mikui::new().child(HoverCard::new("Hover me").content("Details"));
        let id = trigger_id(&app);
        let content_id = content_id_of(app.tree(), id).unwrap();
        assert_eq!(trigger_for(app.tree(), id), Some(id));
        assert_eq!(trigger_for(app.tree(), content_id), Some(id));
    }

    #[test]
    fn trigger_for_on_an_unrelated_node_returns_none() {
        let app = Mikui::new()
            .child(HoverCard::new("Hover me"))
            .child(crate::components::Text::new("unrelated"));
        let unrelated = app.tree().get(app.tree().root()).unwrap().children[1];
        assert_eq!(trigger_for(app.tree(), unrelated), None);
    }

    #[test]
    fn should_be_open_opens_only_once_the_hover_delay_elapses() {
        let open_delay = Duration::from_millis(700);
        let close_delay = Duration::from_millis(300);
        assert!(!should_be_open(
            false,
            true,
            Duration::from_millis(699),
            open_delay,
            close_delay
        ));
        assert!(should_be_open(
            false,
            true,
            Duration::from_millis(700),
            open_delay,
            close_delay
        ));
    }

    #[test]
    fn should_be_open_stays_open_until_the_close_delay_elapses() {
        let open_delay = Duration::from_millis(700);
        let close_delay = Duration::from_millis(300);
        assert!(should_be_open(
            true,
            false,
            Duration::from_millis(299),
            open_delay,
            close_delay
        ));
        assert!(!should_be_open(
            true,
            false,
            Duration::from_millis(300),
            open_delay,
            close_delay
        ));
    }

    #[test]
    fn should_be_open_stays_open_immediately_while_still_hovering() {
        assert!(should_be_open(
            true,
            true,
            Duration::from_millis(0),
            Duration::from_millis(700),
            Duration::from_millis(300),
        ));
    }

    #[test]
    fn pending_deadline_is_none_once_stable() {
        let open_delay = Duration::from_millis(700);
        let close_delay = Duration::from_millis(300);
        assert_eq!(
            pending_deadline(
                false,
                false,
                Duration::from_millis(0),
                open_delay,
                close_delay
            ),
            None
        );
        assert_eq!(
            pending_deadline(
                true,
                true,
                Duration::from_millis(0),
                open_delay,
                close_delay
            ),
            None
        );
    }

    #[test]
    fn pending_deadline_counts_down_to_the_open_delay() {
        let open_delay = Duration::from_millis(700);
        let close_delay = Duration::from_millis(300);
        assert_eq!(
            pending_deadline(
                false,
                true,
                Duration::from_millis(200),
                open_delay,
                close_delay
            ),
            Some(Duration::from_millis(500))
        );
    }

    #[test]
    fn pending_deadline_counts_down_to_the_close_delay() {
        let open_delay = Duration::from_millis(700);
        let close_delay = Duration::from_millis(300);
        assert_eq!(
            pending_deadline(
                true,
                false,
                Duration::from_millis(100),
                open_delay,
                close_delay
            ),
            Some(Duration::from_millis(200))
        );
    }
}
