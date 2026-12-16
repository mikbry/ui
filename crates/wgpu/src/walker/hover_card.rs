//! Paint after the normal walk, using the final, scrolled trigger hit.
use super::{HitTestEntry, NodeLayout, WgpuLeafMeasure};
use crate::bridge::WgpuRenderCtx;
use crate::components::ScrollAreaViewport;
use crate::input_router::{from_core_rect, to_core_rect};
use crate::types::{
    rect_contains, ActiveTransform, CornerRadii, Insets, NodeTransform, Point, Rect, Size, Text,
    TextStyle,
};
use mikui_core::{components::hover_card, geometry};
use mikui_runtime::{AppTree, NodeId};
use std::collections::HashMap;

pub(crate) fn anchor(hits: &[HitTestEntry], trigger: NodeId, viewport: Size) -> Option<Rect> {
    let hit = hits.iter().find(|h| h.node == trigger && !h.disabled)?;
    let mut visible = hit.rect.intersect(Rect::new(Point::new(0., 0.), viewport));
    if let Some(clip) = hit.clip_rect {
        visible = visible.intersect(clip);
    }
    super::trigger_visible(hit, visible).then_some(visible)
}

/// A node's own transform scopes bracket its whole dispatch, so a trigger inside a transformed ancestor is painted somewhere its
/// layout hit does not describe. `true` when the trigger or any ancestor carries a non-identity transform.
pub(crate) fn is_transformed(tree: &AppTree, trigger: NodeId) -> bool {
    let mut current = Some(trigger);
    while let Some(id) = current {
        let Some(node) = tree.get(id) else { break };
        if !node.transform.is_identity() {
            return true;
        }
        current = node.parent;
    }
    false
}

/// The trigger's visible rectangle in viewport space. Untransformed triggers keep the existing hit and clip geometry. Under a
/// transformed ancestor, the trigger rect and each enclosing `ScrollArea` viewport are carried through the same composed
/// transforms the scene paints with (pivot: the node's own laid-out center; the root's: the viewport center), then intersected with
/// the viewport. A rotation is bounded by its axis-aligned box, as for scene clips. Other clips recorded on the hit (such as a
/// sidebar panel) are in layout space and are not applied to a transformed trigger.
pub(crate) fn anchor_in_viewport(
    tree: &AppTree,
    hits: &[HitTestEntry],
    layouts: &[NodeLayout],
    scroll_viewports: &HashMap<NodeId, ScrollAreaViewport>,
    trigger: NodeId,
    viewport: Size,
) -> Option<Rect> {
    if !is_transformed(tree, trigger) {
        return anchor(hits, trigger, viewport);
    }
    let hit = hits.iter().find(|h| h.node == trigger && !h.disabled)?;
    let mut chain = Vec::new();
    let mut current = Some(trigger);
    while let Some(id) = current {
        chain.push(id);
        current = tree.get(id).and_then(|node| node.parent);
    }
    let screen = Rect::new(Point::new(0., 0.), viewport);
    let mut active = ActiveTransform::IDENTITY;
    let mut visible_clip = screen;
    for id in chain.into_iter().rev() {
        let Some(node) = tree.get(id) else { continue };
        if !node.transform.is_identity() {
            let pivot = if id == tree.root() {
                Some(screen.center())
            } else {
                layouts
                    .iter()
                    .find(|l| l.node == id)
                    .map(|l| l.rect.center())
            };
            if let Some(pivot) = pivot {
                active = active.compose_local(NodeTransform {
                    pivot,
                    rotation: node.transform.rotation,
                    scale: node.transform.scale,
                    opacity: node.transform.opacity,
                });
            }
        }
        if let Some(area) = scroll_viewports.get(&id) {
            visible_clip = visible_clip.intersect(active.affine.transform_rect_bounds(area.rect));
        }
    }
    let visible = active
        .affine
        .transform_rect_bounds(hit.rect)
        .intersect(visible_clip);
    (visible.size.width > 0. && visible.size.height > 0.).then_some(visible)
}

/// The transformed trigger the cursor is over, by its viewport-space rectangle. Untransformed triggers are found by the ordinary
/// hit test; a transformed one is hit where it is painted, never where its layout rectangle is.
pub(crate) fn transformed_trigger_at(
    tree: &AppTree,
    hits: &[HitTestEntry],
    layouts: &[NodeLayout],
    scroll_viewports: &HashMap<NodeId, ScrollAreaViewport>,
    viewport: Size,
    cursor: Point,
) -> Option<NodeId> {
    hover_card::all_trigger_ids(tree).into_iter().find(|&id| {
        is_transformed(tree, id)
            && anchor_in_viewport(tree, hits, layouts, scroll_viewports, id, viewport)
                .is_some_and(|rect| rect_contains(rect, cursor))
    })
}

pub(super) fn paint(
    tree: &AppTree,
    ctx: &mut WgpuRenderCtx<'_>,
    measure: &WgpuLeafMeasure<'_>,
    layouts: &[NodeLayout],
    scroll_viewports: &HashMap<NodeId, ScrollAreaViewport>,
) {
    let viewport = ctx.scene.viewport;
    let ordinary_hits = ctx.hits.len();
    for index in 0..ordinary_hits {
        let trigger = ctx.hits[index].node;
        if !hover_card::is_hover_card_open(tree, trigger) || !hover_card::enabled(tree, trigger) {
            continue;
        }
        let (Some(anchor), Some(node), Some(content)) = (
            anchor_in_viewport(tree, ctx.hits, layouts, scroll_viewports, trigger, viewport),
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
