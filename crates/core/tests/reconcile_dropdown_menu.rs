//! Trial of the comparison: DropdownMenu.

mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use common::*;
use mikui_core::components::overlay::{self, Bounds, Input as Event};
use mikui_core::components::trial::Trial;
use mikui_core::components::{Button, DropdownMenu, MenuEntry, View};
use mikui_runtime::view_geometry::ElementAttributes;
use mikui_runtime::{AppTree, NodeId};

const VIEWPORT: Bounds = Bounds {
    x: 0.,
    y: 0.,
    width: 800.,
    height: 600.,
};

#[derive(Clone, Debug)]
enum Entry {
    Action(&'static str),
    Check(&'static str, bool),
    /// A checkbox that shares its value with others of the same check key.
    Shared(&'static str, bool),
    Radio(&'static str, bool),
    Sub(&'static str, Vec<Entry>),
}

impl Entry {
    fn label(&self) -> &'static str {
        match self {
            Self::Action(label)
            | Self::Check(label, _)
            | Self::Shared(label, _)
            | Self::Radio(label, _)
            | Self::Sub(label, _) => label,
        }
    }
}

#[derive(Clone)]
struct Input {
    trigger: &'static str,
    entries: Vec<Entry>,
    handler: usize,
    decided: bool,
    /// Keys are the first letter of the label, so a label can change.
    keyed: bool,
}

type Log = Rc<RefCell<Vec<(usize, &'static str, Option<bool>)>>>;

fn entry(spec: &Entry, input: &Input, log: &Log) -> MenuEntry {
    let label = spec.label();
    let (select, change) = (log.clone(), log.clone());
    let version = input.handler;
    let mut entry = MenuEntry::new(label)
        .on_select(move || select.borrow_mut().push((version, label, None)))
        .on_checked_change(move |on| change.borrow_mut().push((version, label, Some(on))));
    entry = match spec {
        Entry::Action(_) => entry,
        Entry::Check(_, checked) => entry.checkbox(*checked),
        Entry::Shared(_, checked) => entry.checkbox(*checked).check_key("shared"),
        Entry::Radio(_, checked) => entry.radio("size", *checked),
        Entry::Sub(_, children) => {
            entry.submenu(children.iter().map(|child| self::entry(child, input, log)))
        }
    };
    if input.keyed {
        entry = entry.trial_key(&label[..1]);
    }
    if input.decided {
        entry = entry.trial_decided();
    }
    entry
}

fn view(input: &Input, log: &Log) -> DropdownMenu {
    DropdownMenu::new(Button::new(input.trigger))
        .entries(input.entries.iter().map(|spec| entry(spec, input, log)))
}

fn input(entries: &[Entry]) -> Input {
    Input {
        trigger: "Open",
        entries: entries.to_vec(),
        handler: 1,
        decided: false,
        keyed: true,
    }
}

fn mixed() -> Vec<Entry> {
    use Entry::*;
    vec![
        Action("Copy"),
        Check("Grid", false),
        Radio("Small", true),
        Radio("Large", false),
        Sub("More", vec![Action("Rename"), Check("Hidden", false)]),
    ]
}

fn attribute<'a>(tree: &'a AppTree, id: NodeId, name: &str) -> Option<&'a str> {
    let attributes = tree.presentation::<ElementAttributes>(id)?;
    let found = attributes.0.iter().find(|(key, _)| *key == name);
    found.map(|(_, value)| value.as_str())
}

/// Every row: its label, its checked value and whether it is the current one.
fn rows_of(tree: &AppTree) -> Vec<(String, Option<bool>, bool)> {
    below(tree, tree.root())
        .into_iter()
        .filter(|&id| attribute(tree, id, "role").is_some_and(|role| role.starts_with("menuitem")))
        .map(|id| {
            (
                attribute(tree, id, "aria-label").unwrap().to_owned(),
                attribute(tree, id, "aria-checked").map(|value| value == "true"),
                attribute(tree, id, "tabindex") == Some("0"),
            )
        })
        .collect()
}

fn rows(trial: &Trial) -> Vec<(String, Option<bool>, bool)> {
    rows_of(&trial.live.borrow())
}

fn checked(trial: &Trial) -> Vec<(String, bool)> {
    let rows = rows(trial).into_iter();
    rows.filter_map(|(label, checked, _)| Some((label, checked?)))
        .filter(|(_, checked)| *checked)
        .collect()
}

fn row(tree: &AppTree, label: &str) -> NodeId {
    below(tree, tree.root())
        .into_iter()
        .find(|&id| {
            attribute(tree, id, "aria-label") == Some(label)
                && attribute(tree, id, "role").is_some()
        })
        .unwrap_or_else(|| panic!("no row {label}"))
}

/// Route an event to a row, or to the trigger for `""`, as a host does.
fn route_in(tree: &mut AppTree, target: &str, event: Event<'_>) -> Option<NodeId> {
    let id = if target.is_empty() {
        buttons(tree)[0]
    } else {
        row(tree, target)
    };
    overlay::route(tree, id, event, VIEWPORT)
}

fn route(trial: &Trial, target: &str, event: Event<'_>) -> Option<NodeId> {
    route_in(&mut trial.live.borrow_mut(), target, event)
}

/// The label of the row that has the focus in the topmost open panel, and how
/// many panels are open.
fn focus(trial: &Trial) -> (usize, Option<String>) {
    let tree = trial.live.borrow();
    let layers = overlay::layers(&tree, VIEWPORT);
    let focus = layers.last().and_then(|layer| layer.focus);
    let label = focus.map(|id| attribute(&tree, id, "aria-label").unwrap().to_owned());
    (layers.len(), label)
}

/// Send a key where the keyboard is: to the focused row of the topmost panel.
fn key(trial: &Trial, key: &str) {
    let mut tree = trial.live.borrow_mut();
    let layers = overlay::layers(&tree, VIEWPORT);
    let focus = layers.last().and_then(|layer| layer.focus);
    let focus = focus.expect("a focused row");
    overlay::route(&mut tree, focus, Event::Key(key), VIEWPORT);
}

/// Open, check "Grid" and choose "Large". "Large" stays current.
const PRESSES: &[(&str, Event<'static>)] = &[
    ("", Event::Activate),
    ("Grid", Event::Activate),
    ("Large", Event::Activate),
];

fn pressed(input: &Input, log: &Log) -> Trial {
    let trial = Trial::new(view(input, log));
    for &(target, event) in PRESSES {
        route(&trial, target, event);
    }
    trial
}

#[test]
fn a_run_with_the_same_input_changes_nothing() {
    let log = Log::default();
    let base = input(&mixed());
    for decided in [false, true] {
        let input = Input {
            decided,
            ..base.clone()
        };
        let trial = Trial::new(view(&input, &log));
        let steps: &[(&str, Event)] = &[
            ("", Event::Activate),
            ("Grid", Event::Activate),
            ("Large", Event::Hover),
            ("More", Event::Activate),
            ("Hidden", Event::Activate),
            ("Hidden", Event::Key("Escape")),
            ("", Event::Activate),
        ];
        for &(target, event) in std::iter::once(&("Copy", Event::Key("x"))).chain(steps) {
            for _ in 0..2 {
                let before = marks(&trial);
                trial.run(view(&input, &log)).unwrap();
                assert_untouched(&trial, before);
            }
            route(&trial, target, event);
        }
    }
}

#[test]
fn way_a_cannot_keep_checked_values_and_the_current_row_with_the_model_compared() {
    let log = Log::default();
    let input = input(&mixed());
    let trial = pressed(&input, &log);
    assert_eq!(focus(&trial), (1, Some("Large".into())));
    run_undeclared(&trial, view(&input, &log));
    assert_eq!(
        checked(&trial),
        [("Small".into(), true)],
        "wrong: the presses are undone"
    );
    assert!(rows(&trial)[0].2, "wrong: the first row is current again");
}

#[test]
fn way_a_cannot_take_new_labels_with_the_model_as_own_state() {
    let log = Log::default();
    let trial = pressed(&input(&mixed()), &log);
    let mut next = input(&mixed());
    next.entries[0] = Entry::Action("Cut");
    let mut spare = trial.build(view(&next, &log));
    for id in below(&spare.0, spare.0.root()) {
        spare.0.clear_after_run(id);
    }
    trial.apply(spare).unwrap();
    assert_eq!(rows(&trial)[0].0, "Copy", "wrong: the label is Cut");
}

/// The live menu shows what a fresh one shows after the same presses.
fn assert_menu_like_fresh(trial: &Trial, input: &Input, presses: &[(&str, Event<'static>)]) {
    let mut fresh = trial.build(view(input, &Log::default())).0;
    for &(target, event) in presses {
        route_in(&mut fresh, target, event);
    }
    assert_eq!(rows(trial), rows_of(&fresh));
    assert_like_fresh(trial, &fresh, &[]);
}

#[test]
fn a_new_label_keeps_the_current_row_and_the_checked_entries() {
    let log = Log::default();
    let trial = pressed(&input(&mixed()), &log);
    let mut next = input(&mixed());
    next.entries[0] = Entry::Action("Cut");
    next.entries[1] = Entry::Check("Guides", false);
    next.entries[3] = Entry::Radio("Larger", false);
    trial.run(view(&next, &log)).unwrap();
    assert_eq!(
        checked(&trial),
        [("Guides".into(), true), ("Larger".into(), true)]
    );
    assert_eq!(focus(&trial), (1, Some("Larger".into())));
    assert_menu_like_fresh(
        &trial,
        &next,
        &[
            ("", Event::Activate),
            ("Guides", Event::Activate),
            ("Larger", Event::Activate),
        ],
    );
    // The model has the new labels, so typing finds them.
    route(&trial, "Larger", Event::Key("c"));
    assert_eq!(focus(&trial).1, Some("Cut".into()));
}

#[test]
fn entries_can_be_inserted_and_removed_while_the_menu_is_open() {
    let log = Log::default();
    let trial = pressed(&input(&mixed()), &log);
    let large = row(&trial.live.borrow(), "Large");

    let mut next = input(&mixed());
    next.entries.insert(0, Entry::Check("Axis", true));
    next.entries.insert(2, Entry::Radio("Huge", true));
    trial.run(view(&next, &log)).unwrap();
    assert_eq!(row(&trial.live.borrow(), "Large"), large);
    // "Large" is chosen already, so the new "Huge" is not.
    assert_eq!(
        checked(&trial),
        [
            ("Axis".into(), true),
            ("Grid".into(), true),
            ("Large".into(), true)
        ]
    );
    assert_eq!(focus(&trial), (1, Some("Large".into())));

    // The current row goes: the first one becomes current.
    let mut without = input(&mixed());
    without.entries.retain(|entry| entry.label() != "Large");
    trial.run(view(&without, &log)).unwrap();
    assert_eq!(focus(&trial), (1, Some("Copy".into())));
    assert_eq!(checked(&trial), [("Grid".into(), true)]);
    // The keyboard still works.
    key(&trial, "ArrowDown");
    assert_eq!(focus(&trial).1, Some("Grid".into()));
    key(&trial, "Escape");
    assert_eq!(focus(&trial).0, 0);
}

/// Without a key an entry is matched by position among the rows.
#[test]
fn way_a_cannot_follow_an_entry_that_moves_without_a_key() {
    let log = Log::default();
    let unkeyed = |entries: &[Entry]| Input {
        keyed: false,
        ..input(entries)
    };
    let first = [Entry::Check("Grid", false)];
    let trial = Trial::new(view(&unkeyed(&first), &log));
    route(&trial, "", Event::Activate);
    route(&trial, "Grid", Event::Activate);
    let next = [Entry::Check("Axis", false), Entry::Check("Grid", false)];
    trial.run(view(&unkeyed(&next), &log)).unwrap();
    assert_eq!(
        checked(&trial),
        [("Axis".into(), true)],
        "wrong: Grid was checked"
    );
}

#[test]
fn an_open_submenu_keeps_its_state_and_goes_with_its_entry() {
    let log = Log::default();
    let trial = pressed(&input(&mixed()), &log);
    route(&trial, "More", Event::Activate);
    route(&trial, "Hidden", Event::Activate);
    assert_eq!(focus(&trial), (2, Some("Hidden".into())));

    let mut next = input(&mixed());
    next.entries.insert(0, Entry::Action("Undo"));
    next.entries[5] = Entry::Sub(
        "Move",
        vec![
            Entry::Action("Archive"),
            Entry::Action("Rename"),
            Entry::Check("Hidden", false),
        ],
    );
    trial.run(view(&next, &log)).unwrap();
    assert_eq!(focus(&trial), (2, Some("Hidden".into())));
    assert!(checked(&trial).contains(&("Hidden".into(), true)));
    log.borrow_mut().clear();
    route(&trial, "Archive", Event::Activate);
    assert_eq!(*log.borrow(), [(1, "Archive", None)]);

    // Activating it closed the menu. Open it again and remove the branch.
    route(&trial, "", Event::Activate);
    route(&trial, "Move", Event::Activate);
    let size = trial.live.borrow().len();
    let mut without = input(&mixed());
    without.entries.pop();
    trial.run(view(&without, &log)).unwrap();
    assert!(trial.live.borrow().len() < size);
    assert_eq!(focus(&trial).0, 1, "only the top panel is open");
    key(&trial, "Escape");
    assert_eq!(focus(&trial).0, 0);
}

#[test]
fn a_shared_check_value_reaches_a_new_entry_of_another_level() {
    let log = Log::default();
    let first = input(&[Entry::Shared("Bold", false)]);
    let trial = Trial::new(view(&first, &log));
    route(&trial, "", Event::Activate);
    route(&trial, "Bold", Event::Activate);
    let next = input(&[
        Entry::Shared("Bold", false),
        Entry::Sub("More", vec![Entry::Shared("Also bold", false)]),
    ]);
    trial.run(view(&next, &log)).unwrap();
    assert_eq!(
        checked(&trial),
        [("Bold".into(), true), ("Also bold".into(), true)]
    );
}

#[test]
fn a_new_trigger_label_keeps_the_menu_open_and_focused() {
    let log = Log::default();
    let trial = pressed(&input(&mixed()), &log);
    let trigger = buttons(&trial.live.borrow())[0];
    let next = Input {
        trigger: "Options",
        ..input(&mixed())
    };
    trial.run(view(&next, &log)).unwrap();
    assert_eq!(buttons(&trial.live.borrow())[0], trigger);
    assert_eq!(focus(&trial), (1, Some("Large".into())));
    assert_menu_like_fresh(&trial, &next, PRESSES);
    route(&trial, "", Event::Activate);
    assert_eq!(focus(&trial).0, 0, "the trigger still closes it");
}

#[test]
fn the_handlers_of_the_last_applied_run_receive_the_new_values() {
    let log = Log::default();
    let trial = pressed(&input(&mixed()), &log);
    log.borrow_mut().clear();
    let next = Input {
        handler: 2,
        ..input(&mixed())
    };
    trial.run(view(&next, &log)).unwrap();
    route(&trial, "Grid", Event::Activate);
    route(&trial, "Small", Event::Activate);
    route(&trial, "More", Event::Activate);
    route(&trial, "Hidden", Event::Activate);
    assert_eq!(
        *log.borrow(),
        [
            (2, "Grid", Some(false)),
            (2, "Grid", None),
            (2, "Small", Some(true)),
            (2, "Small", None),
            (2, "Hidden", Some(true)),
            (2, "Hidden", None),
        ]
    );
}

#[test]
fn a_decided_entry_reports_the_wanted_value_and_shows_what_it_is_given() {
    let log = Log::default();
    let given = Input {
        decided: true,
        ..input(&mixed())
    };
    let trial = Trial::new(view(&given, &log));
    route(&trial, "", Event::Activate);
    for _ in 0..2 {
        route(&trial, "Grid", Event::Activate);
        route(&trial, "Large", Event::Activate);
    }
    assert_eq!(checked(&trial), [("Small".into(), true)]);
    let reports: Vec<_> = log
        .borrow()
        .iter()
        .filter(|report| report.2.is_some())
        .cloned()
        .collect();
    let wanted = [(1, "Grid", Some(true)), (1, "Large", Some(true))];
    assert_eq!(reports, [wanted, wanted].concat());
    let before = marks(&trial);
    trial.run(view(&given, &log)).unwrap();
    assert_untouched(&trial, before);

    let mut next = given.clone();
    next.entries[1] = Entry::Check("Grid", true);
    next.entries[2] = Entry::Radio("Small", false);
    next.entries[3] = Entry::Radio("Large", true);
    trial.run(view(&next, &log)).unwrap();
    assert_eq!(
        checked(&trial),
        [("Grid".into(), true), ("Large".into(), true)]
    );
    assert_eq!(focus(&trial), (1, Some("Large".into())));
}

fn counted(drops: &Rc<Cell<usize>>) -> DropdownMenu {
    let entry = || {
        let token = Token(drops.clone());
        MenuEntry::new("Copy").on_select(move || {
            let _keep = &token;
        })
    };
    DropdownMenu::new(Button::new("Open"))
        .entries([entry(), MenuEntry::new("More").submenu([entry()])])
}

/// Which action ids are in use.
fn actions(trial: &Trial) -> Vec<bool> {
    let tree = trial.live.borrow();
    (0..tree.actions().len() as u32)
        .map(|index| {
            (0..1_000).any(|generation| {
                let id = mikui_runtime::ActionId::from_raw(index, generation);
                tree.actions().get(id).is_some()
            })
        })
        .collect()
}

#[test]
fn ten_thousand_runs_keep_the_actions_and_drop_each_handler_once() {
    let drops = Rc::new(Cell::new(0));
    let trial = Trial::new(counted(&drops));
    let first = actions(&trial);
    // The trigger's press is owned by the menu's root and named by its button:
    // it must still be one action, as in a fresh build.
    let fresh = trial.build(counted(&drops)).0.actions().len();
    assert_eq!(first.len(), fresh);
    let dropped = drops.get();
    for run in 1..=10_000 {
        trial.run(counted(&drops)).unwrap();
        assert_eq!(drops.get(), dropped + 2 * run);
    }
    assert_eq!(actions(&trial), first);
    trial.run(View::new()).unwrap();
    assert_eq!(drops.get(), dropped + 20_002);
    assert!(actions(&trial).iter().all(|used| !used));
}

#[test]
fn a_run_that_is_thrown_away_keeps_the_live_handlers() {
    let log = Log::default();
    let input = input(&mixed());
    let trial = pressed(&input, &log);
    let size = (trial.live.borrow().len(), actions(&trial));
    let before = marks(&trial);
    let drops = Rc::new(Cell::new(0));
    drop(trial.build(counted(&drops)));
    assert_eq!(drops.get(), 2);
    assert_untouched(&trial, before);
    assert_eq!((trial.live.borrow().len(), actions(&trial)), size);
    log.borrow_mut().clear();
    route(&trial, "Grid", Event::Activate);
    assert_eq!(*log.borrow(), [(1, "Grid", Some(false)), (1, "Grid", None)]);
}

#[test]
fn a_replaced_handler_may_enter_the_tree_again() {
    let drops = Rc::new(Cell::new(0));
    let trial = Trial::default();
    let build = || {
        let guard = Reenter(Rc::downgrade(&trial.live), drops.clone());
        DropdownMenu::new(Button::new("Open")).entries([MenuEntry::new("Copy").on_select(
            move || {
                let _keep = &guard;
            },
        )])
    };
    trial.run(build()).unwrap();
    trial.run(build()).unwrap();
    trial.run(View::new()).unwrap();
    assert_eq!(drops.get(), 2);
}
