//! Where a wheel, a press, a drag, a finger and a key go among scroll areas, and how
//! focus moves them sideways. Both canvas hosts ask here; bar geometry comes from `AreaBar`.
//!
//! "Frameless" is a built-in panel's area: it keeps its vertical wheel and
//! its own thumb drag, which stay in the host.

use std::collections::HashMap;

use mikui_runtime::view_geometry::{Frameless, HorizontalScrollbar, OutOfFlow};
use mikui_runtime::{AppTree, NodeId, NodeKind};

pub use crate::components::BarAxis;
use crate::components::{AreaBar, LaidBar, ScrollAreaViewport};
use crate::scroll::ScrollState;
use crate::types::{rect_contains, rect_contains_rounded, CornerRadii, Point, Rect};

/// Less than this left to scroll is the edge.
const EDGE_PX: f32 = 0.5;

/// A finger that moves no further than this is still a tap.
pub(crate) const PAN_SLOP_PX: f32 = 8.0;

/// A finger that went down on an area's content. It pans the content once it
/// is further than a tap.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pan {
    start: Point,
    state: PanState,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum PanState {
    Pressed,
    /// Taken from the browser, which would pan the page.
    Claimed,
    /// Who takes each axis, and its offset when the pan began.
    Panning {
        x: Option<(NodeId, f32)>,
        y: Option<(NodeId, f32)>,
    },
    /// The finger stays what it was.
    Refused,
}

impl Pan {
    /// Where the finger went down.
    pub fn start(&self) -> Point {
        self.start
    }

    pub fn panning(&self) -> bool {
        matches!(self.state, PanState::Panning { .. })
    }

    /// The finger will not pan, as with a second one before it does.
    pub fn refuse(&mut self) {
        self.state = PanState::Refused;
    }
}

/// What a move of a panning finger asks for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Panned {
    /// This move began the pan: the press it came from counts no more.
    pub began: bool,
    /// An area and its new offset.
    pub x: Option<(NodeId, f32)>,
    pub y: Option<(NodeId, f32)>,
}

/// The smaller axis of a diagonal is dropped when nobody can take the larger
/// one: whether that is so.
fn larger_is_left((x, y): (f32, f32), x_taken: bool, y_taken: bool) -> bool {
    if x.abs() > y.abs() {
        !x_taken
    } else {
        y != 0.0 && !y_taken
    }
}

/// The last walk's scroll areas.
#[derive(Clone, Copy)]
pub struct ScrollAreas<'a> {
    pub tree: &'a AppTree,
    /// In walk order: an area comes after those inside it.
    pub areas: &'a [(NodeId, Rect)],
    pub viewports: &'a HashMap<NodeId, ScrollAreaViewport>,
    pub heights: &'a HashMap<NodeId, f32>,
    pub widths: &'a HashMap<NodeId, f32>,
    pub offsets_y: &'a HashMap<NodeId, f32>,
    pub offsets_x: &'a HashMap<NodeId, f32>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BarHit {
    pub area: NodeId,
    pub axis: BarAxis,
    pub on_thumb: bool,
}

/// A held bar. `offset` counts, as all horizontal ones, from the inline start.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BarDrag {
    pub area: NodeId,
    pub axis: BarAxis,
    offset: f32,
    pointer: f32,
}

/// Who takes the vertical part of a wheel.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum WheelY {
    #[default]
    Nobody,
    /// An area and its new offset.
    Area(NodeId, f32),
    /// The host scrolls it as it always did.
    Frameless(NodeId),
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Wheel {
    /// An area and its new offset.
    pub x: Option<(NodeId, f32)>,
    pub y: WheelY,
}

/// One axis of one area, as the last walk saw it.
struct Extent {
    state: ScrollState,
    viewport: ScrollAreaViewport,
}

/// The smallest move of the screen that brings `target` into `view`, as CSS
/// `nearest`. Each is a start and a length on one axis. Nothing moves for a
/// target that is inside the view or covers all of it.
fn nearest((start, len): (f32, f32), (view_start, view_len): (f32, f32)) -> Option<f32> {
    let before = start < view_start;
    let after = start + len > view_start + view_len;
    if before == after {
        return None;
    }
    Some(if before != (len > view_len) {
        start - view_start
    } else {
        start + len - (view_start + view_len)
    })
}

impl ScrollAreas<'_> {
    /// Right to left, the offset grows towards the left of the screen.
    fn towards(&self, id: NodeId) -> f32 {
        if AreaBar::of(self.tree, id) == (AreaBar::Reference { rtl: true }) {
            -1.0
        } else {
            1.0
        }
    }

    fn frameless(&self, id: NodeId) -> bool {
        self.tree.presentation::<Frameless>(id).is_some()
    }

    fn is_area(&self, id: NodeId) -> bool {
        self.areas.iter().any(|&(area, _)| area == id)
    }

    /// `id` and the areas around it, innermost first. A floating panel ends
    /// the way up.
    fn chain(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        let mut next = Some(id);
        std::iter::from_fn(move || {
            let id = next?;
            let node = self.tree.get(id)?;
            let floats = self.tree.presentation::<OutOfFlow>(id).is_some()
                || matches!(&node.kind, NodeKind::Custom { type_name, .. }
                    if type_name == mikui_core::components::popover::TYPE_NAME);
            next = node.parent.filter(|_| !floats);
            Some(id)
        })
        .filter(|&id| self.is_area(id))
    }

    /// Whether `point` is inside the clip of every area around `id`.
    fn unclipped(&self, id: NodeId, point: Point) -> bool {
        self.chain(id).filter(|&area| area != id).all(|area| {
            match self.viewports.get(&area) {
                Some(viewport) => {
                    let radii = CornerRadii::all(viewport.corner_radius);
                    rect_contains_rounded(viewport.rect, radii, point)
                }
                // Laid out while painting: its box is all that is known.
                None => self
                    .areas
                    .iter()
                    .any(|&(id, rect)| id == area && rect_contains(rect, point)),
            }
        })
    }

    fn extent(&self, id: NodeId, axis: BarAxis) -> Option<Extent> {
        let viewport = *self.viewports.get(&id)?;
        let size = viewport.rect.size;
        let (len, contents, offsets) = match axis {
            BarAxis::Vertical => (size.height, self.heights, self.offsets_y),
            BarAxis::Horizontal => (size.width, self.widths, self.offsets_x),
        };
        let mut state = ScrollState::new(contents.get(&id).copied().unwrap_or(len), len);
        state.scroll_to(offsets.get(&id).copied().unwrap_or(0.0));
        Some(Extent { state, viewport })
    }

    /// The bar of one axis, if paint draws it. A Frameless area has none here.
    fn bar(&self, id: NodeId, axis: BarAxis) -> Option<(LaidBar, Extent)> {
        let bar = AreaBar::of(self.tree, id);
        if bar == AreaBar::Frameless {
            return None;
        }
        let extent = self.extent(id, axis)?;
        if !extent.state.is_scrollable() {
            return None;
        }
        let laid = match axis {
            BarAxis::Vertical => bar.lay(extent.viewport, &extent.state, 0.0),
            BarAxis::Horizontal => {
                self.tree.presentation::<HorizontalScrollbar>(id)?;
                let both = self.extent(id, BarAxis::Vertical)?.state.is_scrollable();
                bar.lay_across(extent.viewport, &extent.state, both)?
            }
        };
        Some((laid, extent))
    }

    /// Whether the bar is still there.
    pub fn has_bar(&self, id: NodeId, axis: BarAxis) -> bool {
        self.is_area(id) && self.bar(id, axis).is_some()
    }

    /// The bar of `id` under `point`, where it can be seen.
    pub fn bar_of(&self, id: NodeId, point: Point) -> Option<BarHit> {
        // The horizontal bar is painted last.
        [BarAxis::Horizontal, BarAxis::Vertical]
            .into_iter()
            .find_map(|axis| {
                let (laid, _) = self.bar(id, axis)?;
                (rect_contains(laid.regions.track_rect, point) && self.unclipped(id, point)).then(
                    || BarHit {
                        area: id,
                        axis,
                        on_thumb: rect_contains(laid.regions.thumb_rect, point),
                    },
                )
            })
    }

    /// The bar painted last under `point`, of the areas `allowed` to take it.
    pub fn bar_at(&self, point: Point, allowed: impl Fn(NodeId) -> bool) -> Option<BarHit> {
        self.areas
            .iter()
            .rev()
            .filter(|&&(id, _)| allowed(id))
            .find_map(|&(id, _)| self.bar_of(id, point))
    }

    /// The offset that puts the pointer's movement `moved` along the rail on
    /// top of `offset`.
    fn dragged(laid: &LaidBar, extent: &Extent, axis: BarAxis, offset: f32, moved: f32) -> f32 {
        let thumb = match axis {
            BarAxis::Vertical => laid.regions.thumb_rect.size.height,
            BarAxis::Horizontal => laid.regions.thumb_rect.size.width,
        };
        let travel = laid.rail_len - thumb;
        let max = extent.state.max_offset();
        if travel <= f32::EPSILON {
            return offset.clamp(0.0, max);
        }
        (offset + moved / travel * max).clamp(0.0, max)
    }

    /// The movement of the pointer that grows the offset.
    fn along(&self, id: NodeId, axis: BarAxis, point: Point) -> f32 {
        match axis {
            BarAxis::Vertical => point.y,
            BarAxis::Horizontal => self.towards(id) * point.x,
        }
    }

    /// A press on a bar: the drag it starts, and the area's offset after it.
    /// On the track, the thumb's centre goes to the pointer.
    pub fn press(&self, hit: BarHit, point: Point) -> Option<(BarDrag, f32)> {
        let (laid, extent) = self.bar(hit.area, hit.axis)?;
        let mut offset = extent.state.offset();
        if !hit.on_thumb {
            let thumb = laid.regions.thumb_rect;
            let center = self.along(hit.area, hit.axis, thumb.center());
            let pointer = self.along(hit.area, hit.axis, point);
            offset = Self::dragged(&laid, &extent, hit.axis, offset, pointer - center);
        }
        let drag = BarDrag {
            area: hit.area,
            axis: hit.axis,
            offset,
            pointer: self.along(hit.area, hit.axis, point),
        };
        Some((drag, offset))
    }

    /// The area's offset with the pointer at `point`; `None` once the bar is
    /// gone.
    pub fn drag(&self, drag: BarDrag, point: Point) -> Option<f32> {
        if !self.is_area(drag.area) {
            return None;
        }
        let (laid, extent) = self.bar(drag.area, drag.axis)?;
        let moved = self.along(drag.area, drag.axis, point) - drag.pointer;
        Some(Self::dragged(&laid, &extent, drag.axis, drag.offset, moved))
    }

    /// The tracks of the bars that are painted over what `node` shows.
    pub fn tracks_over(&self, node: NodeId) -> impl Iterator<Item = Rect> + '_ {
        self.chain(node)
            .flat_map(|id| [(id, BarAxis::Vertical), (id, BarAxis::Horizontal)])
            .filter_map(|(id, axis)| Some(self.bar(id, axis)?.0.regions.track_rect))
    }

    /// Whether a drawn area, or its bar, is under `point`.
    pub fn over_drawn_area(&self, point: Point, allowed: impl Fn(NodeId) -> bool) -> bool {
        self.area_at(point, &allowed)
            .is_some_and(|id| !self.frameless(id))
    }

    /// The innermost area that can be seen under `point`.
    fn area_at(&self, point: Point, allowed: &impl Fn(NodeId) -> bool) -> Option<NodeId> {
        let under: Vec<(NodeId, Rect)> = self
            .areas
            .iter()
            .copied()
            .filter(|&(id, rect)| {
                rect_contains(rect, point) && self.unclipped(id, point) && allowed(id)
            })
            .collect();
        under
            .iter()
            .filter(|&&(id, _)| {
                !under
                    .iter()
                    .any(|&(other, _)| other != id && self.chain(other).any(|up| up == id))
            })
            .min_by(|(_, a), (_, b)| {
                (a.size.width * a.size.height).total_cmp(&(b.size.width * b.size.height))
            })
            .map(|&(id, _)| id)
    }

    /// Where `id` moves to by `delta`, unless it is at that edge.
    fn moved(&self, id: NodeId, axis: BarAxis, delta: f32, pages: bool) -> Option<f32> {
        let mut state = self.extent(id, axis)?.state;
        // A page is the size of the area that takes it.
        let delta = if pages {
            delta * state.viewport_len()
        } else {
            delta
        };
        let left = if delta > 0.0 {
            state.max_offset() - state.offset()
        } else {
            state.offset()
        };
        (delta != 0.0 && left >= EDGE_PX).then(|| {
            state.scroll_by(delta);
            state.offset()
        })
    }

    /// `first` and the areas around it that the overlay rules leave open.
    fn way_up<'b>(
        &'b self,
        first: NodeId,
        allowed: &'b impl Fn(NodeId) -> bool,
    ) -> impl Iterator<Item = NodeId> + 'b {
        self.chain(first).take_while(move |&id| allowed(id))
    }

    fn sideways(
        &self,
        first: NodeId,
        x: f32,
        pages: bool,
        allowed: &impl Fn(NodeId) -> bool,
    ) -> Option<(NodeId, f32)> {
        // A built-in panel takes no `x`, and nothing chains out of it.
        self.way_up(first, allowed)
            .take_while(|&id| !self.frameless(id))
            .find_map(|id| {
                // The offset counts from the inline start.
                let delta = self.towards(id) * x;
                Some((id, self.moved(id, BarAxis::Horizontal, delta, pages)?))
            })
    }

    fn down(
        &self,
        first: NodeId,
        y: f32,
        pages: bool,
        allowed: &impl Fn(NodeId) -> bool,
    ) -> WheelY {
        if y == 0.0 {
            return WheelY::Nobody;
        }
        self.way_up(first, allowed)
            .find_map(|id| {
                if self.frameless(id) {
                    return Some(WheelY::Frameless(id));
                }
                let offset = self.moved(id, BarAxis::Vertical, y, pages)?;
                Some(WheelY::Area(id, offset))
            })
            .unwrap_or_default()
    }

    /// The offset of `id` after an arrow key towards the `right` of the
    /// screen or away from it, `line` pixels far. `None` at the edge and for
    /// a built-in panel.
    pub fn arrow_x(&self, id: NodeId, right: bool, line: f32) -> Option<f32> {
        if self.frameless(id) {
            return None;
        }
        let step = if right { line } else { -line };
        self.moved(id, BarAxis::Horizontal, self.towards(id) * step, false)
    }

    /// The new offsets along `x` that bring `rect`, what `target` shows, into
    /// view: innermost area first, `rect` moving with each. `allowed` says
    /// which areas may scroll.
    pub fn reveal_x(
        &self,
        target: NodeId,
        mut rect: Rect,
        allowed: impl Fn(NodeId) -> bool,
    ) -> Vec<(NodeId, f32)> {
        self.chain(target)
            .filter(|&id| id != target && !self.frameless(id) && allowed(id))
            .filter_map(|id| {
                let Extent {
                    mut state,
                    viewport,
                } = self.extent(id, BarAxis::Horizontal)?;
                let view = viewport.rect;
                let by = nearest(
                    (rect.origin.x, rect.size.width),
                    (view.origin.x, view.size.width),
                )?;
                let before = state.offset();
                state.scroll_by(self.towards(id) * by);
                let applied = state.offset() - before;
                rect.origin.x -= self.towards(id) * applied;
                (applied != 0.0).then(|| (id, state.offset()))
            })
            .collect()
    }

    /// Who takes a wheel at `point`. `x` and `y` are logical pixels, positive
    /// towards the right and the bottom of the screen. With `shift`, a wheel
    /// that only has `y` scrolls sideways. `bars` says which bars take the
    /// pointer, `allowed` which areas may scroll.
    pub fn wheel(
        &self,
        point: Point,
        delta: (f32, f32),
        shift: bool,
        allowed: impl Fn(NodeId) -> bool,
        bars: impl Fn(NodeId) -> bool,
    ) -> Wheel {
        self.wheel_in(point, delta, false, shift, allowed, bars)
    }

    /// [`Self::wheel`] with `x` and `y` in pages.
    pub fn wheel_pages(
        &self,
        point: Point,
        delta: (f32, f32),
        shift: bool,
        allowed: impl Fn(NodeId) -> bool,
        bars: impl Fn(NodeId) -> bool,
    ) -> Wheel {
        self.wheel_in(point, delta, true, shift, allowed, bars)
    }

    fn wheel_in(
        &self,
        point: Point,
        (mut x, mut y): (f32, f32),
        pages: bool,
        shift: bool,
        allowed: impl Fn(NodeId) -> bool,
        bars: impl Fn(NodeId) -> bool,
    ) -> Wheel {
        let bar = self.bar_at(point, bars);
        let start = match bar {
            Some(hit) => Some(hit.area),
            None => self.area_at(point, &allowed),
        };
        let Some(start) = start else {
            return Wheel::default();
        };
        if shift && x == 0.0 && !self.frameless(start) {
            (x, y) = (y, 0.0);
        }
        // Over a bar, the other axis starts at the parent area.
        let above = |axis| match bar {
            Some(hit) if hit.axis != axis => self.chain(start).nth(1),
            _ => Some(start),
        };
        let taken_x =
            above(BarAxis::Horizontal).and_then(|first| self.sideways(first, x, pages, &allowed));
        let taken_y = above(BarAxis::Vertical)
            .map(|first| self.down(first, y, pages, &allowed))
            .unwrap_or_default();
        let mut wheel = Wheel {
            x: taken_x,
            y: taken_y,
        };
        // A built-in panel reads its `y` whatever `x` is.
        let taken_y = wheel.y != WheelY::Nobody;
        if larger_is_left((x, y), wheel.x.is_some(), taken_y) {
            if x.abs() <= y.abs() {
                wheel.x = None;
            } else if !matches!(wheel.y, WheelY::Frameless(_)) {
                wheel.y = WheelY::Nobody;
            }
        }
        wheel
    }

    /// A finger down at `point`. `None` on a bar, which takes its own press,
    /// and where the innermost area is a built-in panel's.
    pub fn pan_at(
        &self,
        point: Point,
        allowed: impl Fn(NodeId) -> bool,
        bars: impl Fn(NodeId) -> bool,
    ) -> Option<Pan> {
        if self.bar_at(point, bars).is_some() {
            return None;
        }
        let area = self.area_at(point, &allowed)?;
        (!self.frameless(area)).then_some(Pan {
            start: point,
            state: PanState::Pressed,
        })
    }

    /// Whether an area that a finger at `point` could pan has more to scroll
    /// to, on either axis and in either direction.
    pub fn can_pan(&self, point: Point, allowed: impl Fn(NodeId) -> bool) -> bool {
        // An area at one edge still takes the move the other way.
        [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)]
            .into_iter()
            .any(|(x, y)| {
                let to = Point::new(point.x + x, point.y + y);
                self.takers(point, to, &allowed) != (None, None)
            })
    }

    /// Whether the browser must leave this move of the finger to the areas.
    /// Asked before the browser starts its own pan, which it never gives back,
    /// so the first move answers for the whole gesture.
    pub fn claim_pan(&self, pan: &mut Pan, point: Point, allowed: impl Fn(NodeId) -> bool) -> bool {
        if pan.state == PanState::Pressed && point != pan.start {
            pan.state = match self.takers(pan.start, point, &allowed) {
                (None, None) => PanState::Refused,
                _ => PanState::Claimed,
            };
        }
        matches!(pan.state, PanState::Claimed | PanState::Panning { .. })
    }

    /// The finger is at `point`. The content stays under it.
    pub fn pan(
        &self,
        pan: &mut Pan,
        point: Point,
        allowed: impl Fn(NodeId) -> bool,
    ) -> Option<Panned> {
        let (dx, dy) = (point.x - pan.start.x, point.y - pan.start.y);
        let began = matches!(pan.state, PanState::Pressed | PanState::Claimed);
        if began {
            if dx.hypot(dy) <= PAN_SLOP_PX {
                return None;
            }
            let (x, y) = self.takers(pan.start, point, &allowed);
            pan.state = match (x, y) {
                (None, None) => PanState::Refused,
                _ => PanState::Panning { x, y },
            };
        }
        let PanState::Panning { x, y } = pan.state else {
            return None;
        };
        // Sizes are read again at each move. An area that is gone stays still.
        let to = |taker: Option<(NodeId, f32)>, axis, by: f32| {
            let (id, from) = taker?;
            let mut state = self.extent(id, axis).filter(|_| self.is_area(id))?.state;
            state.scroll_to(from + by);
            Some((id, state.offset()))
        };
        let towards = x.map_or(1.0, |(id, _)| self.towards(id));
        Some(Panned {
            began,
            x: to(x, BarAxis::Horizontal, -towards * dx),
            y: to(y, BarAxis::Vertical, -dy),
        })
    }

    /// Who would take each axis of a finger going from `start` to `point`, with
    /// its offset now.
    #[allow(clippy::type_complexity)]
    fn takers(
        &self,
        start: Point,
        point: Point,
        allowed: &impl Fn(NodeId) -> bool,
    ) -> (Option<(NodeId, f32)>, Option<(NodeId, f32)>) {
        let Some(first) = self.area_at(start, allowed) else {
            return (None, None);
        };
        // The content goes with the finger, so the offsets go against it.
        let (x, y) = (start.x - point.x, start.y - point.y);
        let offset =
            |offsets: &HashMap<NodeId, f32>, id| (id, offsets.get(&id).copied().unwrap_or(0.0));
        let taken_x = self
            .sideways(first, x, false, allowed)
            .map(|(id, _)| offset(self.offsets_x, id));
        // A built-in panel ends the way up, whether it can move or not.
        let mut ended = false;
        let taken_y = self
            .way_up(first, allowed)
            .take_while(|&id| !std::mem::replace(&mut ended, self.frameless(id)))
            .find(|&id| self.moved(id, BarAxis::Vertical, y, false).is_some())
            .map(|id| offset(self.offsets_y, id));
        if larger_is_left((x, y), taken_x.is_some(), taken_y.is_some()) {
            (None, None)
        } else {
            (taken_x, taken_y)
        }
    }
}

#[cfg(test)]
mod tests {
    use mikui_core::components::{Mikui, ScrollArea, View};
    use mikui_runtime::Direction;

    use super::*;
    use crate::types::Size;

    /// One area with a border of 1, and the maps of a walk over it.
    struct Walked {
        core: Mikui,
        areas: [(NodeId, Rect); 1],
        viewports: HashMap<NodeId, ScrollAreaViewport>,
        heights: HashMap<NodeId, f32>,
        widths: HashMap<NodeId, f32>,
        offsets_y: HashMap<NodeId, f32>,
        offsets_x: HashMap<NodeId, f32>,
    }

    impl Walked {
        fn new(direction: Direction, size: (f32, f32), content: (f32, f32)) -> Self {
            let core = Mikui::new().child(
                View::new()
                    .direction(direction)
                    .child(ScrollArea::new().horizontal_scrollbar()),
            );
            Self::of(core, size, content)
        }

        fn of(core: Mikui, size: (f32, f32), content: (f32, f32)) -> Self {
            let id = core
                .tree()
                .nodes()
                .find(|node| matches!(node.kind, NodeKind::ScrollArea(_)))
                .expect("an area")
                .id;
            let rect = Rect::new(Point::new(0.0, 0.0), Size::new(size.0, size.1));
            Self {
                areas: [(id, rect)],
                viewports: [(id, ScrollAreaViewport::new(rect, 8.0, 1.0))].into(),
                heights: [(id, content.1)].into(),
                widths: [(id, content.0)].into(),
                offsets_y: HashMap::new(),
                offsets_x: HashMap::new(),
                core,
            }
        }

        fn model(&self) -> ScrollAreas<'_> {
            ScrollAreas {
                tree: self.core.tree(),
                areas: &self.areas,
                viewports: &self.viewports,
                heights: &self.heights,
                widths: &self.widths,
                offsets_y: &self.offsets_y,
                offsets_x: &self.offsets_x,
            }
        }

        fn press(&self, x: f32, y: f32) -> (BarHit, BarDrag, f32) {
            let point = Point::new(x, y);
            let hit = self.model().bar_at(point, |_| true).expect("a bar");
            let (drag, offset) = self.model().press(hit, point).expect("a press");
            (hit, drag, offset)
        }
    }

    #[track_caller]
    fn near(actual: f32, expected: f32) {
        assert!((actual - expected).abs() < 0.6, "{actual} != {expected}");
    }

    #[test]
    fn the_vertical_bar_presses_and_drags_as_the_reference() {
        for (direction, x) in [(Direction::Ltr, 186.0), (Direction::Rtl, 6.0)] {
            // 1626 px to scroll.
            let walked = Walked::new(direction, (192.0, 288.0), (190.0, 1912.0));
            let (hit, _, offset) = walked.press(x, 144.0);
            assert_eq!((hit.axis, hit.on_thumb), (BarAxis::Vertical, false));
            near(offset, 813.0);
            // The thumb, 42.5 long at y 2, travels to y 243.5.
            let (hit, drag, offset) = walked.press(x, 20.0);
            assert!(hit.on_thumb);
            assert_eq!(offset, 0.0);
            let moved = |by: f32| walked.model().drag(drag, Point::new(x, 20.0 + by)).unwrap();
            near(moved(120.75), 813.0);
            near(moved(241.5), 1626.0);
            assert_eq!(moved(1000.0), 1626.0);
            assert_eq!(moved(-1000.0), 0.0);
        }
    }

    #[test]
    fn the_horizontal_bar_presses_and_drags_from_the_inline_start() {
        // 582 px to scroll; the thumb, 150.6 long, travels 229.4.
        for (direction, thumb_x, sign) in
            [(Direction::Ltr, 40.0, 1.0), (Direction::Rtl, 344.0, -1.0)]
        {
            let walked = Walked::new(direction, (384.0, 458.0), (964.0, 456.0));
            let (hit, _, offset) = walked.press(192.0, 452.0);
            assert_eq!((hit.axis, hit.on_thumb), (BarAxis::Horizontal, false));
            near(offset, 291.0);
            let (hit, drag, offset) = walked.press(thumb_x, 452.0);
            assert!(hit.on_thumb);
            assert_eq!(offset, 0.0);
            let moved = |by: f32| {
                walked
                    .model()
                    .drag(drag, Point::new(thumb_x + sign * by, 452.0))
                    .unwrap()
            };
            near(moved(114.7), 291.0);
            near(moved(229.4), 582.0);
            assert_eq!(moved(-50.0), 0.0);
        }
    }

    #[test]
    fn with_both_bars_each_takes_its_own_track() {
        // 310 and 314 px to scroll; the horizontal track is 10 short.
        for (direction, down_x, across_x, sign) in [
            (Direction::Ltr, 186.0, 91.0, 1.0),
            (Direction::Rtl, 6.0, 101.0, -1.0),
        ] {
            let walked = Walked::new(direction, (192.0, 288.0), (500.0, 600.0));
            let (hit, _, offset) = walked.press(down_x, 144.0);
            assert_eq!(hit.axis, BarAxis::Vertical);
            near(offset, 157.0);
            let (hit, drag, offset) = walked.press(across_x, 282.0);
            assert_eq!(hit.axis, BarAxis::Horizontal);
            near(offset, 155.0);
            // The thumb, 68.4 long, travels 109.6.
            let to = Point::new(across_x + sign * 54.8, 282.0);
            near(walked.model().drag(drag, to).unwrap(), 310.0);
            // The corner is the vertical bar's.
            let corner = Point::new(down_x, 282.0);
            assert_eq!(
                walked.model().bar_at(corner, |_| true).map(|hit| hit.axis),
                Some(BarAxis::Vertical)
            );
        }
    }

    #[test]
    fn a_wheel_takes_each_axis_by_the_direction_of_the_screen() {
        for (direction, sign) in [(Direction::Ltr, 1.0), (Direction::Rtl, -1.0)] {
            let mut walked = Walked::new(direction, (192.0, 288.0), (500.0, 600.0));
            let id = walked.areas[0].0;
            walked.offsets_x.insert(id, 100.0);
            let point = Point::new(90.0, 90.0);
            let wheel = walked
                .model()
                .wheel(point, (20.0, 10.0), false, |_| true, |_| true);
            assert_eq!(wheel.x, Some((id, 100.0 + sign * 20.0)));
            assert_eq!(wheel.y, WheelY::Area(id, 10.0));
            let shifted = walked
                .model()
                .wheel(point, (0.0, -10.0), true, |_| true, |_| true);
            assert_eq!(shifted.x, Some((id, 100.0 - sign * 10.0)));
            assert_eq!(shifted.y, WheelY::Nobody);
            let refused = walked
                .model()
                .wheel(point, (20.0, 10.0), false, |_| false, |_| false);
            assert_eq!(refused, Wheel::default());
        }
    }

    fn pan(walked: &Walked, from: (f32, f32), to: (f32, f32)) -> Option<Panned> {
        let model = walked.model();
        let point = |(x, y)| Point::new(x, y);
        let mut pan = model.pan_at(point(from), |_| true, |_| true)?;
        model.pan(&mut pan, point(to), |_| true)
    }

    #[test]
    fn a_finger_pans_after_eight_pixels_by_the_direction_of_the_screen() {
        for (direction, sign) in [(Direction::Ltr, 1.0), (Direction::Rtl, -1.0)] {
            let mut walked = Walked::new(direction, (192.0, 288.0), (500.0, 600.0));
            let id = walked.areas[0].0;
            walked.offsets_x.insert(id, 100.0);
            walked.offsets_y.insert(id, 100.0);
            assert_eq!(pan(&walked, (90.0, 90.0), (90.0, 82.0)), None, "a tap");
            let moved = pan(&walked, (90.0, 90.0), (70.0, 60.0)).expect("a pan");
            assert!(moved.began);
            assert_eq!(moved.x, Some((id, 100.0 + sign * 20.0)));
            assert_eq!(moved.y, Some((id, 130.0)));
            // A bar takes its own press.
            let bar_x = if sign > 0.0 { 186.0 } else { 6.0 };
            assert_eq!(pan(&walked, (bar_x, 90.0), (bar_x, 60.0)), None);
        }
    }

    #[test]
    fn who_pans_is_decided_once_and_an_edge_takes_nothing() {
        // Nothing to scroll sideways, 314 down.
        let mut walked = Walked::new(Direction::Ltr, (192.0, 288.0), (190.0, 600.0));
        let id = walked.areas[0].0;
        let at = |x, y| Point::new(x, y);
        let model = walked.model();
        let new_pan = || model.pan_at(at(90.0, 90.0), |_| true, |_| true).unwrap();
        // Down at the top: the page's, also if the finger then turns.
        let mut finger = new_pan();
        assert!(!model.claim_pan(&mut finger, at(90.0, 91.0), |_| true));
        assert_eq!(model.pan(&mut finger, at(90.0, 40.0), |_| true), None);
        // Mostly sideways: the smaller axis does not scroll either.
        assert!(!model.claim_pan(&mut new_pan(), at(60.0, 80.0), |_| true));
        let mut finger = new_pan();
        assert!(model.claim_pan(&mut finger, at(90.0, 89.0), |_| true));
        assert!(!finger.panning());
        let moved = model.pan(&mut finger, at(90.0, 70.0), |_| true).unwrap();
        assert_eq!((moved.x, moved.y), (None, Some((id, 20.0))));
        // Back past the start, and past the other edge: clamped, not refused.
        for (y, offset) in [(150.0, 0.0), (-900.0, 314.0)] {
            let moved = model.pan(&mut finger, at(90.0, y), |_| true).unwrap();
            assert_eq!((moved.began, moved.y), (false, Some((id, offset))));
        }
        assert_eq!(model.pan_at(at(90.0, 90.0), |_| false, |_| false), None);
        walked.core.tree_mut().set_presentation(id, Frameless);
        assert_eq!(
            walked.model().pan_at(at(90.0, 90.0), |_| true, |_| true),
            None
        );
    }

    #[test]
    fn a_finger_can_pan_only_where_an_area_has_more_to_scroll_to() {
        let point = Point::new(90.0, 90.0);
        let can = |walked: &Walked| walked.model().can_pan(point, |_| true);
        let fits = Walked::new(Direction::Ltr, (192.0, 288.0), (190.0, 286.0));
        assert!(!can(&fits));
        for direction in [Direction::Ltr, Direction::Rtl] {
            // Only down, then only sideways; at the start and at the end.
            for (content, offset) in [((190.0, 600.0), 314.0), ((500.0, 286.0), 310.0)] {
                let mut walked = Walked::new(direction, (192.0, 288.0), content);
                let id = walked.areas[0].0;
                assert!(can(&walked), "{content:?}");
                walked.offsets_x.insert(id, offset);
                walked.offsets_y.insert(id, offset);
                assert!(can(&walked), "{content:?}: at the end");
                assert!(!walked.model().can_pan(point, |_| false));
                walked.core.tree_mut().set_presentation(id, Frameless);
                // A built-in panel pans down for no finger that starts on it.
                if content.0 > 192.0 {
                    assert!(!can(&walked), "a built-in panel takes no `x`");
                }
            }
        }
    }

    #[test]
    fn a_finger_at_the_inner_edge_pans_the_area_around() {
        for frameless in [false, true] {
            let mut core = Mikui::new().child(ScrollArea::new().child(ScrollArea::new()));
            let ids: Vec<NodeId> = core
                .tree()
                .nodes()
                .filter(|node| matches!(node.kind, NodeKind::ScrollArea(_)))
                .map(|node| node.id)
                .collect();
            let (outer, inner) = (ids[0], ids[1]);
            if frameless {
                core.tree_mut().set_presentation(outer, Frameless);
            }
            let rect = Rect::new(Point::new(0.0, 0.0), Size::new(100.0, 100.0));
            let areas = [(inner, rect), (outer, rect)];
            let viewport = ScrollAreaViewport::new(rect, 0.0, 0.0);
            let viewports = [(inner, viewport), (outer, viewport)].into();
            let heights = [(inner, 300.0), (outer, 300.0)].into();
            let (widths, offsets_x) = (HashMap::new(), HashMap::new());
            let offsets_y = [(inner, 200.0)].into();
            let model = ScrollAreas {
                tree: core.tree(),
                areas: &areas,
                viewports: &viewports,
                heights: &heights,
                widths: &widths,
                offsets_y: &offsets_y,
                offsets_x: &offsets_x,
            };
            let start = Point::new(50.0, 50.0);
            let mut finger = model.pan_at(start, |_| true, |_| true).expect("the inner");
            let moved = model.pan(&mut finger, Point::new(50.0, 30.0), |_| true);
            assert_eq!(moved.and_then(|moved| moved.y), Some((outer, 20.0)));
        }
    }

    #[test]
    fn an_arrow_moves_by_the_direction_of_the_screen() {
        for (direction, away) in [(Direction::Ltr, true), (Direction::Rtl, false)] {
            let mut walked = Walked::new(direction, (192.0, 288.0), (500.0, 600.0));
            let id = walked.areas[0].0;
            assert_eq!(walked.model().arrow_x(id, away, 20.0), Some(20.0));
            assert_eq!(walked.model().arrow_x(id, !away, 20.0), None);
            walked.offsets_x.insert(id, 309.8);
            assert_eq!(walked.model().arrow_x(id, away, 20.0), None, "the edge");
            assert_eq!(walked.model().arrow_x(id, !away, 20.0), Some(289.8));
            walked.core.tree_mut().set_presentation(id, Frameless);
            assert_eq!(walked.model().arrow_x(id, !away, 20.0), None);
        }
    }

    #[test]
    fn nearest_moves_the_least_that_shows_the_target() {
        let view = (100.0, 200.0);
        for (target, moved) in [
            ((120.0, 50.0), None),
            // Covers the view.
            ((50.0, 300.0), None),
            ((60.0, 50.0), Some(-40.0)),
            ((280.0, 50.0), Some(30.0)),
            // Wider than the view: its near edge goes to the view's.
            ((150.0, 300.0), Some(50.0)),
            ((-50.0, 300.0), Some(-50.0)),
        ] {
            assert_eq!(nearest(target, view), moved, "{target:?}");
        }
    }

    #[test]
    fn a_target_is_revealed_sideways_from_both_directions() {
        // 400 along the content from the inline start, 251 past the view inside
        // its border.
        for (direction, x) in [(Direction::Ltr, 400.0), (Direction::Rtl, -250.0)] {
            let core = Mikui::new().child(
                View::new()
                    .direction(direction)
                    .child(ScrollArea::new().child(View::new())),
            );
            let walked = Walked::of(core, (200.0, 100.0), (900.0, 100.0));
            let area = walked.areas[0].0;
            let child = walked.core.tree().get(area).expect("the area").children[0];
            let rect = Rect::new(Point::new(x, 10.0), Size::new(50.0, 20.0));
            let model = walked.model();
            assert_eq!(model.reveal_x(child, rect, |_| true), [(area, 251.0)]);
            assert!(model.reveal_x(child, rect, |_| false).is_empty());
            // Not for itself.
            assert!(model.reveal_x(area, rect, |_| true).is_empty());
        }
    }

    #[test]
    fn an_area_around_without_a_viewport_clips_by_its_box() {
        let core = Mikui::new().child(ScrollArea::new().child(ScrollArea::new()));
        let ids: Vec<NodeId> = core
            .tree()
            .nodes()
            .filter(|node| matches!(node.kind, NodeKind::ScrollArea(_)))
            .map(|node| node.id)
            .collect();
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(100.0, 100.0));
        let areas = [(ids[1], rect), (ids[0], rect)];
        let empty = HashMap::new();
        let none = HashMap::new();
        let model = ScrollAreas {
            tree: core.tree(),
            areas: &areas,
            viewports: &none,
            heights: &empty,
            widths: &empty,
            offsets_y: &empty,
            offsets_x: &empty,
        };
        assert!(model.unclipped(ids[1], Point::new(50.0, 50.0)));
        assert!(!model.unclipped(ids[1], Point::new(150.0, 50.0)));
    }

    #[test]
    fn no_overflow_or_a_built_in_panel_has_no_bar_here() {
        let point = Point::new(186.0, 144.0);
        let fits = Walked::new(Direction::Ltr, (192.0, 288.0), (190.0, 286.0));
        assert_eq!(fits.model().bar_at(point, |_| true), None);
        let mut panel = Walked::new(Direction::Ltr, (192.0, 288.0), (500.0, 600.0));
        let id = panel.areas[0].0;
        panel.core.tree_mut().set_presentation(id, Frameless);
        assert_eq!(panel.model().bar_at(point, |_| true), None);
        assert!(!panel.model().has_bar(id, BarAxis::Vertical));
    }
}
