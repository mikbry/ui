//! WCAG 2 contrast.

use crate::{srgb_to_linear, Srgb};

/// WCAG relative luminance of a gamma-encoded sRGB colour (alpha ignored).
/// Channels outside `0..=1` are clamped by [`srgb_to_linear`].
pub fn relative_luminance(c: Srgb) -> f32 {
    0.2126 * srgb_to_linear(c.r) + 0.7152 * srgb_to_linear(c.g) + 0.0722 * srgb_to_linear(c.b)
}

/// WCAG contrast ratio, `1.0..=21.0`, symmetric in its arguments.
pub fn contrast_ratio(a: Srgb, b: Srgb) -> f32 {
    let (l1, l2) = (relative_luminance(a), relative_luminance(b));
    let (lighter, darker) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (lighter + 0.05) / (darker + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn black_on_white_is_21() {
        let black = Srgb::new(0.0, 0.0, 0.0, 1.0);
        let white = Srgb::new(1.0, 1.0, 1.0, 1.0);
        assert!((contrast_ratio(black, white) - 21.0).abs() < 1e-4);
        assert_eq!(contrast_ratio(black, white), contrast_ratio(white, black));
        assert_eq!(contrast_ratio(white, white), 1.0);
    }
}
