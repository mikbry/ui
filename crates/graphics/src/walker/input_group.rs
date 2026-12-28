//! Group chrome lives on the outer view. Keep the retained controls and
//! their hit geometry, text editing, selection and IME paths intact.
use super::*;
use mikui_core::components::input_group::{editor_id, slot_parent};
use mikui_runtime::{Node, TextFieldKind};
use mikui_style::input_group::{metrics as metrics_for, NOVA_CLASS};

pub(crate) const TIME_FIELD_PAD_TRIM_PX: f32 = 2.0;

pub(crate) fn editor_style(tree: &AppTree, node: &Node, mut style: InputStyle) -> InputStyle {
    // A time field has the reference's `px-2.5`, 2px less than `px-3`.
    if matches!(&node.kind, NodeKind::TextField(f) if f.kind == TextFieldKind::Time) {
        style.padding.left -= TIME_FIELD_PAD_TRIM_PX;
        style.padding.right -= TIME_FIELD_PAD_TRIM_PX;
    }
    if !matches!(slot_parent(tree, node), Some((_, true))) {
        return style;
    }
    style.stroke_width = 0.0;
    style.corner_radius = 0.0;
    style.fill = Color::TRANSPARENT;
    style.stroke = Color::TRANSPARENT;
    let row = tree.get(node.parent.unwrap()).unwrap();
    if matches!(node.kind, NodeKind::TextField(_)) {
        let class = row
            .parent
            .and_then(|id| tree.get(id))
            .map(|g| g.class.raw());
        let metrics = metrics_for(class.unwrap_or_default());
        let start = if row.children.first() == Some(&node.id) {
            metrics.editor_pad
        } else {
            metrics.editor_pad_beside
        };
        let end = if row.children.last() == Some(&node.id) {
            metrics.editor_pad
        } else {
            metrics.editor_pad_beside
        };
        // The theme centres the line in the default height; a lower group
        // takes the difference from both edges.
        let trim = (metrics_for("").height - metrics.height) / 2.0;
        style.padding.top = (style.padding.top - trim).max(0.0);
        style.padding.bottom = (style.padding.bottom - trim).max(0.0);
        (style.padding.left, style.padding.right) =
            if tree.direction(node.id) == mikui_runtime::Direction::Rtl {
                (end, start)
            } else {
                (start, end)
            };
    } else {
        style.padding = crate::types::Insets::all(12.0);
    }
    style
}

pub(crate) fn area_style(
    tree: &AppTree,
    node: &Node,
    theme: &WgpuTheme,
    viewport: f32,
    mut style: InputStyle,
) -> InputStyle {
    if slot_parent(tree, node).is_some() {
        style.text_style = theme.input_for_viewport(false, viewport).text_style;
        style = editor_style(tree, node, style);
        // A short explicit height (`h-8`) cannot spend 12px on each edge and
        // still show a line: give the line its room first, keeping the
        // outer height as set. The default rows height already includes it.
        let explicit =
            mikui_layout::explicit_height_px(&node.resolved).or_else(|| match &node.kind {
                NodeKind::Custom { props, .. } => props
                    .get("height")
                    .and_then(|v| v.as_f64())
                    .map(|v| v as f32),
                _ => None,
            });
        if let Some(height) = explicit {
            let pad = ((height - style.text_style.line_height_px) / 2.0).clamp(0.0, 12.0);
            style.padding.top = pad;
            style.padding.bottom = pad;
        }
    }
    style
}

pub(super) fn chrome(ctx: &mut WgpuRenderCtx<'_>, group: &Node, rect: Rect) -> Option<Color> {
    let editor = ctx.tree.get(editor_id(ctx.tree, group)?)?;
    let invalid = matches!(&editor.kind, NodeKind::TextField(f) if f.invalid);
    let focused = ctx.tree.focused_text_field() == Some(editor.id);
    let (style, _) = resolve_text_field_style(
        ctx.theme,
        TextFieldStyleInput {
            resolved: &group.resolved,
            invalid,
            disabled: false,
            focused,
            viewport_width: ctx.viewport_width,
            blend_space: ctx.blend_space,
            backdrop: ctx.current_background,
            inherited: None,
        },
    );
    let spacing = &ctx.theme.tokens.spacing;
    let nova = group
        .class
        .raw()
        .split_whitespace()
        .any(|t| t == NOVA_CLASS);
    let default_radius = if nova {
        spacing.radius_relaxed
    } else {
        spacing.radius_card
    };
    let radius = ctx
        .tree
        .presentation::<mikui_style::element::CornerRadius>(group.id)
        .map_or(default_radius, |radius| radius.0)
        .clamp(0.0, rect.size.width.min(rect.size.height) / 2.0);
    ctx.scene.quad(Quad {
        rect,
        fill: style.fill,
        corner_radii: CornerRadii::all(radius),
        stroke: Some(Stroke {
            color: style.stroke,
            width: style.stroke_width,
        }),
    });
    if focused {
        let delta = if mikui_runtime::reduced_motion() {
            1.0
        } else {
            ctx.focus_ring_fade_delta
        };
        editor_ring(ctx, rect, CornerRadii::all(radius), invalid, delta);
    }
    Some(composite_over(
        style.fill,
        ctx.current_background,
        ctx.blend_space,
    ))
}

pub(super) fn editor_ring(
    ctx: &mut WgpuRenderCtx<'_>,
    rect: Rect,
    radii: CornerRadii,
    invalid: bool,
    delta: f32,
) {
    let tokens = &ctx.theme.tokens;
    let (color, alpha) = if invalid {
        (tokens.destructive, tokens.input_invalid_focus_ring_alpha)
    } else {
        (tokens.primary_ring, FOCUS_RING_HALO_ALPHA)
    };
    // The fade is applied to the resolved colour.
    let color = crate::components::halo_color(
        color.multiply_alpha(alpha),
        ctx.current_background,
        ctx.blend_space,
    );
    crate::components::emit_focus_ring_with_radii(
        ctx.scene,
        rect,
        radii,
        color.multiply_alpha(delta),
    );
}
