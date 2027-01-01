//! `Tabs` as one console row over its panels.

use super::*;
use crate::components::retained_layout::RetainedLayout;
use crate::renderer::frame::StyledFrame;
use crossterm::style::Attribute;
use mikui_core::components::{
    Button, TabItem, Table, TableCell, TableRow, Tabs, TabsOrientation, TabsVariant, Text,
};
use std::cell::RefCell;
use std::rc::Rc;

type Seen = Rc<RefCell<Vec<usize>>>;

fn mounted(child: impl Component + 'static) -> Mikui {
    let mut app = Mikui::new().expect("init mikui-console").child(child);
    app.build_layout();
    app
}

fn record(tabs: Tabs, seen: &Seen) -> Tabs {
    let seen = Rc::clone(seen);
    tabs.on_change(move |index| seen.borrow_mut().push(index))
}

fn bar(app: &Mikui, row: usize) -> &ConsoleTabs {
    let Selectable::Tabs(tabs) = &app.selectables[row] else {
        panic!("row {row} is not a Tabs bar")
    };
    tabs
}

fn bar_text(app: &Mikui, row: usize, focused: bool) -> String {
    tabs_styled_content(bar(app, row), focused)
        .iter()
        .map(|span| span.content().as_str())
        .collect()
}

/// The row of the bar as a frame holds it: its text, and what of it is dim.
fn painted(app: &Mikui) -> (String, String) {
    let size = (80, 24);
    let mut frame = StyledFrame::new(size);
    app.render_content(true, size, &mut frame).unwrap();
    let spans = frame
        .rows
        .iter()
        .find(|row| row.iter().any(|span| span.content().contains('[')))
        .expect("a bar row");
    let text = |dim: bool| {
        spans
            .iter()
            .filter(|span| !dim || span.style().attributes.has(Attribute::Dim))
            .map(|span| span.content().as_str())
            .collect::<String>()
    };
    (text(false), text(true))
}

fn body(text: &str) -> Line {
    Line::Body(text.to_string())
}

fn three(middle_disabled: bool) -> Tabs {
    Tabs::new()
        .tab("A", Text::new("first"))
        .item(
            TabItem::new("B")
                .content(Text::new("second"))
                .disabled(middle_disabled),
        )
        .tab("C", Text::new("third"))
}

#[test]
fn a_disabled_tab_is_dim_and_passed_over_both_ways() {
    let seen = Seen::default();
    let mut app = mounted(record(three(true), &seen));
    assert_eq!(app.selectables.len(), 1);
    assert_eq!(painted(&app), ("    [A] B C".into(), "B".into()));
    // With the cursor elsewhere.
    app.app.set_selected_index(1);
    assert_eq!(painted(&app), ("    [A] B C".into(), "B".into()));
    app.app.set_selected_index(0);

    app.adjust_selected(true);
    assert_eq!(bar(&app, 0).selected, 2);
    assert_eq!(*seen.borrow(), [2]);
    assert!(app.layout.contains(&body("third")));
    assert!(!app.layout.contains(&body("first")));

    app.adjust_selected(false);
    assert_eq!(bar(&app, 0).selected, 0);
    assert_eq!(*seen.borrow(), [2, 0], "once for each move");
}

#[test]
fn a_tab_without_content_shows_no_panel() {
    let seen = Seen::default();
    let tabs = Tabs::new()
        .tab("A", Text::new("first"))
        .item(TabItem::new("B"));
    let mut app = mounted(record(tabs, &seen));

    app.adjust_selected(true);
    assert_eq!(app.layout, [Line::Tabs(0)]);
    assert_eq!(*seen.borrow(), [1]);
    app.adjust_selected(true);
    assert!(app.layout.contains(&body("first")));
    assert_eq!(*seen.borrow(), [1, 0]);
}

#[test]
fn bars_with_nothing_to_select_do_not_panic() {
    let none_enabled = || {
        Tabs::new()
            .item(TabItem::new("A").disabled(true))
            .item(TabItem::new("B").disabled(true))
    };
    for tabs in [Tabs::new(), none_enabled()] {
        let mut app = mounted(tabs);
        assert_eq!(app.layout, [Line::Tabs(0)]);
        app.adjust_selected(true);
        app.adjust_selected(false);
        app.handle_enter();
        assert_eq!(app.selectables[0].label(), "");
        let text = bar_text(&app, 0, true);
        assert!(!text.contains("[A]") && !text.contains("[B]"), "{text:?}");
    }
}

#[test]
fn a_disabled_group_is_one_row_that_does_not_move() {
    let seen = Seen::default();
    let mut app = mounted(record(three(true).disabled(true), &seen));
    assert!(bar(&app, 0).disabled);
    assert!(!app.selectables[0].is_adjustable());
    assert_eq!(bar_text(&app, 0, false), "[A] B C");
    app.adjust_selected(true);
    assert_eq!(bar(&app, 0).selected, 0);
    assert!(seen.borrow().is_empty());
}

#[test]
fn nested_tabs_have_a_row_each_and_move_apart() {
    let (outer, inner) = (Seen::default(), Seen::default());
    let nested = record(
        Tabs::new()
            .tab("X", Text::new("x"))
            .tab("Y", Text::new("y")),
        &inner,
    );
    let tabs = record(
        Tabs::new().tab("A", nested).tab("B", Text::new("b")),
        &outer,
    );
    let mut app = mounted(tabs);
    assert_eq!(app.selectables.len(), 2);

    app.step_cursor(false);
    app.adjust_selected(true);
    assert_eq!(bar(&app, 0).selected, 0);
    assert_eq!(bar(&app, 1).selected, 1);
    assert!(app.layout.contains(&body("y")));
    assert!(outer.borrow().is_empty());
    assert_eq!(*inner.borrow(), [1]);

    app.step_cursor(true);
    app.adjust_selected(true);
    assert_eq!(app.selectables.len(), 1, "the hidden panel holds the bar");
    assert_eq!(*outer.borrow(), [1]);
}

#[test]
fn the_control_in_a_panel_comes_after_the_bar() {
    let pressed = Rc::new(RefCell::new(0));
    let count = Rc::clone(&pressed);
    let tabs = Tabs::new().tab(
        "A",
        Button::new("Save").on_press(move || *count.borrow_mut() += 1),
    );
    let mut app = mounted(tabs);
    assert_eq!(app.selectables.len(), 2);
    assert!(matches!(app.selectables[0], Selectable::Tabs(_)));
    app.step_cursor(false);
    assert_eq!(app.selectables[app.app.selected_index()].label(), "Save");
    app.handle_enter();
    assert_eq!(*pressed.borrow(), 1);
}

#[test]
fn the_retained_layout_draws_the_bar_too() {
    let mut app = mounted(three(false));
    let full = app.layout.clone();
    app.retained_layout = Some(RetainedLayout::default());
    app.build_layout();
    assert_eq!(app.layout, full);
    assert_eq!(bar(&app, 0).labels, ["A", "B", "C"]);
}

#[test]
fn orientation_variant_and_icons_change_nothing() {
    let icon = || mikui_core::prelude::VectorDocument {
        width: None,
        height: None,
        view_box: None,
        shapes: Vec::new(),
    };
    let tabs = || {
        Tabs::new()
            .item(TabItem::new("A").content(Text::new("first")).icon(icon()))
            .tab("B", Text::new("second"))
    };
    let default = mounted(tabs());
    for other in [
        tabs().orientation(TabsOrientation::Vertical),
        tabs().variant(TabsVariant::Line),
    ] {
        let other = mounted(other);
        assert_eq!(other.layout, default.layout);
        assert_eq!(bar_text(&other, 0, false), bar_text(&default, 0, false));
    }
}

#[test]
fn a_table_cell_holds_the_panels_text_without_the_labels() {
    let tabs = Tabs::new().tab("Long label", Text::new("x"));
    let table = Table::new().row(TableRow::new().cell(TableCell::new().child(tabs)));
    let app = mounted(table);
    assert!(app.selectables.is_empty());
    assert!(
        app.layout.contains(&Line::TableRow("x".into())),
        "{:?}",
        app.layout
    );
}
