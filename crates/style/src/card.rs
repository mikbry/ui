//! The Card recipe: the radius of shadcn's `Card` (issue #1270), as plain
//! spec data.
//!
//! This is the pilot for per-component recipes. A recipe is a plain `Copy`
//! struct returned by one style function ([`card`]); a renderer reads its
//! numbers and does its own resolving. Nothing renderer-specific belongs
//! here: no blend-space correction or other painter tuning.
//!
//! What it does not decide yet: colours (fill, foreground stay in
//! [`crate::ColorTokens`]), spacing and typography, states (hover, focus,
//! disabled), theme variants, a way to override a recipe per theme, and the
//! other components.

use crate::element::Radius;
use crate::measured::shadcn_nova::card::ROOT_RADIUS;

/// One CSS `box-shadow` layer: `offset-x offset-y blur spread color`, in
/// logical pixels, with a straight (non-premultiplied) sRGB colour.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShadowLayer {
    pub offset_x: f32,
    pub offset_y: f32,
    /// CSS blur radius (not a standard deviation).
    pub blur: f32,
    /// CSS spread radius; negative shrinks the shadow.
    pub spread: f32,
    /// Straight sRGB `[r, g, b, a]`, each in `0.0..=1.0`.
    pub color: [f32; 4],
}

/// The shape of shadcn's `Card`: its corner radius.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CardRecipe {
    /// Corner radius in logical pixels.
    pub radius: f32,
}

/// shadcn's `Card`, as measured.
pub fn card() -> CardRecipe {
    const RADIUS: f32 = match ROOT_RADIUS {
        Radius::Px(radius) => radius,
        Radius::Full => panic!("the Card's radius is a length"),
    };
    CardRecipe { radius: RADIUS }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_radius_is_rounded_xl() {
        // --radius 0.625rem = 10px; rounded-xl = --radius * 1.4.
        assert_eq!(card().radius, 10.0 * 1.4);
    }
}
