//! Bind ordinary triggers, floating Views and dismiss controls to a window's
//! overlay stack. The host supplies the visible viewport and performs focus.
pub use crate::headless::surface::Edge;
use crate::{
    geometry::{Point, Rect, Size},
    headless::surface::{Position, Release, SnapPoint},
    overlay::{DismissOn, OverlayEntry, OverlayStack},
};
use mikui_runtime::{
    reconcile::{Facts, Ids, RemapIds},
    view_geometry::{ElementAttributes, OutOfFlow},
    AppTree, NodeId, NodeKind,
};
use mikui_style::element::PanelFrame;
use mikui_style::element::{PanelRecipe, Scrim};
/// An edge-aligned popup can open above its trigger while retaining
/// logical alignment and the ordinary viewport collision policy.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct PreferAbove;

mod anchor;
mod hover;
mod position;
pub(crate) use anchor::{
    aligned_to_trigger, bind_anchor, bind_route, close_anchor, routed_focus, set_anchor_focus,
    AnchorPlacement, AnchorSpec, CollisionRule,
};
pub use anchor::{
    anchor_auto_height, anchor_auto_width, anchored, fit_anchor_width, fit_trigger_width, outputs,
    place, reconcile_anchors, route, route_deferred, routed, AnchorAlign, AnchorSide, Input,
};
pub(crate) use hover::{bind_hover_anchor, hover_anchor_pinned, pin_hover_anchor};
pub use hover::{
    dismiss_hover_anchor, dismiss_on_press, hover_anchor, hover_panel, hover_trigger_for,
    hover_triggers, immediate_focus, opens_on_press, passive_preview, preview_active,
    preview_on_focus, update_hover_anchor, update_preview, PreviewInput, Previews,
};
pub use position::{PanelPosition, Placed, COLLISION_PADDING};

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Bounds {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Layer {
    pub root: NodeId,
    pub trigger: NodeId,
    pub panel: NodeId,
    pub modal: bool,
    pub dismiss_outside: bool,
    pub rect: Bounds,
    /// [`Scrim::NONE`] when the layer is not modal.
    pub scrim: Scrim,
    pub radius: f32,
    pub swipe: Option<Edge>,
    pub focus: Option<NodeId>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Binding {
    pub trigger: NodeId,
    pub panel: NodeId,
    pub close: Vec<NodeId>,
    pub modal: bool,
    pub outside: bool,
    pub edge: Edge,
    pub wide: Option<Edge>,
    pub snaps: Vec<SnapPoint>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Control {
    Open(NodeId),
    Close(NodeId),
}

impl RemapIds for Control {
    fn remap_ids(&self, ids: &Ids) -> Self {
        match *self {
            Self::Open(root) => Self::Open(ids.node(root)),
            Self::Close(root) => Self::Close(ids.node(root)),
        }
    }
}

impl RemapIds for Binding {
    fn remap_ids(&self, ids: &Ids) -> Self {
        Self {
            trigger: ids.node(self.trigger),
            panel: ids.node(self.panel),
            close: self.close.iter().map(|&id| ids.node(id)).collect(),
            snaps: self.snaps.clone(),
            ..*self
        }
    }
}

/// Whether a bound panel shows is the overlay's state, not the view's.
const PANEL: Facts = Facts {
    own_classes: &["hidden"],
    ..Facts::NONE
};

/// Reinitialize the contents of a retained sheet when it opens again.
#[derive(Clone, Copy)]
pub(crate) struct OnOpen(pub fn(&mut AppTree, NodeId));
impl PartialEq for OnOpen {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::fn_addr_eq(self.0, other.0)
    }
}

pub(crate) fn bind(tree: &mut AppTree, root: NodeId, binding: Binding, recipe: PanelRecipe) {
    tree.set_presentation(binding.panel, OutOfFlow);
    tree.set_presentation(binding.panel, recipe);
    tree.set_binding(binding.trigger, Control::Open(root));
    tree.declare_ids::<Control>(binding.trigger);
    for &button in &binding.close {
        tree.set_binding(button, Control::Close(root));
        tree.declare_ids::<Control>(button);
    }
    tree.set_facts(binding.panel, &PANEL);
    tree.set_binding(root, binding);
    tree.declare_ids::<Binding>(root);
}

/// A renderer that draws the options of a Select from its props says so, and
/// no list of nodes is opened for it.
#[doc(hidden)]
pub fn keep_select_inline(tree: &mut AppTree) {
    tree.keep_selects_inline();
}

fn inline_select(tree: &AppTree, root: NodeId) -> bool {
    tree.selects_are_inline()
        && tree.binding::<Binding>(root).is_some_and(|b| {
            tree.binding::<crate::components::select::ListPanel>(b.panel)
                .is_some()
        })
}

pub fn parts(tree: &AppTree, root: NodeId) -> Option<(NodeId, NodeId)> {
    let b = tree.binding::<Binding>(root)?;
    if inline_select(tree, root) {
        return None;
    }
    if tree.get(b.trigger)?.parent != Some(root) || tree.get(b.panel)?.parent != Some(root) {
        return None;
    }
    Some((b.trigger, b.panel))
}

pub fn is_panel(tree: &AppTree, id: NodeId) -> bool {
    tree.get(id)
        .and_then(|n| n.parent)
        .and_then(|root| parts(tree, root))
        .is_some_and(|(_, panel)| id == panel)
}
/// Whether this control currently exposes its bound popup.
pub fn expanded(tree: &AppTree, trigger: NodeId) -> bool {
    let Some(Control::Open(root)) = tree.binding::<Control>(trigger) else {
        return false;
    };
    parts(tree, *root).is_some_and(|(control, panel)| {
        control == trigger && tree.get(panel).is_some_and(|node| !node.resolved.hidden)
    })
}

/// Whether `id` opens or closes an overlay.
pub(crate) fn is_control(tree: &AppTree, id: NodeId) -> bool {
    match tree.binding::<Control>(id) {
        Some(Control::Open(root) | Control::Close(root)) => !inline_select(tree, *root),
        None => false,
    }
}

#[derive(Clone, Copy, PartialEq)]
struct TriggerGroup(NodeId);

impl RemapIds for TriggerGroup {
    fn remap_ids(&self, ids: &Ids) -> Self {
        Self(ids.node(self.0))
    }
}

/// A grouped preview stays open while focus moves between its peers.
pub fn timed_focus_scope(tree: &AppTree, trigger: NodeId) -> Option<NodeId> {
    let group = tree.binding::<TriggerGroup>(trigger)?.0;
    (hover_anchor(tree, trigger) && contains(tree, group, trigger)).then_some(group)
}

/// Dismiss a non-modal anchor when focus exits its trigger and panel.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct CloseOnFocusExit;

/// The element containing the controls that may retain this popup's focus.
pub fn focus_scope(tree: &AppTree, trigger: NodeId) -> Option<NodeId> {
    timed_focus_scope(tree, trigger).or_else(|| {
        let Control::Open(root) = *tree.binding::<Control>(trigger)? else {
            return None;
        };
        let (control, panel) = parts(tree, root)?;
        (control == trigger
            && anchored(tree, panel)
            && tree.presentation::<CloseOnFocusExit>(panel).is_some())
        .then_some(root)
    })
}

/// Close the focus scope's own branch and leave unrelated layers intact.
pub fn dismiss_on_focus_exit(tree: &mut AppTree, trigger: NodeId) -> bool {
    let Some(scope) = focus_scope(tree, trigger) else {
        return false;
    };
    if hover_anchor(tree, trigger) {
        dismiss_hover_anchor(tree, trigger)
    } else {
        close_anchor(tree, scope).is_some()
    }
}

/// Peers share one popup branch.
pub(crate) fn bind_trigger_group(tree: &mut AppTree, trigger: NodeId, group: NodeId) {
    tree.set_binding(trigger, TriggerGroup(group));
    tree.declare_ids::<TriggerGroup>(trigger);
}

pub fn peer_triggers(tree: &AppTree, first: NodeId, second: NodeId) -> bool {
    let Some(group) = tree.binding::<TriggerGroup>(first) else {
        return false;
    };
    first != second
        && tree.binding::<TriggerGroup>(second) == Some(group)
        && contains(tree, group.0, first)
        && contains(tree, group.0, second)
}

pub fn is_trigger(tree: &AppTree, id: NodeId) -> bool {
    matches!(tree.binding::<Control>(id), Some(Control::Open(root)) if !inline_select(tree, *root))
}
pub fn contains(tree: &AppTree, ancestor: NodeId, node: NodeId) -> bool {
    tree.get(node).is_some()
        && std::iter::successors(Some(node), |id| tree.get(*id)?.parent).any(|id| id == ancestor)
}

fn stack(tree: &AppTree) -> OverlayStack {
    let mut stack = tree
        .binding::<OverlayStack>(tree.root())
        .cloned()
        .unwrap_or_default();
    let stale: Vec<_> = stack
        .entries()
        .filter(|e| parts(tree, e.node).is_none())
        .map(|e| e.node)
        .collect();
    for root in stale {
        stack.remove(root);
    }
    stack
}

fn owned(tree: &AppTree, panel: NodeId, width: f32) -> Vec<NodeId> {
    let mut controls = Vec::new();
    let mut pending = vec![panel];
    while let Some(id) = pending.pop() {
        let Some(node) = tree.get(id) else { continue };
        if id != panel && (tree.is_node_hidden_at(node, width) || is_panel(tree, id)) {
            continue;
        }
        let focusable = match &node.kind {
            NodeKind::Button(props) => !props.disabled,
            NodeKind::TextField(props) => !props.disabled,
            NodeKind::Custom { .. } => focusable_custom(tree, node),
            NodeKind::View(_) => owned_view(tree, id),
            _ => false,
        };
        if focusable {
            controls.push(id);
        }
        pending.extend(node.children.iter().rev().copied());
    }
    controls
}

pub(super) fn focusable_custom(tree: &AppTree, node: &mikui_runtime::Node) -> bool {
    let NodeKind::Custom { props, .. } = &node.kind else {
        return false;
    };
    let access = mikui_runtime::tree_access_semantics(tree, node);
    props["disabled"] != true
        && !tree.inherits_disabled(node.id)
        && access.focusable
        && !access.disabled
}

pub(super) fn owned_view(tree: &AppTree, id: NodeId) -> bool {
    use super::view_input::ViewInput;

    let attributes = tree.presentation::<ElementAttributes>(id);
    let attribute = |name| {
        attributes?
            .0
            .iter()
            .find_map(|(key, value)| (*key == name).then_some(value.as_str()))
    };
    if tree.inherits_disabled(id)
        || attribute("aria-disabled").is_some_and(|value| value.eq_ignore_ascii_case("true"))
    {
        return false;
    }
    ViewInput::focus_target(tree, id) == Some(id)
        || (ViewInput::interactive(tree, id)
            && attribute("tabindex")
                .and_then(|value| value.trim().parse::<i32>().ok())
                .is_some_and(|index| index >= 0))
}

fn stops(snaps: &[SnapPoint], available: f32) -> Vec<f32> {
    let mut values: Vec<_> = snaps.iter().filter_map(|s| s.extent(available)).collect();
    values.sort_by(f32::total_cmp);
    values.dedup();
    values
}

fn inset_bounds(view: Bounds, inset: f32) -> Bounds {
    let margin = inset.max(0.).min(view.width.min(view.height) * 0.5);
    Bounds {
        x: view.x + margin,
        y: view.y + margin,
        width: view.width - 2. * margin,
        height: view.height - 2. * margin,
    }
}

fn layer(tree: &AppTree, root: NodeId, viewport: Bounds) -> Option<Layer> {
    let b = tree.binding::<Binding>(root)?;
    let (trigger, panel) = parts(tree, root)?;
    if let Some(spec) = tree.binding::<AnchorSpec>(panel) {
        return Some(spec.layer(tree, root, trigger, panel, viewport));
    }
    let recipe = tree.presentation::<PanelRecipe>(panel)?;
    let media = media_width(tree, viewport.width);
    let edge = if media >= recipe.breakpoint {
        b.wide.unwrap_or(b.edge)
    } else {
        b.edge
    };
    let side = matches!(edge, Edge::Left | Edge::Right);
    let center = edge == Edge::Center;
    let viewport_width = viewport.width;
    let wide_side = media >= recipe.side_breakpoint;
    let viewport = if center {
        viewport
    } else {
        inset_bounds(viewport, recipe.inset)
    };
    let width = if side {
        if wide_side {
            recipe.side_width.min(viewport.width)
        } else {
            (viewport_width * recipe.narrow_side_fraction).min(viewport.width)
        }
    } else if center {
        recipe
            .center_width
            .min((viewport.width - 2. * recipe.center_margin).max(0.))
    } else {
        viewport.width
    };
    let available = (viewport.height - recipe.max_vertical_gap).max(viewport.height * 0.5);
    let snaps = stops(&b.snaps, available);
    let position = tree.binding::<Position>(root).copied().unwrap_or_default();
    let height = if side {
        viewport.height
    } else if content_sized(tree, root, edge) {
        // The most it may take: `layers_measured` lowers it to the content.
        recipe.height.min(available)
    } else {
        snaps
            .get(position.snap)
            .or_else(|| snaps.last())
            .copied()
            .unwrap_or(recipe.height.min(available))
    };
    let x = viewport.x
        + match edge {
            Edge::Center => (viewport.width - width) / 2.,
            Edge::Right => viewport.width - width,
            _ => 0.,
        };
    let y = viewport.y
        + match edge {
            Edge::Center => (viewport.height - height) / 2.,
            Edge::Bottom => viewport.height - height,
            _ => 0.,
        };
    Some(Layer {
        root,
        trigger,
        panel,
        modal: b.modal,
        dismiss_outside: b.outside,
        rect: Bounds {
            x,
            y,
            width,
            height,
        },
        scrim: if b.modal { recipe.scrim } else { Scrim::NONE },
        radius: recipe.radius,
        swipe: (!center).then_some(edge),
        focus: owned(tree, panel, media).first().copied(),
    })
}

fn visible(tree: &AppTree, root: NodeId, viewport: Bounds) -> bool {
    parts(tree, root).is_some_and(|(trigger, panel)| {
        contains(tree, tree.root(), root)
            && !(tree
                .binding::<crate::components::select::ListPanel>(panel)
                .is_some()
                && tree.inherits_disabled(trigger))
            && !tree.is_hidden_at_viewport(trigger, media_width(tree, viewport.width))
            && !tree.is_hidden_at_viewport(panel, media_width(tree, viewport.width))
    })
}

/// Discard unavailable surfaces before host input or focus projection. Walk
/// parents first so closing a removed trigger also invalidates nested layers.
/// Returning to the original viewport must not resurrect a dismissed modal.
pub fn reconcile(tree: &mut AppTree, viewport: Bounds) -> bool {
    let Some(stack) = tree.binding::<OverlayStack>(tree.root()) else {
        return false;
    };
    if stack.entries().all(|e| visible(tree, e.node, viewport)) {
        return false;
    }
    let mut next = stack.clone();
    let roots = stack.entries().map(|e| e.node).collect::<Vec<_>>();
    for root in roots {
        if !visible(tree, root, viewport) {
            next.remove(root);
            if let Some((trigger, panel)) =
                tree.binding::<Binding>(root).map(|b| (b.trigger, b.panel))
            {
                hover::suppress(tree, trigger);
                set_panel_visible(tree, panel, false);
            }
        }
    }
    tree.set_binding(tree.root(), next);
    true
}

/// A non-spatial host displays the active anchored panel as its own page.
pub fn navigation_panel(tree: &AppTree) -> Option<NodeId> {
    tree.binding::<OverlayStack>(tree.root())?
        .entries()
        .rev()
        .find_map(|entry| {
            let (_, panel) = parts(tree, entry.node)?;
            (entry.modal || (anchored(tree, panel) && !hover_panel(tree, panel))).then_some(panel)
        })
}

/// Whether `panel` is the panel of an open modal, the topmost or not.
pub(crate) fn is_open_modal(tree: &AppTree, panel: NodeId) -> bool {
    tree.binding::<OverlayStack>(tree.root())
        .is_some_and(|stack| {
            stack
                .entries()
                .filter(|entry| entry.modal)
                .any(|entry| parts(tree, entry.node).is_some_and(|(_, id)| id == panel))
        })
}

/// The subtree available for sequential navigation on a non-spatial host.
pub fn modal_panel(tree: &AppTree) -> Option<NodeId> {
    tree.binding::<OverlayStack>(tree.root())?
        .entries()
        .rev()
        .filter(|entry| entry.modal)
        .find_map(|entry| parts(tree, entry.node).map(|(_, panel)| panel))
}

#[derive(Clone, Copy, PartialEq)]
struct MediaWidth(f32);

/// Record the width that a page's media queries see. A classic scrollbar is
/// inside it and outside the viewport that panels are placed in, so it decides
/// the breakpoints. Other hosts have one width and need not call this.
#[doc(hidden)]
pub fn set_media_width(tree: &mut AppTree, width: f32) {
    tree.set_binding(tree.root(), MediaWidth(width));
}

fn media_width(tree: &AppTree, viewport_width: f32) -> f32 {
    tree.binding::<MediaWidth>(tree.root())
        .map_or(viewport_width, |width| width.0)
}

/// The height a renderer last laid a content-sized panel out at.
#[derive(Clone, Copy, PartialEq)]
struct ContentExtent(f32);

fn content_sized(tree: &AppTree, root: NodeId, edge: Edge) -> bool {
    tree.binding::<Binding>(root).is_some_and(|b| {
        b.snaps.is_empty()
            && !matches!(edge, Edge::Left | Edge::Right)
            && tree.presentation::<PanelFrame>(b.panel).is_some()
    })
}

/// The edge a panel is on at this viewport width.
pub fn panel_edge(tree: &AppTree, panel: NodeId, viewport_width: f32) -> Option<Edge> {
    let b = tree.binding::<Binding>(tree.get(panel)?.parent?)?;
    let recipe = tree.presentation::<PanelRecipe>(panel)?;
    Some(if media_width(tree, viewport_width) >= recipe.breakpoint {
        b.wide.unwrap_or(b.edge)
    } else {
        b.edge
    })
}

/// Whether this panel is as high as its content, so that a renderer has to
/// measure it: see [`layers_measured`] and [`record_extent`].
pub fn is_content_sized(tree: &AppTree, panel: NodeId, viewport_width: f32) -> bool {
    panel_edge(tree, panel, viewport_width).is_some_and(|edge| {
        tree.get(panel)
            .and_then(|node| node.parent)
            .is_some_and(|root| content_sized(tree, root, edge))
    })
}

/// Keep the content height a renderer laid out, so that input, swipes and
/// stacking use the panel it shows. Returns whether it changed.
pub fn record_extent(tree: &mut AppTree, panel: NodeId, height: f32) -> bool {
    if tree.binding::<ContentExtent>(panel) == Some(&ContentExtent(height)) {
        return false;
    }
    tree.set_binding(panel, ContentExtent(height));
    true
}

pub fn layers(tree: &AppTree, viewport: Bounds) -> Vec<Layer> {
    layers_measured(tree, viewport, |panel, _| {
        tree.binding::<ContentExtent>(panel).map(|extent| extent.0)
    })
}

/// [`layers`] with the content heights this caller measures: `measure` takes a
/// content-sized panel and its width.
pub fn layers_measured(
    tree: &AppTree,
    viewport: Bounds,
    mut measure: impl FnMut(NodeId, f32) -> Option<f32>,
) -> Vec<Layer> {
    let Some(stack) = tree.binding::<OverlayStack>(tree.root()) else {
        return Vec::new();
    };
    let mut layers: Vec<_> = stack
        .entries()
        .filter(|entry| visible(tree, entry.node, viewport))
        .filter_map(|entry| layer(tree, entry.node, viewport))
        .collect();
    // A panel as high as its content starts at the most it may take.
    let limits: Vec<f32> = layers.iter().map(|layer| layer.rect.height).collect();
    for layer in &mut layers {
        if !is_content_sized(tree, layer.panel, viewport.width) {
            continue;
        }
        let Some(height) = measure(layer.panel, layer.rect.width) else {
            continue;
        };
        let spare = (layer.rect.height - height).max(0.);
        layer.rect.height -= spare;
        match layer.swipe {
            Some(Edge::Top) => {}
            Some(_) => layer.rect.y += spare,
            None => layer.rect.y += spare / 2.,
        }
    }
    // Reveal an edge of the parent under each nested surface.
    for index in (1..layers.len()).rev() {
        let front = layers[index];
        let back = &mut layers[index - 1];
        if !contains(tree, back.panel, front.trigger) || back.swipe != front.swipe {
            continue;
        }
        if let Some(recipe) = tree.presentation::<PanelRecipe>(back.panel) {
            // A parent as high as its content takes the front panel's height,
            // up to its own limit, or its far end would show past the front
            // one.
            if matches!(front.swipe, Some(Edge::Top | Edge::Bottom))
                && is_content_sized(tree, back.panel, viewport.width)
            {
                let height = front.rect.height.min(limits[index - 1]);
                if front.swipe == Some(Edge::Bottom) {
                    back.rect.y += back.rect.height - height;
                }
                back.rect.height = height;
                // Held at its own limit, it stays on its edge of the window.
                if height < front.rect.height {
                    continue;
                }
            }
            let peek = recipe.stack_offset;
            match front.swipe {
                Some(Edge::Right) => back.rect.x = (front.rect.x - peek).max(viewport.x),
                Some(Edge::Left) => back.rect.x = front.rect.x + peek,
                Some(Edge::Top) => back.rect.y = front.rect.y + peek,
                Some(Edge::Bottom) => back.rect.y = (front.rect.y - peek).max(viewport.y),
                _ => {}
            }
        }
    }
    layers
}

/// Alternate trigger decorations follow all visibility changes, including
/// dismissal on focus loss, scrolling and viewport changes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Indicators {
    pub collapsed: NodeId,
    pub expanded: NodeId,
}

impl RemapIds for Indicators {
    fn remap_ids(&self, ids: &Ids) -> Self {
        Self {
            collapsed: ids.node(self.collapsed),
            expanded: ids.node(self.expanded),
        }
    }
}

/// Bind `pair` to `panel`, whose visibility it then follows.
pub(crate) fn bind_indicators(tree: &mut AppTree, panel: NodeId, pair: Indicators) {
    tree.set_facts(pair.collapsed, &PANEL);
    tree.set_facts(pair.expanded, &PANEL);
    tree.set_binding(panel, pair);
    tree.declare_ids::<Indicators>(panel);
}

fn set_panel_visible(tree: &mut AppTree, panel: NodeId, visible: bool) {
    super::view::set_visible(tree, panel, visible);
    if let Some(list) = tree
        .binding::<crate::components::select::ListPanel>(panel)
        .copied()
    {
        crate::components::select::shown(tree, list.0, visible);
    }
    if let Some(pair) = tree.binding::<Indicators>(panel).copied() {
        super::view::set_visible(tree, pair.collapsed, !visible);
        super::view::set_visible(tree, pair.expanded, visible);
    }
}

/// Returns the requested focus target if this button participates in a transition.
pub fn activate(tree: &mut AppTree, control: NodeId, viewport: Bounds) -> Option<NodeId> {
    if routed(tree, control) {
        return route(tree, control, Input::Activate, viewport);
    }
    if hover_anchor(tree, control) {
        return hover::activate(tree, control, viewport);
    }
    open_control(tree, control, viewport)
}

pub(crate) fn open_control(
    tree: &mut AppTree,
    control: NodeId,
    viewport: Bounds,
) -> Option<NodeId> {
    transition(tree, control, viewport, false)
}

/// [`open_control`]; a `passive` one, a preview that hover or focus shows,
/// leaves the surfaces that a press holds open.
fn transition(
    tree: &mut AppTree,
    control: NodeId,
    viewport: Bounds,
    passive: bool,
) -> Option<NodeId> {
    let role = *tree.binding::<Control>(control)?;
    reconcile(tree, viewport);
    if !(matches!(&tree.get(control)?.kind,NodeKind::Button(button) if !button.disabled)
        || (routed(tree, control) && matches!(tree.get(control)?.kind, NodeKind::View(_))))
        || tree.is_hidden_at_viewport(control, media_width(tree, viewport.width))
    {
        return None;
    }
    let mut stack = stack(tree);
    if modal_panel(tree).is_some_and(|panel| !contains(tree, panel, control)) {
        return None;
    }
    let root = match role {
        Control::Close(root) => {
            hover::dismiss_unrelated(tree, control, false);
            stack = self::stack(tree);
            return if stack.top_node() == Some(root) {
                dismiss(tree, false)
            } else {
                None
            };
        }
        Control::Open(root) => root,
    };
    if stack.get(root).is_some() {
        return None;
    }
    if let Some(OnOpen(initialize)) = tree.binding::<OnOpen>(root).copied() {
        initialize(tree, root);
    }
    let entry = layer(tree, root, viewport)?;
    // Press, keyboard entry and pointer dwell must all replace unrelated
    // previews, including ones from a different group of controls.
    hover::dismiss_unrelated(tree, control, passive);
    if !passive {
        close_lists(tree, control);
    }
    stack = self::stack(tree);
    let r = entry.rect;
    stack.push(OverlayEntry {
        node: root,
        rect: Rect::new(Point::new(r.x, r.y), Size::new(r.width, r.height)),
        owned: owned(tree, entry.panel, media_width(tree, viewport.width)),
        dismiss: DismissOn {
            escape: true,
            outside_press: entry.dismiss_outside,
            focus_loss: false,
        },
        modal: entry.modal,
        trigger: Some(entry.trigger),
    });
    tree.set_binding(tree.root(), stack);
    tree.set_binding(root, Position::default());
    set_panel_visible(tree, entry.panel, true);
    Some(entry.focus.unwrap_or(entry.panel))
}

/// Close the open lists of Selects that `control` is not in.
fn close_lists(tree: &mut AppTree, control: NodeId) {
    let others: Vec<_> = stack(tree)
        .entries()
        .filter_map(|entry| Some((entry.node, parts(tree, entry.node)?.1)))
        .filter(|&(_, panel)| {
            tree.binding::<crate::components::select::ListPanel>(panel)
                .is_some()
                && !contains(tree, panel, control)
        })
        .collect();
    for (root, _) in others {
        close_anchor(tree, root);
    }
}

/// Put an anchored panel on the stack for a change that came from the
/// component's state, so there is no viewport to lay it out in yet. Returns
/// whether it shows.
pub(crate) fn show_anchor(tree: &mut AppTree, root: NodeId) -> bool {
    let Some((trigger, panel)) = parts(tree, root) else {
        return false;
    };
    if stack(tree).get(root).is_some() {
        return true;
    }
    if !contains(tree, tree.root(), root)
        || modal_panel(tree).is_some_and(|modal| !contains(tree, modal, trigger))
    {
        return false;
    }
    hover::dismiss_unrelated(tree, trigger, false);
    close_lists(tree, trigger);
    while stack(tree).top_node().is_some_and(|top| {
        parts(tree, top)
            .is_some_and(|(_, open)| anchored(tree, open) && !contains(tree, open, trigger))
    }) {
        if dismiss(tree, true).is_none() {
            break;
        }
    }
    let mut stack = stack(tree);
    stack.push(OverlayEntry {
        node: root,
        rect: Rect::new(Point::new(0., 0.), Size::new(0., 0.)),
        owned: owned(tree, panel, media_width(tree, f32::MAX)),
        dismiss: DismissOn {
            escape: true,
            outside_press: true,
            focus_loss: false,
        },
        modal: false,
        trigger: Some(trigger),
    });
    tree.set_binding(tree.root(), stack);
    set_panel_visible(tree, panel, true);
    true
}

pub fn dismiss(tree: &mut AppTree, outside: bool) -> Option<NodeId> {
    let mut stack = stack(tree);
    if outside && !stack.top()?.dismiss.outside_press {
        return None;
    }
    let mut trigger;
    loop {
        let top = stack.pop()?;
        let (control, panel) = parts(tree, top.node)?;
        trigger = control;
        hover::suppress(tree, control);
        set_panel_visible(tree, panel, false);
        if !outside || !tree.binding::<AnchorSpec>(panel).is_some_and(|s| s.nested) {
            break;
        }
    }
    tree.set_binding(tree.root(), stack);
    Some(trigger)
}

pub fn swipe(tree: &mut AppTree, dx: f32, dy: f32, viewport: Bounds) -> Option<NodeId> {
    let top = layers(tree, viewport).pop()?;
    let side = top.swipe?;
    let b = tree.binding::<Binding>(top.root)?;
    let recipe = tree.presentation::<PanelRecipe>(top.panel)?;
    let viewport = inset_bounds(viewport, recipe.inset);
    let available = (viewport.height - recipe.max_vertical_gap).max(viewport.height * 0.5);
    let count = stops(&b.snaps, available).len();
    let extent = if matches!(side, Edge::Left | Edge::Right) {
        top.rect.width
    } else {
        top.rect.height
    };
    let mut pos = tree.binding::<Position>(top.root).copied()?;
    // A later run of the view may have taken the stored stop away; the panel
    // then shows the last one.
    pos.snap = pos.snap.min(count.saturating_sub(1));
    match pos.release(side, dx, dy, extent, count) {
        Release::Close => dismiss(tree, false),
        Release::Stay => None,
        Release::Move(next) => {
            tree.set_binding(top.root, next);
            Some(top.focus.unwrap_or(top.panel))
        }
    }
}
