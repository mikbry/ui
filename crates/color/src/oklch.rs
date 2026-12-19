//! A single oklch(L C H [/ alpha]) value, kept as spec data, and its
//! conversion to sRGB.

use crate::{linear_to_srgb, Srgb};

/// A CSS `oklch(L C H)` (or `oklch(L C H / alpha)`) triple, kept verbatim as
/// authored in shadcn/ui's pinned `tokens.css` — see
/// `examples/shadcn-parity/tokens.css`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Oklch {
    /// Perceptual lightness, `0.0..=1.0`.
    pub l: f32,
    /// Chroma (colorfulness), unbounded below but never negative in practice.
    pub c: f32,
    /// Hue angle in degrees.
    pub h: f32,
    /// Alpha, `0.0..=1.0`. `1.0` (fully opaque) for every `tokens.css`
    /// variable that carries no `/ N%` suffix.
    pub alpha: f32,
}

impl Oklch {
    /// An opaque oklch value (`alpha` implicitly `1.0`) — the common case,
    /// matching every `tokens.css` variable with no `/ N%` suffix.
    pub const fn new(l: f32, c: f32, h: f32) -> Self {
        Self::with_alpha(l, c, h, 1.0)
    }

    /// An oklch value with an explicit alpha, matching a `tokens.css`
    /// variable's `oklch(L C H / N%)` form (e.g. the dark theme's
    /// `--border`/`--input`).
    pub const fn with_alpha(l: f32, c: f32, h: f32, alpha: f32) -> Self {
        Self { l, c, h, alpha }
    }
}

impl Oklch {
    /// Converts to gamma-encoded sRGB — oklch -> OKLab -> linear sRGB (Björn
    /// Ottosson's matrices) -> gamma-encoded sRGB via [`linear_to_srgb`].
    /// `alpha` passes straight through. Out-of-gamut linear values are clamped
    /// to `[0, 1]` before the gamma encode (ordinary CSS clipping, not
    /// perceptual gamut mapping).
    pub fn to_srgb(self) -> Srgb {
        let oklch = self;
        let (sin_h, cos_h) = oklch.h.to_radians().sin_cos();
        let a = oklch.c * cos_h;
        let b = oklch.c * sin_h;

        let l_ = oklch.l + 0.39633778 * a + 0.21580376 * b;
        let m_ = oklch.l - 0.105561346 * a - 0.06385417 * b;
        let s_ = oklch.l - 0.08948418 * a - 1.2914855 * b;

        let l = l_ * l_ * l_;
        let m = m_ * m_ * m_;
        let s = s_ * s_ * s_;

        let r_linear = 4.0767417 * l - 3.3077116 * m + 0.23096994 * s;
        let g_linear = -1.268438 * l + 2.6097574 * m - 0.34131938 * s;
        let b_linear = -0.0041960864 * l - 0.7034186 * m + 1.7076147 * s;

        Srgb::new(
            linear_to_srgb(r_linear.clamp(0.0, 1.0)),
            linear_to_srgb(g_linear.clamp(0.0, 1.0)),
            linear_to_srgb(b_linear.clamp(0.0, 1.0)),
            oklch.alpha,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_defaults_to_opaque() {
        assert_eq!(Oklch::new(0.5, 0.1, 10.0).alpha, 1.0);
    }

    #[test]
    fn with_alpha_keeps_the_given_alpha() {
        let value = Oklch::with_alpha(1.0, 0.0, 0.0, 0.1);
        assert_eq!(
            value,
            Oklch {
                l: 1.0,
                c: 0.0,
                h: 0.0,
                alpha: 0.1
            }
        );
    }

    fn assert_channel_close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 0.002,
            "got {actual}, expected ~{expected}"
        );
    }

    #[test]
    fn matches_historical_achromatic_conversions() {
        // oklch(0.922 0 0) -> 0.898 (dark --primary / light --border, --input)
        let c = Oklch::new(0.922, 0.0, 0.0).to_srgb();
        assert_channel_close(c.r, 0.898);
        assert_channel_close(c.g, 0.898);
        assert_channel_close(c.b, 0.898);
        assert_eq!(c.a, 1.0);

        // oklch(0.205 0 0) -> 0.0905 (dark --primary-foreground / light --primary)
        let c = Oklch::new(0.205, 0.0, 0.0).to_srgb();
        assert_channel_close(c.r, 0.0905);

        // oklch(0.556 0 0) -> 0.4515 (dark --ring)
        let c = Oklch::new(0.556, 0.0, 0.0).to_srgb();
        assert_channel_close(c.r, 0.4515);

        // oklch(0.708 0 0) -> 0.6302 (dark --muted-foreground / light --ring)
        let c = Oklch::new(0.708, 0.0, 0.0).to_srgb();
        assert_channel_close(c.r, 0.6302);

        // oklch(0.985 0 0) -> 0.9803 (dark --foreground / light --primary-foreground)
        let c = Oklch::new(0.985, 0.0, 0.0).to_srgb();
        assert_channel_close(c.r, 0.9803);

        // oklch(0.145 0 0) -> 0.0394 (dark --background)
        let c = Oklch::new(0.145, 0.0, 0.0).to_srgb();
        assert_channel_close(c.r, 0.0394);

        // oklch(0.269 0 0) -> 0.1494 (dark --secondary / --muted / --accent)
        let c = Oklch::new(0.269, 0.0, 0.0).to_srgb();
        assert_channel_close(c.r, 0.1494);
    }

    #[test]
    fn matches_historical_destructive_conversions() {
        // oklch(0.704 0.191 22.216) -> (1.0, 0.3912, 0.4039) (dark --destructive)
        let c = Oklch::new(0.704, 0.191, 22.216).to_srgb();
        assert_channel_close(c.r, 1.0);
        assert_channel_close(c.g, 0.3912);
        assert_channel_close(c.b, 0.4039);

        // oklch(0.577 0.245 27.325) -> (0.9065, 0.0, 0.0422) (light --destructive)
        let c = Oklch::new(0.577, 0.245, 27.325).to_srgb();
        assert_channel_close(c.r, 0.9065);
        assert_channel_close(c.g, 0.0);
        assert_channel_close(c.b, 0.0422);
    }

    #[test]
    fn preserves_the_oklch_values_own_alpha() {
        let c = Oklch::with_alpha(1.0, 0.0, 0.0, 0.10).to_srgb();
        assert_eq!(c.a, 0.10);
    }

    #[test]
    fn black_and_white_anchors_are_fixed_points() {
        let black = Oklch::new(0.0, 0.0, 0.0).to_srgb();
        assert_eq!((black.r, black.g, black.b), (0.0, 0.0, 0.0));
        let white = Oklch::new(1.0, 0.0, 0.0).to_srgb();
        for ch in [white.r, white.g, white.b] {
            assert!((ch - 1.0).abs() < 1e-6, "{ch}");
        }
    }
}
