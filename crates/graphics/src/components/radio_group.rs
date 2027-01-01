//! `radio_group` — a vertical stack of mutually-exclusive options, each a
//! circular ring with a centered dot once selected.
//!
//! The caller supplies the outer `rect`; the widget draws everything and
//! returns the per-option row rects (index-aligned with `labels`) so the
//! caller can hit-test / assert on them. Unlike
//! [`checkbox`](super::checkbox::checkbox), the ring itself never fills
//! solid — only the inner dot appears or disappears — matching shadcn's
//! own `RadioGroupItem` look; see [`crate::theme::RadioGroupStyle`]'s own
//! doc.
//!
//! Keyboard/gamepad operability is delivered by
//! [`mikui_core::headless::RadioGroup`] — its `handle_key_down` already
//! moves (and wraps) `selected` on the arrow keys / Home / End. This
//! widget only renders whatever `selected` the caller currently holds
//! each frame.

use crate::scene::{Quad, Scene, Stroke};
use crate::theme::RadioGroupStyle;
use crate::types::{CornerRadii, Point, Rect, Size, TextAlign, TextStyle};

use super::label;

/// Default row height, shared with `bridge::builtins::RadioGroupRenderer`'s
/// own default-height computation and `walker::measure_custom`'s layout-
/// time reservation, the same "neither can drift from what the other
/// paints" reasoning [`super::segmented_select::SEGMENT_WIDTH_PX`]
/// documents.
pub const DEFAULT_ROW_HEIGHT_PX: f32 = 24.0;

/// Default track width when no explicit `width` prop is set — shadcn's
/// `RadioGroup` has no fixed width of its own either; this is simply a
/// reasonable default for a short label list, same role
/// [`super::segmented_select::SEGMENT_WIDTH_PX`] plays for that sibling
/// widget.
pub const DEFAULT_WIDTH_PX: f32 = 160.0;

/// Draw a radio group into `rect`, one row per option stacked vertically.
/// Returns the emitted per-row rects, index-aligned with `labels`.
///
/// Review follow-up: rows used to paint at a fixed `style.row_height`
/// each, regardless of `rect`'s own height, while
/// `crate::pointer::row_index_at`'s hit-testing divides whatever
/// `HitTestEntry.rect` (the exact same `rect` the renderer passed here)
/// height it's given *evenly* among `labels.len()` rows. Those two row
/// heights only ever agreed when `rect`'s height happened to equal
/// `labels.len() * style.row_height` (`RadioGroupRenderer`'s own
/// *default*, with no explicit `height` prop/class) — an explicit
/// `height` (e.g. `class("h-36")`) left painting still drawing
/// `style.row_height`-tall rows from the top while hit-testing silently
/// assumed rows that filled the whole (taller or shorter) box, so a
/// click on a row's own painted label could resolve to a different
/// option than the one actually under the cursor. Dividing `rect`'s own
/// height by `labels.len()` here — exactly what `row_index_at` already
/// assumes — makes the two agree by construction, and changes nothing
/// for the default case (`rect.size.height / labels.len() ==
/// style.row_height` there already).
pub fn radio_group(
    scene: &mut Scene,
    rect: Rect,
    labels: &[&str],
    selected: Option<usize>,
    style: &RadioGroupStyle,
) -> Vec<Rect> {
    let mut rows = Vec::with_capacity(labels.len());
    let row_height = if labels.is_empty() {
        style.row_height
    } else {
        rect.size.height / labels.len() as f32
    };

    for (index, label_text) in labels.iter().enumerate() {
        let row_rect = Rect::new(
            Point::new(rect.origin.x, rect.origin.y + row_height * index as f32),
            Size::new(rect.size.width, row_height),
        );

        let diameter = style.indicator_diameter;
        let ring_rect = Rect::new(
            Point::new(
                row_rect.origin.x,
                row_rect.origin.y + (row_height - diameter) * 0.5,
            ),
            Size::new(diameter, diameter),
        );
        scene.quad(Quad {
            rect: ring_rect,
            fill: style.ring_fill,
            corner_radii: CornerRadii::all(diameter * 0.5),
            stroke: Some(Stroke {
                color: style.border,
                width: style.border_width,
            }),
        });

        if selected == Some(index) {
            let dot_diameter = diameter * 0.45;
            let dot_rect = Rect::new(
                Point::new(
                    ring_rect.origin.x + (diameter - dot_diameter) * 0.5,
                    ring_rect.origin.y + (diameter - dot_diameter) * 0.5,
                ),
                Size::new(dot_diameter, dot_diameter),
            );
            scene.quad(Quad {
                rect: dot_rect,
                fill: style.indicator_fill,
                corner_radii: CornerRadii::all(dot_diameter * 0.5),
                stroke: None,
            });
        }

        let label_height = style.label_style.line_height_px;
        let label_rect = Rect::new(
            Point::new(
                ring_rect.origin.x + diameter + style.label_gap,
                row_rect.origin.y + (row_height - label_height) * 0.5,
            ),
            Size::new(
                (row_rect.size.width - diameter - style.label_gap).max(0.0),
                label_height,
            ),
        );
        label(
            scene,
            label_rect,
            *label_text,
            TextStyle {
                align: TextAlign::Start,
                ..style.label_style
            },
        );

        rows.push(row_rect);
    }

    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Primitive;
    use crate::theme::WgpuTheme;
    use crate::types::Size;

    fn scene() -> Scene {
        Scene::new(Size::new(400.0, 300.0))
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
    fn one_row_per_option_stacked_at_row_height() {
        let theme = WgpuTheme::default();
        let style = theme.radio_group();
        let mut s = scene();
        // `rect`'s height exactly matches `RadioGroupRenderer`'s own
        // *default* (`options.len() * style.row_height`, no explicit
        // `height` prop/class) — the case each row's own height equals
        // `style.row_height`, same as before this fix.
        let rect = Rect::new(
            Point::new(0.0, 0.0),
            Size::new(200.0, style.row_height * 3.0),
        );
        let rows = radio_group(&mut s, rect, &["A", "B", "C"], Some(1), &style);

        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].origin.y, 0.0);
        assert_eq!(rows[1].origin.y, style.row_height);
        assert_eq!(rows[2].origin.y, style.row_height * 2.0);
    }

    /// Review finding: painting used to always draw `style.row_height`
    /// (24px)-tall rows from the top, while `crate::pointer::
    /// row_index_at`'s hit-testing divides whatever height the caller's
    /// `HitTestEntry.rect` carries *evenly* among `labels.len()` rows —
    /// an explicit `height` (e.g. a `class("h-36")`, `height: 144.0` for
    /// 3 options here) made those two disagree, so a click on a row's
    /// own painted label could resolve to the wrong option. Rows must
    /// now fill `rect`'s actual height evenly, matching `row_index_at`'s
    /// own assumption by construction.
    #[test]
    fn rows_fill_an_explicit_height_evenly_agreeing_with_row_index_at() {
        let theme = WgpuTheme::default();
        let style = theme.radio_group();
        let mut s = scene();
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(200.0, 144.0));
        let rows = radio_group(&mut s, rect, &["A", "B", "C"], None, &style);

        assert_eq!(rows.len(), 3);
        let row_height = 144.0 / 3.0;
        assert_eq!(rows[0].origin.y, 0.0);
        assert_eq!(rows[1].origin.y, row_height);
        assert_eq!(rows[2].origin.y, row_height * 2.0);
        for row in &rows {
            assert_eq!(
                row.size.height, row_height,
                "every painted row must be exactly rect.height / \
                 labels.len() tall, not the fixed style.row_height"
            );
        }

        // The second row's own painted label (y in [row_height, 2.0 *
        // row_height)) must resolve to index 1 through the exact same
        // row-geometry assumption `crate::pointer::row_index_at` uses —
        // before this fix, a click there (e.g. y = 72.0, the row's own
        // vertical midpoint) fell into `row_index_at`'s old-disagreeing
        // band and resolved to index 0 instead.
        let midpoint_of_row_1 = rows[1].origin.y + rows[1].size.height * 0.5;
        let fraction = (midpoint_of_row_1 - rect.origin.y) / rect.size.height;
        let resolved_index = ((fraction * 3.0) as usize).min(2);
        assert_eq!(
            resolved_index, 1,
            "a click on row 1's own painted label must resolve to option 1"
        );
    }

    #[test]
    fn only_the_selected_row_paints_an_inner_dot() {
        let theme = WgpuTheme::default();
        let style = theme.radio_group();
        let mut s = scene();
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(200.0, 300.0));
        radio_group(&mut s, rect, &["A", "B"], Some(1), &style);

        // One ring quad per option, plus one dot quad for the selected one.
        assert_eq!(quads(&s).len(), 3);
    }

    #[test]
    fn no_selection_paints_no_dot_at_all() {
        let theme = WgpuTheme::default();
        let style = theme.radio_group();
        let mut s = scene();
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(200.0, 300.0));
        radio_group(&mut s, rect, &["A", "B"], None, &style);

        assert_eq!(quads(&s).len(), 2, "just the two rings, no dot");
    }
}
