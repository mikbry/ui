//! A Checkbox whose view runs again.

mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use common::*;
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
}

type Log = Rc<RefCell<Vec<(usize, bool)>>>;

fn view(input: Input, log: &Log) -> Checkbox {
    let mut checkbox = Checkbox::new()
        .default_checked(input.checked)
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
    checkbox
}

fn start() -> Input {
    Input {
        handler: Some(1),
        ..Input::default()
    }
}

fn prop(screen: &Screen, name: &str) -> bool {
    let tree = screen.live.borrow();
    match &tree.get(checkboxes(&tree)[0]).unwrap().kind {
        NodeKind::Custom { props, .. } => props[name] == true,
        _ => unreachable!(),
    }
}

fn press(screen: &Screen) {
    let id = checkboxes(&screen.live.borrow())[0];
    press_checkbox(screen, id);
}

#[test]
fn a_run_with_the_same_input_changes_nothing() {
    let log = Log::default();
    for input in [start(), Input::default()] {
        let screen = Screen::new(view(input, &log));
        let before = marks(&screen);
        screen.run(view(input, &log)).unwrap();
        assert_untouched(&screen, before);
    }
}

#[test]
fn a_start_value_counts_once_and_own_state_survives_other_changes() {
    let log = Log::default();
    let first = Input {
        indeterminate: true,
        ..start()
    };
    let screen = Screen::new(view(first, &log));
    assert!(prop(&screen, "indeterminate"));
    press(&screen);
    assert!(prop(&screen, "checked") && !prop(&screen, "indeterminate"));
    let id = checkboxes(&screen.live.borrow())[0];

    // The same start value again, after the press.
    let before = marks(&screen);
    screen.run(view(first, &log)).unwrap();
    assert_untouched(&screen, before);

    let next = Input {
        invalid: true,
        name: Some("Accept"),
        class: "mt-2",
        ..first
    };
    screen.run(view(next, &log)).unwrap();
    assert!(prop(&screen, "checked") && !prop(&screen, "indeterminate"));
    assert_eq!(checkboxes(&screen.live.borrow()), [id]);
    assert_like_fresh(&screen, &screen.build(view(next, &log)), OWN);

    screen.run(view(start(), &log)).unwrap();
    assert!(prop(&screen, "checked"), "a new start value is not written");
    assert_like_fresh(&screen, &screen.build(view(start(), &log)), OWN);
}

#[test]
fn the_handler_of_the_last_applied_run_reports_the_new_state() {
    let log = Log::default();
    let screen = Screen::new(view(start(), &log));
    press(&screen);
    for version in [2, 3, 4] {
        let next = Input {
            handler: Some(version),
            ..start()
        };
        screen.run(view(next, &log)).unwrap();
        press(&screen);
    }
    assert_eq!(
        *log.borrow(),
        [(1, true), (2, false), (3, true), (4, false)]
    );
}

fn ids(screen: &Screen) -> [Option<ActionId>; 2] {
    let tree = screen.live.borrow();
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
    let screen = Screen::new(counted(&drops));
    let first = ids(&screen);
    for run in 1..=10_000 {
        screen.run(counted(&drops)).unwrap();
        assert_eq!(drops.get(), run);
    }
    assert_eq!(ids(&screen), first);
    assert_eq!(screen.live.borrow().actions().len(), 2);
    drop(screen);
    assert_eq!(drops.get(), 10_001);
}

#[test]
fn handlers_that_come_and_go_change_the_node_and_reuse_their_slots() {
    let drops = Rc::new(Cell::new(0));
    let screen = Screen::new(counted(&drops));
    for _ in 0..100 {
        let before = marks(&screen);
        screen.run(Checkbox::new()).unwrap();
        assert_ne!(marks(&screen).0, before.0);
        assert_eq!(ids(&screen), [None, None]);
        screen.run(counted(&drops)).unwrap();
    }
    assert_eq!(screen.live.borrow().actions().len(), 2);
    assert_eq!(drops.get(), 100);
    screen.run(View::new()).unwrap();
    assert_eq!(drops.get(), 101, "a removed checkbox frees its handler");
}

#[test]
fn a_run_that_is_thrown_away_keeps_the_live_handler() {
    let log = Log::default();
    let screen = Screen::new(view(start(), &log));
    let size = {
        let tree = screen.live.borrow();
        (tree.len(), tree.actions().len())
    };
    let before = marks(&screen);
    let drops = Rc::new(Cell::new(0));
    drop(screen.build(counted(&drops)));
    assert_eq!(drops.get(), 1);
    assert_untouched(&screen, before);
    let tree = screen.live.borrow();
    assert_eq!((tree.len(), tree.actions().len()), size);
    drop(tree);
    press(&screen);
    assert_eq!(*log.borrow(), [(1, true)]);
}

#[test]
fn a_replaced_or_removed_handler_may_enter_the_tree_again() {
    let drops = Rc::new(Cell::new(0));
    let screen = Screen::default();
    let checkbox = || {
        let guard = Reenter(Rc::downgrade(&screen.live), drops.clone());
        Checkbox::new().on_change(move |_| {
            let _keep = &guard;
        })
    };
    screen.run(checkbox()).unwrap();
    screen.run(checkbox()).unwrap();
    assert_eq!(drops.get(), 1);
    screen.run(View::new()).unwrap();
    assert_eq!(drops.get(), 2);
}

#[test]
fn the_attached_types_are_the_reviewed_ones() {
    let screen = Screen::default();
    let spare = screen.build(
        View::new()
            .child(Checkbox::new().accessible_name("A").on_change(|_| {}))
            .child(Checkbox::new().select_all_rows().indeterminate(true)),
    );
    let types: Vec<_> = below(&spare, spare.root())
        .into_iter()
        .flat_map(|id| spare.attachment_types(id))
        .map(|name| name.rsplit("::").next().unwrap())
        .collect();
    // It holds no id.
    assert_eq!(types, ["MixedSelection"]);
}
