//! Paging a windowed ScrollArea nested in a ScrollArea or a split pane,
//! through the calls the Tab, PageUp and PageDown keys make.

use super::*;
use crate::ConsoleResizable;
use mikui_core::components::{ScrollArea, Text, View};
use mikui_core::headless::{PanelLimits, Resizable, ResizableOrientation};
use std::{cell::Cell, num::NonZeroU32, rc::Rc};

const SIZE: (u16, u16) = (80, 24);

fn list(count: usize) -> ScrollArea {
    ScrollArea::windowed(count, NonZeroU32::new(24).unwrap(), |index| {
        Text::new(format!("Row {index}"))
    })
}

fn split(rows: u16, primary: impl Component + 'static) -> ConsoleResizable {
    let model = Resizable::new(
        ResizableOrientation::Horizontal,
        50.0,
        PanelLimits::default(),
        PanelLimits::default(),
    )
    .unwrap();
    ConsoleResizable::new(model, rows, primary, Text::new("x"))
}

fn start(child: impl Component + 'static) -> Mikui {
    let mut app = Mikui::new().unwrap().child(child);
    app.handle_resize(SIZE);
    app.sync_focused_scroll_area();
    app
}

/// The painted text of each line, left pane only where there is a split.
fn screen(app: &mut Mikui) -> Vec<String> {
    let frame = app.interactive_frame(SIZE).unwrap();
    frame
        .rows
        .iter()
        .map(|spans| {
            let line: String = spans.iter().map(|span| span.content().as_str()).collect();
            line.split(['│', '║']).next().unwrap().trim().to_owned()
        })
        .collect()
}

/// The stored page and the page count of `area`.
fn page(app: &Mikui, area: NodeId) -> (usize, usize) {
    let total = app
        .layout
        .iter()
        .find_map(|line| total_pages(line, area))
        .unwrap_or(1);
    let page = app
        .app
        .scroll_pages()
        .iter()
        .find(|(id, _)| *id == area)
        .map_or(0, |(_, page)| *page);
    (page, total)
}

fn total_pages(line: &Line, area: NodeId) -> Option<usize> {
    match line {
        Line::ScrollIndicator {
            area: own,
            total_pages,
            ..
        } if *own == area => Some(*total_pages),
        Line::ResizeRow(row) => [&row.primary, &row.secondary]
            .into_iter()
            .flatten()
            .find_map(|line| total_pages(line, area)),
        _ => None,
    }
}

fn focus(app: &mut Mikui, area: NodeId) {
    for _ in 0..app.scroll_area_ids.len() {
        if app.app.focused_scroll_area() == Some(area) {
            return;
        }
        app.app.focus_next_scroll_area(&app.scroll_area_ids);
    }
    assert_eq!(app.app.focused_scroll_area(), Some(area), "Tab reaches it");
}

fn page_down(app: &mut Mikui) {
    app.app.scroll_page_down();
    app.build_layout();
}

fn page_up(app: &mut Mikui) {
    app.app.scroll_page_up();
    app.build_layout();
}

fn count(seen: &[String], label: &str) -> usize {
    seen.iter().filter(|line| *line == label).count()
}

/// Page through `area` and return every painted line.
fn sweep(app: &mut Mikui, area: NodeId) -> Vec<String> {
    focus(app, area);
    let mut seen = screen(app);
    while page(app, area).0 + 1 < page(app, area).1 {
        page_down(app);
        seen.extend(screen(app));
    }
    seen
}

#[test]
fn pages_a_windowed_area_nested_in_a_scroll_area() {
    let mut app = start(ScrollArea::new().child(list(100)));
    let [inner, outer] = app.scroll_area_ids[..] else {
        panic!("two paged areas: {:?}", app.scroll_area_ids);
    };
    // The outer area has one page, so PageDown starts on the list.
    assert_eq!(app.app.focused_scroll_area(), Some(inner));
    assert_eq!(page(&app, outer), (0, 1));
    assert!(screen(&mut app).contains(&"Row 0".into()));

    page_down(&mut app);
    assert_eq!(page(&app, inner).0, 1);
    assert_eq!(page(&app, outer), (0, 1));
    let second = screen(&mut app);
    assert!(!second.contains(&"Row 0".into()), "{second:#?}");

    page_up(&mut app);
    assert!(screen(&mut app).contains(&"Row 0".into()));

    let seen = sweep(&mut app, inner);
    for row in 0..100 {
        assert_eq!(count(&seen, &format!("Row {row}")), 1, "Row {row}");
    }
}

#[test]
fn outer_pages_hold_the_nested_rows_once_between_its_own_content() {
    let mut outer_area = ScrollArea::new();
    for i in 0..30 {
        outer_area = outer_area.child(Text::new(format!("Before {i}")));
    }
    outer_area = outer_area.child(list(100));
    for i in 0..30 {
        outer_area = outer_area.child(Text::new(format!("After {i}")));
    }
    let mut app = start(
        View::new()
            .child(Text::new("Heading"))
            .child(outer_area)
            .child(Text::new("Footer")),
    );
    let [outer, inner] = app.scroll_area_ids[..] else {
        panic!("two paged areas: {:?}", app.scroll_area_ids);
    };
    assert!(page(&app, outer).1 > 1);
    assert_eq!(app.app.focused_scroll_area(), Some(outer));

    // The list's indicator is not on the first outer page, so count from the
    // rows its page holds.
    let pages = 100_usize.div_ceil(app.core.tree().mounted_windowed_rows(inner).len());
    assert!(pages > 1);
    let mut rows = Vec::new();
    for nested_page in 0..pages {
        focus(&mut app, outer);
        while page(&app, outer).0 > 0 {
            page_up(&mut app);
        }
        let seen = sweep(&mut app, outer);
        for i in 0..30 {
            for label in [format!("Before {i}"), format!("After {i}")] {
                assert_eq!(count(&seen, &label), 1, "{label}");
            }
        }
        // Heading and footer stay, and nothing runs past the screen.
        assert!(app.layout.len() + usize::from(CONTENT_START_ROW) < usize::from(SIZE.1));
        rows.extend(seen.into_iter().filter(|line| line.starts_with("Row ")));
        if nested_page + 1 < pages {
            focus(&mut app, inner);
            page_down(&mut app);
        }
    }
    let expected: Vec<_> = (0..100).map(|row| format!("Row {row}")).collect();
    assert_eq!(rows, expected);
}

#[test]
fn pages_a_windowed_area_below_a_heading_in_a_split_pane() {
    let mut app = start(split(
        8,
        View::new().child(Text::new("Title")).child(list(40)),
    ));
    let [area] = app.scroll_area_ids[..] else {
        panic!("one paged area: {:?}", app.scroll_area_ids);
    };
    let first = screen(&mut app);
    assert!(first.contains(&"Row 0".into()), "{first:#?}");
    assert!(
        first.iter().any(|line| line.starts_with("> [1/")),
        "{first:#?}"
    );
    let seen = sweep(&mut app, area);
    for row in 0..40 {
        assert_eq!(count(&seen, &format!("Row {row}")), 1, "Row {row}");
    }
}

#[test]
fn a_split_shortened_by_the_list_above_it_mounts_the_rows_it_shows() {
    let items = ScrollArea::windowed(40, NonZeroU32::new(24).unwrap(), |index| {
        Text::new(format!("Item {index}"))
    });
    let mut app = start(View::new().child(list(60)).child(split(20, items)));
    let [_, nested] = app.scroll_area_ids[..] else {
        panic!("two paged areas: {:?}", app.scroll_area_ids);
    };
    let seen = sweep(&mut app, nested);
    let in_pane: Vec<_> = app
        .layout
        .iter()
        .filter(|line| matches!(line, Line::ResizeRow(_)))
        .collect();
    assert!(in_pane.len() < 20, "the fixture must shorten the split");
    assert!(page(&app, nested).1 > 1);
    for item in 0..40 {
        assert_eq!(count(&seen, &format!("Item {item}")), 1, "Item {item}");
    }
}

#[test]
fn a_long_nested_list_stays_windowed() {
    let built = Rc::new(Cell::new(0));
    let long = || {
        let built = Rc::clone(&built);
        ScrollArea::windowed(100_000, NonZeroU32::new(24).unwrap(), move |index| {
            built.set(built.get() + 1);
            Text::new(format!("Row {index}"))
        })
    };
    let mut app = start(
        View::new()
            .child(ScrollArea::new().child(long()))
            .child(split(6, long())),
    );
    let areas = app.scroll_area_ids.clone();
    let mounted: usize = areas
        .iter()
        .map(|area| app.core.tree().mounted_windowed_rows(*area).len())
        .sum();
    assert!(mounted > 0 && mounted < 30, "{mounted}");
    assert_eq!(built.get(), mounted);
    assert!(app.layout.len() < 30);

    // A rebuild of the same pages builds nothing new.
    app.build_layout();
    assert_eq!(built.get(), mounted);
}

#[test]
fn a_list_in_a_split_pane_leaves_room_for_what_follows_it() {
    let mut app = start(split(
        12,
        View::new()
            .child(Text::new("Title"))
            .child(list(40))
            .child(Text::new("Footer"))
            .child(mikui_core::components::Button::new("Apply")),
    ));
    let [area] = app.scroll_area_ids[..] else {
        panic!("one paged area: {:?}", app.scroll_area_ids);
    };
    let mut rows = Vec::new();
    loop {
        let shown = screen(&mut app);
        assert!(shown.contains(&"Footer".into()), "{shown:#?}");
        assert!(
            shown.iter().any(|line| line.contains("Apply")),
            "{shown:#?}"
        );
        rows.extend(shown.into_iter().filter(|line| line.starts_with("Row ")));
        if page(&app, area).0 + 1 == page(&app, area).1 {
            break;
        }
        page_down(&mut app);
    }
    let expected: Vec<_> = (0..40).map(|row| format!("Row {row}")).collect();
    assert_eq!(rows, expected);
}

#[test]
fn a_rebuild_keeps_the_rows_of_a_shortened_split() {
    let built = Rc::new(Cell::new(0));
    let counter = Rc::clone(&built);
    let buttons = ScrollArea::windowed(40, NonZeroU32::new(24).unwrap(), move |index| {
        counter.set(counter.get() + 1);
        mikui_core::components::Button::new(format!("Item {index}"))
    });
    let mut app = start(View::new().child(list(60)).child(split(20, buttons)));
    let [_, nested] = app.scroll_area_ids[..] else {
        panic!("two paged areas: {:?}", app.scroll_area_ids);
    };
    focus(&mut app, nested);
    page_down(&mut app);
    let second = app
        .selectables
        .iter()
        .enumerate()
        .filter(|(_, control)| control.scroll_area() == Some(nested))
        .nth(1)
        .unwrap()
        .0;
    app.app.set_selected_index(second);
    let selected = app.selectables[second].id();
    let before = built.get();
    app.build_layout();
    app.build_layout();
    assert_eq!(built.get(), before, "rows were built again");
    assert_eq!(app.selectables[app.app.selected_index()].id(), selected);
}
