//! Where a panel stands against its trigger: the reference's offset, flip,
//! shift and height limit, in that library's order.
use super::AnchorAlign;
use crate::geometry::{Point, Rect, Size};
use crate::overlay::Side;

/// The free space the reference keeps between a panel and the window's edge.
pub const COLLISION_PADDING: f32 = 5.;

/// The wanted place of a panel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelPosition {
    pub side: Side,
    /// `side` was given as the start or end of the line.
    pub logical_side: bool,
    pub align: AnchorAlign,
    pub side_offset: f32,
    /// Follows the inline direction; with end alignment it points inwards.
    pub align_offset: f32,
    pub rtl: bool,
    pub padding: f32,
    /// Try the other axis when neither side fits (popups; menus and lists do not).
    pub fallback_axis: bool,
    /// Cut the panel to the height left on its side (menus and lists).
    pub limit_height: bool,
}

/// Where the panel went.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub rect: Rect,
    pub side: Side,
    pub available_height: f32,
}

impl Placed {
    /// The reference lets a panel without room for the padding pass the edge.
    /// One that was cut to the window stays inside it. Others do not move.
    pub fn rect_inside(&self, frame: Rect) -> Rect {
        let keep = |start: f32, length: f32, low: f32, space: f32| {
            if length > space - 2. * COLLISION_PADDING && length <= space {
                start.clamp(low, low + space - length)
            } else {
                start
            }
        };
        let Rect { origin, size } = self.rect;
        Rect::new(
            Point::new(
                keep(origin.x, size.width, frame.origin.x, frame.size.width),
                keep(origin.y, size.height, frame.origin.y, frame.size.height),
            ),
            size,
        )
    }
}

#[derive(Clone, Copy)]
struct Edges {
    top: f32,
    right: f32,
    bottom: f32,
    left: f32,
}

impl Edges {
    fn get(self, side: Side) -> f32 {
        match side {
            Side::Top => self.top,
            Side::Right => self.right,
            Side::Bottom => self.bottom,
            Side::Left => self.left,
        }
    }

    fn add(self, more: f32) -> Self {
        Self {
            top: self.top + more,
            right: self.right + more,
            bottom: self.bottom + more,
            left: self.left + more,
        }
    }

    /// How far `rect` passes each padded edge of `frame`.
    fn overflow(self, rect: Rect, frame: Rect) -> Self {
        Self {
            top: frame.origin.y + self.top - rect.origin.y,
            right: rect.right() - frame.right() + self.right,
            bottom: rect.bottom() - frame.bottom() + self.bottom,
            left: frame.origin.x + self.left - rect.origin.x,
        }
    }
}

fn opposite(side: Side) -> Side {
    match side {
        Side::Top => Side::Bottom,
        Side::Bottom => Side::Top,
        Side::Left => Side::Right,
        Side::Right => Side::Left,
    }
}

fn vertical(side: Side) -> bool {
    matches!(side, Side::Top | Side::Bottom)
}

fn mirrored(align: AnchorAlign) -> AnchorAlign {
    match align {
        AnchorAlign::Start => AnchorAlign::End,
        AnchorAlign::End => AnchorAlign::Start,
        AnchorAlign::Center => AnchorAlign::Center,
    }
}

type Candidate = (Side, AnchorAlign);

impl PanelPosition {
    pub fn new(side: Side, align: AnchorAlign, side_offset: f32) -> Self {
        Self {
            side,
            logical_side: false,
            align,
            side_offset,
            align_offset: 0.,
            rtl: false,
            padding: COLLISION_PADDING,
            fallback_axis: false,
            limit_height: false,
        }
    }

    pub fn place(&self, anchor: Rect, size: Size, frame: Rect) -> Placed {
        // One more pixel opposite the wanted side, and one more to turn.
        let mut padding = Edges {
            top: self.padding,
            right: self.padding,
            bottom: self.padding,
            left: self.padding,
        };
        if !self.logical_side {
            match self.side {
                Side::Bottom => padding.top += 1.,
                Side::Top => padding.bottom += 1.,
                Side::Right => padding.left += 1.,
                Side::Left => padding.right += 1.,
            }
        }
        let (side, align) = self.choose(anchor, size, frame, padding);
        let mut rect = self.shifted(anchor, size, (side, align), frame, padding);
        let available_height = if vertical(side) {
            let over = padding.overflow(rect, frame);
            (size.height - over.get(side)).min(size.height - over.top - over.bottom)
        } else {
            frame.size.height - padding.top - padding.bottom
        }
        .max(0.);
        if self.limit_height && size.height > available_height {
            let size = Size::new(size.width, available_height);
            rect = self.shifted(anchor, size, (side, align), frame, padding);
        }
        Placed {
            rect,
            side,
            available_height,
        }
    }

    fn candidates(&self) -> Vec<Candidate> {
        let (side, align) = (self.side, self.align);
        let mut list = vec![(side, align)];
        if align == AnchorAlign::Center {
            list.push((opposite(side), align));
        } else {
            list.extend([
                (side, mirrored(align)),
                (opposite(side), align),
                (opposite(side), mirrored(align)),
            ]);
        }
        if self.fallback_axis {
            // The line's end first.
            let sides = match (vertical(side), self.rtl) {
                (true, false) => [Side::Right, Side::Left],
                (true, true) => [Side::Left, Side::Right],
                (false, _) => [Side::Bottom, Side::Top],
            };
            list.extend(sides.map(|side| (side, align)));
            if align != AnchorAlign::Center {
                list.extend(sides.map(|side| (side, mirrored(align))));
            }
        }
        list
    }

    /// The first candidate that fits; else the best of those that were tried.
    fn choose(&self, anchor: Rect, size: Size, frame: Rect, padding: Edges) -> Candidate {
        let list = self.candidates();
        // Per tried candidate: overflow on its side and on the two along it.
        let mut tried: Vec<(Candidate, [f32; 3])> = Vec::new();
        for (index, &candidate) in list.iter().enumerate() {
            let (side, align) = candidate;
            let rect = if align == AnchorAlign::Center {
                self.shifted(anchor, size, candidate, frame, padding)
            } else {
                self.unshifted(anchor, size, candidate)
            };
            let over = padding.add(1.).overflow(rect, frame);
            let along = self.alignment_side(anchor, size, candidate);
            let overflows = [over.get(side), over.get(along), over.get(opposite(along))];
            tried.push((candidate, overflows));
            if overflows.iter().all(|&o| o <= 0.) {
                return candidate;
            }
            let Some(&(next, _)) = list.get(index + 1) else {
                break;
            };
            // The other axis is tried only when no side of this one has room.
            let same_axis = vertical(next) == vertical(self.side);
            if !same_axis
                && !tried
                    .iter()
                    .all(|((side, _), o)| vertical(*side) != vertical(self.side) || o[0] > 0.)
            {
                break;
            }
        }
        let fitting = tried
            .iter()
            .filter(|(_, o)| o[0] <= 0.)
            .min_by(|a, b| a.1[1].total_cmp(&b.1[1]));
        let total = |o: &[f32; 3]| o.iter().map(|o| o.max(0.)).sum::<f32>();
        fitting
            .or_else(|| {
                tried
                    .iter()
                    .filter(|((side, _), _)| {
                        !self.fallback_axis
                            || vertical(*side)
                            || vertical(*side) == vertical(self.side)
                    })
                    .min_by(|a, b| total(&a.1).total_cmp(&total(&b.1)))
            })
            .map_or((self.side, self.align), |&(candidate, _)| candidate)
    }

    /// The end of the trigger's axis that an alignment grows towards.
    fn alignment_side(&self, anchor: Rect, size: Size, (side, align): Candidate) -> Side {
        let (main, longer) = if vertical(side) {
            let right = if self.rtl {
                AnchorAlign::End
            } else {
                AnchorAlign::Start
            };
            (
                if align == right {
                    Side::Right
                } else {
                    Side::Left
                },
                anchor.size.width > size.width,
            )
        } else {
            (
                if align == AnchorAlign::Start {
                    Side::Bottom
                } else {
                    Side::Top
                },
                anchor.size.height > size.height,
            )
        };
        if longer {
            opposite(main)
        } else {
            main
        }
    }

    fn unshifted(&self, anchor: Rect, size: Size, (side, align): Candidate) -> Rect {
        let vertical = vertical(side);
        let (start, length, extent) = if vertical {
            (anchor.origin.x, anchor.size.width, size.width)
        } else {
            (anchor.origin.y, anchor.size.height, size.height)
        };
        let sign = if vertical && self.rtl { -1. } else { 1. };
        let common = (length - extent) * 0.5;
        // Start and end swap places on a horizontal line read right to left.
        let along = match align {
            AnchorAlign::Center => start + common + self.align_offset * sign,
            AnchorAlign::Start => start + common - common * sign + self.align_offset * sign,
            AnchorAlign::End => start + common + common * sign - self.align_offset * sign,
        };
        let gap = self.side_offset;
        let origin = match side {
            Side::Top => Point::new(along, anchor.origin.y - gap - size.height),
            Side::Bottom => Point::new(along, anchor.bottom() + gap),
            Side::Left => Point::new(anchor.origin.x - gap - size.width, along),
            Side::Right => Point::new(anchor.right() + gap, along),
        };
        Rect::new(origin, size)
    }

    /// Moved along the trigger into the window, but no further than its ends.
    fn shifted(
        &self,
        anchor: Rect,
        size: Size,
        candidate: Candidate,
        frame: Rect,
        padding: Edges,
    ) -> Rect {
        let mut rect = self.unshifted(anchor, size, candidate);
        let over = padding.overflow(rect, frame);
        let clamp = |value: f32, start: f32, end: f32, low: f32, high: f32| {
            (value + start)
                .max(value.min(value - end))
                .max(low)
                .min(high)
        };
        if vertical(candidate.0) {
            rect.origin.x = clamp(
                rect.origin.x,
                over.left,
                over.right,
                anchor.origin.x - size.width,
                anchor.right(),
            );
        } else {
            rect.origin.y = clamp(
                rect.origin.y,
                over.top,
                over.bottom,
                anchor.origin.y - size.height,
                anchor.bottom(),
            );
        }
        rect
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PANEL: Size = Size {
        width: 120.,
        height: 80.,
    };

    fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
        Rect::new(Point::new(x, y), Size::new(width, height))
    }

    fn frame() -> Rect {
        rect(0., 0., 400., 300.)
    }

    fn at(position: PanelPosition, x: f32, y: f32) -> (f32, f32, Side) {
        let placed = position.place(rect(x, y, 100., 20.), PANEL, frame());
        assert_eq!(placed.rect.size, PANEL);
        (placed.rect.origin.x, placed.rect.origin.y, placed.side)
    }

    fn centered(side: Side) -> PanelPosition {
        PanelPosition::new(side, AnchorAlign::Center, 4.)
    }

    #[test]
    fn every_side_has_the_offset_and_alignment() {
        for (side, x, y) in [
            (Side::Bottom, 140., 164.),
            (Side::Top, 140., 56.),
            (Side::Left, 26., 110.),
            (Side::Right, 254., 110.),
        ] {
            assert_eq!(at(centered(side), 150., 140.), (x, y, side));
        }
    }

    #[test]
    fn turns_to_the_other_side_near_each_edge() {
        assert_eq!(
            at(centered(Side::Bottom), 150., 250.),
            (140., 166., Side::Top)
        );
        assert_eq!(
            at(centered(Side::Top), 150., 10.),
            (140., 34., Side::Bottom)
        );
        assert_eq!(
            at(centered(Side::Left), 10., 140.),
            (114., 110., Side::Right)
        );
        assert_eq!(
            at(centered(Side::Right), 290., 140.),
            (166., 110., Side::Left)
        );
        // Six pixels stay free: the padding and the one the turn adds.
        assert_eq!(at(centered(Side::Bottom), 150., 190.).2, Side::Bottom);
        assert_eq!(at(centered(Side::Bottom), 150., 191.).2, Side::Top);
    }

    #[test]
    fn shifts_along_the_trigger_and_never_leaves_it() {
        assert_eq!(at(centered(Side::Bottom), 0., 140.).0, 5.);
        assert_eq!(at(centered(Side::Bottom), 300., 140.).0, 275.);
        assert_eq!(at(centered(Side::Bottom), -200., 140.).0, -100.);
        // One more pixel on the side opposite the wanted one.
        assert_eq!(at(centered(Side::Right), 150., 0.).1, 5.);
        assert_eq!(at(centered(Side::Left), 280., 0.).1, 5.);
        let mut logical = centered(Side::Left);
        logical.logical_side = true;
        assert_eq!(at(logical, 2., 140.).2, Side::Right);
    }

    #[test]
    fn an_aligned_panel_takes_the_other_alignment() {
        let start = PanelPosition::new(Side::Bottom, AnchorAlign::Start, 4.);
        assert_eq!(at(start, 280., 140.), (260., 164., Side::Bottom));
        // Neither alignment fits: it is shifted to the padding.
        assert_eq!(at(start, 300., 140.), (275., 164., Side::Bottom));
    }

    #[test]
    fn with_no_room_above_or_below() {
        let short = rect(0., 0., 400., 150.);
        let mut position = centered(Side::Bottom);
        let below = position.place(rect(20., 60., 100., 20.), PANEL, short);
        assert_eq!(below.rect, rect(10., 84., 120., 80.));
        assert_eq!(below.available_height, 61.);
        position.limit_height = true;
        let limited = position.place(rect(20., 60., 100., 20.), PANEL, short);
        assert_eq!(limited.rect, rect(10., 84., 120., 61.));

        position.limit_height = false;
        position.fallback_axis = true;
        let right = position.place(rect(20., 60., 100., 20.), PANEL, short);
        assert_eq!(
            (right.side, right.rect),
            (Side::Right, rect(124., 30., 120., 80.))
        );
        let left = position.place(rect(260., 60., 100., 20.), PANEL, short);
        assert_eq!(
            (left.side, left.rect),
            (Side::Left, rect(136., 30., 120., 80.))
        );
        // Right to left takes the left side first.
        position.rtl = true;
        let first = position.place(rect(140., 60., 100., 20.), PANEL, short);
        assert_eq!(first.side, Side::Left);
        // No side of either axis fits: stay on the wanted axis.
        position.rtl = false;
        let narrow = rect(0., 0., 200., 150.);
        let none = position.place(rect(50., 60., 100., 20.), PANEL, narrow);
        assert_eq!(
            (none.side, none.rect),
            (Side::Bottom, rect(40., 84., 120., 80.))
        );
    }

    #[test]
    fn align_offset_follows_the_inline_direction() {
        for (align, rtl, x) in [
            (AnchorAlign::Start, false, 142.),
            (AnchorAlign::End, false, 138.),
            (AnchorAlign::Start, true, 138.),
            (AnchorAlign::End, true, 142.),
        ] {
            let mut position = PanelPosition::new(Side::Bottom, align, 4.);
            position.align_offset = -8.;
            position.rtl = rtl;
            assert_eq!(at(position, 150., 140.).0, x, "{align:?} {rtl}");
        }
        let mut side = PanelPosition::new(Side::Right, AnchorAlign::Start, 4.);
        side.align_offset = -8.;
        assert_eq!(at(side, 150., 140.).1, 132.);
    }

    #[test]
    fn a_panel_larger_than_the_window() {
        let placed = centered(Side::Bottom).place(
            rect(40., 30., 10., 12.),
            Size::new(150., 120.),
            rect(0., 0., 100., 80.),
        );
        assert_eq!(placed.rect, rect(5., 46., 150., 120.));
        assert_eq!(placed.available_height, 29.);
    }

    #[test]
    fn the_window_may_start_away_from_zero() {
        let moved = rect(30., 1000., 400., 300.);
        let placed = centered(Side::Bottom).place(rect(30., 1250., 100., 20.), PANEL, moved);
        assert_eq!(placed.rect, rect(35., 1166., 120., 80.));
    }
}
