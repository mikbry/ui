//! Anchor geometry and input for floating Views. Hosts supply measured bounds.
use super::{Binding, Bounds, Control, Edge, Layer, PanelPosition};
use crate::{
    geometry::{Point, Rect, Size},
    overlay::Side,
};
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

impl mikui_runtime::reconcile::RemapIds for Route {
    fn remap_ids(&self, ids: &mikui_runtime::reconcile::Ids) -> Self {
        Self {
            owner: ids.node(self.owner),
            handler: self.handler,
        }
    }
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

impl mikui_runtime::reconcile::RemapIds for AnchorSpec {
    fn remap_ids(&self, ids: &mikui_runtime::reconcile::Ids) -> Self {
        Self {
            outputs: self.outputs.iter().map(|&id| ids.node(id)).collect(),
            focus: self.focus.map(|id| ids.node(id)),
            ..self.clone()
        }
    }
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

/// Alignment on an anchor's cross axis. Vertical anchors honor inline direction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AnchorAlign {
    Start,
    #[default]
    Center,
    End,
}

/// The reference's collision rule for a panel; one without it keeps the older
/// placement below.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CollisionRule {
    /// Popover and hover card: may try the other axis, never loses height.
    Popup,
    /// A menu: stays on its axis and is cut to the height left.
    Menu,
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
        let width = tree
            .presentation::<mikui_style::element::AnchorWidth>(panel)
            .filter(|rule| viewport.width >= rule.min_viewport)
            .map_or(self.width, |rule| rule.width);
        Layer {
            root,
            trigger,
            panel,
            modal: false,
            dismiss_outside: true,
            scrim: mikui_style::element::Scrim::NONE,
            rect: Bounds {
                width: width.min(safe.width),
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
    tree.set_facts(panel, &super::PANEL);
    tree.set_binding(panel, spec);
    tree.declare_ids::<AnchorSpec>(panel);
    tree.set_binding(trigger, Control::Open(root));
    tree.declare_ids::<Control>(trigger);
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
    tree.declare_ids::<Binding>(root);
}

/// Set the preferred initial focus from the currently available panel controls.
pub(crate) fn set_anchor_focus(tree: &mut AppTree, panel: NodeId, focus: Option<NodeId>) {
    if let Some(mut spec) = tree.binding::<AnchorSpec>(panel).cloned() {
        spec.focus = focus;
        tree.set_binding(panel, spec);
    }
}

/// Dismiss a particular anchor and its descendants without closing an unrelated layer.
pub(crate) fn close_anchor(tree: &mut AppTree, root: NodeId) -> Option<NodeId> {
    let (trigger, panel) = super::parts(tree, root)?;
    if !anchored(tree, panel) {
        return None;
    }
    let mut stack = super::stack(tree);
    stack.get(root)?;
    let branch = stack
        .entries()
        .filter_map(|entry| {
            let (control, child) = super::parts(tree, entry.node)?;
            (entry.node == root || super::contains(tree, panel, control))
                .then_some((entry.node, control, child))
        })
        .collect::<Vec<_>>();
    for (node, control, child) in branch.into_iter().rev() {
        stack.remove(node);
        super::hover::suppress(tree, control);
        super::set_panel_visible(tree, child, false);
    }
    tree.set_binding(tree.root(), stack);
    Some(trigger)
}

pub(crate) fn bind_route(tree: &mut AppTree, target: NodeId, owner: NodeId, handler: Handler) {
    tree.set_binding(target, Route { owner, handler });
    tree.declare_ids::<Route>(target);
}

pub fn anchored(tree: &AppTree, panel: NodeId) -> bool {
    tree.binding::<AnchorSpec>(panel).is_some()
}

/// Fit this panel to its intrinsic width within the available space.
pub fn anchor_auto_width(tree: &AppTree, panel: NodeId) -> bool {
    tree.binding::<AnchorSpec>(panel).is_some_and(|spec| {
        spec.placement.is_some_and(|placement| placement.auto_width)
            || tree
                .presentation::<mikui_style::element::AnchorIntrinsicWidth>(panel)
                .is_some_and(|s| !s.match_trigger)
    })
}

/// Resolve an anchor-relative width before measuring the surface's height.
pub fn fit_trigger_width(tree: &AppTree, layer: &mut Layer, width: f32) {
    if tree
        .presentation::<mikui_style::element::AnchorIntrinsicWidth>(layer.panel)
        .is_some_and(|s| s.match_trigger)
    {
        fit_anchor_width(tree, layer, width);
    }
}

/// Apply the same minimum and viewport cap after either platform measures.
pub fn fit_anchor_width(tree: &AppTree, layer: &mut Layer, measured: f32) {
    let min = tree
        .presentation::<mikui_style::element::AnchorIntrinsicWidth>(layer.panel)
        .map_or(0., |s| s.min.max(0.));
    layer.rect.width = layer.rect.width.min(measured.ceil().max(min));
}

/// Measure this panel's preferred height from its ordinary child elements.
pub fn anchor_auto_height(tree: &AppTree, panel: NodeId) -> bool {
    tree.binding::<AnchorSpec>(panel).is_some_and(|spec| {
        spec.placement
            .is_some_and(|placement| placement.auto_height)
            || tree
                .presentation::<mikui_style::element::AnchorIntrinsicHeight>(panel)
                .is_some()
    })
}
pub fn routed(tree: &AppTree, target: NodeId) -> bool {
    tree.binding::<Route>(target)
        .is_some_and(|route| !super::inline_select(tree, route.owner))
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
        super::set_panel_visible(tree, panel, false);
    }
    tree.set_binding(tree.root(), stack);
    true
}

pub(crate) fn routed_focus(tree: &AppTree, target: NodeId) -> Option<NodeId> {
    let root = tree.binding::<Route>(target)?.owner;
    if tree
        .binding::<crate::headless::link::Link>(target)
        .is_some()
    {
        return Some(target);
    }
    let (trigger, panel) = super::parts(tree, root)?;
    if target == trigger {
        if tree.binding::<super::TriggerGroup>(target).is_some()
            && !tree
                .presentation::<mikui_runtime::AccessSemantics>(target)
                .is_some_and(|s| s.focusable && !s.disabled)
        {
            return None;
        }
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
    if !routed(tree, target) {
        return None;
    }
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
    if let Some(list) =
        crate::components::select::list_placement(tree, layer.panel, viewport, trigger)
    {
        layer.rect = list.rect;
        return;
    }
    if let Some(&rule) = tree.presentation::<CollisionRule>(layer.panel) {
        apply_rule(tree, layer, viewport, trigger, rule);
        return;
    }
    let frame = super::inset_bounds(viewport, s.inset);
    if let Some(placement) = s.placement {
        let rtl = tree.direction(layer.trigger) == Direction::Rtl;
        let align = tree
            .presentation::<AnchorAlign>(layer.panel)
            .copied()
            .unwrap_or_default();
        let side = physical_side(placement.side, rtl);
        place_aligned(
            &mut layer.rect,
            frame,
            trigger,
            AnchorPlacement { side, ..placement },
            align,
            s.gap,
            rtl,
        );
        return;
    }
    let rect = &mut layer.rect;
    let left = trigger.x - rect.width - s.gap;
    let right = trigger.x + trigger.width + s.gap;
    let offset = tree
        .presentation::<mikui_style::element::AnchorAlignmentOffset>(layer.trigger)
        .map(|value| value.0);
    let down = trigger.y + trigger.height + s.gap;
    let up = trigger.y - rect.height - s.gap;
    let (x, y) = if s.nested
        && left < frame.x
        && right + rect.width > frame.x + frame.width
        && (down + rect.height <= frame.y + frame.height || up >= frame.y)
    {
        // With neither inline side available, keep the parent action reachable.
        let x = if s.rtl {
            trigger.x + trigger.width - rect.width
        } else {
            trigger.x
        };
        let y = if down + rect.height <= frame.y + frame.height {
            down
        } else {
            up
        };
        (x, y)
    } else if s.nested {
        let flip = if s.rtl {
            left < frame.x
        } else {
            right + rect.width > frame.x + frame.width
        };
        (
            if s.rtl ^ flip { left } else { right },
            trigger.y + offset.unwrap_or(-s.gap),
        )
    } else {
        let x = if s.end {
            trigger.x + trigger.width - rect.width
        } else {
            trigger.x
        };
        let offset = offset.unwrap_or_default();
        let x = if s.rtl { x - offset } else { x + offset };
        let overflow =
            |x: f32| (frame.x - x).max(0.) + (x + rect.width - (frame.x + frame.width)).max(0.);
        let fit = tree
            .presentation::<mikui_style::element::FitAroundAnchor>(layer.panel)
            .is_some();
        let x = if fit && overflow(x) > 0. {
            let alternative = if s.end {
                trigger.x
            } else {
                trigger.x + trigger.width - rect.width
            };
            if overflow(alternative) < overflow(x) {
                alternative
            } else {
                x
            }
        } else {
            x
        };
        let above = if tree
            .presentation::<super::PreferAbove>(layer.trigger)
            .is_some()
        {
            up >= frame.y || trigger.y - frame.y - s.gap >= frame.y + frame.height - down
        } else {
            down + rect.height > frame.y + frame.height
                && trigger.y - frame.y > frame.y + frame.height - down
        };
        if fit {
            let space = if above {
                trigger.y - s.gap - frame.y
            } else {
                frame.y + frame.height - down
            };
            rect.height = rect.height.min(space.max(0.));
        }
        (
            x,
            if above {
                trigger.y - rect.height - s.gap
            } else {
                down
            },
        )
    };
    rect.x = x.clamp(frame.x, frame.x + (frame.width - rect.width).max(0.));
    rect.y = y.clamp(frame.y, frame.y + (frame.height - rect.height).max(0.));
}

/// Put `rect` below the trigger, or above it with `above`, turning to the other
/// side when it has more room.
pub(crate) fn aligned_to_trigger(
    rect: &mut Bounds,
    frame: Bounds,
    trigger: Bounds,
    above: bool,
    align: AnchorAlign,
    gap: f32,
    rtl: bool,
) {
    let placement = AnchorPlacement {
        side: if above {
            AnchorSide::Top
        } else {
            AnchorSide::Bottom
        },
        align_offset: 0.,
        auto_height: false,
        auto_width: false,
    };
    place_aligned(rect, frame, trigger, placement, align, gap, rtl);
}

fn physical_side(side: AnchorSide, rtl: bool) -> AnchorSide {
    use AnchorSide::*;
    match side {
        InlineStart if rtl => Right,
        InlineEnd if rtl => Left,
        InlineStart => Left,
        InlineEnd => Right,
        side => side,
    }
}

fn apply_rule(
    tree: &AppTree,
    layer: &mut Layer,
    viewport: Bounds,
    trigger: Bounds,
    rule: CollisionRule,
) {
    let Some(s) = tree.binding::<AnchorSpec>(layer.panel) else {
        return;
    };
    let mut position = if let Some(placement) = s.placement {
        let rtl = tree.direction(layer.trigger) == Direction::Rtl;
        let align = tree
            .presentation::<AnchorAlign>(layer.panel)
            .copied()
            .unwrap_or_default();
        let side = match physical_side(placement.side, rtl) {
            AnchorSide::Top => Side::Top,
            AnchorSide::Left => Side::Left,
            AnchorSide::Right => Side::Right,
            _ => Side::Bottom,
        };
        let mut position = PanelPosition::new(side, align, s.gap);
        position.logical_side = matches!(
            placement.side,
            AnchorSide::InlineStart | AnchorSide::InlineEnd
        );
        position.align_offset = placement.align_offset;
        position.rtl = rtl;
        position
    } else {
        let above = tree
            .presentation::<super::PreferAbove>(layer.trigger)
            .is_some();
        let side = if above { Side::Top } else { Side::Bottom };
        // `end` names the right edge; the rule's alignment follows the line.
        let align = if s.end == s.rtl {
            AnchorAlign::Start
        } else {
            AnchorAlign::End
        };
        let mut position = PanelPosition::new(side, align, s.gap);
        position.align_offset = tree
            .presentation::<mikui_style::element::AnchorAlignmentOffset>(layer.trigger)
            .map_or(0., |offset| offset.0);
        position.rtl = s.rtl;
        position
    };
    position.fallback_axis = rule == CollisionRule::Popup;
    position.limit_height = rule == CollisionRule::Menu;
    let rect = |b: Bounds| Rect::new(Point::new(b.x, b.y), Size::new(b.width, b.height));
    let placed = position
        .place(rect(trigger), rect(layer.rect).size, rect(viewport))
        .rect;
    layer.rect = Bounds {
        x: placed.origin.x,
        y: placed.origin.y,
        width: placed.size.width,
        height: placed.size.height,
    };
}

fn place_aligned(
    rect: &mut Bounds,
    frame: Bounds,
    trigger: Bounds,
    placement: AnchorPlacement,
    align: AnchorAlign,
    gap: f32,
    rtl: bool,
) {
    use AnchorSide::*;

    let side = placement.side;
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
        rect.y = trigger.y
            + aligned_offset(
                trigger.height - rect.height,
                align,
                placement.align_offset,
                false,
            );
    } else {
        rect.height = rect.height.min(available);
        rect.width = rect.width.min(frame.width);
        rect.y = if before {
            trigger.y - gap - rect.height
        } else {
            trigger.y + trigger.height + gap
        };
        rect.x = trigger.x
            + aligned_offset(
                trigger.width - rect.width,
                align,
                placement.align_offset,
                rtl,
            );
    }
    rect.x = rect
        .x
        .clamp(frame.x, frame.x + (frame.width - rect.width).max(0.0));
    rect.y = rect
        .y
        .clamp(frame.y, frame.y + (frame.height - rect.height).max(0.0));
}

fn aligned_offset(space: f32, align: AnchorAlign, offset: f32, reverse: bool) -> f32 {
    let logical = match align {
        AnchorAlign::Start => offset,
        AnchorAlign::Center => space * 0.5 + offset,
        AnchorAlign::End => space - offset,
    };
    if reverse {
        space - logical
    } else {
        logical
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_style::element::{AnchorAlignmentOffset, AnchorIntrinsicWidth};

    #[test]
    fn intrinsic_width_respects_minimum_and_viewport_and_aligns_logically() {
        for rtl in [false, true] {
            let mut tree = AppTree::new();
            let root = tree.push_view(tree.root(), "").unwrap();
            let trigger = tree.push_view(root, "").unwrap();
            let panel = tree.push_view(root, "hidden").unwrap();
            let spec = AnchorSpec {
                nested: false,
                end: rtl,
                rtl,
                width: 260.,
                height: 100.,
                gap: 8.,
                inset: 4.,
                radius: 0.,
                outputs: vec![],
                focus: None,
                placement: None,
            };
            bind_anchor(&mut tree, root, trigger, panel, spec.clone());
            assert!(!anchor_auto_width(&tree, panel));
            tree.set_presentation(
                panel,
                AnchorIntrinsicWidth {
                    min: 144.,
                    match_trigger: true,
                },
            );
            assert!(!anchor_auto_width(&tree, panel));
            let bounds = Bounds {
                x: 0.,
                y: 0.,
                width: 400.,
                height: 300.,
            };
            for (width, expected) in [(30., 144.), (170., 170.), (550., 260.)] {
                let mut layer = spec.layer(&tree, root, trigger, panel, bounds);
                fit_trigger_width(&tree, &mut layer, width);
                assert_eq!(layer.rect.width, expected);
            }
            tree.set_presentation(trigger, AnchorAlignmentOffset(-4.));
            tree.set_presentation(
                panel,
                AnchorIntrinsicWidth {
                    min: 144.,
                    match_trigger: false,
                },
            );
            assert!(anchor_auto_width(&tree, panel));
            assert!(!anchor_auto_height(&tree, panel));
            tree.set_presentation(panel, mikui_style::element::AnchorIntrinsicHeight);
            assert!(anchor_auto_height(&tree, panel));
            let frame = Bounds {
                x: 0.,
                y: 0.,
                width: 500.,
                height: 400.,
            };
            for (viewport, measured, expected) in [
                (500., 70., 144.),
                (500., 190.2, 191.),
                (500., 300., 260.),
                (120., 70., 112.),
            ] {
                let viewport = Bounds {
                    width: viewport,
                    ..frame
                };
                let mut layer = spec.layer(&tree, root, trigger, panel, viewport);
                fit_anchor_width(&tree, &mut layer, measured);
                assert_eq!(layer.rect.width, expected);
                place(
                    &tree,
                    &mut layer,
                    viewport,
                    Bounds {
                        x: 200.,
                        y: 12.,
                        width: 60.,
                        height: 24.,
                    },
                );
                assert_eq!(layer.rect.y, 44.);
                assert_eq!(
                    layer.rect.x,
                    if expected == 112. {
                        4.
                    } else if rtl {
                        264. - expected
                    } else {
                        196.
                    }
                );
            }
        }
    }

    #[test]
    fn nested_surface_uses_cross_offset_then_falls_back_when_neither_side_fits() {
        let mut tree = AppTree::new();
        let root = tree.push_view(tree.root(), "").unwrap();
        let trigger = tree.push_view(root, "").unwrap();
        let panel = tree.push_view(root, "hidden").unwrap();
        let anchor = Bounds {
            x: 90.,
            y: 100.,
            width: 140.,
            height: 28.,
        };
        let spec = AnchorSpec {
            nested: true,
            end: false,
            rtl: false,
            width: 144.,
            height: 80.,
            gap: 0.,
            inset: 4.,
            radius: 0.,
            outputs: vec![],
            focus: None,
            placement: None,
        };
        bind_anchor(&mut tree, root, trigger, panel, spec.clone());
        tree.set_presentation(trigger, AnchorAlignmentOffset(-3.));
        for (width, height, x, y) in [
            (500., 400., 230., 97.),
            (320., 400., 90., 128.),
            (320., 180., 90., 20.),
        ] {
            let frame = Bounds {
                x: 0.,
                y: 0.,
                width,
                height,
            };
            let mut layer = spec.layer(&tree, root, trigger, panel, frame);
            place(&tree, &mut layer, frame, anchor);
            assert_eq!((layer.rect.x, layer.rect.y), (x, y));
        }
    }

    #[test]
    fn trigger_peers_require_a_common_group_and_ancestor() {
        use super::super::{bind_trigger_group, peer_triggers};
        let mut tree = AppTree::new();
        let group = tree.push_view(tree.root(), "").unwrap();
        let first = tree.push_view(group, "").unwrap();
        let second = tree.push_view(group, "").unwrap();
        let unrelated = tree.push_view(tree.root(), "").unwrap();
        bind_trigger_group(&mut tree, first, group);
        assert!(!peer_triggers(&tree, first, second));
        bind_trigger_group(&mut tree, second, group);
        bind_trigger_group(&mut tree, unrelated, group);
        assert!(peer_triggers(&tree, first, second));
        assert!(!peer_triggers(&tree, first, first));
        assert!(!peer_triggers(&tree, first, unrelated));
    }
}
