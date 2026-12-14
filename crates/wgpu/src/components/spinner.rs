use std::f32::consts::TAU;

use mikui_core::{components::Spinner, error::MikuiError};
use mikui_runtime::Node;

use crate::bridge::{WgpuRenderCtx, WgpuRenderOutcome, WgpuRenderable};
use crate::types::{Color, NodeTransform, Point, Rect, Scene, Size};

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
        let center = Rect::new(Point::new(ctx.content_x, ctx.cursor_y), size).center();
        let unit = size.width.min(size.height) / 24.0;
        let style = node.resolved.at_viewport(ctx.viewport_width);
        let color = crate::walker::resolve_text_color(&style, ctx.theme, ctx.current_foreground);
        if unit > 0.0 && color.a > 0.0 {
            // Record only the built-in renderer's transforms. A replacement
            // registered under the same name owns its own motion.
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(slots) = ctx.registry.spinner_slots.borrow_mut().as_mut() {
                if visible(ctx, node, center, 10.0 * unit) {
                    slots.push(ctx.scene.primitives.len());
                }
            }
            ctx.scene.push_transform(NodeTransform {
                pivot: center,
                rotation: 0.0,
                scale: 1.0,
                opacity: 1.0,
            });
            arc(ctx.scene, center, unit, color);
            ctx.scene.pop_transform();
        }
        Ok(WgpuRenderOutcome::ChildrenHandled)
    }
}

// Hidden subtrees are already skipped by the walker. Also drop frame demand
// for transparent ancestors and indicators scrolled out of their viewports.
#[cfg(not(target_arch = "wasm32"))]
fn visible(ctx: &WgpuRenderCtx<'_>, node: &Node, center: Point, radius: f32) -> bool {
    let mut bounds = Rect::new(
        Point::new(center.x - radius, center.y - radius),
        Size::new(2.0 * radius, 2.0 * radius),
    );
    let mut ancestor = Some(node);
    while let Some(current) = ancestor {
        if current.transform.opacity == 0.0 || current.transform.scale == 0.0 {
            return false;
        }
        if let Some(clip) = ctx.scroll_viewports.get(&current.id) {
            bounds = bounds.intersect(clip.rect);
        }
        ancestor = current.parent.and_then(|id| ctx.tree.get(id));
    }
    let clipped = bounds.intersect(Rect::new(Point::new(0.0, 0.0), ctx.scene.viewport));
    clipped.size.width > 0.0 && clipped.size.height > 0.0
}

// Loader2 has a 9-unit centerline radius, round caps and a one-fifth gap.
const SWEEP: f32 = TAU * 0.8;

#[cfg(feature = "slug")]
fn arc(scene: &mut Scene, center: Point, unit: f32, color: Color) {
    use crate::types::PlacedVectorPath;
    use mikui_vector2d_wgpu::{Bounds, FillRule, LineCap, PathCommand, Stroke, Vec2, VectorPath};
    use std::sync::{Arc, LazyLock};

    static ARC: LazyLock<Arc<VectorPath>> = LazyLock::new(|| {
        // Slug paths use y-up coordinates. Place each quadratic control
        // point at the intersection of the two endpoint tangents.
        let point = |angle: f32, r: f32| Vec2::new(r * angle.cos(), -r * angle.sin());
        let step = SWEEP / 8.0;
        let mut path = vec![PathCommand::MoveTo(point(0.0, 9.0))];
        for i in 1..=8 {
            let end = step * i as f32;
            path.push(PathCommand::QuadTo {
                control: point(end - step / 2.0, 9.0 / (step / 2.0).cos()),
                to: point(end, 9.0),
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
    use crate::types::{CornerRadii, Quad};
    // Overlapping round samples trace the same open stroke on the bitmap lane.
    for i in 0..=48 {
        let (sin, cos) = (SWEEP * i as f32 / 48.0).sin_cos();
        let origin = Point::new(
            center.x + unit * (9.0 * cos - 1.0),
            center.y + unit * (9.0 * sin - 1.0),
        );
        scene.quad(Quad {
            rect: Rect::new(origin, Size::new(2.0 * unit, 2.0 * unit)),
            corner_radii: CornerRadii::all(unit),
            fill: color,
            stroke: None,
        });
    }
}
