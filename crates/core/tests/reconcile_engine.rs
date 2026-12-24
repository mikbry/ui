//! Trial of the comparison: what the engine owes every component.

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::*;
use mikui_core::components::element_command;
use mikui_core::components::overlay::{self, Bounds, Input as Event};
use mikui_core::components::trial::Trial;
use mikui_core::components::{
    Accordion, AccordionItem, Button, Checkbox, Collapsible, CollapsibleTrigger, Component,
    DropdownMenu, MenuEntry, Popover, Table, TableCell, TableRow, TextField, View,
};
use mikui_core::platform::WakeSource;
use mikui_core::state::{Engine, Scope};
use mikui_runtime::view_geometry::ElementAttributes;
use mikui_runtime::ActionId;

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
fn deferred_choice(trial: &Trial) -> Vec<ActionId> {
    let mut tree = trial.live.borrow_mut();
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
    let trial = Trial::new(menu(true, &log));
    let actions = deferred_choice(&trial);
    assert_eq!(actions.len(), 2, "the change and the selection");
    trial.run(menu(false, &log)).unwrap();
    for action in &actions {
        trial.live.borrow_mut().fire_action(*action);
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
    let ids = |trial: &Trial| -> Vec<ActionId> {
        let tree = trial.live.borrow();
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
    let trial = Trial::new(button(true));
    let run = |view: Button| trial.run(view).unwrap();
    check_shared(&trial, &ids, &|| run(button(false)), &|| run(button(true)));
    let trial = Trial::new(checkbox(true));
    let run = |view: Checkbox| trial.run(view).unwrap();
    check_shared(&trial, &ids, &|| run(checkbox(false)), &|| {
        run(checkbox(true))
    });
    let trial = Trial::new(accordion(true));
    let run = |view: Accordion| trial.run(view).unwrap();
    check_shared(&trial, &ids, &|| run(accordion(false)), &|| {
        run(accordion(true))
    });
}

fn check_shared(
    trial: &Trial,
    ids: &dyn Fn(&Trial) -> Vec<ActionId>,
    without: &dyn Fn(),
    with: &dyn Fn(),
) {
    let old = ids(trial);
    assert!(!old.is_empty());
    without();
    with();
    assert_eq!(ids(trial).len(), old.len());
    let tree = trial.live.borrow();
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
    let trial = Trial::new(rows(0));
    let size = || {
        let tree = trial.live.borrow();
        (tree.len(), tree.node_slots(), tree.actions().len())
    };
    let mounted = size();
    for run in 1..=10 {
        trial.run(rows(100 * (run % 2))).unwrap();
        assert_eq!(size(), mounted, "run {run}");
    }
}

/// A decided component that was asked to change says so, also when its handler
/// ignores the report, and the host's answer is a run of the view.
#[test]
fn an_ignored_report_of_a_decided_component_is_answered_without_a_run_by_hand() {
    let text = || TextField::new("Ada").trial_decided().on_change(|_| {});
    let trial = Trial::new(text());
    assert!(!trial.answer(text).unwrap(), "nobody asked");
    let field = below(&trial.live.borrow(), trial.root())[0];
    trial
        .live
        .borrow_mut()
        .edit_text_field(field, "Adal", 4, None);
    assert!(trial.answer(text).unwrap());
    assert_eq!(value(&trial), "Ada");
    // Without a handler the text still comes back.
    let silent = || TextField::new("Ada").trial_decided();
    let trial = Trial::new(silent());
    let field = below(&trial.live.borrow(), trial.root())[0];
    trial
        .live
        .borrow_mut()
        .edit_text_field(field, "Adal", 4, None);
    assert!(trial.answer(silent).unwrap());
    assert_eq!(value(&trial), "Ada");
    // And after a composition, not during it.
    trial.live.borrow_mut().begin_text_composition(field);
    trial
        .live
        .borrow_mut()
        .edit_text_field(field, "Adaに", 6, None);
    assert!(!trial.answer(silent).unwrap());
    trial.live.borrow_mut().end_text_composition(field);
    assert!(trial.answer(silent).unwrap());
    assert_eq!(value(&trial), "Ada");

    let checkbox = || Checkbox::new().trial_decided().on_change(|_| {});
    let trial = Trial::new(checkbox());
    let id = checkboxes(&trial.live.borrow())[0];
    press_checkbox(&trial, id);
    assert!(trial.answer(checkbox).unwrap());

    let collapsible = || Collapsible::new("More").trial_decided();
    let trial = Trial::new(collapsible());
    press_item(&trial, 0);
    assert!(trial.answer(collapsible).unwrap());

    let accordion = || {
        Accordion::new()
            .item(AccordionItem::new("a"))
            .trial_decided()
    };
    let trial = Trial::new(accordion());
    press_item(&trial, 0);
    assert!(trial.answer(accordion).unwrap());

    let toggle = || Button::new("Bold").toggle_pressed(false).trial_decided();
    let trial = Trial::new(toggle());
    let id = buttons(&trial.live.borrow())[0];
    element_command::dispatch(&mut trial.live.borrow_mut(), id);
    assert!(trial.answer(toggle).unwrap());

    let entry = || {
        DropdownMenu::new(Button::new("Open"))
            .entries([MenuEntry::new("Grid").checkbox(false).trial_decided()])
    };
    let trial = Trial::new(entry());
    deferred_choice(&trial);
    assert!(trial.answer(entry).unwrap());

    // A component that owns its value asks for nothing.
    let own = || Checkbox::new().on_change(|_| {});
    let trial = Trial::new(own());
    let id = checkboxes(&trial.live.borrow())[0];
    press_checkbox(&trial, id);
    assert!(!trial.answer(own).unwrap());
}

fn value(trial: &Trial) -> String {
    let tree = trial.live.borrow();
    match &tree.get(below(&tree, tree.root())[0]).unwrap().kind {
        mikui_runtime::NodeKind::TextField(field) => field.value.clone(),
        _ => panic!("not a field"),
    }
}

/// The wanted value of a press: two ignored presses ask for the same, and a
/// press after a run asks for the opposite of what that run gave.
fn assert_wanted<C: Component>(view: impl Fn(bool, Wanted) -> C, press: impl Fn(&Trial)) {
    let wanted = Wanted::default();
    let trial = Trial::new(view(false, wanted.clone()));
    press(&trial);
    press(&trial);
    assert_eq!(*wanted.borrow(), [true, true]);
    trial.run(view(false, wanted.clone())).unwrap();
    press(&trial);
    trial.run(view(true, wanted.clone())).unwrap();
    press(&trial);
    press(&trial);
    trial.run(view(false, wanted.clone())).unwrap();
    press(&trial);
    assert_eq!(*wanted.borrow(), [true, true, true, false, false, true]);
}

type Wanted = Rc<RefCell<Vec<bool>>>;

#[test]
fn a_decided_toggle_button_reports_the_wanted_value() {
    assert_wanted(
        |pressed, wanted| {
            Button::new("Bold")
                .toggle_pressed(pressed)
                .trial_on_pressed_change(move |on| wanted.borrow_mut().push(on))
        },
        |trial| {
            let id = buttons(&trial.live.borrow())[0];
            press_button(trial, id);
            element_command::dispatch(&mut trial.live.borrow_mut(), id);
        },
    );
}

#[test]
fn a_decided_collapsible_reports_the_wanted_value() {
    assert_wanted(
        |open, wanted| {
            Collapsible::new("More")
                .open(open)
                .trial_on_open_change(move |on| wanted.borrow_mut().push(on))
        },
        |trial| press_item(trial, 0),
    );
}

#[test]
fn a_decided_composed_collapsible_reports_the_wanted_value() {
    assert_wanted(
        |open, wanted| {
            Collapsible::composed(
                View::new()
                    .child(CollapsibleTrigger::new(Button::new("More")))
                    .child(View::new().class("collapsible-panel")),
            )
            .open(open)
            .trial_on_open_change(move |on| wanted.borrow_mut().push(on))
        },
        |trial| press_item(trial, 0),
    );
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
    trial: &Trial,
    work: &'static str,
    scope: Scope,
    tasks: &Rc<Tasks>,
    pressed: &Log,
) -> mikui_core::components::trial::Spare {
    let pressed = pressed.clone();
    let button = Button::new(work).on_press(move || pressed.borrow_mut().push(work.into()));
    let mut spare = trial.build(View::new().child(button));
    let view = below(&spare.0, spare.0.root())[0];
    let tasks = tasks.clone();
    spare.0.set_after_run(view, move |tree, view, _| {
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
    let trial = Trial::default();
    let build = |work| working(&trial, work, scope, &tasks, &pressed);
    let seen = || {
        engine.turn();
        (
            tasks.started.borrow().clone(),
            tasks.stopped.borrow().clone(),
        )
    };
    let press = || {
        let button = buttons(&trial.live.borrow())[0];
        press_button(&trial, button);
    };

    trial.apply(build("first")).unwrap();
    assert_eq!(seen(), (vec!["first"], vec![]));

    drop(build("second"));
    let (started, stopped) = seen();
    assert_eq!(started, ["first"], "nothing started");
    assert_eq!(stopped, [] as [&str; 0], "nothing cancelled");
    press();

    trial.apply(build("second")).unwrap();
    assert_eq!(seen(), (vec!["first", "second"], vec!["first"]));
    trial.apply(build("second")).unwrap();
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
    let trial = Trial::new(popover(1));
    let before = marks(&trial);
    trial.run(popover(2)).unwrap();
    assert_untouched(&trial, before);
    let handlers: Vec<_> = {
        let tree = trial.live.borrow();
        let found = buttons(&tree).into_iter();
        found.filter_map(|id| on_press(&tree, id)).collect()
    };
    for action in handlers {
        trial.live.borrow_mut().fire_action(action);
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
    let trial = Trial::new(popover());
    let before = marks(&trial);
    trial.run(popover()).unwrap();
    assert_untouched(&trial, before);
}
