//! Avatar chrome, image clipping and passive status decoration.
use mikui_runtime::{AppTree, Node, NodeKind};

use super::{layout_rect_to_wgpu, render_image, NodeLayout, WalkLayout, WgpuRenderCtx};
use crate::types::{CornerRadii, NodeTransform, Point, Quad, Rect, Size, Stroke, Text, TextAlign};

pub(super) fn is_avatar(node: &Node) -> bool {
    has_class(node, "avatar-shaped")
}

fn has_class(node: &Node, name: &str) -> bool {
    node.class
        .raw()
        .split_whitespace()
        .any(|token| token == name)
}

pub(super) fn render(
    node: &Node,
    ctx: &mut WgpuRenderCtx<'_>,
    layout: &WalkLayout<'_>,
    rect: Rect,
    layouts: &mut Vec<NodeLayout>,
) {
    paint(node, ctx, layout, rect, layouts, 0.0);
}

fn paint(
    node: &Node,
    ctx: &mut WgpuRenderCtx<'_>,
    layout: &WalkLayout<'_>,
    mut rect: Rect,
    layouts: &mut Vec<NodeLayout>,
    offset_y: f32,
) {
    rect.origin.y += offset_y;
    let theme = ctx.theme;
    let radius = rect.size.width.min(rect.size.height) / 2.0;
    let radii = CornerRadii::all(radius);
    let count = has_class(node, "avatar-group-count");
    let parent = node.parent.and_then(|id| ctx.tree.get(id));
    let grouped = parent.is_some_and(|parent| has_class(parent, "avatar-group"));
    if grouped {
        circle(ctx, rect.expand(2.0), theme.tokens.surface);
    }
    circle(ctx, rect, theme.tokens.muted);
    let mut badge = None;
    for child in node.children.iter().filter_map(|&id| ctx.tree.get(id)) {
        let Some(mut child_rect) = layout.geometry.get(child.id).map(layout_rect_to_wgpu) else {
            continue;
        };
        child_rect.origin.y += offset_y;
        match &child.kind {
            NodeKind::Image(image) => {
                ctx.scene.push_clip_rounded(rect, radii);
                render_image(child, image, ctx, child_rect, layouts);
                ctx.scene.pop_clip();
            }
            NodeKind::Text(text) => {
                let (size, line_height) = if radius <= 12.0 {
                    (12.0, 16.0)
                } else {
                    (14.0, 20.0)
                };
                let text_rect = Rect::new(
                    Point::new(rect.origin.x, rect.center().y - line_height / 2.0),
                    Size::new(rect.size.width, line_height),
                );
                ctx.scene.text(Text {
                    rect: text_rect,
                    content: text.content.clone(),
                    style: crate::TextStyle {
                        font_size_px: size,
                        line_height_px: line_height,
                        align: TextAlign::Center,
                        color: theme.tokens.muted_foreground,
                        ..theme.body_style()
                    },
                });
                layouts.push(NodeLayout {
                    node: child.id,
                    rect: text_rect,
                });
            }
            NodeKind::Icon(icon) => {
                let inherited = ctx.current_foreground;
                ctx.current_foreground = theme.tokens.muted_foreground;
                super::icon::render_icon(child, &child.resolved, icon, ctx, child_rect, layouts);
                ctx.current_foreground = inherited;
            }
            NodeKind::View(_) if has_class(child, "avatar-badge") => {
                badge = Some((child, child_rect));
            }
            _ => {}
        }
    }
    if !count {
        ctx.scene.quad(Quad {
            rect,
            fill: crate::Color::TRANSPARENT,
            corner_radii: radii,
            stroke: Some(Stroke {
                color: theme.tokens.border,
                width: theme.tokens.spacing.stroke_width_hairline,
            }),
        });
    }
    if let Some((badge, badge_rect)) = badge {
        paint_badge(badge, badge_rect, ctx, layout, layouts, offset_y);
    }
    layouts.push(NodeLayout {
        node: node.id,
        rect,
    });
}

fn circle(ctx: &mut WgpuRenderCtx<'_>, rect: Rect, fill: crate::Color) {
    ctx.scene.quad(Quad {
        rect,
        fill,
        corner_radii: CornerRadii::all(rect.size.width.min(rect.size.height) / 2.0),
        stroke: None,
    });
}

fn paint_badge(
    node: &Node,
    rect: Rect,
    ctx: &mut WgpuRenderCtx<'_>,
    layout: &WalkLayout<'_>,
    layouts: &mut Vec<NodeLayout>,
    offset_y: f32,
) {
    let theme = ctx.theme;
    let fill = if has_class(node, "avatar-badge-success") {
        let light = mikui_color::Oklch::new(0.627, 0.194, 149.214).to_srgb();
        let dark = mikui_color::Oklch::new(0.448, 0.119, 151.328).to_srgb();
        crate::Color::from(light).lerp(dark.into(), theme.tokens.input_idle_fill_opacity)
    } else {
        theme.tokens.primary
    };
    let monochrome = has_class(node, "avatar-badge-monochrome");
    let tone = |color: crate::Color| {
        if monochrome {
            let luma = 0.2126 * color.r + 0.7152 * color.g + 0.0722 * color.b;
            crate::Color::rgba(luma, luma, luma, color.a)
        } else {
            color
        }
    };
    circle(ctx, rect.expand(2.0), theme.tokens.surface);
    circle(ctx, rect, tone(fill));
    if let Some((child, icon)) = badge_icon(ctx.tree, node) {
        if let Some(mut icon_rect) = layout.geometry.get(child.id).map(layout_rect_to_wgpu) {
            icon_rect.origin.y += offset_y;
            let inherited = ctx.current_foreground;
            ctx.current_foreground = tone(theme.tokens.button_default_idle_label);
            super::icon::render_icon(child, &child.resolved, icon, ctx, icon_rect, layouts);
            ctx.current_foreground = inherited;
        }
    }
    layouts.push(NodeLayout {
        node: node.id,
        rect,
    });
}

fn badge_icon<'a>(
    tree: &'a AppTree,
    badge: &Node,
) -> Option<(&'a Node, &'a mikui_runtime::IconProps)> {
    let child = tree.get(*badge.children.first()?)?;
    match &child.kind {
        NodeKind::Icon(icon) => Some((child, icon)),
        _ => None,
    }
}

pub(super) fn render_button_avatar(
    button: &Node,
    ctx: &mut WgpuRenderCtx<'_>,
    layout: &WalkLayout<'_>,
    layouts: &mut Vec<NodeLayout>,
    disabled: bool,
) {
    let Some(avatar) = button
        .children
        .first()
        .and_then(|&id| ctx.tree.get(id))
        .filter(|node| is_avatar(node))
    else {
        return;
    };
    let Some(rect) = layout.geometry.get(avatar.id).map(layout_rect_to_wgpu) else {
        return;
    };
    let opacity = if disabled { 0.5 } else { 1.0 };
    if disabled {
        ctx.scene.push_transform(NodeTransform {
            pivot: rect.origin,
            rotation: 0.0,
            scale: 1.0,
            opacity,
        });
    }
    let offset_y = if !disabled && ctx.armed_node == Some(button.id) {
        1.0
    } else {
        0.0
    };
    paint(avatar, ctx, layout, rect, layouts, offset_y);
    if disabled {
        ctx.scene.pop_transform();
    }
}
