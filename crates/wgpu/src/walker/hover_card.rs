//! Paint after the normal walk, using the final, scrolled trigger hit.
use super::{HitTestEntry, WgpuLeafMeasure};
use crate::bridge::WgpuRenderCtx;
use crate::input_router::{from_core_rect, to_core_rect};
use crate::types::{CornerRadii, Insets, Point, Rect, Size, Text, TextStyle};
use mikui_core::{components::hover_card, geometry};
use mikui_runtime::{AppTree, NodeId};

pub(crate) fn anchor(hits: &[HitTestEntry], trigger: NodeId, viewport: Size) -> Option<Rect> {
    let hit = hits.iter().find(|h| h.node == trigger && !h.disabled)?;
    let mut visible = hit.rect.intersect(Rect::new(Point::new(0., 0.), viewport));
    if let Some(clip) = hit.clip_rect {
        visible = visible.intersect(clip);
    }
    super::trigger_visible(hit, visible).then_some(visible)
}

pub(super) fn paint(tree: &AppTree, ctx: &mut WgpuRenderCtx<'_>, measure: &WgpuLeafMeasure<'_>) {
    let viewport = ctx.scene.viewport;
    let ordinary_hits = ctx.hits.len();
    for index in 0..ordinary_hits {
        let trigger = ctx.hits[index].node;
        if !hover_card::is_hover_card_open(tree, trigger) || !hover_card::enabled(tree, trigger) {
            continue;
        }
        let (Some(anchor), Some(node), Some(content)) = (
            anchor(ctx.hits, trigger, viewport),
            hover_card::content_id_of(tree, trigger),
            hover_card::content(tree, trigger),
        ) else {
            continue;
        };
        let style = TextStyle {
            font_size_px: 14.,
            line_height_px: 20.,
            ..ctx.theme.body_style()
        };
        let width = viewport.width.min(hover_card::WIDTH);
        let pad = 16_f32.min(width / 4.);
        let measured = measure.measure_sized_text(
            content,
            style.font_size_px,
            style.line_height_px,
            style.align,
            Some(width - 2. * pad),
            style.weight,
        );
        let Some(placed) = hover_card::placement(
            to_core_rect(anchor),
            measured.size.height + 2. * pad,
            geometry::Size::new(viewport.width, viewport.height),
        ) else {
            continue;
        };
        let rect = from_core_rect(placed);
        let mut panel = ctx.theme.panel_style();
        panel.padding =
            Insets::all(pad.min(((rect.size.height - style.line_height_px) / 2.).max(0.)));
        panel.corner_radius = 6_f32.min(rect.size.height / 2.).min(width / 2.);
        panel.fill = ctx.theme.tokens.card_fill;
        let inner = crate::components::popover(ctx.scene, rect, panel);
        let corner_radii = CornerRadii::all(panel.corner_radius);
        ctx.scene.push_clip_rounded(rect, corner_radii);
        ctx.scene.text(Text {
            rect: inner,
            content: content.to_owned(),
            style,
        });
        ctx.scene.pop_clip();
        // This is a pointer surface, never a keyboard stop or action.
        ctx.hits.push(HitTestEntry {
            node,
            rect,
            action: None,
            disabled: false,
            corner_radii,
            clip_rect: None,
            value_rect: None,
            rounded_clip: None,
        });
    }
}
