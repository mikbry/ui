//! The opacity of a filled shape, painted as a browser blends it.

use crate::components::BlendSpace;
use crate::theme::css_neutral_fill;
use crate::types::Color;

/// What a transform's opacity has to know about the shape it fades.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Fade {
    pub fill: Color,
    pub backdrop: Color,
    pub space: BlendSpace,
}

impl Fade {
    /// The transform opacity that shows CSS `opacity`. CSS blends in encoded
    /// sRGB, so a linear target needs another alpha for the same pixel. With a
    /// translucent backdrop the real pixel under the shape is unknown.
    pub fn painted(&self, opacity: f32) -> f32 {
        if self.backdrop.a < 1.0 || self.fill.a <= 0.0 {
            return opacity;
        }
        let alpha =
            |alpha| css_neutral_fill(self.fill.with_alpha(alpha), self.backdrop, self.space).a;
        alpha(self.fill.a * opacity) / alpha(self.fill.a)
    }
}
