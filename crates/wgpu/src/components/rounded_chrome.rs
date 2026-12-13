use crate::types::{Quad, Scene};

/// Bounded toast-row / input-box port. Keep the authored Quad when its
/// compositing or coordinate context has not been qualified for this port.
/// Other callers of `emit_rounded_chrome` retain their existing policy.
pub(super) fn emit_input_toast_chrome(scene: &mut Scene, quad: Quad) {
    #[cfg(feature = "slug")]
    if input_toast_supported(scene, quad) {
        emit_rounded_chrome(scene, quad);
        return;
    }
    scene.quad(quad);
}

#[cfg(feature = "slug")]
fn input_toast_supported(scene: &Scene, quad: Quad) -> bool {
    use crate::types::Primitive;

    let rect = quad.rect;
    let Some(stroke) = quad.stroke else {
        return false;
    };
    // Fractional bounds (including tiny nonzero dimensions) retain
    // Quad coverage. Do not repair, round, or discard authored geometry.
    if ![
        rect.origin.x,
        rect.origin.y,
        rect.size.width,
        rect.size.height,
    ]
    .into_iter()
    .all(|v| v.is_finite() && v.fract() == 0.0)
        || rect.size.width <= 0.0
        || rect.size.height <= 0.0
        || !quad.corner_radii.top_left.is_finite()
        || !stroke.width.is_finite()
        || ![quad.fill, stroke.color].into_iter().all(|c| {
            [c.r, c.g, c.b, c.a].into_iter().all(f32::is_finite) && (0.0..=1.0).contains(&c.a)
        })
    {
        return false;
    }
    // Opaque fill supports stroke-over-fill, including toast's translucent
    // border. A transparent input fill is qualified only with an opaque
    // stroke. Partial fills / transparent or translucent input borders keep
    // their combined SDF coverage. Fractional inset widths are unqualified.
    if !(quad.fill.a == 1.0 || (quad.fill.a == 0.0 && stroke.color.a == 1.0))
        || stroke.color.a == 0.0
        || stroke.width.max(1.0).fract() != 0.0
    {
        return false;
    }
    // Preserve the legacy pipeline in active ancestor scopes. In particular,
    // selection partitions and rounded masks must not change coverage. Ignore
    // balanced, already-closed scopes; a preceding editable field is harmless.
    let (mut clips, mut transforms, mut layers) = (0, 0, 0);
    for p in scene.primitives.iter().rev() {
        let depth = match p {
            Primitive::PopClip => {
                clips += 1;
                continue;
            }
            Primitive::PopTransform => {
                transforms += 1;
                continue;
            }
            Primitive::PopLayer => {
                layers += 1;
                continue;
            }
            Primitive::PushClip(_)
            | Primitive::PushClipRounded(_, _)
            | Primitive::PushSelectionPass(_, _) => &mut clips,
            Primitive::PushTransform(_) => &mut transforms,
            Primitive::PushLayer(_) => &mut layers,
            _ => continue,
        };
        if *depth == 0 {
            return false;
        }
        *depth -= 1;
    }
    true
}

/// Use the rounded path for visible, finite bordered chrome at whole-pixel
/// bounds. The analytic Quad preserves its original edge coverage at
/// fractional bounds, where the Slug adapter has shown backend differences.
pub(super) fn emit_whole_pixel_chrome(scene: &mut Scene, quad: Quad) {
    #[cfg(feature = "slug")]
    if let Some(stroke) = quad.stroke {
        let rect = quad.rect;
        if rect.size.width > 0.0
            && rect.size.height > 0.0
            && [
                rect.origin.x,
                rect.origin.y,
                rect.size.width,
                rect.size.height,
            ]
            .into_iter()
            .all(|v| v.is_finite() && v.fract() == 0.0)
            && quad.corner_radii.top_left.is_finite()
            && stroke.width.is_finite()
            && [quad.fill, stroke.color].into_iter().all(|color| {
                [color.r, color.g, color.b, color.a]
                    .into_iter()
                    .all(f32::is_finite)
                    && (0.0..=1.0).contains(&color.a)
            })
            && (quad.fill.a > 0.0 || stroke.color.a > 0.0)
        {
            emit_rounded_chrome(scene, quad);
            return;
        }
    }

    scene.quad(quad);
}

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
