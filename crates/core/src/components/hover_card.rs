use std::time::Duration;

use mikui_runtime::reconcile::Facts;
use mikui_runtime::{
    view_geometry::{ElementAttributes, Frameless, Unbordered, ViewGeometry},
    AppTree, ClassParseError, Direction, NodeId, NodeKind, StyleClass, TextVariant,
};
use serde_json::json;

use crate::geometry::{Point, Rect, Size};
use crate::overlay::Side;

use super::overlay::{AnchorAlign, PanelPosition, Placed};
use super::{overlay, Button, Component, LowerToTree, LoweringRegistry, Text, View};
pub use crate::headless::preview::{pending_deadline, should_be_open};
pub use overlay::AnchorSide as HoverCardSide;

/// shadcn's default `openDelay`/`closeDelay` (`hover-card.tsx` wraps
/// Radix's own `HoverCardPrimitive.Root`, which defaults to `700`/`300`).
pub const DEFAULT_OPEN_DELAY_MS: u64 = 700;
pub const DEFAULT_CLOSE_DELAY_MS: u64 = 300;

/// Whether the card is open is its own state.
const TRIGGER: Facts = Facts {
    own_props: &["open"],
    ..Facts::NONE
};

/// A label trigger with a non-modal, text-only preview. The content subtree
/// stays hidden in flow even when open. Backends project it separately, using
/// [`Interaction`] with a monotonic clock or immediate terminal selection.
pub struct HoverCard {
    trigger_label: String,
    trigger: Option<Button>,
    content: String,
    heading: Option<String>,
    title_emphasis: bool,
    muted_content: bool,
    detail: Option<String>,
    children: View,
    side: HoverCardSide,
    direction: Option<Direction>,
    class: String,
    disabled: bool,
    open_on_press: bool,
    open_delay: Duration,
    close_delay: Duration,
    retired: mikui_runtime::tree::Retired,
    origin: crate::origin::Origin,
}

impl HoverCard {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(trigger_label: impl Into<String>) -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            trigger_label: trigger_label.into(),
            trigger: None,
            content: String::new(),
            heading: None,
            title_emphasis: false,
            muted_content: false,
            detail: None,
            children: View::new(),
            side: HoverCardSide::Bottom,
            direction: None,
            class: String::new(),
            disabled: false,
            open_on_press: false,
            open_delay: Duration::from_millis(DEFAULT_OPEN_DELAY_MS),
            close_delay: Duration::from_millis(DEFAULT_CLOSE_DELAY_MS),
            retired: Default::default(),
        }
    }

    /// Create a rich preview using an ordinary button or button link.
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn with_trigger(trigger: Button) -> Self {
        Self {
            trigger: Some(trigger),
            ..Self::new("")
        }
    }

    /// Preferred side. An inline side follows the inherited reading direction.
    pub fn side(mut self, side: HoverCardSide) -> Self {
        self.side = side;
        self
    }

    pub fn direction(mut self, direction: Direction) -> Self {
        self.direction = Some(direction);
        self
    }

    pub fn heading(mut self, heading: impl Into<String>) -> Self {
        self.heading = Some(heading.into());
        self.title_emphasis = false;
        self
    }

    /// A more prominent name for an entity preview.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.heading = Some(title.into());
        self.title_emphasis = true;
        self
    }

    pub fn muted_content(mut self, content: impl Into<String>) -> Self {
        self.content = content.into();
        self.muted_content = true;
        self
    }

    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// Append ordinary content to a preview created with [`Self::with_trigger`].
    pub fn child(mut self, child: impl Component + 'static) -> Self {
        self.children = self.children.child(child);
        self
    }

    pub fn content(mut self, content: impl Into<String>) -> Self {
        self.content = content.into();
        self.muted_content = false;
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

    /// Allow a button to open an interactive preview by tap or key press.
    /// The preview remains open until dismissed or activated again.
    pub fn open_on_press(mut self, enabled: bool) -> Self {
        self.open_on_press = enabled;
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
        let _origin = self.origin.enter();
        if let Some(trigger) = self.trigger.take() {
            return self.lower_preview(tree, parent, registry, trigger);
        }
        let class = std::mem::take(&mut self.class);
        let trigger_label = std::mem::take(&mut self.trigger_label);
        let content = std::mem::take(&mut self.content);
        let disabled = self.disabled;

        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        let wrapper_id = tree.push_view_unchecked(parent, style);
        if let Some(direction) = self.direction {
            tree.set_direction(wrapper_id, Some(direction));
        }

        let trigger_props = json!({
            "label": trigger_label,
            "open": false,
            "disabled": disabled,
            "open_delay_ms": self.open_delay.as_millis().min(u64::MAX.into()) as u64,
            "close_delay_ms": self.close_delay.as_millis().min(u64::MAX.into()) as u64,
        });
        let trigger = tree.push_custom(wrapper_id, "hover_card_trigger", trigger_props, "")?;
        tree.set_facts(trigger, &TRIGGER);

        let content_style = StyleClass::from_str("hidden".to_string());
        let _ = content_style.parse()?;
        let content_id = tree.push_view_unchecked(wrapper_id, content_style);
        registry.lower_boxed(Box::new(Text::new(content)), tree, content_id)?;

        Ok(wrapper_id)
    }
}

impl HoverCard {
    fn lower_preview(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
        trigger: Button,
    ) -> Result<NodeId, ClassParseError> {
        let style = mikui_style::hover_card::hover_card();
        let mut trigger = if self.disabled {
            trigger.disabled(true)
        } else {
            trigger
        };
        let mut children = std::mem::take(&mut self.children);
        let content = std::mem::take(&mut self.content);
        let heading = self.heading.take().filter(|title| !title.trim().is_empty());
        self.retired.edit(tree, |draft| {
            let result = (|| {
                let root = draft.push_view(parent, std::mem::take(&mut self.class))?;
                if let Some(direction) = self.direction {
                    draft.set_direction(root, Some(direction));
                }
                part(draft, root, "hover-card");
                let control = trigger.lower_to_tree(draft, root, registry)?;
                let mut attributes = vec![("data-slot", "hover-card-trigger".into())];
                if matches!(draft.get(control).map(|node| &node.kind), Some(NodeKind::Button(props)) if !props.disabled) {
                    attributes.push(("tabindex", "0".into()));
                }
                super::button::set_owner_attributes(draft, control, attributes);
                let panel = draft.push_view(root, format!("hidden {}", style.panel))?;
                let trigger_name = match &draft.get(control).expect("just lowered").kind {
                    NodeKind::Button(props) => props.details.as_ref()
                        .and_then(|details| details.accessible_name.as_deref())
                        .filter(|name| !name.trim().is_empty())
                        .unwrap_or(&props.label),
                    _ => "",
                };
                let name = heading.as_deref().or_else(|| (!trigger_name.trim().is_empty()).then_some(trigger_name)).unwrap_or("Preview");
                draft.set_presentation(panel, ElementAttributes(vec![
                    ("data-slot", "hover-card-content".into()),
                    ("aria-label", name.into()),
                ]));
                draft.set_presentation(panel, style.elevation);
                draft.set_presentation(panel, ViewGeometry::default());
                let viewport = draft.push_scroll_area(panel, style.viewport)?;
                draft.set_presentation(viewport, Frameless);
            // The panel has a ring, not a border: the scroll area adds no pixel.
            draft.set_presentation(viewport, Unbordered);
                part(draft, viewport, "hover-card-viewport");
                let body = draft.push_view(viewport, style.content)?;
                draft.set_presentation(
                    body,
                    ViewGeometry {
                        padding: Some(style.padding),
                        gap: Some(if self.detail.is_some() {
                            style.detail_gap
                        } else {
                            style.body_gap
                        }),
                        ..Default::default()
                    },
                );
                if let Some(heading) = heading {
                    let id = draft.push_text(
                        body,
                        heading,
                        TextVariant::Heading4,
                        if self.title_emphasis {
                            style.title
                        } else {
                            style.heading
                        },
                    )?;
                    draft.set_presentation(id, ElementAttributes(vec![
                        ("data-slot", "hover-card-heading".into()),
                        ("data-mikui-overlay-title", String::new()),
                    ]));
                }
                if !content.is_empty() {
                    let id = draft.push_text(
                        body,
                        content,
                        TextVariant::Body,
                        if self.muted_content {
                            style.muted_body
                        } else {
                            style.body
                        },
                    )?;
                    part(draft, id, "hover-card-description");
                }
                if let Some(detail) = self.detail.take() {
                    let id = draft.push_text(body, detail, TextVariant::Caption, style.detail)?;
                    part(draft, id, "hover-card-detail");
                }
                if children.children_len() > 0 {
                    children.lower_to_tree(draft, body, registry)?;
                }
                draft.set_presentation(panel, overlay::CollisionRule::Popup);
                overlay::bind_anchor(
                    draft,
                    root,
                    control,
                    panel,
                    overlay::AnchorSpec {
                        nested: false,
                        end: false,
                        rtl: false,
                        width: style.width,
                        height: f32::INFINITY,
                        gap: style.gap,
                        inset: style.inset,
                        radius: style.radius,
                        focus: None,
                        outputs: vec![control, panel],
                        placement: Some(overlay::AnchorPlacement {
                            side: self.side,
                            align_offset: style.align_offset,
                            auto_height: true,
                            auto_width: false,
                        }),
                    },
                );
                let mut timing = crate::headless::preview::Timing::new(self.open_delay, self.close_delay);
                timing.open_on_press = self.open_on_press;
                overlay::bind_hover_anchor(draft, control, timing);
                Ok(root)
            })();
            draft.retire((trigger, children));
            result
        })
    }
}

fn part(tree: &mut AppTree, id: NodeId, name: &'static str) {
    tree.set_presentation(id, ElementAttributes(vec![("data-slot", name.into())]));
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

/// Below the trigger and centred, by the shared collision rule.
pub fn placement(anchor: Rect, height: f32, viewport: Size) -> Option<Placed> {
    let size = Size::new(WIDTH.min(viewport.width), height.min(viewport.height));
    if size.width <= 0.0
        || size.height <= 0.0
        || anchor.size.width <= 0.0
        || anchor.size.height <= 0.0
    {
        return None;
    }
    let mut position = PanelPosition::new(Side::Bottom, AnchorAlign::Center, 4.0);
    position.align_offset = mikui_style::hover_card::hover_card().align_offset;
    position.fallback_axis = true;
    let frame = Rect::new(Point::ZERO, viewport);
    let mut placed = position.place(anchor, size, frame);
    placed.rect = placed.rect_inside(frame);
    Some(placed)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{Drawer, Mikui};

    const VIEWPORT: overlay::Bounds = overlay::Bounds {
        x: 0.0,
        y: 0.0,
        width: 1000.0,
        height: 600.0,
    };

    #[test]
    fn interactive_preview_stays_open_after_tap_until_dismissed() {
        let mut app = Mikui::new().child(
            HoverCard::with_trigger(Button::new("Show outline").on_press(|| {}))
                .open_on_press(true)
                .child(Button::new("Passive"))
                .child(Button::new("Turn").on_press(|| {})),
        );
        let tree = app.tree_mut();
        let root = tree.get(tree.root()).unwrap().children[0];
        let (trigger, panel) = overlay::parts(tree, root).unwrap();
        let first = tree
            .nodes()
            .find(|node| matches!(&node.kind,NodeKind::Button(button) if button.label=="Turn"))
            .unwrap()
            .id;
        assert!(overlay::contains(tree, panel, first));
        assert_eq!(overlay::activate(tree, trigger, VIEWPORT), Some(first));
        assert_eq!(
            overlay::update_hover_anchor(tree, trigger, false, Duration::from_secs(2), VIEWPORT),
            (false, None)
        );
        assert!(overlay::expanded(tree, trigger));
        assert_eq!(overlay::activate(tree, trigger, VIEWPORT), Some(trigger));
        assert!(!overlay::expanded(tree, trigger));
        assert_eq!(overlay::activate(tree, trigger, VIEWPORT), Some(first));
        overlay::update_hover_anchor(tree, trigger, true, Duration::from_secs(3), VIEWPORT);
        assert_eq!(overlay::dismiss(tree, false), Some(trigger));
        overlay::update_hover_anchor(tree, trigger, true, Duration::from_secs(4), VIEWPORT);
        overlay::update_hover_anchor(tree, trigger, true, Duration::from_secs(6), VIEWPORT);
        assert!(!overlay::expanded(tree, trigger));
    }

    #[test]
    fn rich_preview_waits_for_dwell_survives_panel_entry_and_dismisses_until_leave() {
        let mut app = Mikui::new().child(
            HoverCard::with_trigger(Button::new("Preview"))
                .heading("Title")
                .content("Description")
                .child(Button::new("Details").link("/details"))
                .open_delay(Duration::from_millis(10))
                .close_delay(Duration::from_millis(100)),
        );
        let tree = app.tree_mut();
        let root = tree.get(tree.root()).unwrap().children[0];
        let (trigger, panel) = overlay::parts(tree, root).unwrap();
        let update = |tree: &mut AppTree, active, ms| {
            overlay::update_hover_anchor(tree, trigger, active, Duration::from_millis(ms), VIEWPORT)
        };
        assert!(matches!(
            tree.get(trigger).unwrap().kind,
            NodeKind::Button(_)
        ));
        assert!(overlay::activate(tree, trigger, VIEWPORT).is_none());
        assert_eq!(overlay::hover_triggers(tree), [trigger]);
        assert!(overlay::anchor_auto_height(tree, panel));
        assert_eq!(
            update(tree, true, 1000),
            (false, Some(Duration::from_millis(10)))
        );
        assert_eq!(
            update(tree, true, 1009),
            (false, Some(Duration::from_millis(1)))
        );
        assert_eq!(update(tree, true, 1010), (true, None));
        assert_eq!(overlay::layers(tree, VIEWPORT)[0].panel, panel);
        assert_eq!(overlay::navigation_panel(tree), None);
        let nested = *tree.get(panel).unwrap().children.last().unwrap();
        assert_eq!(overlay::hover_trigger_for(tree, nested), Some(trigger));
        assert_eq!(
            update(tree, false, 1020),
            (false, Some(Duration::from_millis(100)))
        );
        assert_eq!(update(tree, true, 1080), (false, None));
        assert!(overlay::dismiss_hover_anchor(tree, trigger));
        assert_eq!(update(tree, true, 1090), (false, None));
        assert!(overlay::layers(tree, VIEWPORT).is_empty());
        assert_eq!(overlay::hover_trigger_for(tree, nested), None);
        assert_eq!(update(tree, false, 1100), (false, None));
        assert_eq!(
            update(tree, true, 1110),
            (false, Some(Duration::from_millis(10)))
        );
        assert_eq!(update(tree, true, 1120), (true, None));
        assert_eq!(
            update(tree, false, 1130),
            (false, Some(Duration::from_millis(100)))
        );
        assert_eq!(update(tree, false, 1230), (true, None));
        assert!(overlay::layers(tree, VIEWPORT).is_empty());
    }

    #[test]
    fn opening_a_modal_retires_an_unrelated_preview() {
        let mut app = Mikui::new()
            .child(
                HoverCard::with_trigger(Button::new("Preview"))
                    .content("More")
                    .open_delay(Duration::ZERO),
            )
            .child(Drawer::new(Button::new("Drawer"), "Example"));
        let tree = app.tree_mut();
        let roots = &tree.get(tree.root()).unwrap().children;
        let (preview, panel) = overlay::parts(tree, roots[0]).unwrap();
        let (drawer, drawer_panel) = overlay::parts(tree, roots[1]).unwrap();
        assert!(overlay::update_hover_anchor(tree, preview, true, Duration::ZERO, VIEWPORT).0);
        assert!(overlay::activate(tree, drawer, VIEWPORT).is_some());
        assert!(tree.get(panel).unwrap().resolved.hidden);
        assert_eq!(overlay::modal_panel(tree), Some(drawer_panel));
        assert!(
            !overlay::update_hover_anchor(tree, preview, true, Duration::from_secs(2), VIEWPORT).0
        );
        assert_eq!(overlay::layers(tree, VIEWPORT).len(), 1);
    }

    #[test]
    fn rich_preview_resolves_physical_and_logical_placement() {
        let anchor = overlay::Bounds {
            x: 480.0,
            y: 250.0,
            width: 40.0,
            height: 30.0,
        };
        for (requested, direction, x, y) in [
            (HoverCardSide::Left, Direction::Ltr, 220.0, 229.0),
            (HoverCardSide::Right, Direction::Ltr, 524.0, 229.0),
            (HoverCardSide::Top, Direction::Ltr, 376.0, 166.0),
            (HoverCardSide::Bottom, Direction::Ltr, 376.0, 284.0),
            (HoverCardSide::InlineStart, Direction::Ltr, 220.0, 229.0),
            (HoverCardSide::InlineStart, Direction::Rtl, 524.0, 229.0),
            (HoverCardSide::InlineEnd, Direction::Rtl, 220.0, 229.0),
            (HoverCardSide::Left, Direction::Rtl, 220.0, 229.0),
        ] {
            let mut app = Mikui::new().child(
                HoverCard::with_trigger(Button::new("Open"))
                    .side(requested)
                    .direction(direction)
                    .content("Details")
                    .open_delay(Duration::ZERO),
            );
            let trigger = trigger_id(&app);
            let tree = app.tree_mut();
            overlay::update_hover_anchor(tree, trigger, true, Duration::ZERO, VIEWPORT);
            let mut layer = overlay::layers(tree, VIEWPORT)[0];
            layer.rect.height = 80.0;
            overlay::place(tree, &mut layer, VIEWPORT, anchor);
            assert_eq!(
                layer.rect,
                overlay::Bounds {
                    x,
                    y,
                    width: 256.0,
                    height: 80.0
                }
            );
        }
    }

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
        assert_eq!(below.rect.origin, Point::new(56., 84.));
        assert_eq!(below.side, Side::Bottom);
        // No side has room: it keeps its height on the side that lacks less.
        let above = placement(anchor, 96., Size::new(200., 120.)).unwrap();
        assert_eq!(
            above.rect,
            Rect::new(Point::new(0., -40.), Size::new(200., 96.))
        );
        assert_eq!(above.side, Side::Top);
        assert_eq!(placement(anchor, 96., Size::new(0., 120.)), None);
    }
}
