//! A DropdownMenu whose view runs again.

mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use common::*;
use mikui_core::components::overlay::{self, Bounds, Input as Event};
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

fn rows(screen: &Screen) -> Vec<(String, Option<bool>, bool)> {
    rows_of(&screen.live.borrow())
}

fn checked(screen: &Screen) -> Vec<(String, bool)> {
    let rows = rows(screen).into_iter();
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

fn route(screen: &Screen, target: &str, event: Event<'_>) -> Option<NodeId> {
    route_in(&mut screen.live.borrow_mut(), target, event)
}

/// The label of the row that has the focus in the topmost open panel, and how
/// many panels are open.
fn focus(screen: &Screen) -> (usize, Option<String>) {
    let tree = screen.live.borrow();
    let layers = overlay::layers(&tree, VIEWPORT);
    let focus = layers.last().and_then(|layer| layer.focus);
    let label = focus.map(|id| attribute(&tree, id, "aria-label").unwrap().to_owned());
    (layers.len(), label)
}

/// Send a key where the keyboard is: to the focused row of the topmost panel.
fn key(screen: &Screen, key: &str) {
    let mut tree = screen.live.borrow_mut();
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

/// Key each entry's outer node, which the builder has no call for. The key is
/// the first letter of the label, so a label can change.
fn key_rows(tree: &mut AppTree, entries: &[Entry]) {
    for spec in entries {
        let control = row(tree, spec.label());
        let outer = match spec {
            Entry::Sub(_, children) => {
                key_rows(tree, children);
                tree.get(control).unwrap().parent.unwrap()
            }
            _ => control,
        };
        tree.set_key(outer, spec.label()[..1].into());
    }
}

fn run(screen: &Screen, input: &Input, log: &Log) {
    let mut spare = screen.build(view(input, log));
    key_rows(&mut spare, &input.entries);
    screen.apply(spare).unwrap();
}

fn start(input: &Input, log: &Log) -> Screen {
    let screen = Screen::default();
    run(&screen, input, log);
    screen
}

fn pressed(input: &Input, log: &Log) -> Screen {
    let screen = start(input, log);
    for &(target, event) in PRESSES {
        route(&screen, target, event);
    }
    screen
}

#[test]
fn a_run_with_the_same_input_changes_nothing() {
    let log = Log::default();
    let base = input(&mixed());
    let screen = start(&base, &log);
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
            let before = marks(&screen);
            run(&screen, &base, &log);
            assert_untouched(&screen, before);
        }
        route(&screen, target, event);
    }
}

/// The live menu shows what a fresh one shows after the same presses.
fn assert_menu_like_fresh(screen: &Screen, input: &Input, presses: &[(&str, Event<'static>)]) {
    let mut fresh = screen.build(view(input, &Log::default()));
    for &(target, event) in presses {
        route_in(&mut fresh, target, event);
    }
    assert_eq!(rows(screen), rows_of(&fresh));
    assert_like_fresh(screen, &fresh, &[]);
}

#[test]
fn a_new_label_keeps_the_current_row_and_the_checked_entries() {
    let log = Log::default();
    let screen = pressed(&input(&mixed()), &log);
    let mut next = input(&mixed());
    next.entries[0] = Entry::Action("Cut");
    next.entries[1] = Entry::Check("Guides", false);
    next.entries[3] = Entry::Radio("Larger", false);
    run(&screen, &next, &log);
    assert_eq!(
        checked(&screen),
        [("Guides".into(), true), ("Larger".into(), true)]
    );
    assert_eq!(focus(&screen), (1, Some("Larger".into())));
    assert_menu_like_fresh(
        &screen,
        &next,
        &[
            ("", Event::Activate),
            ("Guides", Event::Activate),
            ("Larger", Event::Activate),
        ],
    );
    // The model has the new labels, so typing finds them.
    route(&screen, "Larger", Event::Key("c"));
    assert_eq!(focus(&screen).1, Some("Cut".into()));
}

#[test]
fn entries_can_be_inserted_and_removed_while_the_menu_is_open() {
    let log = Log::default();
    let screen = pressed(&input(&mixed()), &log);
    let large = row(&screen.live.borrow(), "Large");

    let mut next = input(&mixed());
    next.entries.insert(0, Entry::Check("Axis", true));
    next.entries.insert(2, Entry::Radio("Huge", true));
    run(&screen, &next, &log);
    assert_eq!(row(&screen.live.borrow(), "Large"), large);
    // "Large" is chosen already, so the new "Huge" is not.
    assert_eq!(
        checked(&screen),
        [
            ("Axis".into(), true),
            ("Grid".into(), true),
            ("Large".into(), true)
        ]
    );
    assert_eq!(focus(&screen), (1, Some("Large".into())));

    // The current row goes: the first one becomes current.
    let mut without = input(&mixed());
    without.entries.retain(|entry| entry.label() != "Large");
    run(&screen, &without, &log);
    assert_eq!(focus(&screen), (1, Some("Copy".into())));
    assert_eq!(checked(&screen), [("Grid".into(), true)]);
    // The keyboard still works.
    key(&screen, "ArrowDown");
    assert_eq!(focus(&screen).1, Some("Grid".into()));
    key(&screen, "Escape");
    assert_eq!(focus(&screen).0, 0);
}

#[test]
fn an_open_submenu_keeps_its_state_and_goes_with_its_entry() {
    let log = Log::default();
    let screen = pressed(&input(&mixed()), &log);
    route(&screen, "More", Event::Activate);
    route(&screen, "Hidden", Event::Activate);
    assert_eq!(focus(&screen), (2, Some("Hidden".into())));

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
    run(&screen, &next, &log);
    assert_eq!(focus(&screen), (2, Some("Hidden".into())));
    assert!(checked(&screen).contains(&("Hidden".into(), true)));
    log.borrow_mut().clear();
    route(&screen, "Archive", Event::Activate);
    assert_eq!(*log.borrow(), [(1, "Archive", None)]);

    // Activating it closed the menu. Open it again and remove the branch.
    route(&screen, "", Event::Activate);
    route(&screen, "Move", Event::Activate);
    let size = screen.live.borrow().len();
    let mut without = input(&mixed());
    without.entries.pop();
    run(&screen, &without, &log);
    assert!(screen.live.borrow().len() < size);
    assert_eq!(focus(&screen).0, 1, "only the top panel is open");
    key(&screen, "Escape");
    assert_eq!(focus(&screen).0, 0);
}

#[test]
fn a_shared_check_value_reaches_a_new_entry_of_another_level() {
    let log = Log::default();
    let first = input(&[Entry::Shared("Bold", false)]);
    let screen = start(&first, &log);
    route(&screen, "", Event::Activate);
    route(&screen, "Bold", Event::Activate);
    let next = input(&[
        Entry::Shared("Bold", false),
        Entry::Sub("More", vec![Entry::Shared("Also bold", false)]),
    ]);
    run(&screen, &next, &log);
    assert_eq!(
        checked(&screen),
        [("Bold".into(), true), ("Also bold".into(), true)]
    );
}

#[test]
fn a_new_trigger_label_keeps_the_menu_open_and_focused() {
    let log = Log::default();
    let screen = pressed(&input(&mixed()), &log);
    let trigger = buttons(&screen.live.borrow())[0];
    let next = Input {
        trigger: "Options",
        ..input(&mixed())
    };
    run(&screen, &next, &log);
    assert_eq!(buttons(&screen.live.borrow())[0], trigger);
    assert_eq!(focus(&screen), (1, Some("Large".into())));
    assert_menu_like_fresh(&screen, &next, PRESSES);
    route(&screen, "", Event::Activate);
    assert_eq!(focus(&screen).0, 0, "the trigger still closes it");
}

#[test]
fn the_handlers_of_the_last_applied_run_receive_the_new_values() {
    let log = Log::default();
    let screen = pressed(&input(&mixed()), &log);
    log.borrow_mut().clear();
    let next = Input {
        handler: 2,
        ..input(&mixed())
    };
    run(&screen, &next, &log);
    route(&screen, "Grid", Event::Activate);
    route(&screen, "Small", Event::Activate);
    route(&screen, "More", Event::Activate);
    route(&screen, "Hidden", Event::Activate);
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
fn actions(screen: &Screen) -> Vec<bool> {
    let tree = screen.live.borrow();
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
    let screen = Screen::new(counted(&drops));
    let first = actions(&screen);
    // The trigger's press is owned by the menu's root and named by its button:
    // it must still be one action, as in a fresh build.
    let fresh = screen.build(counted(&drops)).actions().len();
    assert_eq!(first.len(), fresh);
    let dropped = drops.get();
    for run in 1..=10_000 {
        screen.run(counted(&drops)).unwrap();
        assert_eq!(drops.get(), dropped + 2 * run);
    }
    assert_eq!(actions(&screen), first);
    screen.run(View::new()).unwrap();
    assert_eq!(drops.get(), dropped + 20_002);
    assert!(actions(&screen).iter().all(|used| !used));
}

#[test]
fn a_run_that_is_thrown_away_keeps_the_live_handlers() {
    let log = Log::default();
    let input = input(&mixed());
    let screen = pressed(&input, &log);
    let size = (screen.live.borrow().len(), actions(&screen));
    let before = marks(&screen);
    let drops = Rc::new(Cell::new(0));
    drop(screen.build(counted(&drops)));
    assert_eq!(drops.get(), 2);
    assert_untouched(&screen, before);
    assert_eq!((screen.live.borrow().len(), actions(&screen)), size);
    log.borrow_mut().clear();
    route(&screen, "Grid", Event::Activate);
    assert_eq!(*log.borrow(), [(1, "Grid", Some(false)), (1, "Grid", None)]);
}

#[test]
fn a_replaced_handler_may_enter_the_tree_again() {
    let drops = Rc::new(Cell::new(0));
    let screen = Screen::default();
    let build = || {
        let guard = Reenter(Rc::downgrade(&screen.live), drops.clone());
        DropdownMenu::new(Button::new("Open")).entries([MenuEntry::new("Copy").on_select(
            move || {
                let _keep = &guard;
            },
        )])
    };
    screen.run(build()).unwrap();
    screen.run(build()).unwrap();
    screen.run(View::new()).unwrap();
    assert_eq!(drops.get(), 2);
}
