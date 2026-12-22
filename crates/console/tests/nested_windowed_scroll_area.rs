//! Regression tests for a windowed ScrollArea nested in another ScrollArea or
//! in a Resizable pane.

use std::num::NonZeroU32;

use mikui_console::components::{materialize_windowed_page, walk_tree, Line, ScrollWindow};
use mikui_console::ConsoleResizable;
use mikui_core::components::{Mikui, ScrollArea, Text};
use mikui_core::headless::{PanelLimits, Resizable, ResizableOrientation};

fn windowed() -> ScrollArea {
    ScrollArea::windowed(100, NonZeroU32::new(24).unwrap(), |index| {
        Text::new(format!("Row {index}"))
    })
}

/// Mount the windowed rows, walk the tree and return the rendered lines.
fn render(mut core: Mikui) -> String {
    let scroll = ScrollWindow {
        page_lines: 5,
        ..Default::default()
    };
    materialize_windowed_page(core.tree_mut(), &scroll).unwrap();
    let mut lines: Vec<Line> = Vec::new();
    walk_tree(core.tree(), &mut lines, &mut Vec::new(), scroll);
    format!("{lines:#?}")
}

fn app() -> Mikui {
    Mikui::new().register::<ConsoleResizable>()
}

#[test]
fn top_level_windowed_scroll_area_renders_rows() {
    let out = render(app().child(windowed()));
    assert!(
        out.contains("Row 0"),
        "no \"Row 0\" in rendered lines:
{out}"
    );
}

#[test]
fn windowed_scroll_area_inside_scroll_area_renders_rows() {
    let out = render(app().child(ScrollArea::new().child(windowed())));
    assert!(
        out.contains("Row 0"),
        "no \"Row 0\" in rendered lines:
{out}"
    );
}

#[test]
fn windowed_scroll_area_inside_resizable_pane_renders_rows() {
    let model = Resizable::new(
        ResizableOrientation::Horizontal,
        50.0,
        PanelLimits::default(),
        PanelLimits::default(),
    )
    .unwrap();
    let split = ConsoleResizable::new(model, 6, windowed(), Text::new("x"));
    let out = render(app().child(split));
    assert!(
        out.contains("Row 0"),
        "no \"Row 0\" in rendered lines:
{out}"
    );
}
