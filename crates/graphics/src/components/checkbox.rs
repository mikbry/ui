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
