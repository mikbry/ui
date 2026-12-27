use crate::{
    bridge::{WgpuRenderCtx, WgpuRenderOutcome, WgpuRenderable},
    types::{
        Color, CornerRadii, FontWeight, Insets, Point, Quad, Rect, Size, Stroke, TextAlign,
        TextStyle,
    },
    walker::HitTestEntry,
};
use mikui_core::{components::toggle_group, error::MikuiError};
use mikui_runtime::Node;
use mikui_text::{FontId, TextSystem};
use serde_json::Value;

pub(crate) fn measure(props: &Value, system: &dyn TextSystem, font: Option<FontId>) -> Size {
    let label = props["label"].as_str().unwrap_or_default();
    let width =
        super::measure_label_width(system, font.unwrap_or(FontId::BITMAP), 14.0, 20.0, label);
    Size::new((width.ceil() + 24.0).max(36.0), 36.0)
}

pub(crate) struct ToggleRenderer(pub &'static str);

impl WgpuRenderable for ToggleRenderer {
    fn type_name(&self) -> &str {
        self.0
    }

    fn container_insets(&self, _: &Node, _: &Value) -> Option<Insets> {
        (self.0 == "toggle_group").then(|| Insets::all(0.0))
    }

    fn render(
        &self,
        node: &Node,
        props: &Value,
        ctx: &mut WgpuRenderCtx<'_>,
    ) -> Result<WgpuRenderOutcome, MikuiError> {
        if self.0 == "toggle_group" {
            return Ok(WgpuRenderOutcome::RecurseChildren);
        }
        let size = ctx
            .resolved_size
            .unwrap_or_else(|| measure(props, ctx.text_system, ctx.slug_font_id));
        let rect = Rect::new(Point::new(ctx.content_x, ctx.cursor_y), size);
        let disabled = !toggle_group::enabled(ctx.tree, node.id);
        let active = props["pressed"] == true;
        let tokens = &ctx.theme.tokens;
        let radius = tokens.spacing.radius_tight;
        let mut corners = CornerRadii::all(radius);
        if let Some(parent) = toggle_group::group(ctx.tree, node.id).and_then(|id| ctx.tree.get(id))
        {
            if parent.children.first() != Some(&node.id) {
                corners.top_left = 0.0;
                corners.bottom_left = 0.0;
            }
            if parent.children.last() != Some(&node.id) {
                corners.top_right = 0.0;
                corners.bottom_right = 0.0;
            }
        }
        let alpha = if disabled { 0.5 } else { 1.0 };
        let armed = ctx.armed_node == Some(node.id) && !disabled;
        if active || armed || (!disabled && ctx.hovered_node == Some(node.id)) {
            let fill = if armed {
                tokens.primary_ring
            } else if active {
                tokens.accent
            } else {
                tokens.muted
            };
            super::rounded_chrome::emit_rounded_chrome(
                ctx.scene,
                Quad {
                    rect,
                    fill: fill.multiply_alpha(alpha),
                    corner_radii: corners,
                    stroke: None,
                },
            );
        }
        let color = if active {
            tokens.accent_foreground
        } else {
            ctx.current_foreground
        };
        let label_rect = Rect::new(
            Point::new(ctx.content_x, ctx.cursor_y + (size.height - 20.0) / 2.0),
            Size::new(size.width, 20.0),
        );
        super::label(
            ctx.scene,
            label_rect,
            props["label"].as_str().unwrap_or_default(),
            TextStyle {
                align: TextAlign::Center,
                font_size_px: 14.0,
                line_height_px: 20.0,
                weight: FontWeight::Medium,
                color: color.multiply_alpha(alpha),
                ..ctx.theme.body_style()
            },
        );
        if !disabled && ctx.focused_node == Some(node.id) {
            // A 1 px border in the ring colour and the halo, both with the
            // item's own corners.
            ctx.scene.quad(Quad {
                rect,
                fill: Color::TRANSPARENT,
                corner_radii: corners,
                stroke: Some(Stroke {
                    color: tokens.primary_ring,
                    width: 1.0,
                }),
            });
            let halo = super::halo_color(
                tokens.primary_ring.multiply_alpha(0.5),
                ctx.current_background,
                ctx.blend_space,
            );
            super::emit_focus_ring_with_radii(ctx.scene, rect, corners, halo);
        }
        ctx.hits.push(HitTestEntry {
            rect,
            node: node.id,
            action: None,
            disabled,
            corner_radii: corners,
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
            transform: None,
        });
        ctx.cursor_y += size.height;
        Ok(WgpuRenderOutcome::ChildrenHandled)
    }
}
