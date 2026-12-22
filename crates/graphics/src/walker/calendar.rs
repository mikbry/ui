//! Additional paint for a Calendar's ordinary retained buttons.
use crate::types::{CornerRadii, Point, Quad, Rect, Size, Text, TextAlign};
use crate::{Scene, TextStyle};

pub(super) fn day_label(
    scene: &mut Scene,
    rect: Rect,
    label: &str,
    style: TextStyle,
    unavailable: bool,
) {
    let (day, note) = label
        .split_once('\n')
        .map_or((label, None), |(day, note)| (day, Some(note)));
    if day.is_empty() {
        return;
    }
    let compact = note.is_some();
    let center = rect.center();
    let line_height = if compact { 15.0 } else { style.line_height_px };
    let y = if compact {
        center.y - 14.0
    } else {
        center.y - line_height / 2.0
    };
    scene.text(Text {
        rect: Rect::new(
            Point::new(rect.origin.x, y),
            Size::new(rect.size.width, line_height),
        ),
        content: day.to_owned(),
        style: TextStyle {
            align: TextAlign::Center,
            line_height_px: line_height,
            ..style
        },
    });
    if let Some(note) = note {
        scene.text(Text {
            rect: Rect::new(
                Point::new(rect.origin.x, center.y + 2.0),
                Size::new(rect.size.width, 13.0),
            ),
            content: note.to_owned(),
            style: TextStyle {
                align: TextAlign::Center,
                font_size_px: 12.0,
                line_height_px: 13.0,
                color: style.color.multiply_alpha(0.7),
                ..style
            },
        });
    }
    if unavailable {
        let width = if day.chars().count() > 1 { 15.0 } else { 8.0 };
        scene.quad(Quad {
            rect: Rect::new(
                Point::new(center.x - width / 2.0, center.y),
                Size::new(width, 1.0),
            ),
            fill: style.color,
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        });
    }
}
