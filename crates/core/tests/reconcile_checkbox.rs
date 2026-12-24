//! Trial of the comparison: Checkbox.

mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use common::*;
use mikui_core::components::trial::Trial;
use mikui_core::components::{Checkbox, View};
use mikui_runtime::{ActionId, NodeKind};

const OWN: &[&str] = &["checked", "indeterminate"];

#[derive(Clone, Copy, Default)]
struct Input {
    checked: bool,
    indeterminate: bool,
    disabled: bool,
    invalid: bool,
    name: Option<&'static str>,
    class: &'static str,
    handler: Option<usize>,
    decided: bool,
}

type Log = Rc<RefCell<Vec<(usize, bool)>>>;

fn view(input: Input, log: &Log) -> Checkbox {
    let mut checkbox = Checkbox::new()
        .checked(input.checked)
        .indeterminate(input.indeterminate)
        .disabled(input.disabled)
        .invalid(input.invalid)
        .class(input.class);
    if let Some(name) = input.name {
        checkbox = checkbox.accessible_name(name);
    }
    if let Some(version) = input.handler {
        let log = log.clone();
        checkbox = checkbox.on_change(move |on| log.borrow_mut().push((version, on)));
    }
    if input.decided {
        checkbox = checkbox.trial_decided();
    }
    checkbox
}

fn start() -> Input {
    Input {
        handler: Some(1),
        ..Input::default()
    }
}

fn decided() -> Input {
    Input {
        decided: true,
        ..start()
    }
}

fn prop(trial: &Trial, name: &str) -> bool {
    let tree = trial.live.borrow();
    match &tree.get(checkboxes(&tree)[0]).unwrap().kind {
        NodeKind::Custom { props, .. } => props[name] == true,
        _ => unreachable!(),
    }
}

fn press(trial: &Trial) {
    let id = checkboxes(&trial.live.borrow())[0];
    press_checkbox(trial, id);
}

#[test]
fn a_run_with_the_same_input_changes_nothing() {
    let log = Log::default();
    for input in [start(), decided(), Input::default()] {
        let trial = Trial::new(view(input, &log));
        let before = marks(&trial);
        trial.run(view(input, &log)).unwrap();
        assert_untouched(&trial, before);
    }
}

#[test]
fn a_start_value_counts_once_and_own_state_survives_other_changes() {
    let log = Log::default();
    let first = Input {
        indeterminate: true,
        ..start()
    };
    let trial = Trial::new(view(first, &log));
    assert!(prop(&trial, "indeterminate"));
    press(&trial);
    assert!(prop(&trial, "checked") && !prop(&trial, "indeterminate"));
    let id = checkboxes(&trial.live.borrow())[0];

    // The same start value again, after the press.
    let before = marks(&trial);
    trial.run(view(first, &log)).unwrap();
    assert_untouched(&trial, before);

    let next = Input {
        invalid: true,
        name: Some("Accept"),
        class: "mt-2",
        ..first
    };
    trial.run(view(next, &log)).unwrap();
    assert!(prop(&trial, "checked") && !prop(&trial, "indeterminate"));
    assert_eq!(checkboxes(&trial.live.borrow()), [id]);
    assert_like_fresh(&trial, &trial.build(view(next, &log)).0, OWN);

    trial.run(view(start(), &log)).unwrap();
    assert!(prop(&trial, "checked"), "a new start value is not written");
    assert_like_fresh(&trial, &trial.build(view(start(), &log)).0, OWN);
}

#[test]
fn the_handler_of_the_last_applied_run_reports_the_new_state() {
    let log = Log::default();
    let trial = Trial::new(view(start(), &log));
    press(&trial);
    for version in [2, 3, 4] {
        let next = Input {
            handler: Some(version),
            ..start()
        };
        trial.run(view(next, &log)).unwrap();
        press(&trial);
    }
    assert_eq!(
        *log.borrow(),
        [(1, true), (2, false), (3, true), (4, false)]
    );
}

#[test]
fn a_decided_checkbox_reports_a_press_and_shows_only_what_it_is_given() {
    let log = Log::default();
    let trial = Trial::new(view(decided(), &log));
    let before = marks(&trial);
    press(&trial);
    press(&trial);
    assert_untouched(&trial, before);
    assert_eq!(*log.borrow(), [(1, true), (1, true)]);

    let given = Input {
        checked: true,
        ..decided()
    };
    trial.run(view(given, &log)).unwrap();
    assert!(prop(&trial, "checked"));
    assert_like_fresh(&trial, &trial.build(view(given, &log)).0, &[]);
    press(&trial);
    assert!(prop(&trial, "checked"));
    assert_eq!(log.borrow().last(), Some(&(1, false)));

    let mixed = Input {
        indeterminate: true,
        ..decided()
    };
    trial.run(view(mixed, &log)).unwrap();
    press(&trial);
    assert!(!prop(&trial, "checked") && prop(&trial, "indeterminate"));
}

#[test]
fn switching_between_start_and_decided_follows_the_newest_run() {
    let log = Log::default();
    let trial = Trial::new(view(start(), &log));
    press(&trial);
    trial.run(view(decided(), &log)).unwrap();
    assert!(!prop(&trial, "checked"), "the given value is written");
    trial
        .run(view(
            Input {
                checked: true,
                ..start()
            },
            &log,
        ))
        .unwrap();
    assert!(!prop(&trial, "checked"), "the shown value is kept");
    press(&trial);
    assert!(prop(&trial, "checked"), "the component decides again");
}

fn ids(trial: &Trial) -> [Option<ActionId>; 2] {
    let tree = trial.live.borrow();
    let NodeKind::Custom { props, .. } = &tree.get(checkboxes(&tree)[0]).unwrap().kind else {
        unreachable!()
    };
    ["on_check_action", "on_uncheck_action"]
        .map(|name| serde_json::from_value(props[name].clone()).unwrap())
}

fn counted(drops: &Rc<Cell<usize>>) -> Checkbox {
    let token = Token(drops.clone());
    Checkbox::new().on_change(move |_| {
        let _keep = &token;
    })
}

#[test]
fn ten_thousand_runs_keep_two_actions_and_drop_each_handler_once() {
    let drops = Rc::new(Cell::new(0));
    let trial = Trial::new(counted(&drops));
    let first = ids(&trial);
    for run in 1..=10_000 {
        trial.run(counted(&drops)).unwrap();
        assert_eq!(drops.get(), run);
    }
    assert_eq!(ids(&trial), first);
    assert_eq!(trial.live.borrow().actions().len(), 2);
    drop(trial);
    assert_eq!(drops.get(), 10_001);
}

#[test]
fn handlers_that_come_and_go_change_the_node_and_reuse_their_slots() {
    let drops = Rc::new(Cell::new(0));
    let trial = Trial::new(counted(&drops));
    for _ in 0..100 {
        let before = marks(&trial);
        trial.run(Checkbox::new()).unwrap();
        assert_ne!(marks(&trial).0, before.0);
        assert_eq!(ids(&trial), [None, None]);
        trial.run(counted(&drops)).unwrap();
    }
    assert_eq!(trial.live.borrow().actions().len(), 2);
    assert_eq!(drops.get(), 100);
    trial.run(View::new()).unwrap();
    assert_eq!(drops.get(), 101, "a removed checkbox frees its handler");
}

#[test]
fn a_run_that_is_thrown_away_keeps_the_live_handler() {
    let log = Log::default();
    let trial = Trial::new(view(start(), &log));
    let size = {
        let tree = trial.live.borrow();
        (tree.len(), tree.actions().len())
    };
    let before = marks(&trial);
    let drops = Rc::new(Cell::new(0));
    drop(trial.build(counted(&drops)));
    assert_eq!(drops.get(), 1);
    assert_untouched(&trial, before);
    let tree = trial.live.borrow();
    assert_eq!((tree.len(), tree.actions().len()), size);
    drop(tree);
    press(&trial);
    assert_eq!(*log.borrow(), [(1, true)]);
}

#[test]
fn a_replaced_or_removed_handler_may_enter_the_tree_again() {
    let drops = Rc::new(Cell::new(0));
    let trial = Trial::default();
    let checkbox = || {
        let guard = Reenter(Rc::downgrade(&trial.live), drops.clone());
        Checkbox::new().on_change(move |_| {
            let _keep = &guard;
        })
    };
    trial.run(checkbox()).unwrap();
    trial.run(checkbox()).unwrap();
    assert_eq!(drops.get(), 1);
    trial.run(View::new()).unwrap();
    assert_eq!(drops.get(), 2);
}

#[test]
fn the_attached_types_are_the_reviewed_ones() {
    let trial = Trial::default();
    let spare = trial.build(
        View::new()
            .child(Checkbox::new().accessible_name("A").on_change(|_| {}))
            .child(Checkbox::new().select_all_rows().indeterminate(true)),
    );
    let types: Vec<_> = below(&spare.0, spare.0.root())
        .into_iter()
        .flat_map(|id| spare.0.attachment_types(id))
        .map(|name| name.rsplit("::").next().unwrap())
        .collect();
    // It holds no id.
    assert_eq!(types, ["MixedSelection"]);
}
