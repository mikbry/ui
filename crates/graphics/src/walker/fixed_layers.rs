use super::*;
use mikui_core::components::overlay::{self, Bounds, Layer};

pub(super) fn open(tree: &AppTree, viewport: Rect) -> Vec<Layer> {
    overlay::layers(
        tree,
        Bounds {
            x: viewport.origin.x,
            y: viewport.origin.y,
            width: viewport.size.width,
            height: viewport.size.height,
        },
    )
}

pub(super) fn layout_rect(bounds: Bounds) -> mikui_layout::Rect {
    mikui_layout::Rect::new(
        mikui_layout::Point::new(bounds.x, bounds.y),
        mikui_layout::Size::new(bounds.width, bounds.height),
    )
}

pub(super) fn paint(
    tree: &AppTree,
    layers: &[Layer],
    viewport: Rect,
    ctx: &mut WgpuRenderCtx<'_>,
    layout: &WalkLayout<'_>,
    layouts: &mut Vec<NodeLayout>,
    stats: &mut WalkTraversal<'_>,
) -> Result<(), MikuiError> {
    let visible = viewport.intersect(Rect::new(Point::new(0.0, 0.0), ctx.scene.viewport));
    let foreground = seed_ambient_foreground(ctx.theme);
    let backdrop = ctx.current_background;
    let background = ctx.theme.tokens.card_fill.with_alpha(1.0);
    for layer in layers {
        let Some(node) = tree.get(layer.panel) else {
            continue;
        };
        let Some(rect) = node_rect(layout.geometry, layer.panel) else {
            continue;
        };
        let clipped = rect.intersect(visible);
        if clipped.size.width <= 0.0 || clipped.size.height <= 0.0 {
            continue;
        }
        if layer.modal {
            ctx.hits.clear();
        }
        let alpha = layer.backdrop_alpha.clamp(0.0, 1.0);
        if alpha > 0.0 {
            ctx.scene.quad(Quad {
                rect: visible,
                fill: crate::theme::css_neutral_fill(
                    Color::rgba(0.0, 0.0, 0.0, alpha),
                    backdrop,
                    ctx.blend_space,
                ),
                corner_radii: CornerRadii::all(0.0),
                stroke: None,
            });
        }
        let radii = CornerRadii::all(layer.radius.max(0.0));
        ctx.scene.push_clip(clipped);
        ctx.scene.quad(Quad {
            rect,
            fill: background,
            corner_radii: radii,
            stroke: None,
        });
        ctx.scene.push_clip_rounded(rect, radii);

        let hit_start = ctx.hits.len();
        ctx.current_foreground = foreground;
        ctx.current_background = background;
        ctx.content_x = rect.origin.x;
        ctx.cursor_y = rect.origin.y;
        ctx.resolved_size = Some(rect.size);
        let result = walk_node_or_cached(tree, node, ctx, layout, Some(rect), layouts, None, stats);
        ctx.scene.pop_clip();
        ctx.scene.pop_clip();
        result?;
        for hit in &mut ctx.hits[hit_start..] {
            hit.clip_rect = Some(
                hit.clip_rect
                    .map_or(clipped, |inner| inner.intersect(clipped)),
            );
            if layer.radius > 0.0 {
                let clips = hit.rounded_clip.get_or_insert_with(Default::default);
                Arc::make_mut(clips).push((rect, radii));
            }
        }
    }
    Ok(())
}
