//! Anchor geometry and input for floating Views. Hosts supply measured bounds.
use super::{Binding, Bounds, Control, Edge, Layer};
use mikui_runtime::{view_geometry::OutOfFlow, ActionId, AppTree, Direction, NodeId};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input<'a> {
    Activate,
    Key(&'a str),
    Hover,
}

type Handler =
    fn(&mut AppTree, NodeId, NodeId, Input<'_>, Bounds, &mut Vec<ActionId>) -> Option<NodeId>;

#[derive(Clone, Copy)]
struct Route {
    owner: NodeId,
    handler: Handler,
}
impl PartialEq for Route {
    fn eq(&self, other: &Self) -> bool {
        self.owner == other.owner && std::ptr::fn_addr_eq(self.handler, other.handler)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AnchorSpec {
    pub nested: bool,
    pub end: bool,
    pub rtl: bool,
    pub width: f32,
    pub height: f32,
    pub gap: f32,
    pub inset: f32,
    pub radius: f32,
    pub outputs: Vec<NodeId>,
    pub focus: Option<NodeId>,
    pub placement: Option<AnchorPlacement>,
}

/// Preferred placement of an anchored surface relative to its trigger.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AnchorSide {
    Left,
    Top,
    #[default]
    Bottom,
    Right,
    InlineStart,
    InlineEnd,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct AnchorPlacement {
    pub side: AnchorSide,
    pub align_offset: f32,
    pub auto_height: bool,
    pub auto_width: bool,
}

impl AnchorSpec {
    pub(super) fn layer(
        &self,
        tree: &AppTree,
        root: NodeId,
        trigger: NodeId,
        panel: NodeId,
        viewport: Bounds,
    ) -> Layer {
        let safe = super::inset_bounds(viewport, self.inset);
        Layer {
            root,
            trigger,
            panel,
            modal: false,
            dismiss_outside: true,
            backdrop_alpha: 0.,
            rect: Bounds {
                width: self.width.min(safe.width),
                height: self.height.min(safe.height),
                ..safe
            },
            focus: self.focus.filter(|id| tree.get(*id).is_some()),
            radius: self.radius,
            swipe: None,
        }
    }
}
pub(crate) fn bind_anchor(
    tree: &mut AppTree,
    root: NodeId,
    trigger: NodeId,
    panel: NodeId,
    spec: AnchorSpec,
) {
    tree.set_presentation(panel, OutOfFlow);
    tree.set_binding(panel, spec);
    tree.set_binding(trigger, Control::Open(root));
    tree.set_binding(
        root,
        Binding {
            trigger,
            panel,
            close: vec![],
            modal: false,
            outside: true,
            edge: Edge::Center,
            wide: None,
            snaps: vec![],
        },
    );
}

pub(crate) fn bind_route(tree: &mut AppTree, target: NodeId, owner: NodeId, handler: Handler) {
    tree.set_binding(target, Route { owner, handler });
}

pub fn anchored(tree: &AppTree, panel: NodeId) -> bool {
    tree.binding::<AnchorSpec>(panel).is_some()
}

/// Fit this panel to its intrinsic width within the available space.
pub fn anchor_auto_width(tree: &AppTree, panel: NodeId) -> bool {
    tree.binding::<AnchorSpec>(panel)
        .and_then(|spec| spec.placement)
        .is_some_and(|placement| placement.auto_width)
}

/// Measure this panel's preferred height from its ordinary child elements.
pub fn anchor_auto_height(tree: &AppTree, panel: NodeId) -> bool {
    tree.binding::<AnchorSpec>(panel)
        .and_then(|spec| spec.placement)
        .is_some_and(|placement| placement.auto_height)
}
pub fn routed(tree: &AppTree, target: NodeId) -> bool {
    tree.binding::<Route>(target).is_some()
}

/// Close anchored surfaces that the host could not place in the latest layout,
/// along with any overlays that depend on the disappearing panels.
pub fn reconcile_anchors(
    tree: &mut AppTree,
    mut panel_visible: impl FnMut(NodeId) -> bool,
) -> bool {
    let Some(stack) = tree.binding::<crate::overlay::OverlayStack>(tree.root()) else {
        return false;
    };
    let mut removed = Vec::new();
    for entry in stack.entries() {
        let Some((trigger, panel)) = super::parts(tree, entry.node) else {
            continue;
        };
        if (anchored(tree, panel) && !panel_visible(panel))
            || removed
                .iter()
                .any(|&(_, _, parent)| super::contains(tree, parent, trigger))
        {
            removed.push((entry.node, trigger, panel));
        }
    }
    if removed.is_empty() {
        return false;
    }
    let mut stack = stack.clone();
    for (root, trigger, panel) in removed {
        stack.remove(root);
        super::hover::suppress(tree, trigger);
        super::super::view::set_visible(tree, panel, false);
    }
    tree.set_binding(tree.root(), stack);
    true
}

pub(crate) fn routed_focus(tree: &AppTree, target: NodeId) -> Option<NodeId> {
    let root = tree.binding::<Route>(target)?.owner;
    let (trigger, panel) = super::parts(tree, root)?;
    if target == trigger {
        return Some(trigger);
    }
    tree.binding::<AnchorSpec>(panel)?
        .focus
        .filter(|id| tree.get(*id).is_some())
}
pub fn outputs(tree: &AppTree, root: NodeId) -> &[NodeId] {
    super::parts(tree, root)
        .and_then(|(_, panel)| tree.binding::<AnchorSpec>(panel))
        .map_or(&[], |s| &s.outputs)
}
pub fn route(
    tree: &mut AppTree,
    target: NodeId,
    event: Input<'_>,
    viewport: Bounds,
) -> Option<NodeId> {
    let mut actions = Vec::new();
    let focus = route_deferred(tree, target, event, viewport, &mut actions);
    for action in actions {
        tree.fire_action(action);
    }
    focus
}

/// Commit a routed input and append application actions in dispatch order.
/// Hosts with a shared tree can release their borrow before firing the actions.
pub fn route_deferred(
    tree: &mut AppTree,
    target: NodeId,
    event: Input<'_>,
    viewport: Bounds,
    actions: &mut Vec<ActionId>,
) -> Option<NodeId> {
    let route = *tree.binding::<Route>(target)?;
    super::reconcile(tree, viewport);
    if tree.is_hidden_at_viewport(target, viewport.width)
        || super::modal_panel(tree).is_some_and(|panel| !super::contains(tree, panel, target))
    {
        return None;
    }
    (route.handler)(tree, route.owner, target, event, viewport, actions)
}

/// Position after measuring the trigger, flipping toward available space and
/// clamping within the visible part of the window (including scrolled frames).
pub fn place(tree: &AppTree, layer: &mut Layer, viewport: Bounds, trigger: Bounds) {
    let Some(s) = tree.binding::<AnchorSpec>(layer.panel) else {
        return;
    };
    let frame = super::inset_bounds(viewport, s.inset);
    if let Some(placement) = s.placement {
        let rtl = tree.direction(layer.trigger) == Direction::Rtl;
        place_centered(&mut layer.rect, frame, trigger, placement, s.gap, rtl);
        return;
    }
    let rect = &mut layer.rect;
    let left = trigger.x - rect.width - s.gap;
    let right = trigger.x + trigger.width + s.gap;
    let (x, y) = if s.nested {
        let flip = if s.rtl {
            left < frame.x
        } else {
            right + rect.width > frame.x + frame.width
        };
        (if s.rtl ^ flip { left } else { right }, trigger.y - s.gap)
    } else {
        let x = if s.end {
            trigger.x + trigger.width - rect.width
        } else {
            trigger.x
        };
        let down = trigger.y + trigger.height + s.gap;
        let up = trigger.y - rect.height - s.gap;
        let above = down + rect.height > frame.y + frame.height
            && trigger.y - frame.y > frame.y + frame.height - down;
        (x, if above { up } else { down })
    };
    rect.x = x.clamp(frame.x, frame.x + (frame.width - rect.width).max(0.));
    rect.y = y.clamp(frame.y, frame.y + (frame.height - rect.height).max(0.));
}

fn place_centered(
    rect: &mut Bounds,
    frame: Bounds,
    trigger: Bounds,
    placement: AnchorPlacement,
    gap: f32,
    rtl: bool,
) {
    use AnchorSide::*;

    let side = match placement.side {
        InlineStart if rtl => Right,
        InlineEnd if rtl => Left,
        InlineStart => Left,
        InlineEnd => Right,
        side => side,
    };
    let spaces = match side {
        Left | Right => (
            trigger.x - frame.x - gap,
            frame.x + frame.width - trigger.x - trigger.width - gap,
        ),
        _ => (
            trigger.y - frame.y - gap,
            frame.y + frame.height - trigger.y - trigger.height - gap,
        ),
    };
    let before = matches!(side, Left | Top);
    let horizontal = matches!(side, Left | Right);
    let preferred = if before { spaces.0 } else { spaces.1 };
    let opposite = if before { spaces.1 } else { spaces.0 };
    let needed = if horizontal { rect.width } else { rect.height };
    let flip = preferred < needed && opposite > preferred;
    let available = if flip { opposite } else { preferred }.max(0.0);
    let before = before ^ flip;

    if horizontal {
        rect.width = rect.width.min(available);
        rect.height = rect.height.min(frame.height);
        rect.x = if before {
            trigger.x - gap - rect.width
        } else {
            trigger.x + trigger.width + gap
        };
        rect.y = trigger.y + (trigger.height - rect.height) * 0.5 + placement.align_offset;
    } else {
        rect.height = rect.height.min(available);
        rect.width = rect.width.min(frame.width);
        rect.y = if before {
            trigger.y - gap - rect.height
        } else {
            trigger.y + trigger.height + gap
        };
        let cross = if rtl {
            -placement.align_offset
        } else {
            placement.align_offset
        };
        rect.x = trigger.x + (trigger.width - rect.width) * 0.5 + cross;
    }
    rect.x = rect
        .x
        .clamp(frame.x, frame.x + (frame.width - rect.width).max(0.0));
    rect.y = rect
        .y
        .clamp(frame.y, frame.y + (frame.height - rect.height).max(0.0));
}
