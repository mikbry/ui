#![forbid(unsafe_code)]
//! # mikui-color — colour types, colour spaces and conversions
//!
//! The one place mikui defines how a colour is stored and converted:
//!
//! - [`Oklch`] — a CSS `oklch(L C H / alpha)` value, kept as spec data.
//! - [`Srgb`] — gamma-encoded (perceptual) sRGB channels plus alpha.
//! - [`LinearRgba`] — linear-light sRGB channels plus alpha.
//! - [`srgb_to_linear`] / [`linear_to_srgb`] — the sRGB transfer functions.
//! - [`Oklch::to_srgb`] / [`Oklch::from_srgb`] — the oklch ⇄ sRGB conversions.
//! - [`SurfaceColorSpace`] / [`BlendSpace`] — how a surface stores colour and
//!   the space alpha blending is done in.
//! - [`text_coverage_for_linear_blend`] — the coverage curve text takes on a
//!   linear-light blend.
//! - [`relative_luminance`] / [`contrast_ratio`] — WCAG contrast.
//!
//! The crate has no dependency, forbids `unsafe` and builds for wasm32.

mod contrast;
mod oklch;
mod space;
mod srgb;
mod text_coverage;

pub use contrast::{contrast_ratio, relative_luminance};
pub use oklch::Oklch;
pub use space::{BlendSpace, SurfaceColorSpace};
pub use srgb::{
    linear_alpha_for_srgb_blend, linear_to_srgb, srgb_over, srgb_to_linear,
    srgb_to_linear_unclamped, LinearRgba, Srgb, SRGB_DECODE_THRESHOLD, SRGB_ENCODE_THRESHOLD,
    SRGB_GAMMA, SRGB_LINEAR_SLOPE, SRGB_OFFSET, SRGB_SCALE,
};
pub use text_coverage::{
    text_coverage_backdrop, text_coverage_for_linear_blend, TEXT_COVERAGE_DARK_BACKDROP,
    TEXT_COVERAGE_LIGHT_BACKDROP, TEXT_COVERAGE_MIN_SPREAD, TEXT_COVERAGE_POLARITY_EDGE_HIGH,
    TEXT_COVERAGE_POLARITY_EDGE_LOW,
};
