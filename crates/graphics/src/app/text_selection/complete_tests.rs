//! Copying a selection whose rows are not all mounted.

use std::cell::{Cell, RefCell};
use std::num::NonZeroU32;
use std::rc::Rc;

use mikui_core::components::{Button, Mikui, ScrollArea, Table, TableCell, TableRow, Text, View};
use mikui_runtime::{ClassParseError, TextVariant, WindowedRows};

use super::*;

const ROWS: usize = 10_000;

/// The indices a row factory was called for.
type Built = Rc<RefCell<Vec<usize>>>;

fn height() -> NonZeroU32 {
    NonZeroU32::new(24).unwrap()
}

/// A row of four cells, the third one empty.
fn row(index: usize) -> TableRow {
    TableRow::new()
        .cell(TableCell::text(format!("row {index}")))
        .cell(TableCell::text(format!("name {index}")))
        .cell(TableCell::text(""))
        .cell(TableCell::text(format!("state {index}")))
}

fn line(index: usize) -> String {
    format!("row {index}\tname {index}\t\tstate {index}")
}

fn lines(rows: std::ops::RangeInclusive<usize>) -> String {
    rows.map(line).collect::<Vec<_>>().join("\n")
}

fn page(count: usize, selectable: bool, built: &Built) -> Window {
    let built = built.clone();
    window(
        Mikui::new().child(
            View::new()
                .class("flex flex-col")
                .selectable(selectable)
                .child(
                    ScrollArea::windowed(count, height(), move |index| {
                        built.borrow_mut().push(index);
                        Table::new().row(row(index))
                    })
                    .class("h-96"),
                ),
        ),
    )
}

impl Window {
    /// The collections of the window, in tree order of their ids.
    fn areas(&self) -> Vec<NodeId> {
        let core = self.core.as_ref().unwrap().borrow();
        let tree = core.tree();
        let areas = tree
            .nodes()
            .map(|node| node.id)
            .filter(|&id| tree.windowed_rows(id).is_some())
            .collect();
        areas
    }

    fn scroll_to(&mut self, row: usize) {
        let area = self.areas()[0];
        self.interaction
            .scroll_offsets
            .insert(area, row as f32 * 24.0);
        self.app.rebuild_scene_from_tree();
    }

    fn mounted(&self) -> Vec<(usize, NodeId)> {
        let area = self.areas()[0];
        let core = self.core.as_ref().unwrap().borrow();
        let rows = core.tree().mounted_windowed_rows(area).to_vec();
        rows
    }

    /// A Shift and click.
    fn extend_to(&mut self, point: Point) {
        self.app.shift_held = true;
        self.click(point);
        self.app.shift_held = false;
    }

    /// The offsets of the two ends of the selection in their texts.
    fn offsets(&self) -> (usize, usize) {
        let core = self.core.as_ref().unwrap().borrow();
        let selection = self.interaction.text_selection(core.tree()).unwrap();
        let offset = |position| match position {
            TextPosition::Row { offset, .. } => offset,
            TextPosition::Node { offset, .. } => offset,
        };
        (offset(selection.anchor), offset(selection.focus))
    }

    /// What a copy must leave as it was.
    fn trace(&self) -> impl PartialEq + std::fmt::Debug {
        let areas = self.areas();
        let core = self.core.as_ref().unwrap().borrow();
        let tree = core.tree();
        let selection = self
            .interaction
            .text_selection(tree)
            .map(|selection| (selection.anchor, selection.focus));
        let mut nodes: Vec<_> = tree
            .nodes()
            .map(|node| (node.id.index(), node.id.generation()))
            .collect();
        nodes.sort_unstable();
        (
            areas
                .iter()
                .map(|&area| tree.mounted_windowed_rows(area).to_vec())
                .collect::<Vec<_>>(),
            (tree.subtree_revision(tree.root()), tree.epoch()),
            tree.is_dirty(),
            self.interaction.scroll_offsets.clone(),
            (self.interaction.focused_node, tree.focused_text_field()),
            selection,
            nodes,
        )
    }

    /// Copy, and check that nothing but the clipboard changed.
    fn copy_without_a_trace(&mut self) -> Option<String> {
        // Settle what earlier input left to draw, a row's fading ground too.
        self.app.update_frame();
        if let Some(registry) = &self.app.registry {
            registry.settle_motion();
        }
        self.app.rebuild_scene_from_tree();
        let before = self.trace();
        let copied = self.copy();
        assert_eq!(self.trace(), before);
        assert!(!self.app.update_frame(), "a copy asks for no frame");
        copied
    }
}

/// Each row that is not mounted was built once and no mounted one was.
fn assert_built_once(built: &Built, mounted: &[(usize, NodeId)], rows: std::ops::Range<usize>) {
    let mut calls = built.borrow().clone();
    calls.sort_unstable();
    let expected: Vec<usize> = rows
        .filter(|row| !mounted.iter().any(|(at, _)| at == row))
        .collect();
    assert_eq!(calls, expected);
}

#[test]
fn select_all_copies_every_row_of_a_long_table() {
    let built = Built::default();
    let mut w = page(ROWS, true, &built);
    w.click(w.start("row 0"));
    assert_eq!(w.select_all(), Some(true));
    let mounted = w.mounted();
    built.borrow_mut().clear();
    // Painting and scrolling build no row for the selection.
    w.app.rebuild_scene_from_tree();
    assert!(built.borrow().is_empty());

    let copied = w.copy_without_a_trace().expect("copied");
    assert_built_once(&built, &mounted, 0..ROWS);
    let copied: Vec<&str> = copied.split('\n').collect();
    assert_eq!(copied.len(), ROWS);
    for index in [0, mounted.len(), ROWS / 2, ROWS - 1] {
        assert_eq!(copied[index], line(index));
    }
}

#[test]
fn a_selection_across_thousands_of_rows_is_copied_with_partial_ends() {
    let built = Built::default();
    let mut w = page(ROWS, true, &built);
    w.press(w.at("name 3", 20.0));
    w.moved(w.at("name 5", 20.0));
    w.release(w.at("name 5", 20.0));
    w.scroll_to(5_000);
    w.extend_to(w.at("name 5003", 30.0));
    let (start, end) = w.offsets();
    assert!(start > 0 && end > 0 && end < "name 5003".len());
    assert!(w.highlights() > 0);

    let expected = format!(
        "{}\t\tstate 3\n{}\nrow 5003\t{}",
        &"name 3"[start..],
        lines(4..=5_002),
        &"name 5003"[..end],
    );
    let check = |w: &mut Window| {
        let mounted = w.mounted();
        built.borrow_mut().clear();
        assert_eq!(w.copy_without_a_trace().as_deref(), Some(expected.as_str()));
        assert_built_once(&built, &mounted, 3..5_004);
    };
    // The start row is out of view, then both end rows are.
    check(&mut w);
    w.scroll_to(9_000);
    check(&mut w);
    w.scroll_to(0);
    assert!(w.highlights() > 0, "painted again");
    check(&mut w);

    // Backward: the anchor stays, and the focus goes before it.
    w.extend_to(w.at("row 1", 12.0));
    let (_, before) = w.offsets();
    assert!(before > 0);
    let expected = format!(
        "{}\tname 1\t\tstate 1\n{}\nrow 3\t{}",
        &"row 1"[before..],
        line(2),
        &"name 3"[..start],
    );
    w.scroll_to(7_000);
    assert_eq!(w.copy_without_a_trace().as_deref(), Some(expected.as_str()));
}

#[cfg(all(target_os = "macos", feature = "appkit-host"))]
#[test]
fn the_appkit_copy_shortcut_copies_the_rows_out_of_view_too() {
    use crate::app::AppKitChord;

    const MAC_C: u16 = 8;
    let built = Built::default();
    let mut w = page(500, true, &built);
    w.click(w.start("row 0"));
    w.select_all();
    let chord = AppKitChord {
        command: true,
        control: false,
        shift: false,
        option: false,
    };
    w.app.cmd_held = true;
    w.app.appkit_shortcut_key(MAC_C, chord, Some("c"));
    w.app.cmd_held = false;
    assert_eq!(*w.clipboard.0.borrow(), [lines(0..=499)]);
}

/// What a row of `rows_with_guards` runs when its button's handler is dropped.
type OnDrop = Rc<RefCell<Box<dyn FnMut()>>>;

struct Guard(OnDrop);

impl Drop for Guard {
    fn drop(&mut self) {
        (self.0.borrow_mut())();
    }
}

/// Rows that read a shared cell when built and hold a handler with a
/// destructor.
fn rows_with_guards(names: Rc<RefCell<String>>, on_drop: OnDrop) -> Window {
    window(
        Mikui::new().child(
            column().child(
                ScrollArea::windowed(200, height(), move |index| {
                    let guard = Guard(on_drop.clone());
                    View::new()
                        .class("flex gap-4")
                        .child(Text::new(format!("{} {index}", names.borrow())))
                        .child(Button::new("act").on_press(move || {
                            let _ = &guard;
                        }))
                })
                .class("h-96"),
            ),
        ),
    )
}

#[test]
fn a_factory_and_a_destructor_can_use_the_owner_during_a_copy() {
    let names = Rc::new(RefCell::new("item".to_string()));
    let on_drop: OnDrop = Rc::new(RefCell::new(Box::new(|| {})));
    let mut w = rows_with_guards(names.clone(), on_drop.clone());
    w.click(w.start("item 0"));
    w.select_all();

    let owner = w.core.clone().unwrap();
    let drops = Rc::new(Cell::new(0));
    let seen = drops.clone();
    *on_drop.borrow_mut() = Box::new(move || {
        let core = owner.try_borrow_mut().expect("the tree is free");
        assert!(core.tree().has_windowed_rows());
        seen.set(seen.get() + 1);
    });
    // A row is read as it is at the time of the copy.
    *names.borrow_mut() = "thing".to_string();
    let copied = w.copy_without_a_trace().expect("copied");
    let copied: Vec<&str> = copied.split('\n').collect();
    assert_eq!(copied.len(), 200);
    assert_eq!((copied[0], copied[199]), ("item 0", "thing 199"));
    assert!(drops.get() > 150);

    // A destructor that edits the tree: nothing is copied.
    let owner = w.core.clone().unwrap();
    let area = w.areas()[0];
    *on_drop.borrow_mut() = Box::new(move || {
        let mut core = owner.borrow_mut();
        core.tree_mut().set_windowed_count(area, 100);
    });
    let written = w.clipboard.0.borrow().len();
    assert_eq!(w.copy(), None);
    assert_eq!(w.clipboard.0.borrow().len(), written);
}

type Row = dyn Fn(&mut mikui_runtime::AppTree, NodeId, usize) -> Result<(), ClassParseError>;

/// A title above 200 rows of a factory that works on the tree itself.
fn with_factory(row: Box<Row>) -> Window {
    let mut w = window(
        Mikui::new().child(
            column()
                .child(Text::new("title"))
                .child(ScrollArea::new().class("h-96")),
        ),
    );
    w.edit_tree(|tree| {
        let area = tree
            .nodes()
            .find(|node| matches!(node.kind, NodeKind::ScrollArea(_)))
            .unwrap()
            .id;
        let spec = WindowedRows {
            count: 200,
            row_height: height(),
        };
        tree.install_windowed_rows(area, spec, row);
    });
    w.click(w.start("title"));
    w.select_all();
    w
}

/// Building these registers actions, bindings and closed overlays, none of
/// which may count as a change of the tree.
#[test]
fn rows_of_controls_and_closed_overlays_are_copied() {
    use mikui_core::components::{
        Avatar, Badge, Checkbox, Collapsible, Dialog, DropdownMenu, Item, MenuEntry, Select,
        TextField, Tooltip,
    };

    type Extra = fn() -> View;
    let extras: [(&str, Extra); 11] = [
        ("checkbox", || View::new().child(Checkbox::new())),
        ("button", || {
            View::new().child(Button::new("act").on_press(|| {}))
        }),
        ("badge", || View::new().child(Badge::new("new"))),
        ("field", || View::new().child(TextField::new("value"))),
        ("select", || {
            View::new().child(Select::new().option("a").option("b"))
        }),
        ("native select", || {
            View::new().child(Select::native("pick").option("a").option("b"))
        }),
        ("menu", || {
            View::new().child(DropdownMenu::new(Button::new("more")).entries([MenuEntry::new("a")]))
        }),
        ("dialog", || View::new().child(Dialog::new("open", "title"))),
        ("tooltip", || {
            View::new().child(Tooltip::description(Button::new("help"), "caption"))
        }),
        ("avatar", || View::new().child(Avatar::new("AB"))),
        ("item", || {
            View::new()
                .child(Item::new("item").link("/there"))
                .child(Collapsible::new("fold").child(Text::new("inside")))
        }),
    ];
    for (name, extra) in extras {
        let mut w = window(
            Mikui::new().child(
                column().child(
                    ScrollArea::windowed(200, height(), move |index| {
                        View::new()
                            .class("flex gap-4")
                            .child(Text::new(format!("row {index}")))
                            .child(extra())
                    })
                    .class("h-96"),
                ),
            ),
        );
        w.click(w.start("row 0"));
        w.select_all();
        assert!(w.mounted().len() < 200);
        let copied = w
            .copy_without_a_trace()
            .unwrap_or_else(|| panic!("nothing copied from rows with a {name}"));
        for index in [0, 199] {
            assert!(
                copied
                    .lines()
                    .any(|line| line.contains(&format!("row {index}"))),
                "{name}: row {index}"
            );
        }
    }
}

#[test]
fn an_edit_by_a_factory_outside_its_row_copies_nothing() {
    let edit = Rc::new(Cell::new(false));
    let editing = edit.clone();
    let mut w = with_factory(Box::new(move |tree, row, index| {
        tree.push_text(row, format!("item {index}"), TextVariant::Body, "")?;
        if index == 150 && editing.get() {
            let title = tree
                .nodes()
                .find(|node| matches!(&node.kind, NodeKind::Text(text) if text.content == "title"));
            let title = title.unwrap().id;
            tree.set_text(title, "changed");
        }
        Ok(())
    }));
    assert_eq!(w.copy().expect("copied").split('\n').count(), 201);
    edit.set(true);
    assert_eq!(w.copy(), None);
    assert_eq!(w.clipboard.0.borrow().len(), 1);
}

#[test]
fn a_row_that_cannot_be_built_copies_nothing() {
    let broken = Rc::new(Cell::new(false));
    let breaks = broken.clone();
    let mut w = with_factory(Box::new(move |tree, row, index| {
        tree.push_text(row, format!("item {index}"), TextVariant::Body, "")?;
        if index == 150 && breaks.get() {
            return Err(ClassParseError::UnknownToken("row".into()));
        }
        Ok(())
    }));
    broken.set(true);
    assert_eq!(w.copy_without_a_trace(), None);
    assert!(w.clipboard.0.borrow().is_empty());
    broken.set(false);
    assert_eq!(w.copy().expect("copied").split('\n').count(), 201);
}

#[test]
fn a_shorter_collection_copies_what_is_still_selected_or_nothing() {
    let built = Built::default();
    let mut w = page(ROWS, true, &built);
    let shorten = |w: &mut Window, count| {
        let area = w.areas()[0];
        w.edit_tree(|tree| {
            tree.set_windowed_count(area, count);
        });
    };
    w.drag(w.start("row 1"), w.end("state 2"));
    shorten(&mut w, 100);
    assert_eq!(w.copy(), Some(lines(1..=2)));

    w.select_all();
    assert_eq!(w.copy(), Some(lines(0..=99)));
    // The last row of the selection is gone, and the selection with it.
    shorten(&mut w, 50);
    assert_eq!(w.copy(), None);
}

#[test]
fn a_hidden_collection_is_left_out_and_builds_nothing() {
    let built = Built::default();
    let calls = built.clone();
    let mut w = window(
        Mikui::new().child(
            column()
                .child(Text::new("before"))
                .child(
                    View::new().class("hidden").child(
                        ScrollArea::windowed(100, height(), move |index| {
                            calls.borrow_mut().push(index);
                            Text::new(format!("item {index}"))
                        })
                        .class("h-96"),
                    ),
                )
                .child(Text::new("after")),
        ),
    );
    w.click(w.start("before"));
    w.select_all();
    built.borrow_mut().clear();
    assert_eq!(w.copy().as_deref(), Some("before\nafter"));
    assert!(built.borrow().is_empty());
}

/// Rows of a title and a collection of ten lines, of which a few are mounted.
fn nested() -> Window {
    nested_with(false)
}

/// The same, and with a text after each collection if `footer` is set.
fn nested_with(footer: bool) -> Window {
    let rows = ScrollArea::windowed(100, NonZeroU32::new(96).unwrap(), move |outer| {
        let row = View::new()
            .class("flex flex-col")
            .child(Text::new(format!("title {outer}")))
            .child(
                ScrollArea::windowed(10, height(), move |inner| {
                    Text::new(format!("line {outer}.{inner}"))
                })
                .class("h-12 w-64"),
            );
        if footer {
            row.child(Text::new(format!("foot {outer}")))
        } else {
            row
        }
    });
    window(Mikui::new().child(column().child(rows.class("h-96"))))
}

fn block(outer: usize) -> String {
    let lines: Vec<_> = (0..10)
        .map(|inner| format!("line {outer}.{inner}"))
        .collect();
    format!("title {outer}\n{}", lines.join("\n"))
}

#[test]
fn a_collection_inside_a_row_is_copied_whole() {
    let mut w = nested();
    w.click(w.start("title 0"));
    w.select_all();
    let all: Vec<_> = (0..100).map(block).collect();
    assert_eq!(w.copy_without_a_trace(), Some(all.join("\n")));

    // Ends inside mounted rows that hold a collection.
    w.drag(w.start("line 0.1"), w.end("line 2.1"));
    let expected = format!(
        "{}\n{}\ntitle 2\nline 2.0\nline 2.1",
        &block(0)["title 0\nline 0.0\n".len()..],
        block(1),
    );
    assert_eq!(w.copy_without_a_trace(), Some(expected));
    w.drag(w.start("line 1.0"), w.end("line 1.1"));
    assert_eq!(w.copy().as_deref(), Some("line 1.0\nline 1.1"));
}

#[test]
fn an_end_inside_a_row_out_of_view_that_holds_a_collection_copies_nothing() {
    let mut w = nested();
    w.drag(w.start("line 0.1"), w.end("line 1.1"));
    w.scroll_to(150);
    assert!(w.mounted().iter().all(|&(row, _)| row > 1));
    assert_eq!(w.copy_without_a_trace(), None);
    // Whole rows need no place inside them.
    w.select_all();
    w.scroll_to(0);
    assert_eq!(w.copy().expect("copied").split('\n').count(), 1_100);
}

/// Walked nodes and factory calls of each step of a scroll. Layouts are
/// counted with the render pass, where the walker is tested.
fn scroll(selectable: bool, select: bool) -> Vec<(u32, usize)> {
    let built = Built::default();
    let mut w = page(ROWS, selectable, &built);
    if select {
        w.click(w.start("row 0"));
        w.select_all();
    }
    [0, 1, 10, 500, 5_000, 9_999, 0]
        .into_iter()
        .map(|row| {
            built.borrow_mut().clear();
            w.scroll_to(row);
            let calls = built.borrow().len();
            (crate::walker::LAST_WALK.get().walked, calls)
        })
        .collect()
}

#[test]
fn scrolling_costs_nothing_more_when_text_is_selectable() {
    let plain = scroll(false, false);
    assert_eq!(scroll(true, false), plain);
    let calls =
        |frames: Vec<(u32, usize)>| frames.into_iter().map(|frame| frame.1).collect::<Vec<_>>();
    assert_eq!(calls(scroll(true, true)), calls(plain));
}

#[test]
fn an_end_in_a_title_out_of_view_is_placed_before_the_collection() {
    let mut w = nested();
    w.drag(w.at("title 0", 12.0), w.at("title 1", 20.0));
    let (start, end) = w.offsets();
    assert!(start > 0 && end > 0 && end < "title 1".len());
    w.scroll_to(150);
    assert!(w.mounted().iter().all(|&(row, _)| row > 1));
    let expected = format!("{}\n{}", &block(0)[start..], &"title 1"[..end]);
    assert_eq!(w.copy_without_a_trace(), Some(expected));
}

#[test]
fn an_end_in_a_hidden_collection_does_not_reach_further() {
    let mut w = nested_with(true);
    w.drag(w.start("title 0"), w.end("line 0.1"));
    // The collection of the first row, which holds the end.
    let inner = {
        let core = w.core.as_ref().unwrap().borrow();
        let tree = core.tree();
        let row = tree.mounted_windowed_rows(w.areas()[0])[0].1;
        let view = tree.get(row).unwrap().children[0];
        let inner = tree.get(view).unwrap().children[1];
        inner
    };
    w.edit_tree(|tree| {
        tree.set_class(inner, "hidden h-12 w-64").unwrap();
    });
    // Not the text after the collection, which is past the end.
    assert_eq!(w.copy().as_deref(), Some("title 0"));
}

#[test]
fn an_edit_of_a_row_out_of_view_from_inside_it_copies_nothing() {
    let grow = Rc::new(Cell::new(false));
    let grows = grow.clone();
    let mut w = with_factory(Box::new(move |tree, row, outer| {
        let area = tree.push_scroll_area(row, "h-12 w-64")?;
        let grows = grows.clone();
        let spec = WindowedRows {
            count: 10,
            row_height: height(),
        };
        tree.install_windowed_rows(area, spec, move |tree, row, inner| {
            tree.push_text(row, format!("line {outer}.{inner}"), TextVariant::Body, "")?;
            if (outer, inner) == (150, 5) && grows.get() {
                tree.set_windowed_count(area, 12);
            }
            Ok(())
        });
        Ok(())
    }));
    assert_eq!(w.copy().expect("copied").split('\n').count(), 2_001);
    grow.set(true);
    assert_eq!(w.copy(), None);
    assert_eq!(w.clipboard.0.borrow().len(), 1);
}

#[test]
#[ignore = "a measurement, for a release build"]
fn measure_the_copy_of_ten_thousand_rows() {
    let built = Built::default();
    let mut w = page(ROWS, true, &built);
    w.click(w.start("row 0"));
    w.select_all();
    for _ in 0..5 {
        let start = Instant::now();
        let copied = w.copy().expect("copied");
        println!(
            "copy of {} rows, {} bytes: {:?}",
            copied.split('\n').count(),
            copied.len(),
            start.elapsed()
        );
    }
}
