//! The straight-alpha [`Color`] value type. Moved from `mikui-svg` (#1250); the
//! `parse_color` text parser stays in `mikui-svg`.

/// A straight-alpha color in `[0.0, 1.0]` per channel, matching the
/// convention `mikui_graphics::types::Color` already uses for its RGBA fields
/// (this crate does not depend on `mikui-graphics`, so it defines its own).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const BLACK: Self = Self {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    };

    /// Return this color with its alpha multiplied by `opacity`, clamped to
    /// `[0, 1]`. Used to fold an element's/group's accumulated `opacity`
    /// into a resolved paint color.
    pub fn with_opacity_multiplied(self, opacity: f32) -> Self {
        Self {
            a: (self.a * opacity.clamp(0.0, 1.0)).clamp(0.0, 1.0),
            ..self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opacity_multiplies_alpha_and_clamps() {
        let c = Color::BLACK.with_opacity_multiplied(0.5);
        assert_eq!(c.a, 0.5);
        let c2 = Color::BLACK.with_opacity_multiplied(2.0);
        assert_eq!(c2.a, 1.0);
    }
}
