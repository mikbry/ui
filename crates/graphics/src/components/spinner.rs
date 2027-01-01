use std::f32::consts::TAU;

use mikui_core::{components::Spinner, error::MikuiError};
use mikui_runtime::{IconDocument, Node};

use crate::bridge::{WgpuRenderCtx, WgpuRenderOutcome, WgpuRenderable};
use crate::scene::{NodeTransform, Scene};
use crate::types::{Color, Point, Rect, Size};

pub(crate) struct SpinnerRenderer;

impl WgpuRenderable for SpinnerRenderer {
    fn type_name(&self) -> &str {
        Spinner::TYPE_NAME
    }

    fn render(
        &self,
        node: &Node,
        _props: &serde_json::Value,
        ctx: &mut WgpuRenderCtx<'_>,
    ) -> Result<WgpuRenderOutcome, MikuiError> {
        let size = ctx
            .resolved_size
            .unwrap_or(Size::new(Spinner::SIZE, Spinner::SIZE));
        let rect = Rect::new(Point::new(ctx.content_x, ctx.cursor_y), size);
        let style = node.resolved.at_viewport(ctx.viewport_width);
        let color = crate::walker::resolve_text_color(&style, ctx.theme, ctx.current_foreground);
        let glyph = ctx.tree.presentation::<IconDocument>(node.id);
        paint(ctx, rect, color, glyph);
        Ok(WgpuRenderOutcome::ChildrenHandled)
    }
}

/// The measured turn at `elapsed`, in radians. An embedder without a window of
/// ours turns nothing, so the function exists only where a clock calls it.
#[cfg(any(native_shell, target_arch = "wasm32"))]
pub(crate) fn rotation(elapsed: std::time::Duration) -> f32 {
    use mikui_style::measured::shadcn_nova::spinner::ROOT_ANGLE;
    ROOT_ANGLE.value_at(elapsed, 0.0).to_radians()
}

/// `glyph` takes the arc's place. Without `slug` no document is painted, so the
/// arc stays.
pub(crate) fn paint(
    ctx: &mut WgpuRenderCtx<'_>,
    rect: Rect,
    color: Color,
    glyph: Option<&IconDocument>,
) {
    let glyph = glyph.filter(|_| cfg!(feature = "slug"));
    let center = rect.center();
    let unit = rect.size.width.min(rect.size.height) / 24.0;
    if unit > 0.0 && color.a > 0.0 {
        // Record only the built-in renderer's transforms. A replacement
        // registered under the same name owns its own motion.
        #[cfg(native_shell)]
        if let Some(slots) = ctx.registry.animation_slots.borrow_mut().as_mut() {
            let (inner, outer) = match glyph {
                Some(glyph) => glyph_radii(glyph, unit * 24.0),
                None => swept_radii(unit),
            };
            slots.push((
                ctx.scene.primitives.len(),
                crate::app::animation::Motion::Ring { inner, outer },
            ));
        }
        let turn = NodeTransform {
            pivot: center,
            #[cfg(target_arch = "wasm32")]
            rotation: ctx.registry.spinner_rotation,
            #[cfg(not(target_arch = "wasm32"))]
            rotation: 0.0,
            scale: 1.0,
            opacity: 1.0,
        };
        ctx.registry.note_turn(turn, rect);
        ctx.scene.push_transform(turn);
        match glyph {
            Some(glyph) => crate::walker::icon::render_document(glyph, ctx.scene, rect, color),
            None => arc(ctx.scene, center, unit, color),
        }
        ctx.scene.pop_transform();
    }
}

// Loader2 has a 9-unit centerline radius, round caps and a one-fifth gap.
const SWEEP: f32 = TAU * 0.8;
const RADIUS: f32 = 9.0;
#[cfg(feature = "slug")]
const SEGMENTS: usize = 8;

/// Bound the full turn, including the one-unit stroke on either side.
/// Slug's stroke expander samples each quadratic at its midpoint. Each
/// half lies outside the chord joining its endpoints on the circle (the
/// midpoint itself is slightly further out). This also bounds the flattened
/// segments. The tangent control point bounds the outside of the curve.
/// Bitmap samples sit directly on the centerline circle.
#[cfg(native_shell)]
pub(crate) fn swept_radii(unit: f32) -> (f32, f32) {
    #[cfg(feature = "slug")]
    let (inner, outer) = {
        let half_angle = SWEEP / SEGMENTS as f32 / 2.0;
        (RADIUS * (half_angle / 2.0).cos(), RADIUS / half_angle.cos())
    };
    #[cfg(not(feature = "slug"))]
    let (inner, outer) = (RADIUS, RADIUS);
    ((inner - 1.0) * unit, (outer + 1.0) * unit)
}

/// Ink may be anywhere in the glyph's square, so there is no hole. A stroke
/// along an edge reaches past the corners; its whole width covers that.
#[cfg(native_shell)]
fn glyph_radii(glyph: &IconDocument, side: f32) -> (f32, f32) {
    let document = glyph.document();
    let extent = document
        .view_box
        .map(|view| view.width.max(view.height))
        .or_else(|| Some(document.width?.max(document.height?)))
        .filter(|extent| *extent > 0.0);
    let scale = extent.map_or(1.0, |extent| side / extent);
    let stroke = document
        .shapes
        .iter()
        .filter_map(|shape| Some(shape.stroke.as_ref()?.0.width_px))
        .fold(0.0, f32::max);
    (0.0, side * std::f32::consts::FRAC_1_SQRT_2 + stroke * scale)
}

#[cfg(feature = "slug")]
fn arc(scene: &mut Scene, center: Point, unit: f32, color: Color) {
    use crate::scene::PlacedVectorPath;
    use mikui_vector::{Bounds, FillRule, LineCap, PathCommand, Stroke, Vec2, VectorPath};
    use std::sync::{Arc, LazyLock};

    static ARC: LazyLock<Arc<VectorPath>> = LazyLock::new(|| {
        // Slug paths use y-up coordinates. Place each quadratic control
        // point at the intersection of the two endpoint tangents.
        let point = |angle: f32, r: f32| Vec2::new(r * angle.cos(), -r * angle.sin());
        let step = SWEEP / SEGMENTS as f32;
        let mut path = vec![PathCommand::MoveTo(point(0.0, RADIUS))];
        for i in 1..=SEGMENTS {
            let end = step * i as f32;
            path.push(PathCommand::QuadTo {
                control: point(end - step / 2.0, RADIUS / (step / 2.0).cos()),
                to: point(end, RADIUS),
            });
        }
        Arc::new(VectorPath::new(
            path,
            FillRule::NonZero,
            Bounds::new(Vec2::new(-10.0, -10.0), Vec2::new(10.0, 10.0)),
        ))
    });
    scene.vector_path(PlacedVectorPath {
        path: Arc::clone(&ARC),
        stroke: Some(Stroke {
            cap: LineCap::Round,
            ..Stroke::new(2.0)
        }),
        stroke_color: color,
        fill_color: None,
        origin_px: [center.x, center.y],
        scale_px_per_unit: unit,
    });
}

#[cfg(not(feature = "slug"))]
fn arc(scene: &mut Scene, center: Point, unit: f32, color: Color) {
    use crate::scene::Quad;
    use crate::types::CornerRadii;
    // Overlapping round samples trace the same open stroke on the bitmap lane.
    for i in 0..=48 {
        let (sin, cos) = (SWEEP * i as f32 / 48.0).sin_cos();
        let origin = Point::new(
            center.x + unit * (RADIUS * cos - 1.0),
            center.y + unit * (RADIUS * sin - 1.0),
        );
        scene.quad(Quad {
            rect: Rect::new(origin, Size::new(2.0 * unit, 2.0 * unit)),
            corner_radii: CornerRadii::all(unit),
            fill: color,
            stroke: None,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Primitive;

    /// Where the drawn arc starts and ends from its center, y down, and its
    /// stroke width, at one pixel for each unit of the glyph.
    fn drawn() -> ([f32; 2], [f32; 2], f32) {
        let mut scene = Scene {
            viewport: Size::new(24.0, 24.0),
            primitives: Vec::new(),
        };
        let ink = Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        };
        arc(&mut scene, Point::new(0.0, 0.0), 1.0, ink);
        #[cfg(feature = "slug")]
        {
            use mikui_vector::PathCommand;
            let [Primitive::VectorPath(placed)] = &scene.primitives[..] else {
                panic!("one path");
            };
            let commands = &placed.path.commands;
            let (Some(PathCommand::MoveTo(start)), Some(PathCommand::QuadTo { to, .. })) =
                (commands.first(), commands.last())
            else {
                panic!("an open arc");
            };
            // The path's y points up.
            let width = placed.stroke.as_ref().expect("a stroke").width_px;
            ([start.x, -start.y], [to.x, -to.y], width)
        }
        #[cfg(not(feature = "slug"))]
        {
            let (Some(Primitive::Quad(start)), Some(Primitive::Quad(end))) =
                (scene.primitives.first(), scene.primitives.last())
            else {
                panic!("round samples");
            };
            let [start_at, end_at] = [start, end].map(|q| [q.rect.center().x, q.rect.center().y]);
            (start_at, end_at, start.rect.size.width)
        }
    }

    /// The glyph's path is `M21 12a9 9 0 1 1-6.219-8.56` around (12, 12).
    #[test]
    fn the_arc_is_the_path_of_the_glyph() {
        let (start, end, width) = drawn();
        for (ours, glyph) in [
            (start, [21.0 - 12.0, 0.0]),
            (end, [21.0 - 6.219 - 12.0, 12.0 - 8.56 - 12.0]),
        ] {
            for (a, b) in ours.into_iter().zip(glyph) {
                assert!((a - b).abs() < 0.001, "{ours:?} is not {glyph:?}");
            }
        }
        assert_eq!(width, 2.0);
    }
}
