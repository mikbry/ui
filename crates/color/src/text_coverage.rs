//! The coverage curve text takes on a linear-light blend.
//!
//! A glyph's coverage is an alpha. A browser composites that alpha on the
//! sRGB-encoded channels ([`BlendSpace::SrgbDirect`](crate::BlendSpace)), so
//! the ink it leaves is the sum of the coverage. A target that blends in
//! linear light ([`BlendSpace::Linear`](crate::BlendSpace)) turns the same
//! coverage into less ink for dark text on a light page and more ink for
//! light text on a dark page: a gap of about a quarter of the line's ink
//! either way at 14 px.
//!
//! [`text_coverage_for_linear_blend`] is the alpha a linear blend needs so a
//! partly covered pixel lands where the sRGB-space blend puts it. The
//! backdrop is not known where coverage is computed, so it is assumed from
//! the text colour: light text sits on a dark page and dark text on a light
//! one. The constants
//! below are mirrored by `slug.wgsl` in `mikui-vector2d-wgpu`, and a test
//! there compares the two.

use crate::{linear_to_srgb, srgb_to_linear};

/// Encoded backdrop assumed behind dark text.
pub const TEXT_COVERAGE_LIGHT_BACKDROP: f32 = 1.0;
/// Encoded backdrop assumed behind light text: about `rgb(23, 23, 23)`, the
/// dark theme's page.
pub const TEXT_COVERAGE_DARK_BACKDROP: f32 = 0.09;
/// Encoded text luminance at or below which the backdrop is the light one.
/// Between the two polarity edges lie no theme's text colours: muted and
/// destructive text are at 0.45 on the light theme and 0.60 to 0.63 on the
/// dark one.
pub const TEXT_COVERAGE_POLARITY_EDGE_LOW: f32 = 0.47;
/// Encoded text luminance at or above which the backdrop is the dark one.
pub const TEXT_COVERAGE_POLARITY_EDGE_HIGH: f32 = 0.57;
/// Squared lightness span between text and backdrop at or below which the
/// curve is raw coverage, its limit there. Nearer than this, rounding in
/// `f32` decides what the division gives.
pub const TEXT_COVERAGE_MIN_SPREAD: f32 = 1e-7;

fn smoothstep(low: f32, high: f32, x: f32) -> f32 {
    let t = ((x - low) / (high - low)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The encoded backdrop [`text_coverage_for_linear_blend`] assumes behind
/// text of the given encoded luminance.
pub fn text_coverage_backdrop(encoded_text_luminance: f32) -> f32 {
    let t = smoothstep(
        TEXT_COVERAGE_POLARITY_EDGE_LOW,
        TEXT_COVERAGE_POLARITY_EDGE_HIGH,
        encoded_text_luminance,
    );
    TEXT_COVERAGE_LIGHT_BACKDROP + (TEXT_COVERAGE_DARK_BACKDROP - TEXT_COVERAGE_LIGHT_BACKDROP) * t
}

/// The coverage to blend in linear light so a partly covered text pixel
/// matches the sRGB-space blend of the same coverage.
///
/// `text_linear_rgb` is the text colour in linear light. A pixel has one
/// alpha for three channels, where each channel has its own answer: the
/// result is the alpha with the least squared error of lightness. For a grey
/// the three answers are the same.
/// `0.0` and `1.0` are fixed points, so a pixel fully outside or inside a
/// glyph never changes; only the antialiased edge does.
pub fn text_coverage_for_linear_blend(coverage: f32, text_linear_rgb: [f32; 3]) -> f32 {
    if coverage <= 0.0 || coverage >= 1.0 {
        return coverage;
    }
    const LIGHTNESS: [f32; 3] = [0.2126, 0.7152, 0.0722];
    let luminance: f32 = (0..3).map(|i| LIGHTNESS[i] * text_linear_rgb[i]).sum();
    let backdrop = text_coverage_backdrop(linear_to_srgb(luminance));
    let backdrop_linear = srgb_to_linear(backdrop);
    // Each channel's alpha is `(target - backdrop) / span`; weighted by its
    // squared lightness span, the division by one channel's span cancels.
    let (mut sum, mut spread) = (0.0, 0.0);
    for i in 0..3 {
        let text = linear_to_srgb(text_linear_rgb[i]);
        let span = text_linear_rgb[i] - backdrop_linear;
        let weighted = LIGHTNESS[i] * LIGHTNESS[i] * span;
        let target = srgb_to_linear(backdrop + (text - backdrop) * coverage);
        sum += weighted * (target - backdrop_linear);
        spread += weighted * span;
    }
    if spread <= TEXT_COVERAGE_MIN_SPREAD {
        coverage
    } else {
        (sum / spread).clamp(0.0, 1.0)
    }
}
