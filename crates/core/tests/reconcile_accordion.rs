//! An Accordion whose view runs again.

mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use common::*;
use mikui_core::components::{Accordion, AccordionItem, Text, TextField, View};
use mikui_runtime::AppTree;

/// A key, and whether the item starts open.
type Item = (&'static str, bool);

#[derive(Clone, Default)]
struct Input {
    items: Vec<Item>,
    multiple: bool,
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
                .default_open(open)
                .child(Text::new(format!("content of {key}"))),
        );
    }
    accordion
}

fn view(input: &Input, log: &Log) -> Accordion {
    let (log, version) = (log.clone(), input.handler);
    base(input).on_toggle(move |open| log.borrow_mut().push((version, open)))
}

/// Key each item's trigger and panel, which the builder has no call for.
fn keyed(screen: &Screen, view: Accordion, keys: &[&str]) -> AppTree {
    let mut spare = screen.build(view);
    let wrapper = below(&spare, spare.root())[0];
    let nodes = spare.get(wrapper).unwrap().children.clone();
    for (pair, key) in nodes.chunks(2).zip(keys) {
        spare.set_key(pair[0], format!("trigger {key}").as_str().into());
        spare.set_key(pair[1], format!("content {key}").as_str().into());
    }
    spare
}

fn run(screen: &Screen, input: &Input, log: &Log) {
    let keys: Vec<_> = input.items.iter().map(|item| item.0).collect();
    let spare = keyed(screen, view(input, log), &keys);
    screen.apply(spare).unwrap();
}

fn start(input: &Input, log: &Log) -> Screen {
    let screen = Screen::default();
    run(&screen, input, log);
    screen
}

fn last(log: &Log) -> (usize, Vec<bool>) {
    log.borrow().last().cloned().unwrap()
}

#[test]
fn the_handler_of_the_last_applied_run_reports_what_the_press_asks_for() {
    for multiple in [false, true] {
        let log = Log::default();
        let first = input(multiple, AB);
        let screen = start(&first, &log);
        press_item(&screen, 0);
        for handler in [2, 3] {
            let next = Input {
                handler,
                ..first.clone()
            };
            run(&screen, &next, &log);
            press_item(&screen, 1);
            assert_eq!(last(&log), (handler, open_items(&screen)));
        }
    }
}

/// A host may route two presses before it fires what they returned.
#[test]
fn handlers_fired_after_two_presses_report_one_press_each() {
    let log = Log::default();
    let screen = start(&input(true, AB), &log);
    let actions: Vec<_> = (0..2)
        .map(|_| {
            let mut tree = screen.live.borrow_mut();
            let id = disclosures(&tree)[0];
            mikui_core::components::disclosure::toggle_disclosure(&mut tree, id)
                .flatten()
                .expect("a handler")
        })
        .collect();
    for action in actions {
        screen.live.borrow_mut().fire_action(action);
    }
    let reports: Vec<_> = log.borrow().iter().map(|report| report.1.clone()).collect();
    assert_eq!(reports, [[true, false], [false, false]]);
}

/// The handlers of a new run count from what is shown, not from what its view
/// gave.
#[test]
fn a_press_after_a_run_counts_the_presses_before_it() {
    let log = Log::default();
    let first = input(true, AB);
    let screen = start(&first, &log);
    press_item(&screen, 0);
    run(&screen, &first, &log);
    press_item(&screen, 1);
    assert_eq!(last(&log).1, [true, true]);
}

#[test]
fn a_run_with_the_same_input_changes_nothing_also_the_first_one() {
    let log = Log::default();
    for multiple in [false, true] {
        for open in [false, true] {
            let input = input(multiple, &[("a", open), ("b", false)]);
            let screen = start(&input, &log);
            for index in [0, 1, 1] {
                let before = marks(&screen);
                run(&screen, &input, &log);
                assert_untouched(&screen, before);
                press_item(&screen, index);
            }
        }
    }
}

#[test]
fn items_that_move_keep_their_state_and_a_removed_item_frees_its_own() {
    let log = Log::default();
    let first = input(true, &[("a", false), ("b", false), ("c", false)]);
    let screen = start(&first, &log);
    press_item(&screen, 1);
    let ids = disclosures(&screen.live.borrow());

    // Moved, inserted and renamed.
    let next = Input {
        title: "Item ",
        ..input(
            true,
            &[("c", false), ("x", true), ("b", false), ("a", false)],
        )
    };
    run(&screen, &next, &log);
    assert_eq!(open_items(&screen), [false, true, true, false]);
    let moved = disclosures(&screen.live.borrow());
    assert_eq!([moved[0], moved[2], moved[3]], [ids[2], ids[1], ids[0]]);
    let mut fresh = screen.build(view(&next, &log));
    let id = disclosures(&fresh)[2];
    press_disclosure(&mut fresh, id);
    assert_like_fresh(&screen, &fresh, &[]);
    press_item(&screen, 3);
    assert_eq!(last(&log).1, [false, true, true, true]);

    let size = screen.live.borrow().len();
    run(&screen, &input(true, &[("a", false)]), &log);
    assert_eq!(open_items(&screen), [true]);
    assert!(screen.live.borrow().len() < size);
    assert!(screen.live.borrow().get(ids[1]).is_none());
    press_item(&screen, 0);
    assert_eq!(last(&log).1, [false]);
}

#[test]
fn a_single_open_group_keeps_the_shown_item() {
    let log = Log::default();
    let screen = start(&input(false, AB), &log);
    press_item(&screen, 1);
    let next = input(false, &[("c", true), ("a", false), ("b", false)]);
    run(&screen, &next, &log);
    assert_eq!(open_items(&screen), [false, false, true]);
    press_item(&screen, 0);
    assert_eq!(last(&log).1, [true, false, false]);

    // Several may be open, then only one.
    let many = input(true, AB);
    let screen = start(&many, &log);
    press_item(&screen, 0);
    press_item(&screen, 1);
    run(&screen, &input(false, AB), &log);
    assert_eq!(open_items(&screen), [true, false]);
    press_item(&screen, 1);
    assert_eq!(last(&log).1, [false, true]);
    assert_eq!(open_items(&screen), [false, true]);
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
    let screen = Screen::new(counted(&drops));
    for run in 1..=10_000 {
        screen.run(counted(&drops)).unwrap();
        assert_eq!(drops.get(), run);
    }
    assert_eq!(screen.live.borrow().actions().len(), 2);
    screen.run(View::new()).unwrap();
    assert_eq!(drops.get(), 10_001);
}

#[test]
fn a_run_that_is_thrown_away_keeps_the_live_handler() {
    let log = Log::default();
    let screen = start(&input(true, AB), &log);
    press_item(&screen, 0);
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
    press_item(&screen, 1);
    assert_eq!(last(&log), (1, vec![true, true]));
}

#[test]
fn a_replaced_handler_may_enter_the_tree_again() {
    let drops = Rc::new(Cell::new(0));
    let screen = Screen::default();
    let build = || {
        let guard = Reenter(Rc::downgrade(&screen.live), drops.clone());
        base(&input(true, AB)).on_toggle(move |_| {
            let _keep = &guard;
        })
    };
    screen.run(build()).unwrap();
    screen.run(build()).unwrap();
    screen.run(View::new()).unwrap();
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
            accordion.item(AccordionItem::new(key).default_open(true).child(field))
        })
    };
    let screen = Screen::default();
    screen
        .apply(keyed(&screen, build(&["a", "b"]), &["a", "b"]))
        .unwrap();
    let field = find(&screen.live.borrow(), |kind| {
        matches!(kind, mikui_runtime::NodeKind::TextField(_))
    })[1];
    assert_eq!(open_items(&screen), [true, true], "the field is on screen");
    {
        let mut tree = screen.live.borrow_mut();
        tree.focus_text_field(field);
        tree.begin_text_composition(field);
        tree.edit_text_field(field, "bに", 4, Some(1));
    }
    let moved = ["b", "new", "a"];
    screen.apply(keyed(&screen, build(&moved), &moved)).unwrap();
    assert!(open_items(&screen)[0], "and still is, after its move");
    {
        let mut tree = screen.live.borrow_mut();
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
    let (action, value) = screen.live.borrow_mut().take_action_report().unwrap();
    screen.live.borrow_mut().fire_action_with(action, value);
    assert_eq!(*log.borrow(), ["bに"]);
}
