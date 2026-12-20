//! sRGB and linear-light colour types and the transfer functions between them.

/// A gamma-encoded (perceptual) sRGB colour, channels in `0.0..=1.0`.
/// Alpha is a coverage weight and is never transformed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Srgb {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Srgb {
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// Converts the colour channels to linear light; alpha is copied.
    pub fn to_linear(self) -> LinearRgba {
        LinearRgba {
            r: srgb_to_linear(self.r),
            g: srgb_to_linear(self.g),
            b: srgb_to_linear(self.b),
            a: self.a,
        }
    }
}

/// A linear-light sRGB colour, channels in `0.0..=1.0`. Alpha is a coverage
/// weight and is never transformed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LinearRgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl LinearRgba {
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// Encodes the colour channels to gamma-encoded sRGB; alpha is copied.
    pub fn to_srgb(self) -> Srgb {
        Srgb {
            r: linear_to_srgb(self.r),
            g: linear_to_srgb(self.g),
            b: linear_to_srgb(self.b),
            a: self.a,
        }
    }
}

/// Input at or below which the sRGB decode is the linear segment.
pub const SRGB_DECODE_THRESHOLD: f32 = 0.04045;
/// Input at or below which the sRGB encode is the linear segment.
pub const SRGB_ENCODE_THRESHOLD: f32 = 0.0031308;
/// Slope of the linear segment of the sRGB transfer.
pub const SRGB_LINEAR_SLOPE: f32 = 12.92;
/// Offset of the power segment of the sRGB transfer.
pub const SRGB_OFFSET: f32 = 0.055;
/// Scale of the power segment of the sRGB transfer (`1 + SRGB_OFFSET`).
pub const SRGB_SCALE: f32 = 1.055;
/// Exponent of the power segment of the sRGB decode (the encode uses its
/// reciprocal).
pub const SRGB_GAMMA: f32 = 2.4;

/// sRGB → linear transfer (the sRGB EOTF). Maps a gamma-encoded perceptual
/// channel in `[0, 1]` to its linear-light value so alpha blending composites
/// in the physically-correct space. `0.0`/`1.0` are fixed points; `0.5` → ~0.214.
/// Inverse of [`linear_to_srgb`]. Input is clamped to `[0, 1]`.
pub fn srgb_to_linear(component: f32) -> f32 {
    srgb_to_linear_unclamped(component.clamp(0.0, 1.0))
}

/// [`srgb_to_linear`] without the clamp, for the SVG solid-paint decoder,
/// whose input is not clamped first. For an input in `[0, 1]` the result is
/// bit-identical to [`srgb_to_linear`]; outside it the formula is applied
/// as written (a NaN takes the power branch and stays NaN).
pub fn srgb_to_linear_unclamped(component: f32) -> f32 {
    if component <= SRGB_DECODE_THRESHOLD {
        component / SRGB_LINEAR_SLOPE
    } else {
        ((component + SRGB_OFFSET) / SRGB_SCALE).powf(SRGB_GAMMA)
    }
}

/// linear → sRGB transfer (the sRGB OETF). Inverse of [`srgb_to_linear`].
/// Input is clamped to `[0, 1]`.
pub fn linear_to_srgb(component: f32) -> f32 {
    let component = component.clamp(0.0, 1.0);
    if component <= SRGB_ENCODE_THRESHOLD {
        component * SRGB_LINEAR_SLOPE
    } else {
        SRGB_SCALE * component.powf(1.0 / SRGB_GAMMA) - SRGB_OFFSET
    }
}

/// Solves for the **linear** alpha a linear-space blend must use so the
/// final pixel (after `fg`'s and `bg`'s conversion to linear light and the
/// linear→sRGB re-encode) matches the literal sRGB-space alpha blend of `fg`
/// over `bg` at `css_alpha` — the composite a browser would produce.
///
/// Solved per-channel and averaged; exact when `fg` and `bg` are both
/// neutral grays. `fg.a` and `bg.a` are ignored.
pub fn linear_alpha_for_srgb_blend(fg: Srgb, bg: Srgb, css_alpha: f32) -> f32 {
    let solve_channel = |fg_c: f32, bg_c: f32| -> f32 {
        let target_srgb = fg_c * css_alpha + bg_c * (1.0 - css_alpha);
        let target_linear = srgb_to_linear(target_srgb);
        let fg_linear = srgb_to_linear(fg_c);
        let bg_linear = srgb_to_linear(bg_c);
        let denom = fg_linear - bg_linear;
        if denom.abs() < f32::EPSILON {
            css_alpha
        } else {
            ((target_linear - bg_linear) / denom).clamp(0.0, 1.0)
        }
    };
    (solve_channel(fg.r, bg.r) + solve_channel(fg.g, bg.g) + solve_channel(fg.b, bg.b)) / 3.0
}

/// `fg` over `bg` blended directly on the sRGB-encoded channels at `fg.a`,
/// returned opaque: the CSS composite.
///
/// Assumes an opaque backdrop: `bg.a` is ignored, as the only caller
/// guarantees. A translucent `bg` is treated as if it were opaque.
pub fn srgb_over(fg: Srgb, bg: Srgb) -> Srgb {
    let mix = |f: f32, b: f32| f * fg.a + b * (1.0 - fg.a);
    Srgb::new(mix(fg.r, bg.r), mix(fg.g, bg.g), mix(fg.b, bg.b), 1.0)
}
