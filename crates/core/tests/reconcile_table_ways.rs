//! Trial of the comparison: one table, run through both ways with the same
//! tests. Way A compares a spare tree, way B the declared data.

mod common;

use std::cell::{Cell as Count, RefCell};
use std::rc::Rc;

use common::*;
use mikui_core::components::trial::table::{Cell, DescribedTable, Row, TableData};
use mikui_core::components::trial::{Compared, Update};
use mikui_core::components::Table;
use mikui_runtime::reconcile::{NodeKey, ReconcileError};

type Ways = [(&'static str, Box<dyn Update<TableData>>); 2];

fn ways() -> Ways {
    let compared: Compared<TableData, Table> = Compared::new(TableData::component);
    [
        ("compared", Box::new(compared)),
        ("described", Box::new(DescribedTable::new(TableData::clone))),
    ]
}

type Log = Rc<RefCell<Vec<(u64, usize, Option<bool>)>>>;

#[derive(Clone)]
struct Input {
    keys: Vec<u64>,
    name: &'static str,
    class: &'static str,
    disabled: bool,
    decided: bool,
    checked: bool,
    handlers: bool,
    version: usize,
}

fn input(keys: &[u64]) -> Input {
    Input {
        keys: keys.to_vec(),
        name: "row",
        class: "",
        disabled: false,
        decided: false,
        checked: false,
        handlers: true,
        version: 1,
    }
}

fn data(input: &Input, log: &Log) -> TableData {
    let version = input.version;
    let row = |&key: &u64| {
        let (change, press) = (log.clone(), log.clone());
        Row {
            key,
            class: input.class.into(),
            cells: vec![
                Cell::Checkbox {
                    checked: input.checked,
                    disabled: input.disabled,
                    decided: input.decided,
                    on_change: input.handlers.then(|| {
                        Rc::new(move |on| change.borrow_mut().push((key, version, Some(on)))) as _
                    }),
                },
                Cell::Text(format!("{} {key}", input.name)),
                Cell::Button {
                    label: format!("Edit {}", input.name),
                    disabled: input.disabled,
                    on_press: input.handlers.then(|| {
                        Rc::new(move || press.borrow_mut().push((key, version, None))) as _
                    }),
                },
            ],
        }
    };
    TableData {
        rows: input.keys.iter().map(row).collect(),
    }
}

/// The live table equals a fresh one, the checkboxes' own values aside.
fn assert_fresh(way: &dyn Update<TableData>, input: &Input) {
    let fresh = way
        .trial()
        .build(data(input, &Log::default()).component())
        .0;
    let own: &[&str] = if input.decided { &[] } else { &["checked"] };
    assert_like_fresh(way.trial(), &fresh, own);
}

#[test]
fn both_ways_change_nothing_when_nothing_differs() {
    for (_, mut way) in ways() {
        let log = Log::default();
        for input in [input(&[1, 2]), input(&[])] {
            way.update(data(&input, &log)).unwrap();
            let before = marks(way.trial());
            way.update(data(&input, &log)).unwrap();
            assert_untouched(way.trial(), before);
            assert_fresh(&*way, &input);
        }
    }
}

#[test]
fn both_ways_give_the_fresh_table_and_keep_the_state_of_moved_rows() {
    for (name, mut way) in ways() {
        let log = Log::default();
        way.update(data(&input(&[1, 2, 3]), &log)).unwrap();
        let second = checkboxes(&way.trial().live.borrow())[1];
        press_checkbox(way.trial(), second);
        let steps = [
            Input {
                name: "item",
                class: "p-2",
                ..input(&[1, 2, 3])
            },
            input(&[3, 4, 2, 1]),
            Input {
                disabled: true,
                ..input(&[3, 4, 2])
            },
            Input {
                handlers: false,
                ..input(&[2, 3])
            },
            input(&[2, 3]),
            input(&[]),
            input(&[2]),
        ];
        for (step, input) in steps.iter().enumerate() {
            way.update(data(input, &log)).unwrap();
            assert_fresh(&*way, input);
            let tree = way.trial().live.borrow();
            // Row 2 keeps its checkbox and its value until the table is empty.
            if step < 5 {
                assert!(tree.get(second).is_some(), "{name}, step {step}");
                assert!(checked(&tree, second), "{name}, step {step}");
            } else {
                assert!(tree.get(second).is_none(), "{name}, step {step}");
            }
        }
    }
}

#[test]
fn both_ways_run_the_handler_of_the_last_run() {
    for (name, mut way) in ways() {
        let log = Log::default();
        way.update(data(&input(&[1, 2]), &log)).unwrap();
        let first = checkboxes(&way.trial().live.borrow())[0];
        press_checkbox(way.trial(), first);
        let next = Input {
            version: 2,
            ..input(&[2, 1])
        };
        way.update(data(&next, &log)).unwrap();
        press_checkbox(way.trial(), first);
        let button = buttons(&way.trial().live.borrow())[0];
        press_button(way.trial(), button);
        assert_eq!(
            *log.borrow(),
            [(1, 1, Some(true)), (1, 2, Some(false)), (2, 2, None)],
            "{name}"
        );
    }
}

#[test]
fn both_ways_show_only_a_given_decided_value() {
    for (name, mut way) in ways() {
        let log = Log::default();
        let given = Input {
            decided: true,
            ..input(&[1, 2])
        };
        way.update(data(&given, &log)).unwrap();
        let first = checkboxes(&way.trial().live.borrow())[0];
        let before = marks(way.trial());
        press_checkbox(way.trial(), first);
        assert_untouched(way.trial(), before);
        assert_eq!(*log.borrow(), [(1, 1, Some(true))], "{name}");
        for checked in [true, false] {
            let next = Input {
                checked,
                ..given.clone()
            };
            way.update(data(&next, &log)).unwrap();
            assert_fresh(&*way, &next);
        }
    }
}

fn counted(keys: &[u64], drops: &Rc<Count<usize>>) -> TableData {
    let row = |&key: &u64| {
        let (change, press) = (Token(drops.clone()), Token(drops.clone()));
        Row {
            key,
            class: String::new(),
            cells: vec![
                Cell::Checkbox {
                    checked: false,
                    disabled: false,
                    decided: false,
                    on_change: Some(Rc::new(move |_| {
                        let _keep = &change;
                    })),
                },
                Cell::Button {
                    label: "Edit".into(),
                    disabled: false,
                    on_press: Some(Rc::new(move || {
                        let _keep = &press;
                    })),
                },
            ],
        }
    };
    TableData {
        rows: keys.iter().map(row).collect(),
    }
}

#[test]
fn both_ways_keep_the_actions_and_drop_each_handler_once() {
    for (name, mut way) in ways() {
        let drops = Rc::new(Count::new(0));
        way.update(counted(&[1, 2], &drops)).unwrap();
        let slots = way.trial().live.borrow().actions().len();
        for run in 1..=10_000 {
            way.update(counted(&[1, 2], &drops)).unwrap();
            assert_eq!(drops.get(), 4 * run, "{name}");
        }
        assert_eq!(way.trial().live.borrow().actions().len(), slots, "{name}");
        way.update(counted(&[], &drops)).unwrap();
        assert_eq!(drops.get(), 40_004, "{name}");
    }
}

#[test]
fn both_ways_leave_the_live_table_alone_until_a_run_applies() {
    for (name, mut way) in ways() {
        let log = Log::default();
        way.update(data(&input(&[1]), &log)).unwrap();
        let size = |way: &dyn Update<TableData>| {
            let tree = way.trial().live.borrow();
            (tree.len(), tree.actions().len())
        };
        let before = (size(&*way), marks(way.trial()));
        // Built and thrown away.
        let drops = Rc::new(Count::new(0));
        drop(counted(&[1, 2], &drops));
        assert_eq!(drops.get(), 4);
        // Refused.
        assert_eq!(
            way.update(data(&input(&[2, 2]), &log)),
            Err(ReconcileError::DuplicateKey(NodeKey::Number(2))),
            "{name}"
        );
        assert_eq!(size(&*way), before.0, "{name}");
        assert_untouched(way.trial(), before.1);
        let button = buttons(&way.trial().live.borrow())[0];
        press_button(way.trial(), button);
        assert_eq!(*log.borrow(), [(1, 1, None)], "{name}");
    }
}

#[test]
fn both_ways_let_a_replaced_handler_enter_the_tree_again() {
    for (name, mut way) in ways() {
        let drops = Rc::new(Count::new(0));
        let tree = Rc::downgrade(&way.trial().live);
        let build = || {
            let guard = Reenter(tree.clone(), drops.clone());
            TableData {
                rows: vec![Row {
                    key: 1,
                    class: String::new(),
                    cells: vec![Cell::Button {
                        label: "Edit".into(),
                        disabled: false,
                        on_press: Some(Rc::new(move || {
                            let _keep = &guard;
                        })),
                    }],
                }],
            }
        };
        way.update(build()).unwrap();
        way.update(build()).unwrap();
        way.update(TableData::default()).unwrap();
        assert_eq!(drops.get(), 2, "{name}");
    }
}

/// The old handler's last owner is the old data, which the described table
/// drops after it has released the tree.
#[test]
fn a_replaced_handler_of_a_described_table_may_enter_the_tree_again() {
    let drops = Rc::new(Count::new(0));
    let mut table = DescribedTable::new(TableData::clone);
    let live = Rc::downgrade(&table.trial().live);
    let data = |handler: Rc<dyn Fn()>| TableData {
        rows: vec![Row {
            key: 1,
            class: String::new(),
            cells: vec![Cell::Button {
                label: "Edit".into(),
                disabled: false,
                on_press: Some(handler),
            }],
        }],
    };
    let guarded = || {
        let guard = Reenter(live.clone(), drops.clone());
        data(Rc::new(move || {
            let _keep = &guard;
        }))
    };
    table.update(guarded()).unwrap();
    table.update(guarded()).unwrap();
    assert_eq!(drops.get(), 1, "replaced");
    table.update(data(Rc::new(|| {}))).unwrap();
    assert_eq!(drops.get(), 2);
    table.update(guarded()).unwrap();
    table.update(TableData::default()).unwrap();
    assert_eq!(drops.get(), 3, "removed with its row");
}
