//! Trial of the comparison: Collapsible, in its plain, text preview and
//! composed forms.

mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use common::*;
use mikui_core::components::trial::Trial;
use mikui_core::components::{
    Button, Collapsible, CollapsibleContent, CollapsibleTrigger, Text, View,
};
use mikui_runtime::NodeKind;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Form {
    Plain,
    Preview,
    Composed,
    Highlight,
}

const FORMS: [Form; 4] = [Form::Plain, Form::Preview, Form::Composed, Form::Highlight];

#[derive(Clone, Copy)]
struct Input {
    form: Form,
    open: bool,
    decided: bool,
    text: &'static str,
    label: &'static str,
    class: &'static str,
    handler: usize,
}

type Log = Rc<RefCell<Vec<usize>>>;

fn input(form: Form) -> Input {
    Input {
        form,
        open: false,
        decided: false,
        text: "a long preview text",
        label: "More",
        class: "",
        handler: 1,
    }
}

fn base(input: Input) -> Collapsible {
    let collapsible = match input.form {
        Form::Plain => Collapsible::new(input.label).child(Text::new(input.text)),
        Form::Preview => Collapsible::new(input.label).text_preview(input.text, 6, "Less"),
        Form::Composed | Form::Highlight => Collapsible::composed(
            View::new()
                .child(CollapsibleTrigger::new(Button::new(input.label)))
                .child(CollapsibleContent::new().child(Text::new(input.text))),
        )
        .highlight_open(input.form == Form::Highlight),
    };
    let collapsible = collapsible.open(input.open).class(input.class);
    if input.decided {
        collapsible.trial_decided()
    } else {
        collapsible
    }
}

fn view(input: Input, log: &Log) -> Collapsible {
    let log = log.clone();
    base(input).on_toggle(move || log.borrow_mut().push(input.handler))
}

fn press(trial: &Trial) {
    press_item(trial, 0);
}

#[test]
fn a_run_with_the_same_input_changes_nothing_also_the_first_one() {
    let log = Log::default();
    for form in FORMS {
        for open in [false, true] {
            for decided in [false, true] {
                let input = Input {
                    open,
                    decided,
                    class: "p-2",
                    ..input(form)
                };
                let trial = Trial::new(view(input, &log));
                for _ in 0..3 {
                    let before = marks(&trial);
                    trial.run(view(input, &log)).unwrap();
                    assert_untouched(&trial, before);
                    press(&trial);
                }
            }
        }
    }
}

#[test]
fn way_a_cannot_keep_a_pressed_collapsible_without_declared_facts() {
    let log = Log::default();
    for form in FORMS {
        let trial = Trial::new(view(input(form), &log));
        press(&trial);
        run_undeclared(&trial, view(input(form), &log));
        assert_eq!(open_items(&trial), [false], "wrong: {form:?} closed again");
    }
}

fn preview_shown(trial: &Trial) -> String {
    texts(&trial.live.borrow())[0].1.clone()
}

/// With the text declared as its own, the view's new text needs the hook.
#[test]
fn way_a_cannot_give_a_preview_new_text_without_a_hook() {
    let log = Log::default();
    let first = input(Form::Preview);
    let next = Input {
        text: "another text entirely",
        ..first
    };
    let trial = Trial::new(view(first, &log));
    let mut spare = trial.build(view(next, &log));
    for id in below(&spare.0, spare.0.root()) {
        spare.0.clear_after_run(id);
    }
    trial.apply(spare).unwrap();
    assert_eq!(preview_shown(&trial), "a long...", "wrong: the old text");
    trial.run(view(next, &log)).unwrap();
    assert_eq!(preview_shown(&trial), "anothe...");
    press(&trial);
    trial.run(view(first, &log)).unwrap();
    assert_eq!(preview_shown(&trial), first.text, "open shows it whole");
}

#[test]
fn own_state_survives_a_run_that_changes_something_else() {
    let log = Log::default();
    for form in FORMS {
        let first = input(form);
        let trial = Trial::new(view(first, &log));
        press(&trial);
        let ids = below(&trial.live.borrow(), trial.root());
        let next = Input {
            label: "Details",
            class: "mt-2",
            text: "a changed preview text",
            handler: 2,
            ..first
        };
        trial.run(view(next, &log)).unwrap();
        assert_eq!(open_items(&trial), [true], "{form:?}");
        assert_eq!(below(&trial.live.borrow(), trial.root()), ids);
        let mut fresh = trial.build(view(next, &log)).0;
        let id = disclosures(&fresh)[0];
        press_disclosure(&mut fresh, id);
        assert_like_fresh(&trial, &fresh, &[]);
        log.borrow_mut().clear();
        press(&trial);
        assert_eq!(*log.borrow(), [2]);
        assert_eq!(open_items(&trial), [false]);
    }
}

/// `bg-muted` is the open highlight, which the component puts in front of every
/// other class. A caller's own use of the token is input: a run can remove it,
/// open or closed.
#[test]
fn a_callers_highlight_token_is_told_apart_from_the_components() {
    let log = Log::default();
    let tinted = Input {
        class: "bg-muted",
        ..input(Form::Highlight)
    };
    let tokens = |trial: &Trial| {
        let tree = trial.live.borrow();
        let root = tree.get(tree.root()).unwrap().children[0];
        let class = tree.get(root).unwrap().class.raw().to_owned();
        class
            .split_whitespace()
            .filter(|&t| t == "bg-muted")
            .count()
    };
    for open in [false, true] {
        let trial = Trial::new(view(tinted, &log));
        if open {
            press(&trial);
        }
        trial.run(view(tinted, &log)).unwrap();
        assert_eq!(tokens(&trial), 1 + usize::from(open));
        trial.run(view(input(Form::Highlight), &log)).unwrap();
        assert_eq!(tokens(&trial), usize::from(open), "open: {open}");
        trial.run(view(tinted, &log)).unwrap();
        assert_eq!(tokens(&trial), 1 + usize::from(open));
        press(&trial);
        assert_eq!(tokens(&trial), 1 + usize::from(!open));
    }
}

#[test]
fn a_decided_collapsible_reports_a_press_and_shows_only_what_it_is_given() {
    let log = Log::default();
    for form in FORMS {
        let closed = Input {
            decided: true,
            ..input(form)
        };
        let open = Input {
            open: true,
            ..closed
        };
        let trial = Trial::new(view(closed, &log));
        log.borrow_mut().clear();
        let before = marks(&trial);
        press(&trial);
        press(&trial);
        assert_untouched(&trial, before);
        assert_eq!(*log.borrow(), [1, 1]);
        trial.run(view(open, &log)).unwrap();
        assert_eq!(open_items(&trial), [true]);
        assert_like_fresh(&trial, &trial.build(view(open, &log)).0, &[]);
        press(&trial);
        assert_eq!(open_items(&trial), [true]);
        trial.run(view(closed, &log)).unwrap();
        assert_like_fresh(&trial, &trial.build(view(closed, &log)).0, &[]);
    }
}

fn counted(form: Form, drops: &Rc<Cell<usize>>) -> Collapsible {
    let token = Token(drops.clone());
    base(input(form)).on_toggle(move || {
        let _keep = &token;
    })
}

#[test]
fn ten_thousand_runs_keep_one_action_and_drop_each_handler_once() {
    for form in FORMS {
        let drops = Rc::new(Cell::new(0));
        let trial = Trial::new(counted(form, &drops));
        let slots = trial.live.borrow().actions().len();
        for run in 1..=10_000 {
            trial.run(counted(form, &drops)).unwrap();
            assert_eq!(drops.get(), run);
        }
        assert_eq!(trial.live.borrow().actions().len(), slots, "{form:?}");
        trial.run(View::new()).unwrap();
        assert_eq!(drops.get(), 10_001);
    }
}

#[test]
fn a_run_that_is_thrown_away_keeps_the_live_handler() {
    let log = Log::default();
    for form in FORMS {
        let trial = Trial::new(view(input(form), &log));
        let size = (
            trial.live.borrow().len(),
            trial.live.borrow().actions().len(),
        );
        let before = marks(&trial);
        let drops = Rc::new(Cell::new(0));
        drop(trial.build(counted(form, &drops)));
        assert_eq!(drops.get(), 1);
        assert_untouched(&trial, before);
        assert_eq!(
            (
                trial.live.borrow().len(),
                trial.live.borrow().actions().len()
            ),
            size
        );
        log.borrow_mut().clear();
        press(&trial);
        assert_eq!(*log.borrow(), [1]);
    }
}

#[test]
fn a_replaced_handler_may_enter_the_tree_again() {
    let drops = Rc::new(Cell::new(0));
    let trial = Trial::default();
    let build = || {
        let guard = Reenter(Rc::downgrade(&trial.live), drops.clone());
        base(input(Form::Plain)).on_toggle(move || {
            let _keep = &guard;
        })
    };
    trial.run(build()).unwrap();
    trial.run(build()).unwrap();
    trial.run(View::new()).unwrap();
    assert_eq!(drops.get(), 2);
}

/// A preview short enough to need no trigger must not leave its handler
/// without an owner, which a comparison refuses.
#[test]
fn a_short_preview_with_a_handler_applies() {
    let trial = Trial::default();
    let short = Input {
        text: "short",
        ..input(Form::Preview)
    };
    trial.run(view(short, &Log::default())).unwrap();
    assert_eq!(trial.live.borrow().actions().len(), 0);
    let tree = trial.live.borrow();
    assert!(below(&tree, tree.root())
        .iter()
        .all(|&id| !matches!(tree.get(id).unwrap().kind, NodeKind::Custom { .. })));
}
