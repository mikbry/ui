//! The Card recipe: the radius and elevation shadow of shadcn's `Card`
//! (issue #1270), as plain spec data.
//!
//! This is the pilot for per-component recipes. A recipe is a plain `Copy`
//! struct returned by one style function ([`card`]); a renderer reads its
//! numbers and does its own resolving. Nothing renderer-specific belongs
//! here: no blend-space correction, no blur-extent or falloff tuning, no
//! tonal overlay for a dark surface. The values are the CSS ones.
//!
//! What it does not decide yet: colours (fill, border, foreground stay in
//! [`crate::ColorTokens`]), spacing and typography, states (hover, focus,
//! disabled), theme variants (the dark theme reuses the same shadow data),
//! a way to override a recipe per theme, and the other components.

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

/// The shape of shadcn's `Card`: corner radius and elevation shadow.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CardRecipe {
    /// Corner radius in logical pixels.
    pub radius: f32,
    /// Elevation shadow layers, in CSS order.
    pub shadow: [ShadowLayer; 2],
}

/// shadcn's `Card` (`rounded-xl shadow-sm`), pinned in
/// `examples/shadcn-parity/tokens.css`.
///
/// - `rounded-xl` is `--radius * 1.4` with `--radius: 0.625rem` (10 px at a
///   16 px root), so 14 px.
/// - `shadow-sm` is Tailwind v4's
///   `0 1px 3px 0 rgb(0 0 0 / 0.1), 0 1px 2px -1px rgb(0 0 0 / 0.1)`.
pub fn card() -> CardRecipe {
    const BLACK_10: [f32; 4] = [0.0, 0.0, 0.0, 0.1];
    CardRecipe {
        radius: 14.0,
        shadow: [
            ShadowLayer {
                offset_x: 0.0,
                offset_y: 1.0,
                blur: 3.0,
                spread: 0.0,
                color: BLACK_10,
            },
            ShadowLayer {
                offset_x: 0.0,
                offset_y: 1.0,
                blur: 2.0,
                spread: -1.0,
                color: BLACK_10,
            },
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_radius_is_rounded_xl() {
        // --radius 0.625rem = 10px; rounded-xl = --radius * 1.4.
        assert_eq!(card().radius, 10.0 * 1.4);
    }

    #[test]
    fn card_shadow_is_tailwind_shadow_sm() {
        let [a, b] = card().shadow;
        assert_eq!(
            (a.offset_x, a.offset_y, a.blur, a.spread, a.color),
            (0.0, 1.0, 3.0, 0.0, [0.0, 0.0, 0.0, 0.1])
        );
        assert_eq!(
            (b.offset_x, b.offset_y, b.blur, b.spread, b.color),
            (0.0, 1.0, 2.0, -1.0, [0.0, 0.0, 0.0, 0.1])
        );
    }
}
