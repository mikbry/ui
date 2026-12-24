//! Trial of the comparison: TextField.

mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use common::*;
use mikui_core::components::trial::Trial;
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
    decided: bool,
}

type Log = Rc<RefCell<Vec<(usize, String)>>>;

fn view(input: Input, log: &Log) -> TextField {
    let log = log.clone();
    let version = input.handler;
    let field = TextField::new(input.value)
        .placeholder(input.placeholder)
        .class(input.class)
        .disabled(input.disabled)
        .required(input.required)
        .read_only(input.read_only)
        .accessible_name("Name")
        .on_change(move |text| log.borrow_mut().push((version, text)));
    if input.decided {
        field.trial_decided()
    } else {
        field
    }
}

fn start() -> Input {
    Input {
        value: "Ada",
        handler: 1,
        ..Input::default()
    }
}

fn decided() -> Input {
    Input {
        decided: true,
        ..start()
    }
}

fn field(trial: &Trial) -> NodeId {
    find(&trial.live.borrow(), |kind| {
        matches!(kind, NodeKind::TextField(_))
    })[0]
}

fn props(trial: &Trial) -> TextFieldProps {
    match &trial.live.borrow().get(field(trial)).unwrap().kind {
        NodeKind::TextField(props) => props.clone(),
        _ => unreachable!(),
    }
}

fn shown(trial: &Trial) -> (String, usize, Option<usize>) {
    let props = props(trial);
    (props.value, props.caret, props.anchor)
}

fn typed(value: &str, caret: usize, anchor: Option<usize>) -> (String, usize, Option<usize>) {
    (value.to_owned(), caret, anchor)
}

/// A user's edit, as hosts make it.
fn edit(trial: &Trial, value: &str, caret: usize, anchor: Option<usize>) {
    let id = field(trial);
    trial
        .live
        .borrow_mut()
        .edit_text_field(id, value, caret, anchor);
}

/// What hosts run after an edit.
fn fire(trial: &Trial) {
    loop {
        let report = trial.live.borrow_mut().take_action_report();
        let Some((action, value)) = report else { break };
        let handler = trial.live.borrow().actions().get(action).cloned();
        if let Some(handler) = handler {
            handler.borrow_mut()(&mut mikui_runtime::RuntimeCtx::with_value(value));
        }
    }
}

fn composition(trial: &Trial, begin: bool) {
    let id = field(trial);
    let mut tree = trial.live.borrow_mut();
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
    for input in [start(), decided()] {
        let trial = Trial::new(view(input, &log));
        for _ in 0..2 {
            let before = marks(&trial);
            trial.run(view(input, &log)).unwrap();
            assert_untouched(&trial, before);
        }
    }
}

/// Why the field needs a declared fact: compared wholesale, its text is input.
#[test]
fn way_a_cannot_keep_typed_text_without_a_declared_fact() {
    let log = Log::default();
    let trial = Trial::new(view(start(), &log));
    edit(&trial, "Grace", 2, None);
    let mut spare = trial.build(view(start(), &log));
    let id = below(&spare.0, spare.0.root())[0];
    spare.0.clear_own_state(id);
    trial.apply(spare).unwrap();
    assert_eq!(props(&trial).value, "Ada", "wrong: the typed text is gone");
}

#[test]
fn a_start_value_counts_once_and_text_selection_and_focus_survive() {
    let log = Log::default();
    let trial = Trial::new(view(start(), &log));
    let id = field(&trial);
    trial.live.borrow_mut().focus_text_field(id);
    edit(&trial, "Grace", 4, Some(1));
    let next = Input {
        value: "Alan",
        placeholder: "Your name",
        class: "w-full",
        required: true,
        ..start()
    };
    trial.run(view(next, &log)).unwrap();
    assert_eq!(shown(&trial), typed("Grace", 4, Some(1)));
    assert_eq!(field(&trial), id);
    assert_eq!(trial.live.borrow().focused_text_field(), Some(id));
    assert_eq!(props(&trial).placeholder, "Your name");
    assert!(props(&trial).required);
    let mut fresh = trial.build(view(next, &log)).0;
    let fresh_id = below(&fresh, fresh.root())[0];
    fresh.set_text_field_value(fresh_id, "Grace", 4, Some(1));
    assert_like_fresh(&trial, &fresh, &[]);
}

#[test]
fn the_handler_of_the_last_applied_run_receives_the_text() {
    let log = Log::default();
    let trial = Trial::new(view(start(), &log));
    edit(&trial, "Ad", 2, None);
    // Queued before the run, fired after it.
    let next = Input {
        handler: 2,
        ..start()
    };
    trial.run(view(next, &log)).unwrap();
    fire(&trial);
    edit(&trial, "Adam", 4, None);
    fire(&trial);
    assert_eq!(reports(&log), [(2, "Ad".into()), (2, "Adam".into())]);
}

#[test]
fn a_run_puts_the_given_text_back_after_an_ignored_report() {
    let log = Log::default();
    let trial = Trial::new(view(decided(), &log));
    let id = field(&trial);
    trial.live.borrow_mut().focus_text_field(id);
    edit(&trial, "Adal", 4, None);
    fire(&trial);
    assert_eq!(reports(&log), [(1, "Adal".into())]);
    // Nothing restores it by itself: somebody has to ask for a run although
    // no state changed.
    assert_eq!(props(&trial).value, "Adal");
    trial.run(view(decided(), &log)).unwrap();
    assert_eq!(shown(&trial), typed("Ada", 3, None));
    assert_eq!(trial.live.borrow().focused_text_field(), Some(id));

    edit(&trial, "Ada Lovelace", 8, Some(2));
    trial.run(view(decided(), &log)).unwrap();
    assert_eq!(
        shown(&trial),
        typed("Ada", 3, Some(2)),
        "kept where it fits"
    );
    assert_like_fresh(
        &trial,
        &{
            let mut fresh = trial.build(view(decided(), &log)).0;
            let fresh_id = below(&fresh, fresh.root())[0];
            fresh.set_text_field_value(fresh_id, "Ada", 3, Some(2));
            fresh
        },
        &[],
    );
}

#[test]
fn a_decided_text_keeps_the_caret_on_a_character_and_writes_a_read_only_field() {
    let log = Log::default();
    let first = Input {
        read_only: true,
        ..decided()
    };
    let trial = Trial::new(view(first, &log));
    let id = field(&trial);
    trial
        .live
        .borrow_mut()
        .set_text_field_value(id, "Ada", 2, None);
    let next = Input {
        value: "é🦀",
        ..first
    };
    trial.run(view(next, &log)).unwrap();
    assert_eq!(shown(&trial), typed("é🦀", 2, None));
    trial
        .run(view(
            Input {
                value: "a🦀",
                ..first
            },
            &log,
        ))
        .unwrap();
    assert_eq!(shown(&trial), typed("a🦀", 1, None));
}

/// The report of an edit still waits when a run restores the decided text.
#[test]
fn a_run_between_an_edit_and_its_report_keeps_the_report() {
    let log = Log::default();
    let trial = Trial::new(view(decided(), &log));
    edit(&trial, "Adaline", 7, None);
    trial.run(view(decided(), &log)).unwrap();
    assert_eq!(props(&trial).value, "Ada");
    fire(&trial);
    assert_eq!(reports(&log), [(1, "Adaline".into())]);
}

#[test]
fn a_decided_text_waits_until_a_composition_ends() {
    let log = Log::default();
    let trial = Trial::new(view(decided(), &log));
    composition(&trial, true);
    edit(&trial, "Adaに", 6, None);
    // The application has not changed its mind: nothing waits.
    let before = marks(&trial);
    trial.run(view(decided(), &log)).unwrap();
    assert_untouched(&trial, before);
    composition(&trial, false);
    assert_eq!(props(&trial).value, "Adaに");
    fire(&trial);
    assert_eq!(reports(&log), [(1, "Adaに".into())]);

    composition(&trial, true);
    edit(&trial, "Adaにほ", 9, None);
    let other = Input {
        value: "Grace",
        ..decided()
    };
    let before = marks(&trial);
    trial.run(view(other, &log)).unwrap();
    assert_untouched(&trial, before);
    composition(&trial, false);
    assert_eq!(shown(&trial), typed("Grace", 5, None));
    log.borrow_mut().clear();
    fire(&trial);
    assert_eq!(
        reports(&log),
        [(1, "Adaにほ".into())],
        "what was typed is reported"
    );
}

#[test]
fn the_newest_run_replaces_the_waiting_text() {
    let log = Log::default();
    let trial = Trial::new(view(decided(), &log));
    composition(&trial, true);
    edit(&trial, "Adaに", 6, None);
    for value in ["Grace", "Alan"] {
        trial.run(view(Input { value, ..decided() }, &log)).unwrap();
    }
    // Back to a start value: the field keeps what is composed.
    trial.run(view(start(), &log)).unwrap();
    composition(&trial, false);
    assert_eq!(props(&trial).value, "Adaに");

    composition(&trial, true);
    for value in ["Grace", "Alan"] {
        trial.run(view(Input { value, ..decided() }, &log)).unwrap();
    }
    composition(&trial, false);
    assert_eq!(props(&trial).value, "Alan");
}

/// A generic comparison, without any fact, still does not interrupt.
#[test]
fn a_composition_in_a_start_value_field_survives_a_change() {
    let log = Log::default();
    let trial = Trial::new(view(start(), &log));
    composition(&trial, true);
    edit(&trial, "Adaに", 6, None);
    let next = Input {
        placeholder: "new",
        ..start()
    };
    trial.run(view(next, &log)).unwrap();
    assert_eq!(props(&trial).value, "Adaに");
    assert!(reports(&log).is_empty());
    composition(&trial, false);
    fire(&trial);
    assert_eq!(reports(&log), [(1, "Adaに".into())]);
}

#[test]
fn a_password_stays_out_of_errors_and_debug_output() {
    let secret = |value: &str| {
        TextField::new(value)
            .kind(TextFieldKind::Password)
            .trial_decided()
    };
    let trial = Trial::new(secret("hunter2"));
    composition(&trial, true);
    edit(&trial, "hunter2x", 8, None);
    trial.run(secret("correct-horse")).unwrap();
    let debug = format!(
        "{:?} {:?}",
        *trial.live.borrow(),
        trial.live.borrow().get(field(&trial))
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
    let trial = Trial::new(counted(&drops));
    let action = |trial: &Trial| trial.live.borrow().text_change_action(field(trial));
    let first = action(&trial);
    for run in 1..=10_000 {
        trial.run(counted(&drops)).unwrap();
        assert_eq!(drops.get(), run);
    }
    assert_eq!(action(&trial), first);
    assert_eq!(trial.live.borrow().actions().len(), 1);
    trial.run(View::new()).unwrap();
    assert_eq!(drops.get(), 10_001);
    assert!(!trial.live.borrow().actions().contains(first.unwrap()));
}

#[test]
fn a_run_that_is_thrown_away_keeps_the_live_handler() {
    let log = Log::default();
    let trial = Trial::new(view(decided(), &log));
    composition(&trial, true);
    edit(&trial, "Adaに", 6, None);
    let size = (
        trial.live.borrow().len(),
        trial.live.borrow().actions().len(),
    );
    let before = marks(&trial);
    let drops = Rc::new(Cell::new(0));
    drop(trial.build(counted(&drops)));
    assert_eq!(drops.get(), 1);
    assert_untouched(&trial, before);
    assert_eq!(
        (
            trial.live.borrow().len(),
            trial.live.borrow().actions().len()
        ),
        size
    );
    composition(&trial, false);
    assert_eq!(props(&trial).value, "Adaに", "nothing was left waiting");
    fire(&trial);
    assert_eq!(reports(&log), [(1, "Adaに".into())]);
}

#[test]
fn a_replaced_handler_may_enter_the_tree_again() {
    let drops = Rc::new(Cell::new(0));
    let trial = Trial::default();
    let build = || {
        let guard = Reenter(Rc::downgrade(&trial.live), drops.clone());
        TextField::new("").on_change(move |_| {
            let _keep = &guard;
        })
    };
    trial.run(build()).unwrap();
    trial.run(build()).unwrap();
    trial.run(View::new()).unwrap();
    assert_eq!(drops.get(), 2);
}

/// The application takes the composed text as it is while the composition is
/// open: that is what it then shows, whatever is typed afterwards.
#[test]
fn a_given_text_equal_to_the_composed_one_is_kept_when_typing_goes_on() {
    let log = Log::default();
    let trial = Trial::new(view(decided(), &log));
    composition(&trial, true);
    edit(&trial, "Adaに", 6, None);
    let next = Input {
        value: "Adaに",
        ..decided()
    };
    let before = marks(&trial);
    trial.run(view(next, &log)).unwrap();
    assert_untouched(&trial, before);
    edit(&trial, "Adaにほ", 9, None);
    composition(&trial, false);
    assert_eq!(props(&trial).value, "Adaに");
    fire(&trial);
    assert_eq!(reports(&log), [(1, "Adaにほ".into())]);
}
