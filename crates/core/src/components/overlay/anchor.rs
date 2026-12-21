//! Anchor geometry and input for floating Views. Hosts supply measured bounds.
use super::{Binding, Bounds, Control, Edge, Layer};
use mikui_runtime::{view_geometry::OutOfFlow, ActionId, AppTree, NodeId};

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
                .any(|&(_, parent)| super::contains(tree, parent, trigger))
        {
            removed.push((entry.node, panel));
        }
    }
    if removed.is_empty() {
        return false;
    }
    let mut stack = stack.clone();
    for (root, panel) in removed {
        stack.remove(root);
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
