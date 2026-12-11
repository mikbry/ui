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

use crate::theme::RadioGroupStyle;
use crate::types::{CornerRadii, Point, Quad, Rect, Scene, Size, Stroke, TextAlign, TextStyle};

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

/// Draw a radio group into `rect`, one row per option stacked vertically
/// at `style.row_height` each. Returns the emitted per-row rects,
/// index-aligned with `labels`.
pub fn radio_group(
    scene: &mut Scene,
    rect: Rect,
    labels: &[&str],
    selected: Option<usize>,
    style: &RadioGroupStyle,
) -> Vec<Rect> {
    let mut rows = Vec::with_capacity(labels.len());

    for (index, label_text) in labels.iter().enumerate() {
        let row_rect = Rect::new(
            Point::new(
                rect.origin.x,
                rect.origin.y + style.row_height * index as f32,
            ),
            Size::new(rect.size.width, style.row_height),
        );

        let diameter = style.indicator_diameter;
        let ring_rect = Rect::new(
            Point::new(
                row_rect.origin.x,
                row_rect.origin.y + (style.row_height - diameter) * 0.5,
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
                row_rect.origin.y + (style.row_height - label_height) * 0.5,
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
    use crate::theme::WgpuTheme;
    use crate::types::{Primitive, Size};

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
        let rect = Rect::new(Point::new(0.0, 0.0), Size::new(200.0, 300.0));
        let rows = radio_group(&mut s, rect, &["A", "B", "C"], Some(1), &style);

        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].origin.y, 0.0);
        assert_eq!(rows[1].origin.y, style.row_height);
        assert_eq!(rows[2].origin.y, style.row_height * 2.0);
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
