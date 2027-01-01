//! `scrollbar` — vertical pill-shaped track + thumb.
//!
//! The caller precomputes both rects in the layout pass (so hit-testing
//! matches rendering) and the widget paints the two pills; chrome resolves
//! through [`ScrollbarStyle`].

use crate::scene::{Quad, Scene};
use crate::theme::ScrollbarStyle;
use crate::types::{CornerRadii, Rect};

/// Vertical scrollbar — pill-shaped track + thumb. The caller precomputes
/// both rects (in the layout pass, so hit-testing matches rendering) and
/// the widget paints the pills. With `slug`, visible, supported chrome uses
/// the shared rounded path; invisible or unsupported chrome retains its Quad.
/// Without `slug`, both original Quads are emitted unchanged.
pub fn scrollbar(scene: &mut Scene, track_rect: Rect, thumb_rect: Rect, style: &ScrollbarStyle) {
    emit_chrome(
        scene,
        Quad {
            rect: track_rect,
            fill: style.track_fill,
            corner_radii: CornerRadii::all(track_rect.size.width * 0.5),
            stroke: None,
        },
    );
    emit_chrome(
        scene,
        Quad {
            rect: thumb_rect,
            fill: style.thumb_fill,
            corner_radii: CornerRadii::all(thumb_rect.size.width * 0.5),
            stroke: None,
        },
    );
}

fn emit_chrome(scene: &mut Scene, quad: Quad) {
    // Keep authored invisible paint (including #759's transparent track),
    // and unsupported geometry, in its original position. Decide independently
    // for track and thumb; neither endpoint can suppress the other.
    #[cfg(feature = "slug")]
    if quad.fill.a > 0.0
        && quad.rect.origin.x.is_finite()
        && quad.rect.origin.y.is_finite()
        && quad.rect.size.width.is_finite()
        && quad.rect.size.height.is_finite()
        && quad.rect.size.width > 0.0
        && quad.rect.size.height > 0.0
    {
        super::rounded_chrome::emit_rounded_chrome(scene, quad);
        return;
    }
    scene.quad(quad);
}

#[cfg(test)]
#[path = "scrollbar_chrome_tests.rs"]
mod chrome_tests;

#[cfg(all(test, not(feature = "slug")))]
mod tests {
    use super::*;
    use crate::scene::Primitive;
    use crate::theme::WgpuTheme;
    use crate::types::{Point, Size};

    #[test]
    fn scrollbar_emits_track_and_thumb_quads() {
        let mut scene = Scene::new(Size::new(80.0, 400.0));
        let theme = WgpuTheme::default();
        let track = Rect::new(Point::new(60.0, 0.0), Size::new(8.0, 400.0));
        let thumb = Rect::new(Point::new(60.0, 40.0), Size::new(8.0, 120.0));
        scrollbar(&mut scene, track, thumb, &theme.scrollbar());
        let quads: Vec<_> = scene
            .primitives
            .iter()
            .filter(|p| matches!(p, Primitive::Quad(_)))
            .collect();
        assert_eq!(quads.len(), 2);
    }
}
