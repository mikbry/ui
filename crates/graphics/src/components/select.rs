//! Select paints the supplied trigger and rows. The legacy presentation
//! reserves the list in flow. Intrinsically sized triggers keep their
//! measured box while the list paints above or below the control.
//!
//! Keyboard/gamepad operability is delivered by
//! [`mikui_core::headless::Select`] — its `handle_key_down` already
//! opens/closes and moves (and wraps) `highlighted`. This widget only
//! renders whatever `open`/`highlighted`/`selected` the caller currently
//! holds each frame.

use crate::scene::{Quad, Scene, Stroke};
use crate::theme::{InputStyle, SelectListStyle};
use crate::types::{CornerRadii, Point, Rect, Size, TextAlign, TextStyle};

use super::label;
use mikui_core::components::select::Row;

pub(crate) fn trigger_height(props: &serde_json::Value) -> f32 {
    if let Some(height) = props["trigger_height"]
        .as_f64()
        .filter(|height| (20.0..=48.0).contains(height))
    {
        height as f32
    } else if props["small"] == true {
        32.0
    } else {
        DEFAULT_TRIGGER_HEIGHT_PX
    }
}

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
    let rows: Vec<_> = option_labels
        .iter()
        .enumerate()
        .map(|(index, label)| Row::Option {
            index,
            label,
            disabled: false,
        })
        .collect();
    paint(
        scene,
        trigger_rect,
        trigger_label,
        open,
        &rows,
        highlighted,
        selected,
        trigger_style,
        list_style,
        trigger_rect.size.width,
        false,
        None,
        false,
        trigger_rect.height_end(),
        DEFAULT_OPTION_ROW_HEIGHT_PX,
    )
    .0
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn paint(
    scene: &mut Scene,
    trigger_rect: Rect,
    trigger_label: &str,
    open: bool,
    option_labels: &[Row<'_>],
    highlighted: usize,
    selected: Option<usize>,
    trigger_style: &InputStyle,
    list_style: &SelectListStyle,
    list_width: f32,
    native: bool,
    icon: Option<(f32, f32, crate::types::Color)>,
    rtl: bool,
    list_top: f32,
    row_height: f32,
) -> (Vec<Rect>, usize) {
    scene.quad(Quad {
        rect: trigger_rect,
        fill: trigger_style.fill,
        corner_radii: CornerRadii::all(trigger_style.corner_radius),
        stroke: Some(Stroke {
            color: trigger_style.stroke,
            width: trigger_style.stroke_width,
        }),
    });
    let compact = trigger_rect.size.height <= 28.0;
    let left = if compact && icon.is_none() {
        trigger_style.padding.left.min(7.0)
    } else {
        trigger_style.padding.left
    };
    let mut right = trigger_style.padding.right;
    if native && trigger_rect.size.width >= 36.0 {
        // Reserve the Base UI trigger's 16px icon, 6px gap and 8px end
        // padding. The older 36px inset clipped labels that fit beside it.
        if icon.is_none() {
            right = if compact { 22.0 } else { 30.0 };
        }
        let (inset, offset, length, stroke, color) = match icon {
            // The native chevron spans half its square viewport. Each
            // diagonal has round caps extending half a stroke past its ends.
            Some((inset, size, color)) => {
                let stroke = size / 12.;
                (
                    inset,
                    size / 8.,
                    size / 4. * std::f32::consts::SQRT_2 + stroke,
                    stroke,
                    color,
                )
            }
            None => (
                right - 8.,
                2.,
                7.,
                1.5,
                trigger_style.text_color.multiply_alpha(0.5),
            ),
        };
        let icon_x = if rtl {
            trigger_rect.origin.x + inset
        } else {
            trigger_rect.origin.x + trigger_rect.size.width - inset
        };
        // Two strokes keep the chevron independent of font coverage.
        let center = trigger_rect.center();
        for sign in [-1.0, 1.0] {
            let pivot = Point::new(icon_x + sign * offset, center.y);
            scene.push_transform(crate::scene::NodeTransform {
                pivot,
                rotation: -sign * std::f32::consts::FRAC_PI_4,
                scale: 1.0,
                opacity: 1.0,
            });
            scene.quad(Quad {
                rect: Rect::new(
                    Point::new(pivot.x - length / 2., pivot.y - stroke / 2.),
                    Size::new(length, stroke),
                ),
                fill: color,
                corner_radii: CornerRadii::all(stroke / 2.),
                stroke: None,
            });
            scene.pop_transform();
        }
    }
    let trigger_label_rect = Rect::new(
        Point::new(
            trigger_rect.origin.x + if rtl { right } else { left },
            trigger_rect.origin.y
                + (trigger_rect.size.height - trigger_style.text_style.line_height_px) * 0.5,
        ),
        Size::new(
            (trigger_rect.size.width - left - right).max(0.0),
            trigger_style.text_style.line_height_px,
        ),
    );
    label(
        scene,
        trigger_label_rect,
        trigger_label,
        TextStyle {
            align: if rtl {
                TextAlign::End
            } else {
                TextAlign::Start
            },
            color: trigger_style.text_color,
            ..trigger_style.text_style
        },
    );

    let popup_start = scene.primitives.len();
    if !open || option_labels.is_empty() {
        return (Vec::new(), popup_start);
    }

    let list_rect = Rect::new(
        Point::new(trigger_rect.origin.x, list_top),
        Size::new(list_width, option_labels.len() as f32 * row_height),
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
    for (row, item) in option_labels.iter().enumerate() {
        let (index, option_text, disabled) = match *item {
            Row::Group(label) => (None, label, true),
            Row::Option {
                index,
                label,
                disabled,
            } => (Some(index), label, disabled),
        };
        let row_rect = Rect::new(
            Point::new(
                list_rect.origin.x,
                list_rect.origin.y + row_height * row as f32,
            ),
            Size::new(list_rect.size.width, row_height),
        );

        if !disabled && index == Some(highlighted) {
            scene.quad(Quad {
                rect: row_rect,
                fill: list_style.option_highlighted_fill,
                corner_radii: if native {
                    let top = if row == 0 {
                        list_style.corner_radius
                    } else {
                        0.
                    };
                    let bottom = if row + 1 == option_labels.len() {
                        list_style.corner_radius
                    } else {
                        0.
                    };
                    CornerRadii {
                        top_left: top,
                        top_right: top,
                        bottom_left: bottom,
                        bottom_right: bottom,
                    }
                } else {
                    CornerRadii::all(0.)
                },
                stroke: None,
            });
        }

        let color = if disabled {
            list_style
                .label_idle
                .multiply_alpha(if index.is_none() { 0.7 } else { 0.45 })
        } else if selected == index {
            list_style.label_selected
        } else {
            list_style.label_idle
        };
        let indent = if native && index.is_some() { 12.0 } else { 0.0 };
        let row_end = if icon.is_some() {
            trigger_style.padding.left
        } else {
            trigger_style.padding.right
        };
        let row_label_rect = Rect::new(
            Point::new(
                row_rect.origin.x
                    + if rtl {
                        row_end
                    } else {
                        trigger_style.padding.left + indent
                    },
                row_rect.origin.y
                    + (row_rect.size.height - list_style.label_style.line_height_px) * 0.5,
            ),
            Size::new(
                (row_rect.size.width - indent - trigger_style.padding.left - row_end).max(0.0),
                list_style.label_style.line_height_px,
            ),
        );
        label(
            scene,
            row_label_rect,
            option_text,
            TextStyle {
                align: if rtl {
                    TextAlign::End
                } else {
                    TextAlign::Start
                },
                color,
                ..list_style.label_style
            },
        );

        rows.push(row_rect);
    }

    (rows, popup_start)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Primitive;
    use crate::theme::WgpuTheme;
    use crate::types::Size;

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
