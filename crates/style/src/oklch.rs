//! A single oklch(L C H [/ alpha]) value, kept as spec data.
//!
//! `mikui-style` never converts this to sRGB or any other color space — that
//! conversion (and any renderer-specific blend-space correction on top of it)
//! is each backend's own resolve step, not this crate's (see
//! `crates/style/src/lib.rs`'s own doc comment).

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
}
