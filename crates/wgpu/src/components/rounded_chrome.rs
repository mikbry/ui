use crate::types::{Quad, Scene};

/// Paint chrome with uniform corner radii using the component's legacy quad
/// or the same Slug rounded rectangle and inset border used by Card.
pub(super) fn emit_rounded_chrome(scene: &mut Scene, quad: Quad) {
    #[cfg(not(feature = "slug"))]
    scene.quad(quad);

    #[cfg(feature = "slug")]
    {
        use super::card::{rounded_rect_border_path, rounded_rect_path};
        use crate::types::{PlacedVectorPath, Primitive};

        let rect = quad.rect;
        let width = rect.size.width;
        let height = rect.size.height;
        if !(width.is_finite()
            && width > 0.0
            && height.is_finite()
            && height > 0.0
            && rect.origin.x.is_finite()
            && rect.origin.y.is_finite())
        {
            return;
        }
        let half_short_side = width.min(height) * 0.5;
        let radius = quad.corner_radii.top_left.max(0.0).min(half_short_side);
        let placed = |path, color| PlacedVectorPath {
            path,
            stroke: None,
            stroke_color: color,
            fill_color: Some(color),
            origin_px: [rect.origin.x, rect.origin.y],
            scale_px_per_unit: 1.0,
        };
        if let Some(stroke) = quad.stroke.filter(|stroke| stroke.color.a > 0.0) {
            // Match the quad tessellator's minimum stroke and inset clamp.
            let inset = stroke.width.max(1.0).min(half_short_side);
            let border = rounded_rect_border_path(width, height, radius, inset);
            if quad.fill.a > 0.0 {
                scene.push(Primitive::VectorPathWithBorder {
                    fill: placed(rounded_rect_path(width, height, radius), quad.fill),
                    border,
                    border_color: stroke.color,
                });
            } else {
                scene.vector_path(placed(border, stroke.color));
            }
        } else if quad.fill.a > 0.0 {
            scene.vector_path(placed(rounded_rect_path(width, height, radius), quad.fill));
        }
    }
}
