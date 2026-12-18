use std::time::Duration;

use mikui_runtime::{AppTree, ClassParseError, NodeId, NodeKind, StyleClass};
use serde_json::json;

use crate::geometry::{Rect, Size};
use crate::overlay::{place_anchored, Anchor, Side};

use super::{Component, LowerToTree, LoweringRegistry, Text};

/// shadcn's default `openDelay`/`closeDelay` (`hover-card.tsx` wraps
/// Radix's own `HoverCardPrimitive.Root`, which defaults to `700`/`300`).
pub const DEFAULT_OPEN_DELAY_MS: u64 = 700;
pub const DEFAULT_CLOSE_DELAY_MS: u64 = 300;

/// A label trigger with a non-modal, text-only preview. The content subtree
/// stays hidden in flow even when open. Backends project it separately, using
/// [`Interaction`] with a monotonic clock or immediate terminal selection.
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
            "open_delay_ms": self.open_delay.as_millis().min(u64::MAX.into()) as u64,
            "close_delay_ms": self.close_delay.as_millis().min(u64::MAX.into()) as u64,
        });
        tree.push_custom(wrapper_id, "hover_card_trigger", trigger_props, "")?;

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

/// Identity of the out-of-flow preview, also used for pointer ownership.
pub fn content_id_of(tree: &AppTree, trigger_id: NodeId) -> Option<NodeId> {
    let wrapper = tree.get(tree.get(trigger_id)?.parent?)?;
    let [first, content] = wrapper.children.as_slice() else {
        return None;
    };
    (*first == trigger_id && read_trigger_state(tree, trigger_id).is_some()).then_some(*content)
}

pub fn content(tree: &AppTree, trigger: NodeId) -> Option<&str> {
    let view = tree.get(content_id_of(tree, trigger)?)?;
    match &tree.get(*view.children.first()?)?.kind {
        NodeKind::Text(text) => Some(&text.content),
        _ => None,
    }
}

pub fn enabled(tree: &AppTree, trigger: NodeId) -> bool {
    read_trigger_state(tree, trigger).is_some_and(|s| !s.disabled)
        && content(tree, trigger).is_some()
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
    if state.disabled || state.open || content(tree, trigger_id).is_none() {
        return false;
    }
    // A programmatic switch follows the same single-preview contract.
    for other in all_trigger_ids(tree) {
        if other != trigger_id {
            close_hover_card(tree, other);
        }
    }
    write_open(tree, trigger_id, true)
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
    write_open(tree, trigger_id, false)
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

/// Resolve only the trigger and its own content subtree.
pub fn trigger_for(tree: &AppTree, node: NodeId) -> Option<NodeId> {
    if read_trigger_state(tree, node).is_some() {
        return Some(node);
    }
    let mut current = node;
    for _ in 0..2 {
        let parent = tree.get(tree.get(current)?.parent?)?;
        let first = *parent.children.first()?;
        if content_id_of(tree, first) == Some(current) {
            return Some(first);
        }
        current = parent.id;
    }
    None
}

/// The pinned registry's w-64 default.
pub const WIDTH: f32 = 256.0;

/// Center with sideOffset=4. Shrink to the larger free side before
/// flipping so a constrained preview never covers its trigger.
pub fn placement(anchor: Rect, height: f32, viewport: Size) -> Option<Rect> {
    const GAP: f32 = 4.0;
    let above = anchor.origin.y - GAP;
    let below = viewport.height - anchor.origin.y - anchor.size.height - GAP;
    let size = Size::new(WIDTH.min(viewport.width), height.min(above.max(below)));
    if size.width <= 0.0
        || size.height <= 0.0
        || anchor.size.width <= 0.0
        || anchor.size.height <= 0.0
    {
        return None;
    }
    Some(place_anchored(
        Anchor::Element(anchor),
        size,
        Side::Bottom,
        GAP,
        viewport,
    ))
}

/// Timing for a single live trigger. The backend supplies monotonic instants
/// (native Instant or browser performance time) and combines pointer over
/// trigger/content with focus. Only a change of that union resets the clock.
pub struct Interaction<T> {
    active: bool,
    suppressed: bool,
    since: T,
}

impl<T: Copy + std::ops::Sub<Output = Duration>> Interaction<T> {
    pub fn new(now: T) -> Self {
        Self {
            active: false,
            suppressed: false,
            since: now,
        }
    }

    pub fn active(&self) -> bool {
        self.active && !self.suppressed
    }

    pub fn dismiss(&mut self, tree: &mut AppTree, trigger: NodeId) -> bool {
        self.suppressed = self.active;
        close_hover_card(tree, trigger)
    }

    /// Returns a paint change and time to the next transition, if any.
    pub fn update(
        &mut self,
        tree: &mut AppTree,
        trigger: NodeId,
        active: bool,
        now: T,
    ) -> (bool, Option<Duration>) {
        if self.active != active {
            self.since = now;
            self.active = active;
            self.suppressed = false;
        }
        let Some(state) = read_trigger_state(tree, trigger) else {
            return (false, None);
        };
        if state.disabled || self.suppressed {
            return (self.dismiss(tree, trigger), None);
        }
        let elapsed = now - self.since;
        let open = Duration::from_millis(state.open_delay_ms);
        let close = Duration::from_millis(state.close_delay_ms);
        let next = should_be_open(state.open, active, elapsed, open, close);
        let changed = next != state.open
            && if next {
                open_hover_card(tree, trigger)
            } else {
                close_hover_card(tree, trigger)
            };
        (
            changed,
            pending_deadline(next, active, elapsed, open, close),
        )
    }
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
/// frame-driven backend (`mikui-graphics`) can schedule its next wakeup no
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
    fn legacy_trigger_props_keep_default_delays_and_survive_open_and_close() {
        let mut app = Mikui::new().child(HoverCard::new("Link").content("Preview"));
        let id = trigger_id(&app);
        let tree = app.tree_mut();
        let props = json!({"label": "Link", "open": false, "x": 12, "y": 24});
        assert!(tree.set_custom_props(id, &props));
        assert_eq!(
            hover_card_open_delay(tree, id),
            Some(Duration::from_millis(700))
        );
        assert_eq!(
            hover_card_close_delay(tree, id),
            Some(Duration::from_millis(300))
        );
        assert!(open_hover_card(tree, id));
        assert_eq!(content(tree, id), Some("Preview"));
        assert!(close_hover_card(tree, id));
        let NodeKind::Custom {
            type_name,
            props: closed,
        } = &tree.get(id).unwrap().kind
        else {
            panic!("expected a custom trigger")
        };
        assert_eq!(type_name, "hover_card_trigger");
        assert_eq!(closed, &props);
    }

    #[test]
    fn open_then_close_keeps_preview_out_of_flow() {
        let mut app = Mikui::new().child(HoverCard::new("Hover me").content("Details"));
        let id = trigger_id(&app);
        assert!(!is_hover_card_open(app.tree(), id));

        assert!(open_hover_card(app.tree_mut(), id));
        assert!(is_hover_card_open(app.tree(), id));
        let content_id = content_id_of(app.tree(), id).unwrap();
        assert!(app.tree().get(content_id).unwrap().resolved.hidden);
        assert_eq!(content(app.tree(), id), Some("Details"));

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

    #[test]
    fn programmatic_switch_is_exclusive_and_rejects_stale_content() {
        let mut app = Mikui::new()
            .child(HoverCard::new("One"))
            .child(HoverCard::new("Two"));
        let tree = app.tree_mut();
        let ids = all_trigger_ids(tree);
        assert!(open_hover_card(tree, ids[0]));
        assert!(open_hover_card(tree, ids[1]));
        assert!(!is_hover_card_open(tree, ids[0]));
        let first = content_id_of(tree, ids[0]).unwrap();
        tree.remove_node(first);
        assert!(!open_hover_card(tree, ids[0]));
        assert!(is_hover_card_open(tree, ids[1]));
        assert_eq!(trigger_for(tree, first), None);
    }

    #[test]
    fn stable_deadlines_and_suppression_until_exit() {
        let mut app = Mikui::new().child(HoverCard::new("Link"));
        let id = trigger_id(&app);
        let mut card = Interaction::new(Duration::ZERO);
        let ms = Duration::from_millis;
        let tree = app.tree_mut();
        assert_eq!(card.update(tree, id, true, ms(20)), (false, Some(ms(700))));
        assert_eq!(card.update(tree, id, true, ms(710)), (false, Some(ms(10))));
        assert_eq!(card.update(tree, id, true, ms(720)), (true, None));
        assert_eq!(
            card.update(tree, id, false, ms(800)),
            (false, Some(ms(300)))
        );
        assert_eq!(card.update(tree, id, true, ms(1099)), (false, None));
        assert!(card.dismiss(tree, id));
        assert_eq!(card.update(tree, id, true, ms(2400)), (false, None));
        card.update(tree, id, false, ms(2401));
        assert_eq!(
            card.update(tree, id, true, ms(2402)),
            (false, Some(ms(700)))
        );
    }

    #[test]
    fn centered_flipped_and_bounded_placement() {
        use crate::geometry::Point;
        let anchor = Rect::new(Point::new(155., 60.), Size::new(50., 20.));
        let below = placement(anchor, 48., Size::new(360., 150.)).unwrap();
        assert_eq!(below.origin, Point::new(52., 84.));
        let above = placement(anchor, 96., Size::new(200., 120.)).unwrap();
        assert_eq!(above, Rect::new(Point::new(0., 0.), Size::new(200., 56.)));
        assert_eq!(placement(anchor, 96., Size::new(0., 120.)), None);
    }
}
