//! `Shadow` emission (#279, #481).
//!
//! `panel`/`glass_panel`/`toast_stack`/`card_elevated`'s only seam for
//! pushing a shadow into the scene. #279 once forked this on the `slug`
//! feature (a `Primitive::Shadow` off `slug`, a stack of `VectorPath`
//! layers on it); #481 round 8 collapsed that fork entirely — every
//! shadow now renders through one analytic signed-distance GPU pipeline
//! (`render::shadow`), regardless of the `slug` feature, so [`emit_shadow`]
//! is just [`Scene::shadow`] by another name. See that pipeline's own
//! module doc for why, and `CHANGELOG.md`'s #481 entry for the five
//! layered-approach bugs (rounds 1, 3, 4, 7) and the one structurally-
//! distinct compositing-seam bug (round 8) that motivated dropping layering
//! altogether in favor of one continuous per-pixel calculation.

use crate::scene::{Scene, Shadow};

/// Maps a CSS `box-shadow` blur and spread onto the shadow painter's falloff
/// (#1270). CSS blurs with a Gaussian of standard deviation `blur / 2`
/// centred on the (spread) edge; the painter ramps linearly from full alpha
/// at its edge to zero over `blur_radius * BLUR_EXTENT_PER_RADIUS`. A ramp
/// with the Gaussian's own slope at the edge is `sigma * sqrt(2 pi)` wide,
/// and centring it on the CSS edge moves the painter's edge in by half that.
/// Feeding the CSS numbers straight through starts the ramp at the edge, so
/// the shadow reads too dark right next to the card and too wide.
pub(crate) fn painter_falloff(css_blur: f32, css_spread: f32) -> (f32, f32) {
    use crate::scene_rules::BLUR_EXTENT_PER_RADIUS;
    let ramp = css_blur.max(0.0) / 2.0 * (2.0 * std::f32::consts::PI).sqrt();
    (ramp / BLUR_EXTENT_PER_RADIUS, css_spread - ramp / 2.0)
}

/// Push `shadow`'s chrome into `scene`. A thin, feature-independent wrapper
/// — kept as its own function (rather than inlining `scene.shadow(shadow)`
/// at each of `panel`/`glass_panel`/`toast_stack`/`card`'s own call sites)
/// so a future renderer-side change to how a shadow reaches the scene has
/// one seam to change, not four.
pub(crate) fn emit_shadow(scene: &mut Scene, shadow: Shadow) {
    scene.shadow(shadow);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Primitive;
    use crate::types::{Color, CornerRadii, Point, Rect, Size};

    #[test]
    fn emit_shadow_pushes_exactly_one_shadow_primitive_unchanged() {
        let shadow = Shadow {
            rect: Rect::new(Point::new(10.0, 10.0), Size::new(60.0, 40.0)),
            blur_radius: 6.0,
            spread: 2.0,
            color: Color::rgba(0.0, 0.0, 0.0, 0.3),
            corner_radii: CornerRadii::all(8.0),
            offset_x: 0.0,
            offset_y: 0.0,
        };
        let mut scene = Scene::new(Size::new(400.0, 400.0));
        emit_shadow(&mut scene, shadow);
        assert_eq!(scene.primitives, vec![Primitive::Shadow(shadow)]);
    }
}
