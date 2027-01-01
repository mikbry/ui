//! The choice card: a Field that is one clickable option around a Checkbox or
//! a Switch. Its surface comes from the measured values.

use super::rounded_chrome::emit_whole_pixel_chrome;
use super::{button::emit_ring, BlendSpace};
use crate::scene::{Quad, Scene, Stroke};
use crate::theme::{css_neutral_fill, srgb_over, WgpuTheme};
use crate::types::{Color, CornerRadii, Rect};
use mikui_runtime::{AppTree, FieldSlot, Node, NodeId, NodeKind};
use mikui_style::element::Radius;
use mikui_style::measured::shadcn_nova::choice_card as measured;

#[cfg(test)]
#[path = "choice_card_tests.rs"]
mod tests;

/// What the card shows, from its control and the pointer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct CardState {
    pub checked: bool,
    pub disabled: bool,
    pub hovered: bool,
    /// Its control is focused from the keyboard.
    pub focused: bool,
}

/// Paint the card at `rect` over an opaque or unknown `backdrop`, and return
/// what its contents are painted on, as CSS composites it.
pub(crate) fn surface(
    scene: &mut Scene,
    rect: Rect,
    state: CardState,
    theme: &WgpuTheme,
    backdrop: Color,
    space: BlendSpace,
) -> Color {
    let paint = |paint| crate::walker::preformatted::color(paint, theme);
    let fill = paint(measured::root_fill(
        state.checked,
        state.disabled,
        state.hovered,
    ));
    let under = srgb_over(fill, backdrop);
    let mut border = paint(measured::root_border_color(state.checked, state.focused));
    // CSS paints a border over the fill. The shader would mix the two in
    // linear light, so give it the colour CSS shows.
    if under.a >= 1.0 && border.a < 1.0 {
        border = srgb_over(border, under);
    }
    let radius = match measured::ROOT_RADIUS {
        Radius::Px(px) => px,
        Radius::Full => rect.size.height * 0.5,
    };
    let corner_radii = CornerRadii::all(radius);
    emit_whole_pixel_chrome(
        scene,
        Quad {
            rect,
            fill: translucent(fill, backdrop, space),
            corner_radii,
            stroke: Some(Stroke {
                color: border,
                width: measured::ROOT_BORDER_WIDTH,
            }),
        },
    );
    for ring in measured::root_shadows(state.focused) {
        let color = translucent(paint(ring.color), backdrop, space);
        emit_ring(scene, rect, corner_radii, ring.spread, color);
    }
    under
}

/// A translucent colour for the painter. A linear target needs another alpha,
/// which is exact only for greys: a tint over an opaque backdrop is given as
/// the colour CSS shows.
pub(super) fn translucent(color: Color, backdrop: Color, space: BlendSpace) -> Color {
    let grey = |c: Color| c.r == c.g && c.g == c.b;
    let tint = !(grey(color) && grey(backdrop));
    if space == BlendSpace::Linear && backdrop.a >= 1.0 && tint && color.a > 0.0 && color.a < 1.0 {
        srgb_over(color, backdrop)
    } else {
        css_neutral_fill(color, backdrop, space)
    }
}

/// The Checkbox or Switch of the Field around `id`: its node, whether it is
/// on and whether it is disabled.
pub(crate) fn field_control(tree: &AppTree, mut id: NodeId) -> Option<(NodeId, bool, bool)> {
    while !matches!(tree.field_slot(id), Some(FieldSlot::Field { .. })) {
        id = tree.get(id)?.parent?;
    }
    let id = mikui_core::components::field::field_part(tree, id, FieldSlot::Control)?;
    match &tree.get(id)?.kind {
        NodeKind::Custom { type_name, props }
            if type_name == "checkbox" || type_name == "toggle" =>
        {
            Some((id, props["checked"] == true, props["disabled"] == true))
        }
        _ => None,
    }
}

/// A hit on a Field's card or caption, which its control answers.
pub(crate) fn hit(
    ctx: &mut crate::bridge::WgpuRenderCtx<'_>,
    control: NodeId,
    rect: Rect,
    radius: f32,
    disabled: bool,
) {
    ctx.hits.push(crate::walker::HitTestEntry {
        node: control,
        rect,
        action: None,
        disabled,
        corner_radii: CornerRadii::all(radius),
        clip_rect: None,
        rounded_clip: None,
        value_rect: None,
        transform: None,
    });
}

/// Paint the card of a `field-option` view and make all of it its control.
/// Returns what the card's contents are painted on.
pub(crate) fn field_option(
    ctx: &mut crate::bridge::WgpuRenderCtx<'_>,
    node: &Node,
    rect: Rect,
) -> Option<Color> {
    if !node
        .class
        .raw()
        .split_whitespace()
        .any(|token| token == "field-option")
    {
        return None;
    }
    let (control, checked, disabled) = field_control(ctx.tree, node.id)?;
    let radius = match measured::ROOT_RADIUS {
        Radius::Px(px) => px,
        Radius::Full => rect.size.height * 0.5,
    };
    hit(ctx, control, rect, radius, disabled);
    let state = CardState {
        checked,
        disabled,
        // As CSS `:hover`, over the card or anything in it.
        hovered: !disabled && super::hover::within(ctx.tree, ctx.hovered_node, node.id),
        focused: !disabled && ctx.focused_node == Some(control),
    };
    Some(surface(
        ctx.scene,
        rect,
        state,
        ctx.theme,
        ctx.current_background,
        ctx.blend_space,
    ))
}
