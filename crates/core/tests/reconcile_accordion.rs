//! Trial of the comparison: Accordion.

mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use common::*;
use mikui_core::components::trial::Trial;
use mikui_core::components::{Accordion, AccordionItem, Text, TextField, View};

/// A key, and whether the item starts open.
type Item = (&'static str, bool);

#[derive(Clone, Default)]
struct Input {
    items: Vec<Item>,
    multiple: bool,
    decided: bool,
    captured: bool,
    title: &'static str,
    handler: usize,
}

type Log = Rc<RefCell<Vec<(usize, Vec<bool>)>>>;

fn input(multiple: bool, items: &[Item]) -> Input {
    Input {
        items: items.to_vec(),
        multiple,
        handler: 1,
        ..Input::default()
    }
}

const AB: &[Item] = &[("a", false), ("b", false)];

fn base(input: &Input) -> Accordion {
    let mut accordion = Accordion::new().multiple(input.multiple);
    for &(key, open) in &input.items {
        accordion = accordion.item(
            AccordionItem::new(format!("{}{key}", input.title))
                .trial_key(key)
                .open(open)
                .child(Text::new(format!("content of {key}"))),
        );
    }
    if input.decided {
        accordion = accordion.trial_decided();
    }
    if input.captured {
        accordion = accordion.trial_captured_state();
    }
    accordion
}

fn view(input: &Input, log: &Log) -> Accordion {
    let (log, version) = (log.clone(), input.handler);
    base(input).on_toggle(move |open| log.borrow_mut().push((version, open)))
}

fn last(log: &Log) -> (usize, Vec<bool>) {
    log.borrow().last().cloned().unwrap()
}

#[test]
fn way_a_cannot_report_the_right_items_after_a_press_between_runs() {
    let log = Log::default();
    let first = Input {
        captured: true,
        ..input(true, AB)
    };
    let trial = Trial::new(view(&first, &log));
    press_item(&trial, 0);
    trial.run(view(&first, &log)).unwrap();
    press_item(&trial, 1);
    assert_eq!(open_items(&trial), [true, true]);
    assert_eq!(last(&log).1, [false, true], "wrong: the first item is open");
}

#[test]
fn way_a_cannot_report_the_right_items_after_an_ignored_report() {
    let log = Log::default();
    let decided = Input {
        captured: true,
        decided: true,
        ..input(true, AB)
    };
    let trial = Trial::new(view(&decided, &log));
    press_item(&trial, 0);
    press_item(&trial, 0);
    assert_eq!(open_items(&trial), [false, false]);
    assert_eq!(last(&log).1, [false, false], "wrong: it asks to open");
}

#[test]
fn the_handler_of_the_last_applied_run_reports_what_the_press_asks_for() {
    for multiple in [false, true] {
        let log = Log::default();
        let first = input(multiple, AB);
        let trial = Trial::new(view(&first, &log));
        press_item(&trial, 0);
        for handler in [2, 3] {
            let next = Input {
                handler,
                ..first.clone()
            };
            trial.run(view(&next, &log)).unwrap();
            press_item(&trial, 1);
            assert_eq!(last(&log), (handler, open_items(&trial)));
        }
    }
}

#[test]
fn a_run_with_the_same_input_changes_nothing_also_the_first_one() {
    let log = Log::default();
    for multiple in [false, true] {
        for open in [false, true] {
            for decided in [false, true] {
                let input = Input {
                    decided,
                    ..input(multiple, &[("a", open), ("b", false)])
                };
                let trial = Trial::new(view(&input, &log));
                for index in [0, 1, 1] {
                    let before = marks(&trial);
                    trial.run(view(&input, &log)).unwrap();
                    assert_untouched(&trial, before);
                    press_item(&trial, index);
                }
            }
        }
    }
}

#[test]
fn items_that_move_keep_their_state_and_a_removed_item_frees_its_own() {
    let log = Log::default();
    let first = input(true, &[("a", false), ("b", false), ("c", false)]);
    let trial = Trial::new(view(&first, &log));
    press_item(&trial, 1);
    let ids = disclosures(&trial.live.borrow());

    // Moved, inserted and renamed.
    let next = Input {
        title: "Item ",
        ..input(
            true,
            &[("c", false), ("x", true), ("b", false), ("a", false)],
        )
    };
    trial.run(view(&next, &log)).unwrap();
    assert_eq!(open_items(&trial), [false, true, true, false]);
    let moved = disclosures(&trial.live.borrow());
    assert_eq!([moved[0], moved[2], moved[3]], [ids[2], ids[1], ids[0]]);
    let mut fresh = trial.build(view(&next, &log)).0;
    let id = disclosures(&fresh)[2];
    press_disclosure(&mut fresh, id);
    assert_like_fresh(&trial, &fresh, &[]);
    press_item(&trial, 3);
    assert_eq!(last(&log).1, [false, true, true, true]);

    let size = trial.live.borrow().len();
    trial
        .run(view(&input(true, &[("a", false)]), &log))
        .unwrap();
    assert_eq!(open_items(&trial), [true]);
    assert!(trial.live.borrow().len() < size);
    assert!(trial.live.borrow().get(ids[1]).is_none());
    press_item(&trial, 0);
    assert_eq!(last(&log).1, [false]);
}

#[test]
fn way_a_cannot_keep_one_item_open_without_a_hook() {
    let log = Log::default();
    let trial = Trial::new(view(&input(false, AB), &log));
    press_item(&trial, 1);
    let next = input(false, &[("a", false), ("b", false), ("c", true)]);
    let mut spare = trial.build(view(&next, &log));
    for id in below(&spare.0, spare.0.root()) {
        spare.0.clear_after_run(id);
    }
    trial.apply(spare).unwrap();
    assert_eq!(open_items(&trial), [false, true, true], "wrong: two open");
}

#[test]
fn a_single_open_group_keeps_the_shown_item() {
    let log = Log::default();
    let trial = Trial::new(view(&input(false, AB), &log));
    press_item(&trial, 1);
    let next = input(false, &[("c", true), ("a", false), ("b", false)]);
    trial.run(view(&next, &log)).unwrap();
    assert_eq!(open_items(&trial), [false, false, true]);
    press_item(&trial, 0);
    assert_eq!(last(&log).1, [true, false, false]);

    // Several may be open, then only one.
    let many = input(true, AB);
    let trial = Trial::new(view(&many, &log));
    press_item(&trial, 0);
    press_item(&trial, 1);
    trial.run(view(&input(false, AB), &log)).unwrap();
    assert_eq!(open_items(&trial), [true, false]);
    press_item(&trial, 1);
    assert_eq!(last(&log).1, [false, true]);
    assert_eq!(open_items(&trial), [false, true]);
}

#[test]
fn a_decided_group_does_not_close_the_siblings_either() {
    let log = Log::default();
    let given = Input {
        decided: true,
        ..input(false, &[("a", true), ("b", false)])
    };
    let trial = Trial::new(view(&given, &log));
    let before = marks(&trial);
    press_item(&trial, 1);
    press_item(&trial, 1);
    assert_untouched(&trial, before);
    assert_eq!(
        *log.borrow(),
        [(1, vec![false, true]), (1, vec![false, true])]
    );
    let other = Input {
        decided: true,
        ..input(false, &[("a", false), ("b", true)])
    };
    trial.run(view(&other, &log)).unwrap();
    assert_like_fresh(&trial, &trial.build(view(&other, &log)).0, &[]);
}

fn counted(drops: &Rc<Cell<usize>>) -> Accordion {
    let token = Token(drops.clone());
    base(&input(true, AB)).on_toggle(move |_| {
        let _keep = &token;
    })
}

#[test]
fn ten_thousand_runs_keep_two_actions_and_drop_each_handler_once() {
    let drops = Rc::new(Cell::new(0));
    let trial = Trial::new(counted(&drops));
    for run in 1..=10_000 {
        trial.run(counted(&drops)).unwrap();
        assert_eq!(drops.get(), run);
    }
    assert_eq!(trial.live.borrow().actions().len(), 2);
    trial.run(View::new()).unwrap();
    assert_eq!(drops.get(), 10_001);
}

#[test]
fn a_run_that_is_thrown_away_keeps_the_live_handler() {
    let log = Log::default();
    let trial = Trial::new(view(&input(true, AB), &log));
    press_item(&trial, 0);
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
    press_item(&trial, 1);
    assert_eq!(last(&log), (1, vec![true, true]));
}

#[test]
fn a_replaced_handler_may_enter_the_tree_again() {
    let drops = Rc::new(Cell::new(0));
    let trial = Trial::default();
    let build = || {
        let guard = Reenter(Rc::downgrade(&trial.live), drops.clone());
        base(&input(true, AB)).on_toggle(move |_| {
            let _keep = &guard;
        })
    };
    trial.run(build()).unwrap();
    trial.run(build()).unwrap();
    trial.run(View::new()).unwrap();
    assert_eq!(drops.get(), 2);
}

#[test]
fn a_text_field_in_a_moved_item_keeps_its_text_focus_and_composition() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let build = |keys: &[&'static str]| {
        let group = Accordion::new().multiple(true);
        keys.iter().fold(group, |accordion, &key| {
            let log = log.clone();
            let field = TextField::new(key).on_change(move |text| log.borrow_mut().push(text));
            accordion.item(
                AccordionItem::new(key)
                    .trial_key(key)
                    .open(true)
                    .child(field),
            )
        })
    };
    let trial = Trial::new(build(&["a", "b"]));
    let field = find(&trial.live.borrow(), |kind| {
        matches!(kind, mikui_runtime::NodeKind::TextField(_))
    })[1];
    assert_eq!(open_items(&trial), [true, true], "the field is on screen");
    {
        let mut tree = trial.live.borrow_mut();
        tree.focus_text_field(field);
        tree.begin_text_composition(field);
        tree.edit_text_field(field, "bに", 4, Some(1));
    }
    trial.run(build(&["b", "new", "a"])).unwrap();
    assert!(open_items(&trial)[0], "and still is, after its move");
    {
        let mut tree = trial.live.borrow_mut();
        assert_eq!(tree.focused_text_field(), Some(field));
        let Some(mikui_runtime::NodeKind::TextField(props)) =
            tree.get(field).map(|node| &node.kind)
        else {
            panic!("the field is gone");
        };
        assert_eq!(
            (props.value.as_str(), props.caret, props.anchor),
            ("bに", 4, Some(1))
        );
        assert!(tree.take_action_report().is_none(), "still composing");
        tree.end_text_composition(field);
    }
    assert!(!trial.answer(View::new).unwrap(), "it owns its text");
    assert_eq!(*log.borrow(), ["bに"]);
}
