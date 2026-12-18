//! Minimal backend-neutral geometry for [`crate::overlay`] (#271).
//!
//! Deliberately not `mikui-graphics::types::Rect` / `mikui-layout::geometry::Rect`
//! — `mikui-core` must not depend on a renderer crate, and `mikui-layout`
//! keeps its own copy for the same reason (see that crate's `geometry`
//! module doc). A consuming backend converts these into its own geometry at
//! the call site, the same pattern `mikui-layout` already documents.

/// A 2D point in logical pixels, origin top-left.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

/// A 2D size in logical pixels. Never negative in practice — callers clamp
/// at the measurement/arithmetic boundary rather than carrying signed sizes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

impl Size {
    pub const ZERO: Self = Self {
        width: 0.0,
        height: 0.0,
    };

    pub fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }
}

/// An axis-aligned box: `origin` is the top-left corner, `size` extends
/// right/down.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub origin: Point,
    pub size: Size,
}

impl Rect {
    pub fn new(origin: Point, size: Size) -> Self {
        Self { origin, size }
    }

    pub fn right(&self) -> f32 {
        self.origin.x + self.size.width
    }

    pub fn bottom(&self) -> f32 {
        self.origin.y + self.size.height
    }

    /// Whether `point` falls within this rect (inclusive of the edges), the
    /// same convention [`crate::overlay::OverlayStack::outside_press_dismisses`]
    /// relies on to tell a backdrop click from an interior one.
    pub fn contains(&self, point: Point) -> bool {
        point.x >= self.origin.x
            && point.x <= self.right()
            && point.y >= self.origin.y
            && point.y <= self.bottom()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contains_is_inclusive_of_edges() {
        let rect = Rect::new(Point::new(10.0, 10.0), Size::new(20.0, 20.0));
        assert!(rect.contains(Point::new(10.0, 10.0)));
        assert!(rect.contains(Point::new(30.0, 30.0)));
        assert!(rect.contains(Point::new(20.0, 20.0)));
        assert!(!rect.contains(Point::new(9.9, 10.0)));
        assert!(!rect.contains(Point::new(10.0, 30.1)));
    }
}
