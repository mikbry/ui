//! A TextField whose view runs again.

mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use common::*;
use mikui_core::components::{TextField, TextFieldKind, View};
use mikui_runtime::{NodeId, NodeKind, TextFieldProps};

#[derive(Clone, Copy, Default)]
struct Input {
    value: &'static str,
    placeholder: &'static str,
    class: &'static str,
    disabled: bool,
    required: bool,
    read_only: bool,
    handler: usize,
}

type Log = Rc<RefCell<Vec<(usize, String)>>>;

fn view(input: Input, log: &Log) -> TextField {
    let log = log.clone();
    let version = input.handler;
    TextField::new(input.value)
        .placeholder(input.placeholder)
        .class(input.class)
        .disabled(input.disabled)
        .required(input.required)
        .read_only(input.read_only)
        .accessible_name("Name")
        .on_change(move |text| log.borrow_mut().push((version, text)))
}

fn start() -> Input {
    Input {
        value: "Ada",
        handler: 1,
        ..Input::default()
    }
}

fn field(screen: &Screen) -> NodeId {
    find(&screen.live.borrow(), |kind| {
        matches!(kind, NodeKind::TextField(_))
    })[0]
}

fn props(screen: &Screen) -> TextFieldProps {
    match &screen.live.borrow().get(field(screen)).unwrap().kind {
        NodeKind::TextField(props) => props.clone(),
        _ => unreachable!(),
    }
}

fn shown(screen: &Screen) -> (String, usize, Option<usize>) {
    let props = props(screen);
    (props.value, props.caret, props.anchor)
}

fn typed(value: &str, caret: usize, anchor: Option<usize>) -> (String, usize, Option<usize>) {
    (value.to_owned(), caret, anchor)
}

/// A user's edit, as hosts make it.
fn edit(screen: &Screen, value: &str, caret: usize, anchor: Option<usize>) {
    let id = field(screen);
    screen
        .live
        .borrow_mut()
        .edit_text_field(id, value, caret, anchor);
}

/// What hosts run after an edit.
fn fire(screen: &Screen) {
    loop {
        let report = screen.live.borrow_mut().take_action_report();
        let Some((action, value)) = report else { break };
        let handler = screen.live.borrow().actions().get(action).cloned();
        if let Some(handler) = handler {
            handler.borrow_mut()(&mut mikui_runtime::RuntimeCtx::with_value(value));
        }
    }
}

fn composition(screen: &Screen, begin: bool) {
    let id = field(screen);
    let mut tree = screen.live.borrow_mut();
    if begin {
        tree.begin_text_composition(id);
    } else {
        tree.end_text_composition(id);
    }
}

fn reports(log: &Log) -> Vec<(usize, String)> {
    log.borrow().clone()
}

#[test]
fn a_run_with_the_same_input_changes_nothing() {
    let log = Log::default();
    let screen = Screen::new(view(start(), &log));
    for _ in 0..2 {
        let before = marks(&screen);
        screen.run(view(start(), &log)).unwrap();
        assert_untouched(&screen, before);
    }
}

#[test]
fn a_start_value_counts_once_and_text_selection_and_focus_survive() {
    let log = Log::default();
    let screen = Screen::new(view(start(), &log));
    let id = field(&screen);
    screen.live.borrow_mut().focus_text_field(id);
    edit(&screen, "Grace", 4, Some(1));
    let next = Input {
        value: "Alan",
        placeholder: "Your name",
        class: "w-full",
        required: true,
        ..start()
    };
    screen.run(view(next, &log)).unwrap();
    assert_eq!(shown(&screen), typed("Grace", 4, Some(1)));
    assert_eq!(field(&screen), id);
    assert_eq!(screen.live.borrow().focused_text_field(), Some(id));
    assert_eq!(props(&screen).placeholder, "Your name");
    assert!(props(&screen).required);
    let mut fresh = screen.build(view(next, &log));
    let fresh_id = below(&fresh, fresh.root())[0];
    fresh.set_text_field_value(fresh_id, "Grace", 4, Some(1));
    assert_like_fresh(&screen, &fresh, &[]);
}

#[test]
fn the_handler_of_the_last_applied_run_receives_the_text() {
    let log = Log::default();
    let screen = Screen::new(view(start(), &log));
    edit(&screen, "Ad", 2, None);
    // Queued before the run, fired after it.
    let next = Input {
        handler: 2,
        ..start()
    };
    screen.run(view(next, &log)).unwrap();
    fire(&screen);
    edit(&screen, "Adam", 4, None);
    fire(&screen);
    assert_eq!(reports(&log), [(2, "Ad".into()), (2, "Adam".into())]);
}

#[test]
fn a_composition_in_a_start_value_field_survives_a_change() {
    let log = Log::default();
    let screen = Screen::new(view(start(), &log));
    composition(&screen, true);
    edit(&screen, "Adaに", 6, None);
    let next = Input {
        placeholder: "new",
        ..start()
    };
    screen.run(view(next, &log)).unwrap();
    assert_eq!(props(&screen).value, "Adaに");
    assert!(reports(&log).is_empty());
    composition(&screen, false);
    fire(&screen);
    assert_eq!(reports(&log), [(1, "Adaに".into())]);
}

#[test]
fn a_password_stays_out_of_errors_and_debug_output() {
    let secret = |value: &str| TextField::new(value).kind(TextFieldKind::Password);
    let screen = Screen::new(secret("hunter2"));
    composition(&screen, true);
    edit(&screen, "hunter2x", 8, None);
    screen.run(secret("correct-horse")).unwrap();
    let debug = format!(
        "{:?} {:?}",
        *screen.live.borrow(),
        screen.live.borrow().get(field(&screen))
    );
    assert!(!["hunter2", "correct-horse"]
        .iter()
        .any(|text| debug.contains(text)));
}

fn counted(drops: &Rc<Cell<usize>>) -> TextField {
    let token = Token(drops.clone());
    TextField::new("").on_change(move |_| {
        let _keep = &token;
    })
}

#[test]
fn ten_thousand_runs_keep_one_action_and_drop_each_handler_once() {
    let drops = Rc::new(Cell::new(0));
    let screen = Screen::new(counted(&drops));
    let action = |screen: &Screen| screen.live.borrow().text_change_action(field(screen));
    let first = action(&screen);
    for run in 1..=10_000 {
        screen.run(counted(&drops)).unwrap();
        assert_eq!(drops.get(), run);
    }
    assert_eq!(action(&screen), first);
    assert_eq!(screen.live.borrow().actions().len(), 1);
    screen.run(View::new()).unwrap();
    assert_eq!(drops.get(), 10_001);
    assert!(!screen.live.borrow().actions().contains(first.unwrap()));
}

#[test]
fn a_run_that_is_thrown_away_keeps_the_live_handler() {
    let log = Log::default();
    let screen = Screen::new(view(start(), &log));
    composition(&screen, true);
    edit(&screen, "Adaに", 6, None);
    let size = (
        screen.live.borrow().len(),
        screen.live.borrow().actions().len(),
    );
    let before = marks(&screen);
    let drops = Rc::new(Cell::new(0));
    drop(screen.build(counted(&drops)));
    assert_eq!(drops.get(), 1);
    assert_untouched(&screen, before);
    assert_eq!(
        (
            screen.live.borrow().len(),
            screen.live.borrow().actions().len()
        ),
        size
    );
    composition(&screen, false);
    assert_eq!(props(&screen).value, "Adaに");
    fire(&screen);
    assert_eq!(reports(&log), [(1, "Adaに".into())]);
}

#[test]
fn a_replaced_handler_may_enter_the_tree_again() {
    let drops = Rc::new(Cell::new(0));
    let screen = Screen::default();
    let build = || {
        let guard = Reenter(Rc::downgrade(&screen.live), drops.clone());
        TextField::new("").on_change(move |_| {
            let _keep = &guard;
        })
    };
    screen.run(build()).unwrap();
    screen.run(build()).unwrap();
    screen.run(View::new()).unwrap();
    assert_eq!(drops.get(), 2);
}
