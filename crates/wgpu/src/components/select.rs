//! `select` (#581) — a disclosure trigger plus, only while open, a
//! vertical list of options stacked directly below it.
//!
//! Unlike every other #581 widget this crate paints, `Select`'s open
//! list is **in-flow**, not a floating popover: `walker::measure_custom`
//! reserves the trigger's own height plus `option_count *
//! DEFAULT_OPTION_ROW_HEIGHT_PX` while open, so later siblings get
//! pushed down the page rather than the list painting over them. This is
//! the deliberate, minimal, self-contained choice the standing #581
//! scope rules call for — see `bridge::builtins::SelectRenderer`'s own
//! doc for the full #619/#271 coordination note; nothing here touches
//! `crates/core/src/overlay.rs`.
//!
//! Keyboard/gamepad operability is delivered by
//! [`mikui_core::headless::Select`] — its `handle_key_down` already
//! opens/closes and moves (and wraps) `highlighted`. This widget only
//! renders whatever `open`/`highlighted`/`selected` the caller currently
//! holds each frame.

use crate::theme::{InputStyle, SelectListStyle};
use crate::types::{CornerRadii, Point, Quad, Rect, Scene, Size, Stroke, TextAlign, TextStyle};

use super::label;

/// Default trigger width when no explicit `width` prop is set.
pub const DEFAULT_WIDTH_PX: f32 = 200.0;

/// Default trigger height — matches shadcn's own `SelectTrigger`
/// (`h-9`).
pub const DEFAULT_TRIGGER_HEIGHT_PX: f32 = 36.0;

/// Default height of each row in the open option list — shared with
/// `bridge::builtins::SelectRenderer`'s own painting and
/// `walker::measure_custom`'s layout-time reservation, the same
/// "neither can drift from what the other paints" reasoning
/// [`super::segmented_select::SEGMENT_WIDTH_PX`] documents.
pub const DEFAULT_OPTION_ROW_HEIGHT_PX: f32 = 32.0;

/// Draw the trigger at `trigger_rect` showing `trigger_label` (the
/// currently-selected option's own text, or `""` if there are no
/// options), then, only when `open`, one row per `option_labels` stacked
/// directly below it. Returns the emitted per-option row rects
/// (index-aligned with `option_labels`) — empty when `open` is `false`.
#[allow(clippy::too_many_arguments)]
pub fn select(
    scene: &mut Scene,
    trigger_rect: Rect,
    trigger_label: &str,
    open: bool,
    option_labels: &[&str],
    highlighted: usize,
    selected: Option<usize>,
    trigger_style: &InputStyle,
    list_style: &SelectListStyle,
) -> Vec<Rect> {
    scene.quad(Quad {
        rect: trigger_rect,
        fill: trigger_style.fill,
        corner_radii: CornerRadii::all(trigger_style.corner_radius),
        stroke: Some(Stroke {
            color: trigger_style.stroke,
            width: trigger_style.stroke_width,
        }),
    });
    let trigger_label_rect = Rect::new(
        Point::new(
            trigger_rect.origin.x + trigger_style.padding.left,
            trigger_rect.origin.y
                + (trigger_rect.size.height - trigger_style.text_style.line_height_px) * 0.5,
        ),
        Size::new(
            (trigger_rect.size.width - trigger_style.padding.left - trigger_style.padding.right)
                .max(0.0),
            trigger_style.text_style.line_height_px,
        ),
    );
    label(
        scene,
        trigger_label_rect,
        trigger_label,
        TextStyle {
            align: TextAlign::Start,
            color: trigger_style.text_color,
            ..trigger_style.text_style
        },
    );

    if !open || option_labels.is_empty() {
        return Vec::new();
    }

    let list_rect = Rect::new(
        Point::new(
            trigger_rect.origin.x,
            trigger_rect.origin.y + trigger_rect.size.height,
        ),
        Size::new(
            trigger_rect.size.width,
            option_labels.len() as f32 * DEFAULT_OPTION_ROW_HEIGHT_PX,
        ),
    );
    scene.quad(Quad {
        rect: list_rect,
        fill: list_style.list_fill,
        corner_radii: CornerRadii::all(list_style.corner_radius),
        stroke: Some(Stroke {
            color: list_style.list_stroke,
            width: list_style.list_stroke_width,
        }),
    });

    let mut rows = Vec::with_capacity(option_labels.len());
    for (index, option_text) in option_labels.iter().enumerate() {
        let row_rect = Rect::new(
            Point::new(
                list_rect.origin.x,
                list_rect.origin.y + DEFAULT_OPTION_ROW_HEIGHT_PX * index as f32,
            ),
            Size::new(list_rect.size.width, DEFAULT_OPTION_ROW_HEIGHT_PX),
        );

        if index == highlighted {
            scene.quad(Quad {
                rect: row_rect,
                fill: list_style.option_highlighted_fill,
                corner_radii: CornerRadii::all(0.0),
                stroke: None,
            });
        }

        let color = if selected == Some(index) {
            list_style.label_selected
        } else {
            list_style.label_idle
        };
        let row_label_rect = Rect::new(
            Point::new(
                row_rect.origin.x + trigger_style.padding.left,
                row_rect.origin.y
                    + (row_rect.size.height - list_style.label_style.line_height_px) * 0.5,
            ),
            Size::new(
                (row_rect.size.width - trigger_style.padding.left - trigger_style.padding.right)
                    .max(0.0),
                list_style.label_style.line_height_px,
            ),
        );
        label(
            scene,
            row_label_rect,
            *option_text,
            TextStyle {
                align: TextAlign::Start,
                color,
                ..list_style.label_style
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
        Scene::new(Size::new(400.0, 400.0))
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

    fn trigger_rect() -> Rect {
        Rect::new(
            Point::new(0.0, 0.0),
            Size::new(DEFAULT_WIDTH_PX, DEFAULT_TRIGGER_HEIGHT_PX),
        )
    }

    #[test]
    fn closed_select_paints_only_the_trigger_and_no_rows() {
        let theme = WgpuTheme::default();
        let trigger_style = theme.input(false);
        let list_style = theme.select_list();
        let mut s = scene();
        let rows = select(
            &mut s,
            trigger_rect(),
            "Light",
            false,
            &["Light", "Dark", "System"],
            0,
            Some(0),
            &trigger_style,
            &list_style,
        );

        assert!(rows.is_empty());
        assert_eq!(quads(&s).len(), 1, "just the trigger box");
    }

    #[test]
    fn open_select_stacks_one_row_per_option_below_the_trigger() {
        let theme = WgpuTheme::default();
        let trigger_style = theme.input(false);
        let list_style = theme.select_list();
        let mut s = scene();
        let rows = select(
            &mut s,
            trigger_rect(),
            "Light",
            true,
            &["Light", "Dark", "System"],
            1,
            Some(0),
            &trigger_style,
            &list_style,
        );

        assert_eq!(rows.len(), 3);
        let trigger_bottom = trigger_rect().origin.y + trigger_rect().size.height;
        assert_eq!(rows[0].origin.y, trigger_bottom);
        assert_eq!(
            rows[1].origin.y,
            trigger_bottom + DEFAULT_OPTION_ROW_HEIGHT_PX
        );
        assert_eq!(
            rows[2].origin.y,
            trigger_bottom + DEFAULT_OPTION_ROW_HEIGHT_PX * 2.0
        );
        // trigger + list background + one highlight quad for the
        // highlighted row (index 1).
        assert_eq!(quads(&s).len(), 3);
    }

    #[test]
    fn only_the_highlighted_row_paints_a_highlight_quad() {
        let theme = WgpuTheme::default();
        let trigger_style = theme.input(false);
        let list_style = theme.select_list();
        let mut s = scene();
        select(
            &mut s,
            trigger_rect(),
            "",
            true,
            &["A", "B"],
            0,
            None,
            &trigger_style,
            &list_style,
        );

        // trigger + list background + exactly one highlight quad.
        assert_eq!(quads(&s).len(), 3);
    }
}
