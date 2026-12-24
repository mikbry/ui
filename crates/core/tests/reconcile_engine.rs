//! What a comparison owes every component.

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::*;
use mikui_core::components::overlay::{self, Bounds, Input as Event};
use mikui_core::components::{
    Accordion, AccordionItem, Button, Checkbox, Collapsible, Component, DropdownMenu, MenuEntry,
    Popover, Table, TableCell, TableRow, TextField, View,
};
use mikui_core::platform::WakeSource;
use mikui_core::state::{Engine, Scope};
use mikui_runtime::reconcile::reconcile_node;
use mikui_runtime::tree::Retired;
use mikui_runtime::view_geometry::ElementAttributes;
use mikui_runtime::{ActionId, AppTree, NodeId, NodeKind};

const VIEWPORT: Bounds = Bounds {
    x: 0.,
    y: 0.,
    width: 800.,
    height: 600.,
};

type Log = Rc<RefCell<Vec<String>>>;

/// A checkbox entry that can lose its select handler.
fn menu(select: bool, log: &Log) -> DropdownMenu {
    let change = log.clone();
    let mut entry = MenuEntry::new("Grid")
        .checkbox(false)
        .on_checked_change(move |on| change.borrow_mut().push(format!("change {on}")));
    if select {
        let log = log.clone();
        entry = entry.on_select(move || log.borrow_mut().push("select".into()));
    }
    DropdownMenu::new(Button::new("Open")).entries([entry])
}

/// The actions a host fires after routing the choice of the entry.
fn deferred_choice(screen: &Screen) -> Vec<ActionId> {
    let mut tree = screen.live.borrow_mut();
    let trigger = buttons(&tree)[0];
    overlay::route(&mut tree, trigger, Event::Activate, VIEWPORT);
    let row = below(&tree, tree.root())
        .into_iter()
        .find(|&id| {
            tree.presentation::<ElementAttributes>(id)
                .is_some_and(|found| found.0.contains(&("aria-label", "Grid".into())))
        })
        .expect("the entry");
    let mut actions = Vec::new();
    overlay::route_deferred(&mut tree, row, Event::Activate, VIEWPORT, &mut actions);
    actions
}

/// A deferred press must never fire a handler of another purpose.
#[test]
fn a_dropped_handler_leaves_its_id_dead_and_the_others_keep_theirs() {
    let log = Log::default();
    let screen = Screen::new(menu(true, &log));
    let actions = deferred_choice(&screen);
    assert_eq!(actions.len(), 2, "the change and the selection");
    screen.run(menu(false, &log)).unwrap();
    for action in &actions {
        screen.live.borrow_mut().fire_action(*action);
    }
    assert_eq!(*log.borrow(), ["change true"]);
}

#[test]
fn a_handler_that_returns_gets_a_new_id_on_a_button_a_checkbox_and_an_item() {
    let button = |on: bool| {
        let button = Button::new("Go");
        if on {
            button.on_press(|| {})
        } else {
            button
        }
    };
    let checkbox = |on: bool| {
        let checkbox = Checkbox::new();
        if on {
            checkbox.on_change(|_| {})
        } else {
            checkbox
        }
    };
    let accordion = |on: bool| {
        let accordion = Accordion::new().item(AccordionItem::new("a"));
        if on {
            accordion.on_toggle(|_| {})
        } else {
            accordion
        }
    };
    let ids = |screen: &Screen| -> Vec<ActionId> {
        let tree = screen.live.borrow();
        let mut found = Vec::new();
        for id in below(&tree, tree.root()) {
            match &tree.get(id).unwrap().kind {
                mikui_runtime::NodeKind::Button(button) => found.extend(button.on_press),
                mikui_runtime::NodeKind::Custom { props, .. } => {
                    for name in ["on_check_action", "on_uncheck_action", "on_toggle_action"] {
                        let value = props.get(name).cloned().unwrap_or_default();
                        found.extend(serde_json::from_value::<ActionId>(value).ok());
                    }
                }
                _ => {}
            }
        }
        found
    };
    let screen = Screen::new(button(true));
    let run = |view: Button| drop(screen.run(view).unwrap());
    check_shared(&screen, &ids, &|| run(button(false)), &|| run(button(true)));
    let screen = Screen::new(checkbox(true));
    let run = |view: Checkbox| drop(screen.run(view).unwrap());
    check_shared(&screen, &ids, &|| run(checkbox(false)), &|| {
        run(checkbox(true))
    });
    let screen = Screen::new(accordion(true));
    let run = |view: Accordion| drop(screen.run(view).unwrap());
    check_shared(&screen, &ids, &|| run(accordion(false)), &|| {
        run(accordion(true))
    });
}

fn check_shared(
    screen: &Screen,
    ids: &dyn Fn(&Screen) -> Vec<ActionId>,
    without: &dyn Fn(),
    with: &dyn Fn(),
) {
    let old = ids(screen);
    assert!(!old.is_empty());
    without();
    with();
    assert_eq!(ids(screen).len(), old.len());
    let tree = screen.live.borrow();
    assert!(old.iter().all(|&id| !tree.actions().contains(id)));
}

/// Rows of a checkbox and a button, keyed from `first`.
fn rows(first: u64) -> Table {
    (first..first + 20).fold(Table::new(), |table, key| {
        let row = TableRow::new()
            .key(key)
            .cell(TableCell::new().child(Checkbox::new().on_change(|_| {})))
            .cell(TableCell::text(format!("row {key}")))
            .cell(TableCell::new().child(Button::new("Edit").on_press(|| {})));
        table.row(row)
    })
}

#[test]
fn replacing_every_row_takes_no_more_slots_than_the_mount() {
    let screen = Screen::new(rows(0));
    let size = || {
        let tree = screen.live.borrow();
        let slots = tree.nodes().map(|node| node.id.index()).max();
        (tree.len(), slots, tree.actions().len())
    };
    let mounted = size();
    for run in 1..=10 {
        screen.run(rows(100 * (run % 2))).unwrap();
        assert_eq!(size(), mounted, "run {run}");
    }
}

/// What the run that was applied last declared to work on.
#[derive(PartialEq)]
struct Work(&'static str);

/// The names of the tasks that started and of those that were stopped.
#[derive(Default)]
struct Tasks {
    started: RefCell<Vec<&'static str>>,
    stopped: RefCell<Vec<&'static str>>,
}

struct Stopped(Rc<Tasks>, &'static str);

impl Drop for Stopped {
    fn drop(&mut self) {
        self.0.stopped.borrow_mut().push(self.1);
    }
}

/// A view that declares one task by name, which starts after the run is
/// applied and replaces the task of another name.
fn working(
    screen: &Screen,
    work: &'static str,
    scope: Scope,
    tasks: &Rc<Tasks>,
    pressed: &Log,
) -> AppTree {
    let pressed = pressed.clone();
    let button = Button::new(work).on_press(move || pressed.borrow_mut().push(work.into()));
    let mut spare = screen.build(View::new().child(button));
    let view = below(&spare, spare.root())[0];
    let tasks = tasks.clone();
    spare.set_after_run(view, move |tree, view, _| {
        if tree.binding::<Work>(view) == Some(&Work(work)) {
            return;
        }
        let (tasks, started) = (tasks.clone(), tasks.clone());
        let guard = Stopped(tasks, work);
        scope.spawn_named("work", async move {
            let _guard = guard;
            started.started.borrow_mut().push(work);
            std::future::pending::<()>().await;
        });
        tree.set_binding(view, Work(work));
    });
    spare
}

#[test]
fn a_thrown_away_run_starts_no_work_and_cancels_none() {
    let engine = Engine::new();
    engine.attach(WakeSource::new(|| {}).handle());
    let scope = engine.scope();
    let tasks = Rc::new(Tasks::default());
    let pressed = Log::default();
    let screen = Screen::default();
    let build = |work| working(&screen, work, scope, &tasks, &pressed);
    let seen = || {
        engine.turn();
        (
            tasks.started.borrow().clone(),
            tasks.stopped.borrow().clone(),
        )
    };
    let press = || {
        let button = buttons(&screen.live.borrow())[0];
        press_button(&screen, button);
    };

    screen.apply(build("first")).unwrap();
    assert_eq!(seen(), (vec!["first"], vec![]));

    drop(build("second"));
    let (started, stopped) = seen();
    assert_eq!(started, ["first"], "nothing started");
    assert_eq!(stopped, [] as [&str; 0], "nothing cancelled");
    press();

    screen.apply(build("second")).unwrap();
    assert_eq!(seen(), (vec!["first", "second"], vec!["first"]));
    screen.apply(build("second")).unwrap();
    assert_eq!(seen(), (vec!["first", "second"], vec!["first"]));
    press();
    assert_eq!(*pressed.borrow(), ["first", "second"]);
}

/// A popover owns every action registered while it is lowered, so the presses
/// of the buttons in its content have one owner. Each belongs to its button.
#[test]
fn buttons_inside_a_popover_keep_their_own_handlers() {
    let log = Log::default();
    let popover = |version: usize| {
        let button = |name: &'static str| {
            let log = log.clone();
            Button::new(name).on_press(move || log.borrow_mut().push(format!("{name} {version}")))
        };
        Popover::new("Open", "Title")
            .child(button("First"))
            .child(button("Second"))
    };
    let screen = Screen::new(popover(1));
    let before = marks(&screen);
    screen.run(popover(2)).unwrap();
    assert_untouched(&screen, before);
    let handlers: Vec<_> = {
        let tree = screen.live.borrow();
        let found = buttons(&tree).into_iter();
        found.filter_map(|id| on_press(&tree, id)).collect()
    };
    for action in handlers {
        screen.live.borrow_mut().fire_action(action);
    }
    assert_eq!(*log.borrow(), ["First 2", "Second 2"]);
}

/// Controls in a popover each own their actions, so several of them are not
/// mistaken for one node with several.
#[test]
fn a_popover_with_several_reporting_controls_is_applied() {
    let popover = || {
        Popover::new("Open", "Title")
            .child(Checkbox::new().on_change(|_| {}))
            .child(Checkbox::new().on_change(|_| {}))
            .child(TextField::new("").on_change(|_| {}))
            .child(TextField::new("").on_change(|_| {}))
    };
    let screen = Screen::new(popover());
    let before = marks(&screen);
    screen.run(popover()).unwrap();
    assert_untouched(&screen, before);
}

/// Apply to `live` the node that `find` picks in a fresh build of `view`.
fn apply_node(
    screen: &Screen,
    live: NodeId,
    view: impl Component + 'static,
    find: impl Fn(&AppTree) -> NodeId,
) -> bool {
    let spare = screen.build(view);
    let node = find(&spare);
    Retired::with_borrow(&screen.live, |tree, retired| {
        reconcile_node(tree, live, spare, node, retired)
    })
    .unwrap()
    .changed
}

#[test]
fn one_component_keeps_its_own_state_and_its_sibling() {
    let view = |label| {
        View::new()
            .child(Checkbox::new())
            .child(Collapsible::new(label))
    };
    let screen = Screen::new(view("More"));
    press_item(&screen, 0);
    let collapsible = |tree: &AppTree| {
        let outer = tree.get(tree.root()).unwrap().children[0];
        tree.get(outer).unwrap().children[1]
    };
    let live = collapsible(&screen.live.borrow());
    let before = marks(&screen);
    assert!(!apply_node(&screen, live, view("More"), collapsible));
    assert_untouched(&screen, before);
    assert!(apply_node(&screen, live, view("Details"), collapsible));
    assert_eq!(open_items(&screen), [true]);
    assert_eq!(collapsible(&screen.live.borrow()), live);
}

/// The popover's root owns the presses of the buttons in its content.
#[test]
fn a_button_whose_handler_its_wrapper_owns_is_applied_alone() {
    let log = Log::default();
    let popover = |version: usize| {
        let button = |name: &'static str| {
            let log = log.clone();
            Button::new(name).on_press(move || log.borrow_mut().push(format!("{name} {version}")))
        };
        Popover::new("Open", "Title")
            .child(button("First"))
            .child(button("Second"))
    };
    let screen = Screen::new(popover(1));
    let named = |tree: &AppTree, name: &str| {
        find(
            tree,
            |kind| matches!(kind, NodeKind::Button(button) if button.label == name),
        )[0]
    };
    let first = named(&screen.live.borrow(), "First");
    apply_node(&screen, first, popover(2), |tree| named(tree, "First"));
    let ids: Vec<_> = {
        let tree = screen.live.borrow();
        ["First", "Second"]
            .map(|name| on_press(&tree, named(&tree, name)).unwrap())
            .to_vec()
    };
    for action in ids {
        screen.live.borrow_mut().fire_action(action);
    }
    assert_eq!(*log.borrow(), ["First 2", "Second 1"]);
}
