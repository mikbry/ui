//! Generic shadcn-aligned `Skeleton` atom (#582) — a static muted
//! placeholder rect (no shimmer/pulse animation, see
//! `mikui_core::components::Skeleton`'s own doc for why).

use crate::theme::WgpuTheme;
use crate::types::{CornerRadii, Quad, Rect, Scene};

/// Emit a skeleton placeholder into `scene` at `rect`.
pub fn skeleton(scene: &mut Scene, rect: Rect, theme: &WgpuTheme) {
    scene.quad(Quad {
        rect,
        fill: theme.tokens.muted,
        corner_radii: CornerRadii::all(6.0),
        stroke: None,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Point, Primitive, Size};

    #[test]
    fn emits_exactly_one_filled_quad() {
        let theme = WgpuTheme::default();
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(100.0, 16.0));
        let mut s = Scene::new(Size::new(200.0, 80.0));
        skeleton(&mut s, rect, &theme);
        let quads: Vec<&Quad> = s
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Quad(q) => Some(q),
                _ => None,
            })
            .collect();
        assert_eq!(quads.len(), 1);
        assert_eq!(quads[0].fill, theme.tokens.muted);
        assert!(quads[0].stroke.is_none());
    }
}
