//! The opt-in Nova Badge metrics and painting shared by ordinary badge layouts.

use mikui_runtime::view_geometry::ElementAttributes;
use mikui_runtime::{ButtonDetails, ButtonIconPosition, Direction, Node};
use serde_json::Value;

use crate::bridge::WgpuRenderCtx;
use crate::scene::{Quad, Scene, Stroke, Text};
use crate::tessellation::snap_box;
use crate::theme::recipe_color;
use crate::types::{Color, CornerRadii, FontWeight, Point, Rect, Size, TextAlign, TextStyle};
use crate::walker::button_motion::{self, Paints};
use crate::walker::{icon, HitTestEntry};
use mikui_style::badge::{badge, BadgePalette, BadgeState};
use mikui_style::element::{Inheritable, Underline};
use mikui_style::measured::shadcn_nova::badge as measured;

use super::{composite_over, emit_halo_of, emit_outset, halo_color, BlendSpace};

pub(crate) fn details(props: &Value) -> ButtonDetails {
    props
        .get("details")
        .and_then(|details| serde_json::from_value(details.clone()).ok())
        .unwrap_or_default()
}

/// A `ghost` or `link` Badge changes under the pointer also where it is no link.
pub(crate) fn hovers_without_a_hit(props: &Value) -> bool {
    props["nova"] == true
        && !props["href"].is_string()
        && matches!(props["variant"].as_str(), Some("ghost" | "link"))
}

pub(crate) fn chrome_width(details: &ButtonDetails) -> f32 {
    let recipe = badge();
    (recipe.inset(details.has_start()) + recipe.inset(details.has_end())) as f32
}

pub(crate) fn paint(
    ctx: &mut WgpuRenderCtx<'_>,
    node: &Node,
    props: &Value,
    rect: Rect,
    label: &str,
) {
    let details = details(props);
    let link = props["href"].is_string();
    let passive = hovers_without_a_hit(props);
    let hover = ctx.hovered_node == Some(node.id)
        || passive && ctx.registry.passive.borrow().hovered == Some(node.id);
    let focus = link && ctx.focused_node == Some(node.id);
    let invalid = ctx
        .tree
        .presentation::<ElementAttributes>(node.id)
        .is_some_and(|all| {
            all.0
                .iter()
                .any(|(name, value)| *name == "aria-invalid" && value == "true")
        });
    let tokens = &ctx.theme.tokens;
    let dark = tokens.input_idle_fill_opacity > 0.0;
    let recipe = badge();
    let variant = props["variant"].as_str().unwrap_or("default");
    let palette = props
        .get("palette")
        .and_then(|value| serde_json::from_value::<BadgePalette>(value.clone()).ok());
    let state = BadgeState {
        linked: link,
        hovered: hover,
        invalid,
        focused: focus,
    };
    let paint = recipe.paint(variant, dark, state, palette);
    // The CSS paints of this state, before anything is composited.
    let wanted = Paints {
        fill: recipe_color(paint.fill, tokens),
        border: recipe_color(paint.border, tokens),
        // A ghost badge has no text colour of its own.
        label: match paint.text {
            Inheritable::Own(color) => recipe_color(color, tokens),
            Inheritable::Inherited => ctx.current_foreground,
        },
        ring: recipe_color(paint.ring, tokens),
        ring_width: paint.ring_width,
    };
    let shown = {
        let mut motion = ctx.registry.transitions.borrow_mut();
        let timing = if link {
            &measured::LINK_TRANSITION
        } else {
            &measured::ROOT_TRANSITION
        };
        button_motion::paints(&mut motion, ctx.tree, node.id, timing, wanted)
    };
    let mut fill = shown.fill.unwrap_or(wanted.fill);
    // A translucent fill is mixed with the ground as CSS mixes it.
    if fill.a > 0.0 && fill.a < 1.0 {
        fill = composite_over(fill, ctx.current_background, BlendSpace::SrgbDirect);
    }
    let mut edge = shown.border.unwrap_or(wanted.border);
    if focus {
        // The browser's ring of a focused link also paints the border, in its
        // `outline-color`: that of a valid link's ring, invalid or not.
        let valid = BadgeState {
            invalid: false,
            ..state
        };
        let tint = recipe_color(recipe.paint("default", dark, valid, None).ring, tokens);
        edge = composite_over(tint, edge, BlendSpace::SrgbDirect);
    }
    // A translucent border that moves, or that the outline painted, is mixed with
    // its fill here: the linear canvas's mix of a grey over a colour is off.
    if (focus || shown.border.is_some()) && fill.a >= 1.0 && edge.a > 0.0 && edge.a < 1.0 {
        edge = composite_over(edge, fill, BlendSpace::SrgbDirect);
    }
    // A badge that fades as a group is mixed as CSS mixes it, from its CSS colours.
    let grouped = crate::fade::dims_as_group(
        ctx.tree,
        node.id,
        node.transform.opacity,
        ctx.current_background,
    );
    let space = if grouped {
        BlendSpace::SrgbDirect
    } else {
        ctx.blend_space
    };
    // The border lies over the badge's own fill.
    let border = crate::theme::stroke_for_blend_space(edge, fill, ctx.current_background, space);
    let text = shown.label.unwrap_or(wanted.label);
    let radius = recipe.radius_px(ctx.theme.tokens.spacing.radius_relaxed);
    let corner_radii = CornerRadii::all(radius);
    // A browser paints a box on whole device pixels, with or without a border.
    let ratio = ctx.registry.device_pixel_ratio;
    let boxed = snap_box(rect, ratio, ratio).unwrap_or(rect);
    ctx.scene.quad(Quad {
        rect: boxed,
        fill,
        corner_radii,
        stroke: (border.a > 0.0).then_some(Stroke {
            color: border,
            width: recipe.border as f32,
        }),
    });
    let rtl = ctx.tree.direction(node.id) == Direction::Rtl;
    let leading = recipe.inset(details.has_start()) as f32;
    let trailing = recipe.inset(details.has_end()) as f32;
    let line_height = recipe.line_height as f32;
    let label_rect = Rect::new(
        Point::new(
            rect.origin.x + if rtl { trailing } else { leading },
            rect.center().y - line_height * 0.5,
        ),
        Size::new((rect.size.width - leading - trailing).max(0.0), line_height),
    );
    super::underline::label(
        ctx,
        Text {
            rect: label_rect,
            content: label.to_owned(),
            style: TextStyle {
                font_size_px: recipe.font_size as f32,
                line_height_px: line_height,
                color: text,
                align: TextAlign::Center,
                weight: FontWeight::Medium,
                ..ctx.theme.body_style()
            },
        },
        paint
            .underline
            .then(|| Underline::offset(recipe.underline_offset as f32)),
    );
    for (position, icon) in [
        (ButtonIconPosition::Start, details.leading_icon),
        (ButtonIconPosition::End, details.trailing_icon),
    ] {
        let left = (position == ButtonIconPosition::Start) != rtl;
        let inset = (recipe.border + recipe.icon_padding) as f32;
        let icon_size = recipe.icon as f32;
        let x = if left {
            rect.origin.x + inset
        } else {
            rect.width_end() - inset - icon_size
        };
        let bounds = Rect::new(
            Point::new(x, rect.center().y - icon_size * 0.5),
            Size::new(icon_size, icon_size),
        );
        if details.loading == Some(position) {
            super::spinner::paint(ctx, bounds, text, None);
        } else if let Some(icon) = &icon {
            icon::render_document(icon, ctx.scene, bounds, text);
        }
    }
    if shown.ring_width > 0.0 && shown.ring.a > 0.0 {
        let ring = halo_color(shown.ring, ctx.current_background, space);
        emit_halo_of(ctx.scene, boxed, corner_radii, shown.ring_width, 0.0, ring);
    }
    if focus {
        outline(ctx.scene, boxed, radius, dark);
    }
    if passive {
        let entry = crate::passive_hover::entry(node.id, rect, corner_radii);
        ctx.hits.push(entry);
    } else if link {
        ctx.hits.push(HitTestEntry {
            node: node.id,
            rect,
            action: None,
            disabled: false,
            corner_radii,
            clip_rect: None,
            value_rect: None,
            transform: None,
            rounded_clip: None,
        });
    }
}

/// The browser's own ring of a focused link, drawn over the shadow ring: a grey
/// line against the box and a contrasting one outside it. The colours are read
/// from the reference's pixels, the same for every variant, invalid or not.
fn outline(scene: &mut Scene, rect: Rect, radius: f32, dark: bool) {
    let grey = |byte: u8| {
        let v = f32::from(byte) / 255.0;
        Color::rgb(v, v, v)
    };
    let (inner, outer) = if dark { (66, 16) } else { (208, 255) };
    let recipe = badge();
    let width = recipe.outline_width as f32;
    let offset = recipe.outline_offset as f32;
    for (outset, color) in [(offset, inner), (offset + width, outer)] {
        let radii = CornerRadii::all(radius);
        emit_outset(scene, rect, radii, outset, width, grey(color));
    }
}
