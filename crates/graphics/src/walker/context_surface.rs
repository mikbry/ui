//! Context-menu trigger chrome for a focusable scene surface.
use super::WgpuRenderCtx;
use crate::{
    types::{CornerRadii, Point, Rect, Size, TextAlign},
    HitTestEntry, NodeLayout, TextStyle,
};
use mikui_runtime::Node;

pub(super) fn paint(
    node: &Node,
    props: &serde_json::Value,
    ctx: &mut WgpuRenderCtx<'_>,
    rect: Rect,
    layouts: &mut Vec<NodeLayout>,
) {
    let theme = ctx.theme;
    let disabled = props["disabled"] == true;
    let radius = theme.tokens.spacing.radius_card;
    super::dashed_border::paint(
        ctx,
        rect,
        radius,
        theme.tokens.spacing.stroke_width_hairline,
        theme.tokens.border,
    );
    let focused = ctx.focused_node == Some(node.id) && !disabled;
    if focused {
        crate::components::emit_focus_ring_with_radii(
            ctx.scene,
            rect,
            CornerRadii::all(radius),
            crate::components::halo_color(
                theme.tokens.primary_ring.multiply_alpha(0.5),
                ctx.current_background,
                ctx.blend_space,
            ),
        );
    }
    let label = props["label"].as_str().unwrap_or_default();
    crate::components::label(
        ctx.scene,
        Rect::new(
            Point::new(rect.origin.x, rect.center().y - 10.0),
            Size::new(rect.size.width, 20.0),
        ),
        label,
        TextStyle {
            font_size_px: 14.0,
            line_height_px: 20.0,
            align: TextAlign::Center,
            ..theme.body_style()
        },
    );
    layouts.push(NodeLayout {
        node: node.id,
        rect,
    });
    ctx.hits.push(HitTestEntry {
        rect,
        node: node.id,
        action: None,
        disabled,
        corner_radii: CornerRadii::all(radius),
        clip_rect: None,
        rounded_clip: None,
        value_rect: None,
        transform: None,
    });
}
