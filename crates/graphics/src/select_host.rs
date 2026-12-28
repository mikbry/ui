//! The pointer, scroll arrows and keys of a Select's own list, for the hosts
//! that draw it. A host passes what it laid out and applies what comes back.

use std::collections::HashMap;

use mikui_core::components::overlay;
use mikui_core::components::select::{
    self,
    position::{scroll_list, ListHold, ListSide},
};
use mikui_runtime::{ActionId, AppTree, NodeId, NodeKind};

use crate::components::{scroll_area_regions, ScrollAreaViewport};
use crate::scroll::ScrollState;
use crate::types::{Point, Rect};
use crate::walker::select_list::{arrow_rect, arrows};
use crate::walker::NodeLayout;

/// Time between two steps while the pointer rests on a scroll arrow.
pub const ARROW_STEP_MS: f64 = 40.;
/// Scroll distances up to this count as the end.
const EDGE: f32 = 1.;

/// The last frame's geometry.
pub struct ListFrame<'a> {
    pub layouts: &'a [NodeLayout],
    pub offsets: &'a mut HashMap<NodeId, f32>,
    pub content_lens: &'a HashMap<NodeId, f32>,
}

impl ListFrame<'_> {
    fn rect(&self, id: NodeId) -> Option<Rect> {
        self.layouts
            .iter()
            .find(|frame| frame.node == id)
            .map(|frame| frame.rect)
    }
}

/// What a press is to the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// Not the list's.
    Pass,
    /// Swallow it.
    Consumed,
    /// Activate this trigger now, on the way down.
    Activate(NodeId),
}

struct Held {
    trigger: NodeId,
    from_trigger: bool,
    /// The item a press inside the list went down on.
    item: Option<select::ListItem>,
    opening: bool,
    at_ms: f64,
    travel: f32,
    y: f32,
}

struct Arrow {
    trigger: NodeId,
    up: bool,
    next_ms: f64,
}

/// A held scrollbar thumb of a list, for a host without one drag for every
/// scroll area.
pub struct ListThumb {
    viewport: NodeId,
    state: ScrollState,
}

impl ListThumb {
    /// The thumb of the open list of `trigger` that is under `point`.
    pub fn press(
        tree: &AppTree,
        trigger: NodeId,
        viewports: &HashMap<NodeId, ScrollAreaViewport>,
        frame: &ListFrame<'_>,
        min_len: f32,
        point: Point,
    ) -> Option<Self> {
        let viewport = viewport_of(tree, trigger)?;
        if hides_scrollbar(tree, viewport) {
            return None;
        }
        let area = viewports.get(&viewport)?;
        let content = *frame.content_lens.get(&viewport)?;
        let mut state = ScrollState::new(content, area.rect.size.height);
        state.scroll_to(frame.offsets.get(&viewport).copied().unwrap_or(0.));
        if !state.is_scrollable() {
            return None;
        }
        let regions = scroll_area_regions(
            area.rect,
            crate::walker::SCROLLBAR_TRACK_WIDTH_PX,
            area.corner_radius,
            &state,
            min_len,
        );
        if !crate::types::rect_contains(regions.thumb_rect, point) {
            return None;
        }
        let top = regions.track_rect.origin.y;
        state.begin_drag(
            point.y - top,
            regions.thumb_rect.origin.y - top,
            regions.thumb_rect.size.height,
        );
        Some(Self { viewport, state })
    }

    /// Scroll with the pointer at `point`. Returns whether the list is still
    /// there to scroll.
    pub fn drag(
        &mut self,
        viewports: &HashMap<NodeId, ScrollAreaViewport>,
        frame: &mut ListFrame<'_>,
        min_len: f32,
        point: Point,
    ) -> bool {
        let (Some(area), Some(&content)) = (
            viewports.get(&self.viewport),
            frame.content_lens.get(&self.viewport),
        ) else {
            return false;
        };
        self.state.set_extent(content, area.rect.size.height);
        let regions = scroll_area_regions(
            area.rect,
            crate::walker::SCROLLBAR_TRACK_WIDTH_PX,
            area.corner_radius,
            &self.state,
            min_len,
        );
        self.state.drag_to(
            regions.track_rect.size.height,
            regions.thumb_rect.size.height,
            point.y - regions.track_rect.origin.y,
        );
        frame.offsets.insert(self.viewport, self.state.offset());
        true
    }
}

/// What a list remembers between two events.
#[derive(Default)]
pub struct ListHost {
    held: Option<Held>,
    arrow: Option<Arrow>,
    over_item: Option<NodeId>,
    /// Where the pointer last was.
    at: Option<Point>,
}

fn is_open(tree: &AppTree, trigger: NodeId) -> bool {
    matches!(
        tree.get(trigger).map(|node| &node.kind),
        Some(NodeKind::Custom { props, .. }) if props["open"] == true
    )
}

/// The open list that was laid out: its trigger and panel.
pub fn open_list(tree: &AppTree, layouts: &[NodeLayout]) -> Option<(NodeId, NodeId)> {
    layouts.iter().find_map(|frame| {
        if !select::is_list_panel(tree, frame.node) {
            return None;
        }
        let trigger = select::list_trigger(tree, frame.node)?;
        is_open(tree, trigger).then_some((trigger, frame.node))
    })
}

/// The option of the Select `trigger` that `node` is, or is part of.
fn item_at(tree: &AppTree, trigger: NodeId, node: NodeId) -> Option<usize> {
    select::list_items(tree, trigger)
        .iter()
        .position(|&(control, _)| overlay::contains(tree, control, node))
}

/// Whether `point` is on the panel of the open list.
pub fn over_list(tree: &AppTree, layouts: &[NodeLayout], point: Point) -> bool {
    open_list(tree, layouts)
        .and_then(|(_, panel)| layouts.iter().find(|frame| frame.node == panel))
        .is_some_and(|frame| {
            let rect = frame.rect;
            point.x >= rect.origin.x
                && point.x < rect.width_end()
                && point.y >= rect.origin.y
                && point.y < rect.height_end()
        })
}

/// Keep where the walk put each list, for the next frame.
pub fn keep_places(tree: &mut AppTree, lists: &[(NodeId, select::ListState)]) {
    for &(panel, state) in lists {
        if let Some(trigger) = select::list_trigger(tree, panel) {
            select::set_list_state(tree, trigger, state);
        }
    }
}

/// The node of the list that should have the focus.
pub fn focus_of(tree: &AppTree, trigger: NodeId) -> Option<NodeId> {
    let NodeKind::Custom { props, .. } = &tree.get(trigger)?.kind else {
        return None;
    };
    if props["open"] != true {
        return Some(trigger);
    }
    props["highlighted"]
        .as_u64()
        .and_then(|at| select::list_items(tree, trigger).get(at as usize))
        .map(|&(control, _)| control)
        .or_else(|| select::list_panel(tree, trigger))
}

/// A typed character searches the labels, before any other meaning of the key.
/// `None` leaves the key to the caller.
pub fn type_character(
    tree: &mut AppTree,
    focused: NodeId,
    text: &str,
    now_ms: f64,
) -> Option<(Option<ActionId>, NodeId)> {
    let trigger = select::list_trigger(tree, focused)?;
    let mut characters = text.chars();
    let (Some(character), None) = (characters.next(), characters.next()) else {
        return None;
    };
    let action = select::typeahead(tree, trigger, character, now_ms)?;
    Some((action, focus_of(tree, trigger)?))
}

/// Focus moved from `from` to `to`: a list it left closes.
pub fn focus_left(tree: &mut AppTree, from: NodeId, to: Option<NodeId>) -> bool {
    let Some(trigger) = select::list_trigger(tree, from) else {
        return false;
    };
    let Some(root) = tree.get(trigger).and_then(|node| node.parent) else {
        return false;
    };
    if to.is_some_and(|to| overlay::contains(tree, root, to)) {
        return false;
    }
    select::clear_typeahead(tree, trigger);
    is_open(tree, trigger) && overlay::dismiss_on_focus_exit(tree, trigger)
}

/// An aligned list grows towards the other edge before its content moves.
/// Returns whether its box changed.
pub fn scrolled(tree: &mut AppTree, trigger: NodeId, frame: &mut ListFrame<'_>) -> bool {
    let (Some(mut state), Some(viewport)) = (
        select::list_state(tree, trigger),
        viewport_of(tree, trigger),
    ) else {
        return false;
    };
    if !matches!(
        state.placement.side,
        ListSide::Aligned(ListHold::Top | ListHold::Bottom)
    ) {
        return false;
    }
    let offset = frame.offsets.get(&viewport).copied().unwrap_or(0.);
    let next = scroll_list(&state.input, state.placement, offset);
    let grown = next.rect != state.placement.rect;
    state.placement = next;
    select::set_list_state(tree, trigger, state);
    if grown {
        frame.offsets.insert(viewport, next.scroll);
    }
    grown
}

fn viewport_of(tree: &AppTree, trigger: NodeId) -> Option<NodeId> {
    let panel = select::list_panel(tree, trigger)?;
    tree.get(panel)?.children.first().copied()
}

/// Whether `node` is the scrolling box of a list, which is no Tab stop.
pub fn is_list_viewport(tree: &AppTree, node: NodeId) -> bool {
    tree.get(node)
        .and_then(|node| node.parent)
        .is_some_and(|panel| select::is_list_panel(tree, panel))
}

/// Whether `viewport` is that of a list laid over its trigger, which has
/// arrows and no scrollbar.
pub fn hides_scrollbar(tree: &AppTree, viewport: NodeId) -> bool {
    let panel = tree.get(viewport).and_then(|node| node.parent);
    panel
        .filter(|&panel| select::is_list_panel(tree, panel))
        .and_then(|panel| select::list_trigger(tree, panel))
        .and_then(|trigger| select::list_state(tree, trigger))
        .is_some_and(|state| matches!(state.placement.side, ListSide::Aligned(_)))
}

/// Scroll the list, and nothing around it, to show `node`. Returns whether
/// `node` is an item of an open list, which needs no other scrolling.
pub fn reveal(tree: &mut AppTree, node: NodeId, frame: &mut ListFrame<'_>) -> bool {
    let Some(trigger) = select::list_trigger(tree, node) else {
        return false;
    };
    if node == trigger {
        return false;
    }
    let (Some(viewport), Some(item)) = (viewport_of(tree, trigger), frame.rect(node)) else {
        return true;
    };
    let Some(view) = frame.rect(viewport) else {
        return true;
    };
    if item_at(tree, trigger, node).is_none() {
        return true;
    }
    let above = item.origin.y - view.origin.y;
    let below = item.height_end() - view.height_end();
    let by = if above < 0. {
        above
    } else if below > 0. {
        below.min(above)
    } else {
        return true;
    };
    let offset = frame.offsets.get(&viewport).copied().unwrap_or(0.);
    frame.offsets.insert(viewport, (offset + by).max(0.));
    scrolled(tree, trigger, frame);
    true
}

/// The window changed size: an aligned list closes. Returns its trigger.
pub fn resized(tree: &mut AppTree, layouts: &[NodeLayout]) -> Option<NodeId> {
    let (trigger, _) = open_list(tree, layouts)?;
    let aligned = matches!(
        select::list_state(tree, trigger)?.placement.side,
        ListSide::Aligned(_)
    );
    aligned.then(|| {
        select::close(tree, trigger);
        trigger
    })
}

/// The scroll arrow under `point`: true for the upper one.
fn arrow_at(tree: &AppTree, trigger: NodeId, frame: &ListFrame<'_>, point: Point) -> Option<bool> {
    if select::list_touched(tree, trigger) {
        return None;
    }
    let state = select::list_state(tree, trigger)?;
    let panel = frame.rect(select::list_panel(tree, trigger)?)?;
    let shown = shown_arrows(tree, trigger, frame, &state)?;
    [(true, shown[0]), (false, shown[1])]
        .into_iter()
        .find(|&(up, shown)| {
            shown && {
                let rect = arrow_rect(panel, up);
                point.x >= rect.origin.x
                    && point.x < rect.width_end()
                    && point.y >= rect.origin.y
                    && point.y < rect.height_end()
            }
        })
        .map(|(up, _)| up)
}

fn shown_arrows(
    tree: &AppTree,
    trigger: NodeId,
    frame: &ListFrame<'_>,
    state: &select::ListState,
) -> Option<[bool; 2]> {
    let viewport = viewport_of(tree, trigger)?;
    let height = frame.rect(viewport)?.size.height;
    let offset = frame.offsets.get(&viewport).copied().unwrap_or(0.);
    let content = frame.content_lens.get(&viewport).copied().unwrap_or(height);
    Some(arrows(state, offset, content, height))
}

/// Bring the next item out from under an arrow.
fn step(tree: &mut AppTree, trigger: NodeId, up: bool, frame: &mut ListFrame<'_>) {
    let Some(viewport) = viewport_of(tree, trigger) else {
        return;
    };
    let (Some(view), Some(panel)) = (
        frame.rect(viewport),
        select::list_panel(tree, trigger).and_then(|panel| frame.rect(panel)),
    ) else {
        return;
    };
    let top = frame.offsets.get(&viewport).copied().unwrap_or(0.);
    let client = view.size.height;
    let max = frame.content_lens.get(&viewport).copied().unwrap_or(client) - client;
    let arrow = arrow_rect(panel, up).size.height;
    // Each item's place in the scrolled content.
    let mut spans = select::list_items(tree, trigger)
        .iter()
        .filter_map(|&(control, _)| frame.rect(control))
        .map(|rect| {
            let start = rect.origin.y - view.origin.y + top;
            (start, start + rect.size.height)
        });
    let target = if up {
        let mut before = None;
        let first = spans.find(|span| {
            let found = span.0 >= top + arrow - EDGE;
            if !found {
                before = Some(span.0);
            }
            found
        });
        match (first, before) {
            (Some(_), Some(before)) => before - arrow,
            _ => 0.,
        }
    } else {
        let bottom = top + client - arrow + EDGE;
        match spans.find(|span| span.1 > bottom) {
            Some(next) => next.1 - client + arrow,
            None => max,
        }
    };
    frame
        .offsets
        .insert(viewport, target.clamp(0., max.max(0.)));
    scrolled(tree, trigger, frame);
}

impl ListHost {
    /// A primary button or finger went down on `hit`.
    pub fn press(
        &mut self,
        tree: &mut AppTree,
        hit: Option<NodeId>,
        point: Point,
        frame: &ListFrame<'_>,
        now_ms: f64,
        touch: bool,
    ) -> Press {
        self.held = None;
        self.at = Some(point);
        if let Some((trigger, _)) = open_list(tree, frame.layouts) {
            if arrow_at(tree, trigger, frame, point).is_some() {
                return Press::Consumed;
            }
        }
        // Its padding and labels may have no hit of their own.
        let inert = over_list(tree, frame.layouts, point)
            .then(|| open_list(tree, frame.layouts))
            .flatten()
            .filter(|&(trigger, _)| {
                hit.and_then(|hit| select::list_trigger(tree, hit)) != Some(trigger)
            });
        if let Some((trigger, _)) = inert {
            self.held = Some(Held {
                trigger,
                from_trigger: false,
                item: None,
                opening: false,
                at_ms: now_ms,
                travel: 0.,
                y: point.y,
            });
            return Press::Consumed;
        }
        let Some(hit) = hit else { return Press::Pass };
        let Some(trigger) = select::list_trigger(tree, hit) else {
            return Press::Pass;
        };
        let from_trigger = hit == trigger;
        let opening = from_trigger && !is_open(tree, trigger);
        if opening {
            select::set_list_touch(tree, trigger, touch);
        }
        self.held = Some(Held {
            trigger,
            from_trigger,
            item: item_at(tree, trigger, hit).and_then(|at| select::list_item(tree, trigger, at)),
            opening,
            at_ms: now_ms,
            travel: 0.,
            y: point.y,
        });
        if from_trigger {
            Press::Activate(trigger)
        } else {
            // The list's clicks are its own: no other press rule moves the
            // focus out of it.
            Press::Consumed
        }
    }

    /// The button or finger went up. `Some` when the release is the list's,
    /// with what to tell the application.
    pub fn release(
        &mut self,
        tree: &mut AppTree,
        hit: Option<NodeId>,
        point: Point,
        frame: &ListFrame<'_>,
        now_ms: f64,
    ) -> Option<Option<ActionId>> {
        let held = self.held.take()?;
        let trigger = held.trigger;
        if !held.from_trigger {
            // A view that ran again may have put another option there.
            let over = hit
                .and_then(|hit| item_at(tree, trigger, hit))
                .filter(|&at| select::list_item(tree, trigger, at) == held.item);
            return Some(over.and_then(|index| select::select(tree, trigger, index)));
        }
        if !held.opening || !is_open(tree, trigger) {
            return Some(None);
        }
        if let Some(index) = hit.and_then(|hit| item_at(tree, trigger, hit)) {
            let action =
                select::release_on_item(tree, trigger, index, now_ms - held.at_ms, held.travel);
            return Some(action);
        }
        let inside = select::list_panel(tree, trigger)
            .and_then(|panel| frame.rect(panel))
            .is_some_and(|rect| {
                point.x >= rect.origin.x
                    && point.x < rect.width_end()
                    && point.y >= rect.origin.y
                    && point.y < rect.height_end()
            });
        if !inside && hit != Some(trigger) {
            if let Some(rect) = frame.rect(trigger) {
                let bounds = overlay::Bounds {
                    x: rect.origin.x,
                    y: rect.origin.y,
                    width: rect.size.width,
                    height: rect.size.height,
                };
                select::release_outside(tree, trigger, (point.x, point.y), bounds);
            }
        }
        Some(None)
    }

    /// The pointer moved to `point`, over `hit`. Returns the list itself when
    /// the focus goes back to it from an item the pointer no longer marks.
    pub fn moved(
        &mut self,
        tree: &mut AppTree,
        hit: Option<NodeId>,
        point: Point,
        frame: &ListFrame<'_>,
        now_ms: f64,
    ) -> Option<NodeId> {
        let open = open_list(tree, frame.layouts);
        let over = open.and_then(|(trigger, _)| hit.and_then(|hit| item_at(tree, trigger, hit)));
        if let Some(held) = &mut self.held {
            if over.is_some() {
                held.travel += point.y - held.y;
            }
            held.y = point.y;
        }
        let Some((trigger, _)) = open else {
            self.arrow = None;
            self.over_item = None;
            return None;
        };
        let arrow = arrow_at(tree, trigger, frame, point);
        match arrow {
            Some(up) => {
                if self.arrow.as_ref().is_none_or(|armed| armed.up != up) {
                    self.arrow = Some(Arrow {
                        trigger,
                        up,
                        next_ms: now_ms + ARROW_STEP_MS,
                    });
                }
            }
            None => self.arrow = None,
        }
        // A list may open with an item already under the pointer.
        let was_over = self.at.replace(point).is_some_and(|at| {
            select::list_items(tree, trigger)
                .iter()
                .filter_map(|&(control, _)| frame.rect(control))
                .any(|rect| {
                    at.x >= rect.origin.x
                        && at.x < rect.width_end()
                        && at.y >= rect.origin.y
                        && at.y < rect.height_end()
                })
        });
        let left = (self.over_item.take().is_some() || was_over) && over.is_none();
        self.over_item = over.map(|_| trigger);
        if left || arrow.is_some() {
            select::hover(tree, trigger, None);
            return select::list_panel(tree, trigger);
        }
        None
    }

    /// A list that scrolls under a resting pointer drops the highlight the
    /// pointer gave. Returns the list, which then takes the focus.
    pub fn wheeled(&mut self, tree: &mut AppTree) -> Option<NodeId> {
        let trigger = self.over_item.take()?;
        select::hover(tree, trigger, None);
        select::list_panel(tree, trigger)
    }

    /// The list a press opened is on screen: the hold counts from here, so
    /// that a slow first layout does not turn a click into a long press.
    pub fn shown(&mut self, now_ms: f64) {
        if let Some(held) = self.held.as_mut().filter(|held| held.opening) {
            held.at_ms = now_ms;
        }
    }

    /// Whether a press is being held on a list.
    pub fn holding(&self) -> bool {
        self.held.is_some()
    }

    /// Forget a gesture that will not end.
    pub fn cancel(&mut self) {
        self.held = None;
        self.arrow = None;
        self.over_item = None;
    }

    /// When the arrow under a resting pointer steps next.
    pub fn deadline(&self) -> Option<f64> {
        self.arrow.as_ref().map(|arrow| arrow.next_ms)
    }

    /// Step the list if its arrow is due. Returns whether it moved.
    pub fn tick(&mut self, tree: &mut AppTree, frame: &mut ListFrame<'_>, now_ms: f64) -> bool {
        let Some(arrow) = &mut self.arrow else {
            return false;
        };
        if now_ms < arrow.next_ms {
            return false;
        }
        let (trigger, up) = (arrow.trigger, arrow.up);
        arrow.next_ms = now_ms + ARROW_STEP_MS;
        let shown = select::list_state(tree, trigger)
            .and_then(|state| shown_arrows(tree, trigger, frame, &state))
            .is_some_and(|shown| shown[usize::from(!up)]);
        if !shown || !is_open(tree, trigger) {
            self.arrow = None;
            return false;
        }
        step(tree, trigger, up, frame);
        true
    }
}
