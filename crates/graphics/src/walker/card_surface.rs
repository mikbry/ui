//! What a Card's box is painted with, what a popover's body is and how a
//! Card's cover image is rounded.

use mikui_runtime::{AppTree, Node, NodeKind};
use mikui_style::element::Radius;
use mikui_style::measured::shadcn_nova::card::{COVER_RADIUS, ROOT_SHADOWS};

use super::{preformatted, resolve_card_colors, WgpuRenderCtx};
use crate::components::card_border;
use crate::scene::{Primitive, Scene};
use crate::theme::{
    card_shadow_for_blend_space, elevation_shadow_color, stroke_for_blend_space, CardStyle,
    ShadowStyle,
};
use crate::types::{Color, CornerRadii, Rect};

/// A popover's body keeps the shadow the Card had before its ring.
const POPOVER_SHADOW: [ShadowStyle; 2] = [shadow_layer(3.0, 0.0), shadow_layer(2.0, -1.0)];

const fn shadow_layer(blur_radius: f32, spread: f32) -> ShadowStyle {
    ShadowStyle {
        color: Color::rgba(0.0, 0.0, 0.0, 0.1),
        blur_radius,
        spread,
        offset_x: 0.0,
        offset_y: 1.0,
    }
}

pub(super) struct Surface {
    /// Its stroke is still the CSS colour.
    pub style: CardStyle,
    pub foreground: Color,
    pub ring: Option<Color>,
}

impl Surface {
    pub(super) fn card(node: &mikui_runtime::Node, ctx: &WgpuRenderCtx<'_>) -> Self {
        let (style, foreground) = resolve(node, ctx);
        // The ring lies on what is behind the card, not on the card.
        let ring = stroke_for_blend_space(
            preformatted::color(ROOT_SHADOWS[0].color, ctx.theme),
            Color::TRANSPARENT,
            ctx.current_background,
            ctx.blend_space,
        );
        Self {
            style,
            foreground,
            ring: Some(ring),
        }
    }

    /// An inner border and a shadow, no ring.
    pub(super) fn popover_body(node: &mikui_runtime::Node, ctx: &WgpuRenderCtx<'_>) -> Self {
        let (style, foreground) = resolve(node, ctx);
        let layers = POPOVER_SHADOW.map(|layer| ShadowStyle {
            color: elevation_shadow_color(ctx.theme.tokens.surface, layer.color.a),
            ..layer
        });
        let bordered = ctx.theme.card();
        Self {
            style: CardStyle {
                stroke: bordered.stroke,
                stroke_width: bordered.stroke_width,
                shadow: Some(card_shadow_for_blend_space(
                    layers,
                    ctx.current_background,
                    ctx.blend_space,
                )),
                ..style
            },
            foreground,
            ring: None,
        }
    }
}

/// #382: the hover-aware fill and foreground.
fn resolve(node: &mikui_runtime::Node, ctx: &WgpuRenderCtx<'_>) -> (CardStyle, Color) {
    resolve_card_colors(
        ctx.theme,
        &node.resolved,
        ctx.hovered_node == Some(node.id),
        ctx.current_background,
        ctx.blend_space,
    )
}

/// The Card's ring: its measured shadow, which is a spread alone, painted as a
/// band just outside `rect`. Not a shadow primitive, whose density would change
/// the colour.
pub(super) fn paint_ring(scene: &mut Scene, rect: Rect, radius: f32, color: Color) {
    let width = ROOT_SHADOWS[0].spread;
    card_border(
        scene,
        rect.expand(width),
        CardStyle {
            fill: Color::TRANSPARENT,
            stroke: color,
            stroke_width: width,
            corner_radius: radius + width,
            shadow: None,
        },
    );
}

/// A Card with a cover does not cache its children: what a cover looks like
/// follows the Card's class and child order, which revise no child.
pub(super) fn has_cover(node: &Node) -> bool {
    matches!(node.kind, NodeKind::Card(_))
        && node
            .class
            .raw()
            .split_whitespace()
            .any(|class| class == "card-has-cover")
}

/// A cover is the first child of such a Card, or the own image of an
/// `AspectRatio` which is that child.
fn is_cover(tree: &AppTree, image: &Node) -> bool {
    let parent = |node: &Node| node.parent.and_then(|id| tree.get(id));
    let first = |of: &Node, node: &Node| of.children.first() == Some(&node.id);
    let slot = match parent(image) {
        Some(frame)
            if matches!(&frame.kind, NodeKind::View(p) if p.aspect_ratio.is_some())
                && first(frame, image) =>
        {
            frame
        }
        _ => image,
    };
    parent(slot).is_some_and(|card| has_cover(card) && first(card, slot))
}

/// Give a cover the measured corners, unless its caller rounds it. `image` has
/// just been painted.
pub(super) fn round_cover(scene: &mut Scene, tree: &AppTree, image: &Node) {
    if image.resolved.rounded_lg || image.resolved.rounded_full || !is_cover(tree, image) {
        return;
    }
    if let Some(Primitive::Image(placed)) = scene.primitives.last_mut() {
        let px = |radius| match radius {
            Radius::Px(px) => px,
            Radius::Full => placed.rect.size.width.min(placed.rect.size.height) / 2.0,
        };
        placed.corner_radii = CornerRadii {
            top_left: px(COVER_RADIUS.top_left),
            top_right: px(COVER_RADIUS.top_right),
            bottom_right: px(COVER_RADIUS.bottom_right),
            bottom_left: px(COVER_RADIUS.bottom_left),
        };
    }
}
