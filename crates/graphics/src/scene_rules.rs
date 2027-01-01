//! Rules about a scene that more than one reader needs, on the CPU: how
//! transforms stack, where a clip lands at its push, which layer spans are
//! valid, how an edge snaps to a pixel, how far a shadow reaches. Each is
//! written here once. A reader takes the ones it needs: the tessellation on
//! the CPU, for one, stacks transforms by this rule and clips a selection
//! without the pixel snap.
//! Nothing here names a GPU type.

use crate::types::{CornerRadii, Rect};
use mikui_core::error::MikuiError;

/// `(v * dpr - 0.5).ceil()` — the pixel-center snap Rule 2 (#504 sixth
/// follow-up review, fourth round) requires for a `TextField` selection's
/// logical edges: physical pixel `i` is selected iff its center `i + 0.5`
/// falls inside `[start_logical * dpr, end_logical * dpr)`. Deliberately
/// not `f32::round` (round-half-away-from-zero) — the two diverge exactly
/// at `x.5` physical boundaries, which happen on *every* odd-integer
/// logical coordinate at a `.5`-fractional DPR (1.5x, 2.5x — both real,
/// not hypothetical): e.g. `23 * 1.5 = 34.5`: `round` gives `35`,
/// `ceil(34.5 - 0.5) = ceil(34.0) = 34` is correct — physical pixel 34's
/// own center, `34.5`, is not `< 34.5`, so it must *not* be selected, but
/// `round`'s `35` would wrongly include it as the far edge. Applied to
/// all four of a selection's logical edges via `snap_highlight`, so
/// every one of its five passes ([`crate::types::SelectionPass`]) derives
/// the exact same four snapped integers from the exact same four inputs
/// — there is no separate "which mode wins a tie" question, because
/// there is no tie to resolve.
pub(crate) fn snap_to_pixel_center(v: f32, dpr: f32) -> f32 {
    (v * dpr - 0.5).ceil()
}

/// Resolve a clip at its push, before descendants introduce more transforms.
/// GPU scissors use the axis-aligned bounding box under rotation (#267).
pub(crate) fn transform_clip_rect(
    rect: Rect,
    transform: Option<&crate::types::ActiveTransform>,
) -> Rect {
    transform.map_or(rect, |t| t.affine.transform_rect_bounds(rect))
}

pub(crate) fn transform_clip_radii(
    radii: CornerRadii,
    transform: Option<&crate::types::ActiveTransform>,
) -> CornerRadii {
    let scale = transform.map_or(1.0, |t| t.affine.a.hypot(t.affine.b));
    CornerRadii {
        top_left: radii.top_left * scale,
        top_right: radii.top_right * scale,
        bottom_right: radii.bottom_right * scale,
        bottom_left: radii.bottom_left * scale,
    }
}

/// Update `transform_stack` from one `Primitive::PushTransform`/
/// `Primitive::PopTransform` marker (#267) — the `Transform`-lane
/// counterpart to `apply_clip_primitive`. A push composes the node's own
/// local rotation/scale/opacity with whatever transform is already active
/// (`transform_stack.last()`, or identity if the stack is empty), so
/// nested scopes cascade — see [`crate::types::ActiveTransform::compose_local`].
pub(crate) fn apply_transform_primitive(
    primitive: &crate::types::Primitive,
    transform_stack: &mut Vec<crate::types::ActiveTransform>,
) {
    match primitive {
        crate::types::Primitive::PushTransform(local) => {
            let active = transform_stack
                .last()
                .copied()
                .unwrap_or(crate::types::ActiveTransform::IDENTITY)
                .compose_local(*local);
            transform_stack.push(active);
        }
        crate::types::Primitive::PopTransform => {
            transform_stack.pop();
        }
        _ => unreachable!(
            "classify_primitive routes only PushTransform/PopTransform to RenderLane::Transform"
        ),
    }
}

/// Enforces flat, balanced, backdrop-free layer spans as documented by
/// [`crate::types::DisabledLayerMarker`]. Both backdrop variants require
/// their own composite pass and cannot be drawn into the layer's scratch
/// target. `Renderer::render` validates before acquiring a surface frame.
pub(crate) fn validate_layer_primitives(
    primitives: &[crate::types::Primitive],
) -> Result<(), MikuiError> {
    use crate::types::Primitive;
    let mut open_at: Option<usize> = None;
    for (index, primitive) in primitives.iter().enumerate() {
        match primitive {
            Primitive::PushLayer(_) => {
                if let Some(outer) = open_at {
                    return Err(MikuiError::rendering(format!(
                        "scene primitive {index}: PushLayer opened while another \
                         PushLayer (primitive {outer}) was still open — \
                         PushLayer/PopLayer spans must be flat, never nested"
                    )));
                }
                open_at = Some(index);
            }
            Primitive::PopLayer => {
                if open_at.take().is_none() {
                    return Err(MikuiError::rendering(format!(
                        "scene primitive {index}: PopLayer with no matching \
                         PushLayer currently open"
                    )));
                }
            }
            Primitive::Backdrop(_) | Primitive::BackdropWithShadow { .. } | Primitive::Scrim(_) => {
                if let Some(outer) = open_at {
                    return Err(MikuiError::rendering(format!(
                        "scene primitive {index}: backdrop effect drawn inside an open \
                         PushLayer span (primitive {outer}) — PushLayer/PopLayer \
                         spans must be backdrop-free"
                    )));
                }
            }
            _ => {}
        }
    }
    if let Some(outer) = open_at {
        return Err(MikuiError::rendering(format!(
            "scene primitive {outer}: PushLayer has no matching PopLayer"
        )));
    }
    Ok(())
}

/// Below this placement scale, a Slug glyph or vector path is treated as
/// fully collapsed and skipped outright (#267 review follow-up) — see
/// `scene_slug_glyphs`/`vector_path_paints`. Deliberately *not*
/// `f32::EPSILON`: that is small enough that a near-zero divide in
/// `pack`/`vs_slug` can still overflow toward `inf`/`NaN` before the result
/// ever reaches a meaningful coverage test, and visually a sub-this-scale
/// shape is indistinguishable from invisible anyway.
///
/// `pub(crate)` so `slug_text::expand_slug_text` can reuse the exact same
/// threshold when deciding whether an ancestor `PushTransform`'s own
/// collapsed-toward-zero scale is even worth folding into a hint key — see
/// that threading's own doc for why a *literal* zero would otherwise reach
/// `hint_outline` as a `scale_px_per_unit` of `0.0`.
#[cfg(feature = "slug")]
pub(crate) const MIN_VISIBLE_SCALE_PX_PER_UNIT: f32 = 1e-4;

/// The painter's linear falloff width per unit of `Shadow::blur_radius`.
pub(crate) const BLUR_EXTENT_PER_RADIUS: f32 = 0.7;

/// The opacity a layer most often has: that of a disabled control. A backend
/// may keep what it needs for this one value ready; any other opacity draws
/// the same, only without that shortcut.
pub(crate) const READY_LAYER_OPACITY: f32 = mikui_style::button::DISABLED_OPACITY;
