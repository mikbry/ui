//! Additional paint for a Calendar's ordinary retained buttons.
use crate::scene::{Quad, Text};
use crate::types::{Color, CornerRadii, Point, Rect, Size, TextAlign};
use crate::{Scene, TextStyle};
use mikui_core::components::calendar;
use mikui_runtime::{AppTree, Node, NodeId};

/// Whether the day is the first and the last one of its week.
pub(super) fn week_ends(tree: &AppTree, node: &Node) -> (bool, bool) {
    let week = node.parent.and_then(|parent| tree.get(parent));
    let children = week.map_or(&[][..], |week| &week.children[..]);
    let day = |&&id: &&NodeId| {
        tree.get(id)
            .is_some_and(|child| calendar::has_token(child, calendar::DAY))
    };
    (
        children.iter().find(day) == Some(&node.id),
        children.iter().rev().find(day) == Some(&node.id),
    )
}

pub(super) fn day_label(
    scene: &mut Scene,
    rect: Rect,
    label: &str,
    style: TextStyle,
    note_color: Color,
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
    // With a note: a 14px number line, 4px, then the note's 16px line.
    let line_height = if compact { 14.0 } else { style.line_height_px };
    let y = if compact {
        center.y - 17.0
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
                Point::new(rect.origin.x, center.y + 1.0),
                Size::new(rect.size.width, 16.0),
            ),
            content: note.to_owned(),
            style: TextStyle {
                align: TextAlign::Center,
                font_size_px: 12.0,
                line_height_px: 16.0,
                color: note_color,
                ..style
            },
        });
    }
    if unavailable {
        let width = if day.chars().count() > 1 { 15.0 } else { 8.0 };
        scene.quad(Quad {
            rect: Rect::new(
                Point::new(
                    center.x - width / 2.0,
                    // Through the number, which a note moves up.
                    if compact { center.y - 10.0 } else { center.y },
                ),
                Size::new(width, 1.0),
            ),
            fill: style.color,
            corner_radii: CornerRadii::all(0.0),
            stroke: None,
        });
    }
}
