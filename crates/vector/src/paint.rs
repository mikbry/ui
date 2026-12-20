//! A resolved paint. Moved from `mikui-svg` (#1250); `PaintRef` and
//! `parse_paint_ref` stay there.

use crate::color::Color;
use crate::gradient::Gradient;

/// A fully-resolved paint, ready to hand to a renderer.
#[derive(Debug, Clone, PartialEq)]
pub enum Paint {
    Solid(Color),
    /// `currentColor` (#1198). The parser does not guess a colour (the `color`
    /// attribute is outside the subset); the renderer supplies it. `opacity`
    /// is the element's accumulated group/element `opacity` in `[0, 1]`, which
    /// the renderer multiplies into the colour's alpha — the same folding
    /// [`Paint::Solid`] gets at parse time.
    CurrentColor {
        opacity: f32,
    },
    Gradient(Gradient),
}
