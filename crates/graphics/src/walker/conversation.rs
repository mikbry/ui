//! Slot chrome. The regular walker still paints and hit-tests the leaves.
use super::{
    node_rect, Color, CornerRadii, Point, Primitive, Quad, Rect, Size, Stroke, WalkLayout,
    WgpuRenderCtx,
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
        Some(Slot::Attachment(state, size, _)) => {
            let border = match state {
                AttachmentState::Error => tokens.destructive.with_alpha(0.5),
                AttachmentState::Idle => tokens.muted_foreground,
                _ => tokens.border,
            };
            let radius = if size == AttachmentSize::Xs {
                8.0
            } else {
                12.0
            };
            quad(ctx, rect, tokens.card_fill, radius, Some(border));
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

pub(super) fn text(ctx: &mut WgpuRenderCtx<'_>, node: &Node, rect: Rect, color: Color) -> Color {
    let t = &ctx.theme.tokens;
    let (fill, ink, radius, border) = match node.class.conversation() {
        Some(Slot::BubbleContent(variant)) => match variant {
            BubbleVariant::Default => (t.primary, t.primary_foreground, 12.0, None),
            BubbleVariant::Secondary => (t.secondary, t.secondary_foreground, 12.0, None),
            BubbleVariant::Muted => (t.muted, t.body_foreground, 12.0, None),
            BubbleVariant::Tinted => (
                t.surface.lerp(t.primary, 0.15),
                t.body_foreground,
                12.0,
                None,
            ),
            BubbleVariant::Outline => (t.surface, t.body_foreground, 12.0, Some(t.border)),
            BubbleVariant::Ghost => return color,
            BubbleVariant::Destructive => {
                (t.destructive.with_alpha(0.15), t.destructive, 12.0, None)
            }
        },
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
