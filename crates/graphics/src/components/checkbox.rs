//! `checkbox` — a square box, filled solid once checked, with a small
//! inset indicator distinguishing checked from indeterminate.
//!
//! Keyboard operability (Space) is delivered by
//! [`mikui_core::headless::Checkbox`]; this widget only renders whatever
//! `checked`/`indeterminate` the caller currently holds each frame, same
//! immediate-mode "no state of its own" contract [`super::toggle::toggle`]
//! already has.

use crate::theme::CheckboxStyle;
use crate::types::{CornerRadii, Point, Quad, Rect, Scene, Size, Stroke};

/// Return value of [`checkbox`]. `hit_rect` is the rect the caller should
/// push into their `PanelLayout<T>` (expanded by `style.hit_padding`,
/// mirroring [`super::toggle::ToggleRegions::hit_rect`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CheckboxRegions {
    pub box_rect: Rect,
    pub hit_rect: Rect,
}

/// Square box at `rect`. `indeterminate` wins visually over `checked` is
/// not a real state to worry about here — [`mikui_core::headless::
/// Checkbox`] never carries both as independently meaningful at once in a
/// way this widget needs to disambiguate (an `indeterminate` box paints
/// the dash regardless of the underlying `checked` boolean, matching the
/// native `<input>` property's own override semantics).
pub fn checkbox(
    scene: &mut Scene,
    rect: Rect,
    checked: bool,
    indeterminate: bool,
    style: &CheckboxStyle,
) -> CheckboxRegions {
    let filled = checked || indeterminate;
    scene.quad(Quad {
        rect,
        fill: if filled {
            style.checked_fill
        } else {
            style.idle_fill
        },
        corner_radii: CornerRadii::all(style.corner_radius),
        stroke: Some(Stroke {
            color: style.border,
            width: style.border_width,
        }),
    });

    if indeterminate {
        // A centered horizontal dash — half the box's width, a fixed
        // thin height, independent of `rect`'s own size so it stays
        // legible at the small sizes a checkbox is normally drawn at.
        let dash_width = rect.size.width * 0.5;
        let dash_height = (rect.size.height * 0.14).max(1.5);
        let dash_rect = Rect::new(
            Point::new(
                rect.origin.x + (rect.size.width - dash_width) * 0.5,
                rect.origin.y + (rect.size.height - dash_height) * 0.5,
            ),
            Size::new(dash_width, dash_height),
        );
        scene.quad(Quad {
            rect: dash_rect,
            fill: style.indicator_fill,
            corner_radii: CornerRadii::all(dash_height * 0.5),
            stroke: None,
        });
    } else if checked {
        // A centered inset square — see this module's own doc for why a
        // literal checkmark glyph isn't drawn.
        let indicator_size = rect.size.width.min(rect.size.height) * 0.45;
        let indicator_rect = Rect::new(
            Point::new(
                rect.origin.x + (rect.size.width - indicator_size) * 0.5,
                rect.origin.y + (rect.size.height - indicator_size) * 0.5,
            ),
            Size::new(indicator_size, indicator_size),
        );
        scene.quad(Quad {
            rect: indicator_rect,
            fill: style.indicator_fill,
            corner_radii: CornerRadii::all(style.corner_radius * 0.5),
            stroke: None,
        });
    }

    CheckboxRegions {
        box_rect: rect,
        hit_rect: rect.expand(style.hit_padding),
    }
}

/// Draw the Lucide check mark for the Nova indicator.
#[cfg(feature = "slug")]
pub fn checkbox_check_mark(scene: &mut Scene, rect: Rect, color: crate::Color) {
    use mikui_vector::{Bounds, FillRule, LineCap, LineJoin, PathCommand, Vec2, VectorPath};
    use std::sync::{Arc, OnceLock};
    // lucide-react 0.468.0: <path d="M20 6 9 17l-5-5"/>, viewBox 0 0 24 24,
    // stroke-width=2, round caps/joins. Y-up path, centered 14px SVG box.
    static CHECK: OnceLock<Arc<VectorPath>> = OnceLock::new();
    let path = CHECK.get_or_init(|| {
        Arc::new(VectorPath::new(
            vec![
                PathCommand::MoveTo(Vec2::new(20.0, -6.0)),
                PathCommand::LineTo(Vec2::new(9.0, -17.0)),
                PathCommand::LineTo(Vec2::new(4.0, -12.0)),
            ],
            FillRule::NonZero,
            Bounds::new(Vec2::new(4.0, -17.0), Vec2::new(20.0, -6.0)),
        ))
    });
    scene.vector_path(crate::PlacedVectorPath {
        path: path.clone(),
        stroke: Some(mikui_vector::Stroke {
            width_px: 2.0,
            cap: LineCap::Round,
            join: LineJoin::Round,
            dash: None,
        }),
        stroke_color: color,
        fill_color: None,
        origin_px: [
            rect.origin.x + (rect.size.width - 14.0) * 0.5,
            rect.origin.y + (rect.size.height - 14.0) * 0.5,
        ],
        scale_px_per_unit: 14.0 / 24.0,
    });
}

pub(crate) fn field_checkbox(
    tree: &mikui_runtime::AppTree,
    mut id: mikui_runtime::NodeId,
) -> Option<(mikui_runtime::NodeId, bool, bool)> {
    use mikui_runtime::{FieldSlot, NodeKind};
    while !matches!(tree.field_slot(id), Some(FieldSlot::Field { .. })) {
        id = tree.get(id)?.parent?;
    }
    let id = mikui_core::components::field::field_part(tree, id, FieldSlot::Control)?;
    match &tree.get(id)?.kind {
        NodeKind::Custom { type_name, props } if type_name == "checkbox" => {
            Some((id, props["checked"] == true, props["disabled"] == true))
        }
        _ => None,
    }
}

pub(crate) fn field_hit(
    ctx: &mut crate::bridge::WgpuRenderCtx<'_>,
    node: mikui_runtime::NodeId,
    rect: Rect,
    radius: f32,
    disabled: bool,
) {
    ctx.hits.push(crate::walker::HitTestEntry {
        node,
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

pub(crate) fn field_option(
    ctx: &mut crate::bridge::WgpuRenderCtx<'_>,
    node: &mikui_runtime::Node,
    rect: Rect,
) {
    if !node
        .class
        .raw()
        .split_whitespace()
        .any(|token| token == "field-option")
    {
        return;
    }
    let Some((checkbox, checked, disabled)) = field_checkbox(ctx.tree, node.id) else {
        return;
    };
    field_hit(ctx, checkbox, rect, 8.0, disabled);
    let tokens = &ctx.theme.tokens;
    let hovered = !disabled && ctx.hovered_node == Some(checkbox);
    let focused = !disabled && ctx.focused_node == Some(checkbox);
    ctx.scene.quad(Quad {
        rect,
        fill: if checked {
            tokens.primary.multiply_alpha(0.05)
        } else if hovered {
            tokens.muted.multiply_alpha(0.5)
        } else {
            crate::Color::TRANSPARENT
        },
        corner_radii: CornerRadii::all(8.0),
        stroke: Some(Stroke {
            color: if focused {
                tokens.primary_ring
            } else if checked {
                tokens.primary.multiply_alpha(0.3)
            } else {
                tokens.border
            },
            width: 1.0,
        }),
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::WgpuTheme;
    use crate::types::{Primitive, Size};

    fn scene() -> Scene {
        Scene::new(Size::new(200.0, 80.0))
    }

    fn quads(scene: &Scene) -> Vec<&Quad> {
        scene
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Quad(q) => Some(q),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn unchecked_paints_only_the_box() {
        let theme = WgpuTheme::default();
        let style = theme.checkbox();
        let mut s = scene();
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(18.0, 18.0));
        checkbox(&mut s, rect, false, false, &style);
        assert_eq!(quads(&s).len(), 1, "unchecked is just the box");
    }

    #[test]
    fn checked_paints_the_box_and_an_inset_indicator() {
        let theme = WgpuTheme::default();
        let style = theme.checkbox();
        let mut s = scene();
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(18.0, 18.0));
        checkbox(&mut s, rect, true, false, &style);
        let q = quads(&s);
        assert_eq!(q.len(), 2, "box + inset indicator");
        assert_eq!(q[0].fill, style.checked_fill);
        assert_eq!(q[1].fill, style.indicator_fill);
    }

    #[test]
    fn indeterminate_paints_the_box_and_a_dash_regardless_of_checked() {
        let theme = WgpuTheme::default();
        let style = theme.checkbox();
        for checked in [true, false] {
            let mut s = scene();
            let rect = Rect::new(Point::new(0.0, 0.0), Size::new(18.0, 18.0));
            checkbox(&mut s, rect, checked, true, &style);
            let q = quads(&s);
            assert_eq!(q.len(), 2, "box + dash, regardless of checked={checked}");
            assert_eq!(
                q[0].fill, style.checked_fill,
                "indeterminate fills the box too"
            );
            assert!(
                q[1].rect.size.width > q[1].rect.size.height,
                "the dash is wider than it is tall"
            );
        }
    }

    #[test]
    fn hit_rect_expands_by_the_style_s_padding() {
        let theme = WgpuTheme::default();
        let style = theme.checkbox();
        let mut s = scene();
        let rect = Rect::new(Point::new(10.0, 10.0), Size::new(18.0, 18.0));
        let regions = checkbox(&mut s, rect, false, false, &style);
        assert_eq!(regions.box_rect, rect);
        assert_eq!(
            regions.hit_rect,
            rect.expand(style.hit_padding),
            "hit_rect must mirror ToggleRegions' own expand-by-hit_padding contract"
        );
    }
}
