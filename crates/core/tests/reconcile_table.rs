//! Trial of the comparison: Table, with checkboxes and buttons in its cells.

mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use common::*;
use mikui_core::components::trial::Trial;
use mikui_core::components::{
    Accordion, AccordionItem, Button, Checkbox, Table, TableCell, TableRow, Text, View,
};
use mikui_runtime::reconcile::ReconcileError;
use mikui_runtime::{NodeId, NodeKind};

const OWN: &[&str] = &["checked", "indeterminate"];

#[derive(Clone)]
struct Input {
    /// The body rows, by key.
    rows: Vec<&'static str>,
    renamed: Option<&'static str>,
    header: bool,
    footer: bool,
    classes: [&'static str; 3],
    version: usize,
    /// Row checkboxes are decided, and these rows are checked.
    decided_rows: Option<Vec<&'static str>>,
    decided_header: Option<bool>,
}

fn rows(rows: &[&'static str]) -> Input {
    Input {
        rows: rows.to_vec(),
        renamed: None,
        header: true,
        footer: false,
        classes: ["", "", ""],
        version: 1,
        decided_rows: None,
        decided_header: None,
    }
}

type Log = Rc<RefCell<Vec<(&'static str, usize, Option<bool>)>>>;

fn view(input: &Input, log: &Log) -> Table {
    let [table_class, row_class, cell_class] = input.classes;
    let version = input.version;
    let mut table = Table::new().class(table_class);
    if input.header {
        let mut all = Checkbox::new().select_all_rows();
        if let Some(on) = input.decided_header {
            all = all.checked(on).trial_decided();
        }
        table = table.header(
            TableRow::new()
                .cell(TableCell::header().child(all))
                .cell(TableCell::header_text("Name")),
        );
    }
    for &key in &input.rows {
        let (on_change, on_press) = (log.clone(), log.clone());
        let mut select = Checkbox::new()
            .select_table_row()
            .on_change(move |on| on_change.borrow_mut().push((key, version, Some(on))));
        if let Some(on) = &input.decided_rows {
            select = select.checked(on.contains(&key)).trial_decided();
        }
        let name = match input.renamed {
            Some(renamed) if renamed == key => format!("{key}, renamed"),
            _ => key.to_owned(),
        };
        let edit =
            Button::new("Edit").on_press(move || on_press.borrow_mut().push((key, version, None)));
        table = table.row(
            TableRow::new()
                .key(key)
                .class(row_class)
                .cell(TableCell::new().child(select))
                .cell(TableCell::text(name).class(cell_class))
                .cell(TableCell::new().child(edit)),
        );
    }
    if input.footer {
        table = table.footer_row(TableRow::new().cell(TableCell::text("Total")));
    }
    table
}

fn body_rows(trial: &Trial) -> Vec<NodeId> {
    let tree = trial.live.borrow();
    let rows = find(&tree, |kind| matches!(kind, NodeKind::TableRow(_)));
    rows.into_iter()
        .filter(|&row| {
            let section = tree.get(row).unwrap().parent.unwrap();
            format!("{:?}", tree.get(section).unwrap().kind).contains("Body")
        })
        .collect()
}

/// The row's node, its checkbox and its button, found by the row's text.
fn row(trial: &Trial, key: &str) -> (NodeId, NodeId, NodeId) {
    let rows = body_rows(trial);
    let tree = trial.live.borrow();
    let id = rows
        .into_iter()
        .find(|&row| {
            below(&tree, row).iter().any(|&id| {
                matches!(&tree.get(id).unwrap().kind,
                    NodeKind::Text(text) if text.content.split(',').next() == Some(key))
            })
        })
        .expect("a row with this key");
    let inside = below(&tree, id);
    let checkbox = checkboxes(&tree).into_iter().find(|c| inside.contains(c));
    let button = buttons(&tree).into_iter().find(|b| inside.contains(b));
    (id, checkbox.unwrap(), button.unwrap())
}

/// The keys of the checked rows, in the order shown.
fn selected(trial: &Trial) -> Vec<String> {
    let rows = body_rows(trial);
    let tree = trial.live.borrow();
    rows.into_iter()
        .filter(|&row| mikui_core::components::checkbox::table_row_selected(&tree, row))
        .map(|row| {
            let inside = below(&tree, row);
            let text = texts(&tree).into_iter().find(|(id, _)| inside.contains(id));
            text.unwrap().1
        })
        .collect()
}

/// `checked` and `indeterminate` of the header checkbox.
fn header(trial: &Trial) -> (bool, bool) {
    let tree = trial.live.borrow();
    let id = checkboxes(&tree)[0];
    let NodeKind::Custom { props, .. } = &tree.get(id).unwrap().kind else {
        unreachable!()
    };
    (props["checked"] == true, props["indeterminate"] == true)
}

fn press_row(trial: &Trial, key: &str) {
    press_checkbox(trial, row(trial, key).1);
}

fn press_header(trial: &Trial) {
    let id = checkboxes(&trial.live.borrow())[0];
    press_checkbox(trial, id);
}

#[test]
fn a_run_with_the_same_input_changes_nothing() {
    let log = Log::default();
    let input = Input {
        footer: true,
        classes: ["text-xs", "text-lg", "text-xl"],
        ..rows(&["a", "b", "c"])
    };
    let trial = Trial::new(view(&input, &log));
    let before = marks(&trial);
    trial.run(view(&input, &log)).unwrap();
    assert_untouched(&trial, before);
    press_row(&trial, "b");
    let before = marks(&trial);
    trial.run(view(&input, &log)).unwrap();
    assert_untouched(&trial, before);
}

#[test]
fn sorted_inserted_and_removed_rows_keep_their_nodes_and_state() {
    let log = Log::default();
    let trial = Trial::new(view(&rows(&["a", "b", "c"]), &log));
    press_row(&trial, "a");
    press_row(&trial, "c");
    let (a, b, c) = (row(&trial, "a"), row(&trial, "b"), row(&trial, "c"));

    for keys in [
        &["c", "b", "a"][..],
        &["c", "new", "b", "a"],
        &["c", "new", "a"],
    ] {
        let next = rows(keys);
        trial.run(view(&next, &log)).unwrap();
        assert_like_fresh(&trial, &trial.build(view(&next, &log)).0, OWN);
        assert_eq!(selected(&trial), ["c", "a"]);
        assert_eq!(row(&trial, "a"), a);
        assert_eq!(row(&trial, "c"), c);
    }
    assert!(trial.live.borrow().get(b.0).is_none(), "the removed row");
    // At most four rows of three handlers were ever live at once.
    assert!(trial.live.borrow().actions().len() <= 12);
}

#[test]
fn a_removed_row_frees_its_own_handlers() {
    let drops = Rc::new(Cell::new(0));
    let table = |keys: &[u64]| {
        keys.iter().fold(Table::new(), |table, &key| {
            let token = Token(drops.clone());
            let button = Button::new("Go").on_press(move || {
                let _keep = &token;
            });
            table.row(
                TableRow::new()
                    .key(key)
                    .cell(TableCell::new().child(button)),
            )
        })
    };
    let trial = Trial::new(table(&[1, 2, 3]));
    trial.run(table(&[1, 3])).unwrap();
    // All three old handlers: two replaced, one removed with its row.
    assert_eq!(drops.get(), 3);
    for _ in 0..1_000 {
        trial.run(table(&[1, 2, 3])).unwrap();
        trial.run(table(&[3, 1])).unwrap();
    }
    assert_eq!(trial.live.borrow().actions().len(), 3);
}

#[test]
fn ten_thousand_runs_keep_the_action_table_and_drop_each_handler_once() {
    let drops = Rc::new(Cell::new(0));
    let table = || {
        (0..3_u64).fold(Table::new(), |table, key| {
            let (pressed, changed) = (Token(drops.clone()), Token(drops.clone()));
            let button = Button::new("Go").on_press(move || {
                let _keep = &pressed;
            });
            let checkbox = Checkbox::new().on_change(move |_| {
                let _keep = &changed;
            });
            let cell = TableCell::new().child(button).child(checkbox);
            table.row(TableRow::new().key(key).cell(cell))
        })
    };
    let trial = Trial::new(table());
    let slots = trial.live.borrow().actions().len();
    for run in 1..=10_000 {
        trial.run(table()).unwrap();
        assert_eq!(drops.get(), run * 6);
    }
    assert_eq!(trial.live.borrow().actions().len(), slots);
    drop(trial);
    assert_eq!(drops.get(), 10_001 * 6);
}

#[test]
fn one_changed_cell_moves_only_the_revisions_above_it() {
    let log = Log::default();
    let trial = Trial::new(view(&rows(&["a", "b", "c"]), &log));
    let revision = |key| {
        let id = row(&trial, key).0;
        trial.live.borrow().subtree_revision(id)
    };
    let (a, b, c) = (revision("a"), revision("b"), revision("c"));
    let next = Input {
        renamed: Some("b"),
        ..rows(&["a", "b", "c"])
    };
    trial.run(view(&next, &log)).unwrap();
    assert_eq!((revision("a"), revision("c")), (a, c));
    assert_ne!(revision("b"), b);
    assert_like_fresh(&trial, &trial.build(view(&next, &log)).0, OWN);
}

#[test]
fn inherited_text_follows_class_changes_as_in_a_fresh_build() {
    let log = Log::default();
    let trial = Trial::new(view(&rows(&["a", "b"]), &log));
    for classes in [
        ["text-xs leading-none", "", ""],
        ["text-xs leading-none", "text-lg", ""],
        ["text-xs leading-none", "text-lg", "text-xl"],
        ["leading-relaxed", "", ""],
        ["", "", ""],
    ] {
        let next = Input {
            classes,
            ..rows(&["b", "new", "a"])
        };
        trial.run(view(&next, &log)).unwrap();
        assert_like_fresh(&trial, &trial.build(view(&next, &log)).0, OWN);
        let before = marks(&trial);
        trial.run(view(&next, &log)).unwrap();
        assert_untouched(&trial, before);
    }
}

#[test]
fn a_header_and_a_footer_come_and_go_without_disturbing_the_rows() {
    let log = Log::default();
    let trial = Trial::new(view(&rows(&["a", "b"]), &log));
    press_row(&trial, "b");
    let b = row(&trial, "b");
    for (header, footer) in [(false, false), (false, true), (true, true), (true, false)] {
        let next = Input {
            header,
            footer,
            ..rows(&["a", "b"])
        };
        trial.run(view(&next, &log)).unwrap();
        assert_eq!(row(&trial, "b"), b);
        assert_eq!(selected(&trial), ["b"]);
        assert_like_fresh(&trial, &trial.build(view(&next, &log)).0, OWN);
    }
}

#[test]
fn handlers_after_a_sort_belong_to_their_row_and_the_last_run() {
    let log = Log::default();
    let trial = Trial::new(view(&rows(&["a", "b", "c"]), &log));
    press_row(&trial, "b");
    let next = Input {
        version: 2,
        ..rows(&["c", "b", "a"])
    };
    trial.run(view(&next, &log)).unwrap();
    press_row(&trial, "b");
    press_row(&trial, "c");
    press_button(&trial, row(&trial, "a").2);
    assert_eq!(
        *log.borrow(),
        [
            ("b", 1, Some(true)),
            ("b", 2, Some(false)),
            ("c", 2, Some(true)),
            ("a", 2, None),
        ]
    );
}

/// An inserted row must not take over the handlers of another row.
#[test]
fn every_row_has_its_own_handlers_after_an_insert_a_removal_and_a_move() {
    let log = Log::default();
    let trial = Trial::new(view(&rows(&["a", "b", "c"]), &log));
    let next = Input {
        version: 2,
        ..rows(&["c", "new", "a"])
    };
    trial.run(view(&next, &log)).unwrap();
    for key in ["c", "new", "a"] {
        press_row(&trial, key);
        press_button(&trial, row(&trial, key).2);
    }
    assert_eq!(
        *log.borrow(),
        [
            ("c", 2, Some(true)),
            ("c", 2, None),
            ("new", 2, Some(true)),
            ("new", 2, None),
            ("a", 2, Some(true)),
            ("a", 2, None),
        ]
    );
}

#[test]
fn equal_keys_are_refused_and_nothing_changes() {
    let log = Log::default();
    let trial = Trial::new(view(&rows(&["a", "b"]), &log));
    press_row(&trial, "a");
    let nodes: Vec<_> = trial.live.borrow().nodes().cloned().collect();
    let before = marks(&trial);
    let drops = Rc::new(Cell::new(0));
    let guard = Reenter(Rc::downgrade(&trial.live), drops.clone());
    let twice = view(
        &Input {
            version: 2,
            ..rows(&["b", "c", "c"])
        },
        &log,
    )
    .row(
        TableRow::new().cell(TableCell::new().child(Button::new("x").on_press(move || {
            let _keep = &guard;
        }))),
    );
    assert_eq!(
        trial.run(twice),
        Err(ReconcileError::DuplicateKey("c".into()))
    );
    assert_eq!(drops.get(), 1, "dropped after the borrow");
    assert_untouched(&trial, before);
    let after: Vec<_> = trial.live.borrow().nodes().cloned().collect();
    assert_eq!(after, nodes);
    press_row(&trial, "b");
    assert_eq!(log.borrow().last(), Some(&("b", 1, Some(true))));
}

#[test]
fn a_thrown_away_run_leaves_the_table_and_its_handlers() {
    let log = Log::default();
    let trial = Trial::new(view(&rows(&["a", "b"]), &log));
    let size = |trial: &Trial| {
        let tree = trial.live.borrow();
        (tree.len(), tree.actions().len())
    };
    let (marks_before, size_before) = (marks(&trial), size(&trial));
    drop(trial.build(view(
        &Input {
            version: 2,
            ..rows(&["b"])
        },
        &log,
    )));
    assert_untouched(&trial, marks_before);
    assert_eq!(size(&trial), size_before);
    assert_eq!(Rc::strong_count(&log), 5, "only the live handlers");
    press_row(&trial, "a");
    assert_eq!(*log.borrow(), [("a", 1, Some(true))]);
}

#[test]
fn selection_follows_its_rows_through_a_sort() {
    let log = Log::default();
    let trial = Trial::new(view(&rows(&["a", "b", "c"]), &log));
    press_header(&trial);
    assert_eq!(selected(&trial), ["a", "b", "c"]);
    press_row(&trial, "b");
    trial.run(view(&rows(&["c", "b", "a"]), &log)).unwrap();
    assert_eq!(selected(&trial), ["c", "a"]);
    assert_eq!(header(&trial), (false, false));
}

/// Compare and apply without the hooks a view declares.
fn run_without_hook(trial: &Trial, view: Table) {
    let mut spare = trial.build(view);
    for id in below(&spare.0, spare.0.root()) {
        spare.0.clear_after_run(id);
    }
    trial.apply(spare).unwrap();
}

/// The header checkbox is computed from the live rows: it is neither input nor
/// state of its own, and the comparison does not compute it. The Table's hook
/// does.
#[test]
fn way_a_cannot_update_the_header_checkbox_when_rows_change() {
    let log = Log::default();
    let trial = Trial::new(view(&rows(&["a", "b"]), &log));
    press_header(&trial);
    run_without_hook(&trial, view(&rows(&["a", "b", "new"]), &log));
    assert_eq!(selected(&trial), ["a", "b"]);
    assert_eq!(header(&trial), (true, false), "wrong: not all rows are");
}

#[test]
fn way_a_cannot_check_a_header_that_appears_over_checked_rows() {
    let log = Log::default();
    let without = Input {
        header: false,
        ..rows(&["a", "b"])
    };
    let trial = Trial::new(view(&without, &log));
    press_row(&trial, "a");
    press_row(&trial, "b");
    run_without_hook(&trial, view(&rows(&["a", "b"]), &log));
    assert_eq!(selected(&trial), ["a", "b"]);
    assert_eq!(header(&trial), (false, false), "wrong: all rows are");
}

/// No row comes or goes: the given rows change, and the header keeps what it
/// showed.
#[test]
fn way_a_cannot_update_the_header_when_decided_rows_change() {
    let log = Log::default();
    let given = |on: &[&'static str]| Input {
        decided_rows: Some(on.to_vec()),
        ..rows(&["a", "b"])
    };
    let trial = Trial::new(view(&given(&[]), &log));
    run_without_hook(&trial, view(&given(&["a", "b"]), &log));
    assert_eq!(selected(&trial), ["a", "b"]);
    assert_eq!(header(&trial), (false, false), "wrong: all rows are");
}

#[test]
fn the_header_follows_the_rows_after_every_run() {
    let log = Log::default();
    let trial = Trial::new(view(&rows(&["a", "b"]), &log));
    press_header(&trial);
    trial.run(view(&rows(&["a", "b", "new"]), &log)).unwrap();
    assert_eq!(header(&trial), (false, false));
    trial.run(view(&rows(&["a"]), &log)).unwrap();
    assert_eq!(header(&trial), (true, false));
    let before = marks(&trial);
    trial.run(view(&rows(&["a"]), &log)).unwrap();
    assert_untouched(&trial, before);
}

#[test]
fn a_header_that_appears_over_checked_rows_is_checked() {
    let log = Log::default();
    let without = Input {
        header: false,
        ..rows(&["a", "b"])
    };
    let trial = Trial::new(view(&without, &log));
    press_row(&trial, "a");
    press_row(&trial, "b");
    trial.run(view(&rows(&["a", "b"]), &log)).unwrap();
    assert_eq!(header(&trial), (true, false));
}

#[test]
fn the_header_follows_decided_rows_that_change() {
    let log = Log::default();
    let given = |on: &[&'static str]| Input {
        decided_rows: Some(on.to_vec()),
        ..rows(&["a", "b"])
    };
    let trial = Trial::new(view(&given(&[]), &log));
    trial.run(view(&given(&["a", "b"]), &log)).unwrap();
    assert_eq!(header(&trial), (true, false));
    trial.run(view(&given(&["a"]), &log)).unwrap();
    assert_eq!(header(&trial), (false, false));
}

#[test]
fn decided_rows_are_not_written_by_select_all() {
    let log = Log::default();
    let input = Input {
        decided_rows: Some(vec!["b"]),
        ..rows(&["a", "b"])
    };
    let trial = Trial::new(view(&input, &log));
    let before = marks(&trial);
    press_row(&trial, "a");
    assert_untouched(&trial, before);
    // The header is not decided: it is pressed, then computed from the rows
    // again, so only its revision moves.
    press_header(&trial);
    assert_eq!(header(&trial), (false, false));
    assert_eq!(selected(&trial), ["b"]);
    assert_eq!(log.borrow().as_slice(), [("a", 1, Some(true))]);
}

#[test]
fn a_decided_header_is_not_computed_from_the_rows() {
    let log = Log::default();
    let input = Input {
        decided_header: Some(false),
        ..rows(&["a", "b"])
    };
    let trial = Trial::new(view(&input, &log));
    let before = marks(&trial);
    press_header(&trial);
    assert_untouched(&trial, before);
    press_row(&trial, "a");
    press_row(&trial, "b");
    assert_eq!(header(&trial), (false, false), "given, though all rows are");
    let next = Input {
        decided_header: Some(true),
        ..rows(&["a", "b", "new"])
    };
    trial.run(view(&next, &log)).unwrap();
    assert_eq!(header(&trial), (true, false));
}

#[test]
fn the_attached_types_are_the_reviewed_ones() {
    let trial = Trial::default();
    let input = Input {
        footer: true,
        ..rows(&["a"])
    };
    let spare = trial.build(
        View::new()
            .child(view(&input, &Log::default()))
            .child(Table::new().row(TableRow::new().cell(TableCell::new().child(Text::new("x"))))),
    );
    let types: Vec<_> = below(&spare.0, spare.0.root())
        .into_iter()
        .flat_map(|id| spare.0.attachment_types(id))
        .map(|name| name.rsplit("::").next().unwrap())
        .collect();
    assert_eq!(types, [""; 0]);
}

/// The Accordion's hook closes an item, and with it hides a selected row's
/// neighbor. The Table's header is computed from what is shown, so its hook has
/// to run after that one.
#[test]
fn one_run_is_enough_for_a_header_over_an_accordion_that_closes_an_item() {
    let view = |multiple| {
        let item = |key: &'static str, checked| {
            AccordionItem::new(key)
                .trial_key(key)
                .open(true)
                .child(Checkbox::new().select_table_row().checked(checked))
        };
        let accordion = Accordion::new()
            .multiple(multiple)
            .item(item("a", true))
            .item(item("b", false));
        Table::new()
            .header(
                TableRow::new().cell(TableCell::header().child(Checkbox::new().select_all_rows())),
            )
            .row(TableRow::new().cell(TableCell::new().child(accordion)))
    };
    let trial = Trial::new(view(true));
    assert_eq!(header(&trial), (false, false));
    trial.run(view(false)).unwrap();
    assert_eq!(open_items(&trial), [true, false]);
    assert_eq!(header(&trial), (true, false));
}
