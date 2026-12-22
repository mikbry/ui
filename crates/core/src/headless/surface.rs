//! Element-based floating surface interaction. Hosts supply logical pointer
//! displacement and viewport bounds. Only the front surface handles dismissal.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Top,
    Bottom,
    Left,
    Right,
    Center,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SnapPoint {
    Pixels(f32),
    Fraction(f32),
}

impl SnapPoint {
    pub fn extent(self, available: f32) -> Option<f32> {
        let value = match self {
            Self::Pixels(px) => px,
            Self::Fraction(f) if f <= 1. => available * f,
            _ => return None,
        };
        (value.is_finite() && value > 0.).then_some(value.min(available))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Position {
    pub snap: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Release {
    Stay,
    Move(Position),
    Close,
}

impl Position {
    pub fn release(self, side: Edge, dx: f32, dy: f32, extent: f32, stops: usize) -> Release {
        if !dx.is_finite() || !dy.is_finite() || !extent.is_finite() || extent <= 0. {
            return Release::Stay;
        }
        let (distance, cross) = match side {
            Edge::Left => (-dx, dy),
            Edge::Right => (dx, dy),
            Edge::Top => (-dy, dx),
            Edge::Bottom => (dy, dx),
            Edge::Center => return Release::Stay,
        };
        if distance.abs() <= cross.abs() {
            return Release::Stay;
        }
        if stops > 1 && distance.abs() >= extent * 0.1 {
            if distance < 0. && self.snap + 1 < stops {
                return Release::Move(Self {
                    snap: self.snap + 1,
                });
            }
            if distance > 0. && self.snap > 0 {
                return Release::Move(Self {
                    snap: self.snap - 1,
                });
            }
        }
        if distance >= extent * 0.25 {
            Release::Close
        } else {
            Release::Stay
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn swipes_are_directional_and_visit_snap_points_before_dismissal() {
        for (edge, x, y) in [
            (Edge::Bottom, 0., 1.),
            (Edge::Top, 0., -1.),
            (Edge::Right, 1., 0.),
            (Edge::Left, -1., 0.),
        ] {
            let start = Position::default();
            let expanded = Position { snap: 1 };
            assert_eq!(
                start.release(edge, -100. * x, -100. * y, 400., 2),
                Release::Move(expanded)
            );
            assert_eq!(
                expanded.release(edge, 100. * x, 100. * y, 400., 2),
                Release::Move(start)
            );
            assert_eq!(
                start.release(edge, 100. * x, 100. * y, 400., 2),
                Release::Close
            );
            assert_eq!(
                start.release(edge, 100. * y, 100. * x, 400., 2),
                Release::Stay
            );
            assert_eq!(start.release(edge, f32::NAN, 0., 400., 2), Release::Stay);
        }
    }
}
