//! Slot chrome. The regular walker still paints and hit-tests the leaves.
use super::{
    node_rect, Color, CornerRadii, HitTestEntry, NodeLayout, Point, Primitive, Quad, Rect, Size,
    Stroke, WalkLayout, WgpuRenderCtx,
};
use mikui_runtime::conversation::{
    AttachmentSize, AttachmentState, BubbleVariant, ConversationSlot as Slot, MarkerVariant,
};
use mikui_runtime::Node;

fn quad(ctx: &mut WgpuRenderCtx<'_>, rect: Rect, fill: Color, radius: f32, border: Option<Color>) {
    let from = ctx.scene.primitives.len();
    ctx.scene.primitives.push(Primitive::Quad(Quad {
        rect,
        fill,
        corner_radii: CornerRadii::all(radius),
        stroke: border.map(|color| Stroke { color, width: 1.0 }),
    }));
    // #1240: the translucent `--border` (an attachment's edge, a marker
    // rule), solved against this quad's fill on this target.
    crate::theme::resolve_border_tokens(
        ctx.scene,
        from,
        ctx.theme,
        ctx.current_background,
        ctx.blend_space,
    );
}

pub(super) fn container(
    ctx: &mut WgpuRenderCtx<'_>,
    node: &Node,
    layout: &WalkLayout<'_>,
    rect: Rect,
) {
    let tokens = &ctx.theme.tokens;
    match node.class.conversation() {
        Some(Slot::Attachment(state, _, _)) => {
            let border = match state {
                AttachmentState::Error => tokens.destructive.with_alpha(0.5),
                AttachmentState::Idle => tokens.muted_foreground,
                _ => tokens.border,
            };
            let fill = ctx
                .tree
                .presentation::<mikui_style::element::HoverFill>(node.id)
                .filter(|_| crate::components::hover::within(ctx.tree, ctx.hovered_node, node.id))
                .map_or(tokens.card_fill, |hover| {
                    // The hover fill replaces the card's own.
                    crate::theme::srgb_over(
                        super::preformatted::color(hover.0, ctx.theme),
                        ctx.current_background,
                    )
                });
            quad(ctx, rect, fill, attachment_radius(Some(node)), Some(border));
        }
        Some(Slot::Marker(variant)) => {
            let color = tokens.border;
            let mut line = |x: f32, y: f32, width: f32| {
                if width > 0.0 {
                    quad(
                        ctx,
                        Rect::new(Point::new(x, y), Size::new(width, 1.0)),
                        color,
                        0.0,
                        None,
                    );
                }
            };
            match variant {
                MarkerVariant::Default => {}
                MarkerVariant::Border => line(
                    rect.origin.x,
                    rect.origin.y + rect.size.height - 1.0,
                    rect.size.width,
                ),
                MarkerVariant::Separator => {
                    let Some(first) = node
                        .children
                        .first()
                        .and_then(|id| node_rect(layout.geometry, *id))
                    else {
                        return;
                    };
                    let width = first.origin.x - rect.origin.x - 12.0;
                    let y = rect.origin.y + rect.size.height / 2.0;
                    line(rect.origin.x, y, width);
                    line(rect.origin.x + rect.size.width - width, y, width);
                }
            }
        }
        Some(Slot::AttachmentMedia { image: false }) => {
            let (fill, radius) = if state(ctx, node) == Some(AttachmentState::Error) {
                (tokens.destructive.with_alpha(0.1), 8.0)
            } else {
                (tokens.muted, 8.0)
            };
            quad(ctx, rect, fill, radius, None);
        }
        _ => {}
    }
}

pub(super) fn is_attachment_group(node: &Node) -> bool {
    node.class.conversation() == Some(Slot::AttachmentGroup) || node.class.scrolls_horizontally()
}

pub(super) fn finish_attachment_group(
    ctx: &mut WgpuRenderCtx<'_>,
    node: &Node,
    rect: Rect,
    first_hit: usize,
) {
    for hit in &mut ctx.hits[first_hit..] {
        hit.clip_rect = Some(hit.clip_rect.map_or(rect, |clip| clip.intersect(rect)));
    }

    if node.class.scrolls_horizontally() {
        return;
    }
    let offset = ctx.scroll_offsets.get(&node.id).copied().unwrap_or(0.0);
    let extent = ctx
        .scroll_content_lens
        .get(&node.id)
        .copied()
        .unwrap_or(rect.size.width);
    let max_fade = (rect.size.width * 0.12).min(40.0);
    let fade = |distance: f32| max_fade * (distance / 96.0).clamp(0.0, 1.0);
    let before = fade(offset);
    let after = fade(extent - rect.size.width - offset);
    let rtl = ctx.tree.direction(node.id) == mikui_runtime::Direction::Rtl;
    let edges = if rtl {
        [after, before]
    } else {
        [before, after]
    };
    for (right, extent) in [(false, edges[0]), (true, edges[1])] {
        if extent <= 0.5 {
            continue;
        }
        let step = extent / 8.0;
        for i in 0..8 {
            let distance = i as f32 * step;
            let x = if right {
                rect.width_end() - distance - step
            } else {
                rect.origin.x + distance
            };
            let strip = Rect::new(
                Point::new(x, rect.origin.y),
                Size::new(step, rect.size.height),
            );
            quad(
                ctx,
                strip,
                ctx.current_background.with_alpha(1.0 - i as f32 / 8.0),
                0.0,
                None,
            );
        }
    }
    if ctx.focused_node == Some(node.id) && extent > rect.size.width {
        quad(
            ctx,
            rect,
            Color::TRANSPARENT,
            4.0,
            Some(ctx.theme.tokens.primary_ring),
        );
    }
}

pub(super) fn trigger(
    ctx: &mut WgpuRenderCtx<'_>,
    node: &Node,
    button: &mikui_runtime::ButtonProps,
    rect: Rect,
    layouts: &mut Vec<NodeLayout>,
) {
    layouts.push(NodeLayout {
        node: node.id,
        rect,
    });
    let parent = node.parent.and_then(|id| ctx.tree.get(id));
    let radius = attachment_radius(parent);
    if ctx.focused_node == Some(node.id) && !button.disabled {
        crate::components::emit_focus_ring_with_radii(
            ctx.scene,
            rect,
            CornerRadii::all(radius),
            crate::components::halo_color(
                ctx.theme
                    .tokens
                    .primary_ring
                    .multiply_alpha(super::FOCUS_RING_HALO_ALPHA),
                ctx.current_background,
                ctx.blend_space,
            ),
        );
    }
    ctx.hits.push(HitTestEntry {
        node: node.id,
        rect,
        action: if button.disabled {
            None
        } else {
            button.on_press
        },
        disabled: button.disabled,
        corner_radii: CornerRadii::all(radius),
        clip_rect: None,
        rounded_clip: None,
        value_rect: None,
        transform: None,
    });
}

fn attachment_radius(node: Option<&Node>) -> f32 {
    if matches!(
        node.and_then(|node| node.class.conversation()),
        Some(Slot::Attachment(_, AttachmentSize::Xs, _))
    ) {
        14.0
    } else {
        18.0
    }
}

pub(super) fn state(ctx: &WgpuRenderCtx<'_>, node: &Node) -> Option<AttachmentState> {
    let mut parent = node.parent.and_then(|id| ctx.tree.get(id));
    while let Some(node) = parent {
        match node.class.conversation()? {
            Slot::Attachment(state, ..) => return Some(state),
            Slot::AttachmentContent => parent = node.parent.and_then(|id| ctx.tree.get(id)),
            _ => break,
        }
    }
    None
}

/// The ink of an attachment media tile, for an icon placed in it that follows
/// the text colour: the destructive token when the attachment failed, the body
/// foreground otherwise (as [`text`] gives the tile's text). `None` when the
/// icon's parent is not a media tile.
pub(super) fn media_ink(ctx: &WgpuRenderCtx<'_>, node: &Node) -> Option<Color> {
    let parent = node.parent.and_then(|id| ctx.tree.get(id))?;
    if parent.class.conversation() != Some(Slot::AttachmentMedia { image: false }) {
        return None;
    }
    let t = &ctx.theme.tokens;
    Some(if state(ctx, parent) == Some(AttachmentState::Error) {
        t.destructive
    } else {
        t.body_foreground
    })
}

pub(super) fn bubble_colors(
    ctx: &WgpuRenderCtx<'_>,
    node: &Node,
) -> Option<(Color, Color, f32, Option<Color>)> {
    let t = &ctx.theme.tokens;
    let rhea = node
        .class
        .raw()
        .split_whitespace()
        .any(|token| token == "bubble-rhea-content");
    let radius = if rhea { 24.0 } else { 12.0 };
    let Some(Slot::BubbleContent(variant)) = node.class.conversation() else {
        return None;
    };
    let (fill, ink, border) = match variant {
        BubbleVariant::Default => (t.primary, t.primary_foreground, None),
        BubbleVariant::Secondary => (t.secondary, t.secondary_foreground, None),
        BubbleVariant::Muted => (t.muted, t.body_foreground, None),
        BubbleVariant::Tinted => (
            super::preformatted::color(
                mikui_style::message_content::bubble(mikui_style::message_content::Tone::Tinted)
                    .surface
                    .fill,
                ctx.theme,
            ),
            t.body_foreground,
            None,
        ),
        BubbleVariant::Outline => (t.surface, t.body_foreground, Some(t.border)),
        BubbleVariant::Ghost => return None,
        BubbleVariant::Destructive => (t.destructive.with_alpha(0.15), t.destructive, None),
    };
    Some((fill, ink, radius, border))
}

/// The bubble surface also provides the inherited colors for composed children.
pub(super) fn bubble_chrome(
    ctx: &mut WgpuRenderCtx<'_>,
    node: &Node,
    rect: Rect,
) -> Option<(Color, Color)> {
    if matches!(node.class.conversation(), Some(Slot::BubbleReactions(..))) {
        let t = &ctx.theme.tokens;
        quad(ctx, rect, t.muted, rect.size.height * 0.5, None);
        return Some((t.muted, t.body_foreground));
    }
    let (fill, ink, radius, border) = bubble_colors(ctx, node)?;
    quad(ctx, rect, fill, radius, border);
    Some((
        super::composite_over(fill, ctx.current_background, ctx.blend_space),
        ink,
    ))
}

pub(super) fn text(ctx: &mut WgpuRenderCtx<'_>, node: &Node, rect: Rect, color: Color) -> Color {
    let t = &ctx.theme.tokens;
    let (fill, ink, radius, border) = match node.class.conversation() {
        Some(Slot::BubbleContent(_)) => {
            let Some(chrome) = bubble_chrome(ctx, node, rect) else {
                return color;
            };
            return chrome.1;
        }
        Some(Slot::MessageAvatar | Slot::BubbleReactions(..)) => {
            (t.muted, t.body_foreground, rect.size.height * 0.5, None)
        }
        Some(Slot::AttachmentMedia { .. }) if state(ctx, node) == Some(AttachmentState::Error) => {
            (t.destructive.with_alpha(0.1), t.destructive, 8.0, None)
        }
        Some(Slot::AttachmentMedia { .. }) => (t.muted, t.body_foreground, 8.0, None),
        Some(Slot::AttachmentDescription) if state(ctx, node) == Some(AttachmentState::Error) => {
            return t.destructive
        }
        Some(Slot::AttachmentTitle)
            if matches!(
                state(ctx, node),
                Some(AttachmentState::Uploading | AttachmentState::Processing)
            ) =>
        {
            return t.muted_foreground
        }
        _ => return color,
    };
    quad(ctx, rect, fill, radius, border);
    ink
}
