//! A single oklch(L C H [/ alpha]) value, kept as spec data, and its
//! conversion to sRGB.

use crate::{linear_to_srgb, srgb_to_linear, Srgb};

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

    /// Converts a gamma-encoded sRGB colour to oklch: sRGB -> linear sRGB
    /// (via [`srgb_to_linear`]) -> OKLab (Björn Ottosson's matrices) -> oklch.
    /// The inverse of [`Oklch::to_srgb`] for in-gamut colours. `alpha` passes
    /// straight through.
    ///
    /// The hue is in degrees in `[0, 360)`. An achromatic colour (chroma below
    /// `1e-4`, which is far under the chroma of any one-byte step away from
    /// grey) has chroma `0.0` and hue `0.0`, since its hue is undefined and
    /// the noise in `atan2` there must not leak out.
    // The matrices keep Ottosson's published digits; they round to f32 anyway.
    #[allow(clippy::excessive_precision)]
    pub fn from_srgb(srgb: Srgb) -> Oklch {
        let r = srgb_to_linear(srgb.r);
        let g = srgb_to_linear(srgb.g);
        let b = srgb_to_linear(srgb.b);

        let l = 0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b;
        let m = 0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b;
        let s = 0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b;

        let l_ = l.cbrt();
        let m_ = m.cbrt();
        let s_ = s.cbrt();

        let lightness = 0.2104542553 * l_ + 0.793617785 * m_ - 0.0040720468 * s_;
        let a = 1.9779984951 * l_ - 2.428592205 * m_ + 0.4505937099 * s_;
        let b = 0.0259040371 * l_ + 0.7827717662 * m_ - 0.808675766 * s_;

        let chroma = a.hypot(b);
        if chroma < ACHROMATIC_CHROMA {
            return Oklch::with_alpha(lightness, 0.0, 0.0, srgb.a);
        }
        let mut hue = b.atan2(a).to_degrees();
        if hue < 0.0 {
            hue += 360.0;
        }
        // `-1e-9 + 360.0` rounds to exactly 360.0 in f32; keep the range half-open.
        if hue >= 360.0 {
            hue = 0.0;
        }
        Oklch::with_alpha(lightness, chroma, hue, srgb.a)
    }
}

/// Chroma below which [`Oklch::from_srgb`] reports a colour as achromatic.
const ACHROMATIC_CHROMA: f32 = 1e-4;
