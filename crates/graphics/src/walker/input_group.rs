//! Group chrome lives on the outer view. Keep the retained controls and
//! their hit geometry, text editing, selection and IME paths intact.
use super::*;
use mikui_core::components::input_group::{editor_id, slot_parent};
use mikui_core::components::view_input::EditorProjection;
use mikui_runtime::{Node, TextFieldKind};
use mikui_style::button::ButtonMetrics;
use mikui_style::element::Inheritable;
use mikui_style::input_group::{metrics as metrics_for, NOVA_CLASS};
use mikui_text::bidi::{BaseDirection, BidiInfo};

use crate::theme::TEXT_SM;

pub(crate) const TIME_FIELD_PAD_TRIM_PX: f32 = 2.0;
/// The row of a group gives every other action this height, as the DOM does.
pub(super) const ACTION_HEIGHT_PX: f32 = 24.0;
/// `px-1.5` of an `xs` action in a `nova` group.
const ACTION_PAD_PX: u32 = 6;
/// `size-3.5` of the icon beside its label.
const ACTION_ICON_PX: u32 = 14;
/// Its corners are the theme's radius less this.
pub(super) const ACTION_RADIUS_TRIM_PX: f32 = 3.0;

fn is_nova(group: &Node) -> bool {
    group
        .class
        .raw()
        .split_whitespace()
        .any(|t| t == NOVA_CLASS)
}

/// The measures of an `xs` action in a `nova` group, which has the group's
/// text and its own padding. `None` for any other node; a link keeps the
/// Button's.
pub(super) fn action_metrics(tree: &AppTree, node: &Node) -> Option<ButtonMetrics> {
    let NodeKind::Button(button) = &node.kind else {
        return None;
    };
    let details = button.details.as_deref()?;
    let xs = details.size == Some(mikui_runtime::ButtonSize::Xs) && details.href.is_none();
    if !xs || !is_nova(slot_parent(tree, node)?.0) {
        return None;
    }
    let mut metrics = mikui_style::button::button("xs", false);
    metrics.font_size = TEXT_SM.font_size_px;
    metrics.line_height = Inheritable::Own(TEXT_SM.line_height_px);
    metrics.icon = ACTION_ICON_PX;
    metrics.padding = ACTION_PAD_PX;
    // The side with the icon keeps the default size's padding.
    metrics.icon_padding = mikui_style::button::button("default", false).icon_padding;
    Some(metrics)
}

/// The input among the chips of a multiple Combobox.
fn among_chips(tree: &AppTree, node: &Node) -> bool {
    combobox_props(tree, node).is_some_and(|props| props["multiple"] == true)
}

fn combobox_props<'a>(tree: &'a AppTree, node: &Node) -> Option<&'a serde_json::Value> {
    match &tree.get(node.parent?)?.kind {
        NodeKind::Custom { type_name, props }
            if type_name == mikui_core::components::combobox::TYPE_NAME =>
        {
            Some(props)
        }
        _ => None,
    }
}

/// The screen's pixel ratio for a field of a set height, which places its line.
/// The input among chips has none: a browser places it as any line.
pub(crate) fn set_height_ratio(tree: &AppTree, node: &Node, ratio: f32) -> Option<f32> {
    (!among_chips(tree, node)).then_some(ratio)
}

/// The text size and line an editor has of its own.
pub(crate) fn own_text(tree: &AppTree, node: &Node, viewport: f32, text: &mut TextStyle) {
    if among_chips(tree, node) {
        text.font_size_px = TEXT_SM.font_size_px;
        text.line_height_px = TEXT_SM.line_height_px;
    }
    // The node's own class: `resolved` also holds what it inherits.
    let Ok(class) = node.class.parse() else {
        return;
    };
    let class = class.at_viewport(viewport);
    if class.text_size.is_some() || class.text_rem_08 {
        text.font_size_px = text_font_size_px(TextVariant::Body, &class);
        text.line_height_px = resolved_line_height_px(text.font_size_px, &class, None);
    }
}

/// `muted` is the theme's placeholder colour, `value` the editor's text colour.
pub(crate) fn placeholder_color(tree: &AppTree, node: &Node, value: Color, muted: Color) -> Color {
    if among_chips(tree, node) {
        value.multiply_alpha(0.5)
    } else {
        muted.multiply_alpha(group_fade(tree, node))
    }
}

/// A disabled Nova Combobox fades its field, and the input again inside it. A
/// popup's input is outside the field.
fn group_fade(tree: &AppTree, node: &Node) -> f32 {
    let faded = |props: &serde_json::Value| {
        props["disabled"] == true && props["nova"] == true && props["popup"] != true
    };
    if combobox_props(tree, node).is_some_and(faded) {
        DISABLED_CSS_ALPHA_FACTOR
    } else {
        1.0
    }
}

/// Whether `node` is the character of a one-time code's slot.
pub(crate) fn in_code_slot(tree: &AppTree, node: &Node) -> bool {
    node.parent.is_some_and(|parent| {
        tree.presentation::<mikui_runtime::view_geometry::ElementAttributes>(parent)
            .is_some_and(|attributes| {
                attributes
                    .0
                    .iter()
                    .any(|(name, value)| *name == "data-slot" && value == "input-otp-slot")
            })
    })
}

/// The base direction of a field's, a Textarea's or a code slot's text: the page's, but a
/// telephone number reads left to right. `Auto` for what has no text of its own.
pub(crate) fn text_direction(tree: &AppTree, node: &Node) -> BaseDirection {
    let telephone = match &node.kind {
        NodeKind::TextField(f) if f.kind != TextFieldKind::File => f.kind == TextFieldKind::Tel,
        NodeKind::Custom { type_name, .. } if type_name == "textarea" => false,
        NodeKind::Text(_) if in_code_slot(tree, node) => false,
        _ => return BaseDirection::Auto,
    };
    if !telephone && tree.direction(node.id) == mikui_runtime::Direction::Rtl {
        BaseDirection::Rtl
    } else {
        BaseDirection::Ltr
    }
}

/// Whether the Left key (`left`) or the Right key moves the caret of the
/// editor `id` back in its text. Right to left the two trade places, as in a
/// browser: the field's direction decides, not the letters'. A selection that
/// collapses is the exception: between two left-to-right letters it keeps the
/// sides.
pub fn arrow_moves_back(tree: &AppTree, id: NodeId, left: bool, extend: bool) -> bool {
    let turned = tree.get(id).is_some_and(|node| {
        // Not a projected editor (a one-time code): its keys are left to it.
        tree.binding::<EditorProjection>(id).is_none()
            && text_direction(tree, node) == BaseDirection::Rtl
            && (extend || !collapses_left_to_right(node))
    });
    left != turned
}

/// Whether both ends of the selection are at left-to-right letters.
fn collapses_left_to_right(node: &Node) -> bool {
    let (value, caret, anchor) = match &node.kind {
        NodeKind::TextField(f) if f.kind != TextFieldKind::Password => {
            (f.value.as_str(), f.caret, f.anchor)
        }
        NodeKind::Custom { props, .. } => {
            let offset = |name| props.get(name).and_then(|v| v.as_u64()).map(|v| v as usize);
            let value = props.get("value").and_then(|v| v.as_str());
            (
                value.unwrap_or_default(),
                offset("caret").unwrap_or(0),
                offset("anchor"),
            )
        }
        // A password shows bullets, which follow the line.
        _ => return false,
    };
    let Some(anchor) = anchor.filter(|&anchor| anchor != caret) else {
        return false;
    };
    let info = BidiInfo::new(value, BaseDirection::Rtl);
    [caret, anchor].into_iter().all(|offset| {
        // The letter after the offset, or before it at the end of a line.
        let ends_line = value
            .get(offset..)
            .is_none_or(|rest| rest.starts_with('\n') || rest.is_empty());
        let at = offset.saturating_sub(usize::from(ends_line));
        info.levels().get(at).is_some_and(|level| level % 2 == 0)
    })
}

pub(crate) fn editor_style(
    tree: &AppTree,
    node: &Node,
    viewport: f32,
    mut style: InputStyle,
) -> InputStyle {
    if matches!(node.kind, NodeKind::TextField(_)) {
        let line = style.text_style.line_height_px;
        own_text(tree, node, viewport, &mut style.text_style);
        style.text_style.base_direction = text_direction(tree, node);
        // The line stays in the middle of the box.
        let half = (line - style.text_style.line_height_px) / 2.0;
        style.padding.top = (style.padding.top + half).max(0.0);
        style.padding.bottom = (style.padding.bottom + half).max(0.0);
        let fade = group_fade(tree, node);
        style.text_color = style.text_color.multiply_alpha(fade);
        style.caret_color = style.caret_color.multiply_alpha(fade);
    }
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
    style.text_style = theme.input_for_viewport(false, viewport).text_style;
    own_text(tree, node, viewport, &mut style.text_style);
    style.text_style.base_direction = text_direction(tree, node);
    if slot_parent(tree, node).is_some() {
        style = editor_style(tree, node, viewport, style);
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

fn holds_invalid_button(tree: &AppTree, node: &Node) -> bool {
    node.children.iter().any(|&id| {
        tree.get(id).is_some_and(|child| match &child.kind {
            NodeKind::Button(button) => super::button_invalid(tree, id, button),
            _ => holds_invalid_button(tree, child),
        })
    })
}

pub(super) fn chrome(ctx: &mut WgpuRenderCtx<'_>, group: &Node, rect: Rect) -> Option<Color> {
    let editor = ctx.tree.get(editor_id(ctx.tree, group)?)?;
    let invalid = matches!(&editor.kind, NodeKind::TextField(f) if f.invalid);
    // The group is invalid with any of its controls, and keeps its ring then.
    let marked = invalid || holds_invalid_button(ctx.tree, group);
    let focused = ctx.tree.focused_text_field() == Some(editor.id);
    let (style, _) = resolve_text_field_style(
        ctx.theme,
        TextFieldStyleInput {
            resolved: &group.resolved,
            invalid: marked,
            disabled: false,
            focused,
            viewport_width: ctx.viewport_width,
            blend_space: ctx.blend_space,
            backdrop: ctx.current_background,
            inherited: None,
        },
    );
    let spacing = &ctx.theme.tokens.spacing;
    let default_radius = if is_nova(group) {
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
    if focused || marked {
        // An invalid group has its ring already: only a new one fades in.
        let delta = if marked || mikui_runtime::reduced_motion() {
            1.0
        } else {
            ctx.focus_ring_fade_delta
        };
        editor_ring(ctx, rect, CornerRadii::all(radius), marked, delta);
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
