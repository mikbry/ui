//! A Collapsible whose view runs again, in its plain, text preview and composed
//! forms.

mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use common::*;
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
    collapsible.default_open(input.open).class(input.class)
}

fn view(input: Input, log: &Log) -> Collapsible {
    let log = log.clone();
    base(input).on_toggle(move |_| log.borrow_mut().push(input.handler))
}

fn press(screen: &Screen) {
    press_item(screen, 0);
}

#[test]
fn a_run_with_the_same_input_changes_nothing_also_the_first_one() {
    let log = Log::default();
    for form in FORMS {
        for open in [false, true] {
            let input = Input {
                open,
                class: "p-2",
                ..input(form)
            };
            let screen = Screen::new(view(input, &log));
            for _ in 0..3 {
                let before = marks(&screen);
                screen.run(view(input, &log)).unwrap();
                assert_untouched(&screen, before);
                press(&screen);
            }
        }
    }
}

fn preview_shown(screen: &Screen) -> String {
    texts(&screen.live.borrow())[0].1.clone()
}

#[test]
fn a_preview_takes_new_text_and_stays_as_pressed() {
    let log = Log::default();
    let first = input(Form::Preview);
    let next = Input {
        text: "another text entirely",
        ..first
    };
    let screen = Screen::new(view(first, &log));
    screen.run(view(next, &log)).unwrap();
    assert_eq!(preview_shown(&screen), "anothe...");
    press(&screen);
    screen.run(view(first, &log)).unwrap();
    assert_eq!(preview_shown(&screen), first.text, "open shows it whole");
}

#[test]
fn own_state_survives_a_run_that_changes_something_else() {
    let log = Log::default();
    for form in FORMS {
        let first = input(form);
        let screen = Screen::new(view(first, &log));
        press(&screen);
        let ids = below(&screen.live.borrow(), screen.root());
        let next = Input {
            label: "Details",
            class: "mt-2",
            text: "a changed preview text",
            handler: 2,
            ..first
        };
        screen.run(view(next, &log)).unwrap();
        assert_eq!(open_items(&screen), [true], "{form:?}");
        assert_eq!(below(&screen.live.borrow(), screen.root()), ids);
        let mut fresh = screen.build(view(next, &log));
        let id = disclosures(&fresh)[0];
        press_disclosure(&mut fresh, id);
        assert_like_fresh(&screen, &fresh, &[]);
        log.borrow_mut().clear();
        press(&screen);
        assert_eq!(*log.borrow(), [2]);
        assert_eq!(open_items(&screen), [false]);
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
    let tokens = |screen: &Screen| {
        let tree = screen.live.borrow();
        let root = tree.get(tree.root()).unwrap().children[0];
        let class = tree.get(root).unwrap().class.raw().to_owned();
        class
            .split_whitespace()
            .filter(|&t| t == "bg-muted")
            .count()
    };
    for open in [false, true] {
        let screen = Screen::new(view(tinted, &log));
        if open {
            press(&screen);
        }
        screen.run(view(tinted, &log)).unwrap();
        assert_eq!(tokens(&screen), 1 + usize::from(open));
        screen.run(view(input(Form::Highlight), &log)).unwrap();
        assert_eq!(tokens(&screen), usize::from(open), "open: {open}");
        screen.run(view(tinted, &log)).unwrap();
        assert_eq!(tokens(&screen), 1 + usize::from(open));
        press(&screen);
        assert_eq!(tokens(&screen), 1 + usize::from(!open));
    }
}

fn counted(form: Form, drops: &Rc<Cell<usize>>) -> Collapsible {
    let token = Token(drops.clone());
    base(input(form)).on_toggle(move |_| {
        let _keep = &token;
    })
}

#[test]
fn ten_thousand_runs_keep_one_action_and_drop_each_handler_once() {
    for form in FORMS {
        let drops = Rc::new(Cell::new(0));
        let screen = Screen::new(counted(form, &drops));
        let slots = screen.live.borrow().actions().len();
        for run in 1..=10_000 {
            screen.run(counted(form, &drops)).unwrap();
            assert_eq!(drops.get(), run);
        }
        assert_eq!(screen.live.borrow().actions().len(), slots, "{form:?}");
        screen.run(View::new()).unwrap();
        assert_eq!(drops.get(), 10_001);
    }
}

#[test]
fn a_run_that_is_thrown_away_keeps_the_live_handler() {
    let log = Log::default();
    for form in FORMS {
        let screen = Screen::new(view(input(form), &log));
        let size = (
            screen.live.borrow().len(),
            screen.live.borrow().actions().len(),
        );
        let before = marks(&screen);
        let drops = Rc::new(Cell::new(0));
        drop(screen.build(counted(form, &drops)));
        assert_eq!(drops.get(), 1);
        assert_untouched(&screen, before);
        assert_eq!(
            (
                screen.live.borrow().len(),
                screen.live.borrow().actions().len()
            ),
            size
        );
        log.borrow_mut().clear();
        press(&screen);
        assert_eq!(*log.borrow(), [1]);
    }
}

#[test]
fn a_replaced_handler_may_enter_the_tree_again() {
    let drops = Rc::new(Cell::new(0));
    let screen = Screen::default();
    let build = || {
        let guard = Reenter(Rc::downgrade(&screen.live), drops.clone());
        base(input(Form::Plain)).on_toggle(move |_| {
            let _keep = &guard;
        })
    };
    screen.run(build()).unwrap();
    screen.run(build()).unwrap();
    screen.run(View::new()).unwrap();
    assert_eq!(drops.get(), 2);
}

/// A preview short enough to need no trigger must not leave its handler
/// without an owner, which a comparison refuses.
#[test]
fn a_short_preview_with_a_handler_applies() {
    let screen = Screen::default();
    let short = Input {
        text: "short",
        ..input(Form::Preview)
    };
    screen.run(view(short, &Log::default())).unwrap();
    assert_eq!(screen.live.borrow().actions().len(), 0);
    let tree = screen.live.borrow();
    assert!(below(&tree, tree.root())
        .iter()
        .all(|&id| !matches!(tree.get(id).unwrap().kind, NodeKind::Custom { .. })));
}
