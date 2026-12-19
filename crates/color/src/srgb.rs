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

/// sRGB → linear transfer (the sRGB EOTF). Maps a gamma-encoded perceptual
/// channel in `[0, 1]` to its linear-light value so alpha blending composites
/// in the physically-correct space. `0.0`/`1.0` are fixed points; `0.5` → ~0.214.
/// Inverse of [`linear_to_srgb`]. Input is clamped to `[0, 1]`.
pub fn srgb_to_linear(component: f32) -> f32 {
    let component = component.clamp(0.0, 1.0);
    if component <= 0.04045 {
        component / 12.92
    } else {
        ((component + 0.055) / 1.055).powf(2.4)
    }
}

/// linear → sRGB transfer (the sRGB OETF). Inverse of [`srgb_to_linear`].
/// Input is clamped to `[0, 1]`.
pub fn linear_to_srgb(component: f32) -> f32 {
    let component = component.clamp(0.0, 1.0);
    if component <= 0.0031308 {
        component * 12.92
    } else {
        1.055 * component.powf(1.0 / 2.4) - 0.055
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
pub fn srgb_over(fg: Srgb, bg: Srgb) -> Srgb {
    let mix = |f: f32, b: f32| f * fg.a + b * (1.0 - fg.a);
    Srgb::new(mix(fg.r, bg.r), mix(fg.g, bg.g), mix(fg.b, bg.b), 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pre-move formulas, kept verbatim as the oracle.
    fn old_to_linear(c: f32) -> f32 {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }
    fn old_to_srgb(c: f32) -> f32 {
        if c <= 0.0031308 {
            c * 12.92
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        }
    }

    #[test]
    fn fixed_points() {
        assert_eq!(srgb_to_linear(0.0), 0.0);
        assert!((srgb_to_linear(1.0) - 1.0).abs() < 1e-6);
        assert_eq!(linear_to_srgb(0.0), 0.0);
        assert!((linear_to_srgb(1.0) - 1.0).abs() < 1e-6);
        assert!((srgb_to_linear(0.5) - 0.21404114).abs() < 1e-5);
    }

    #[test]
    fn byte_sweep_matches_the_pre_move_formulas_bit_for_bit() {
        for byte in 0..=255u8 {
            let c = f32::from(byte) / 255.0;
            assert_eq!(srgb_to_linear(c).to_bits(), old_to_linear(c).to_bits());
            assert_eq!(linear_to_srgb(c).to_bits(), old_to_srgb(c).to_bits());
        }
    }

    #[test]
    fn srgb_round_trips_every_byte() {
        for byte in 0..=255u8 {
            let c = f32::from(byte) / 255.0;
            let round = linear_to_srgb(srgb_to_linear(c));
            assert!((round - c).abs() < 1e-6, "byte {byte}: {c} -> {round}");
        }
    }

    #[test]
    fn linear_round_trips() {
        for i in 0..=1000 {
            let c = i as f32 / 1000.0;
            let round = srgb_to_linear(linear_to_srgb(c));
            assert!((round - c).abs() < 1e-6, "{c} -> {round}");
        }
    }

    #[test]
    fn struct_conversions_copy_alpha() {
        let s = Srgb::new(0.2, 0.5, 0.8, 0.3);
        let l = s.to_linear();
        assert_eq!(l.a, 0.3);
        assert_eq!(l.r, srgb_to_linear(0.2));
        let back = l.to_srgb();
        assert_eq!(back.a, 0.3);
        assert!((back.g - 0.5).abs() < 1e-6);
    }

    #[test]
    fn blend_alpha_is_identity_at_zero_and_full_coverage() {
        let fg = Srgb::new(1.0, 1.0, 1.0, 1.0);
        let bg = Srgb::new(0.1, 0.1, 0.1, 1.0);
        assert!(linear_alpha_for_srgb_blend(fg, bg, 0.0).abs() < 1e-5);
        assert!((linear_alpha_for_srgb_blend(fg, bg, 1.0) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn srgb_over_is_opaque_and_mixes_encoded_channels() {
        let out = srgb_over(Srgb::new(1.0, 0.0, 0.5, 0.5), Srgb::new(0.0, 0.0, 0.5, 1.0));
        assert_eq!(out, Srgb::new(0.5, 0.0, 0.5, 1.0));
    }
}
