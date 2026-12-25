//! Components whose value the application decides. They report what the user
//! asked for and show what the view gives, also when the report is ignored.

mod common;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use common::*;
use mikui_core::application::{Application, Window};
use mikui_core::components::{
    checkbox, tabs, Accordion, AccordionItem, Button, Checkbox, Collapsible, CollapsibleContent,
    CollapsibleTrigger, Table, TableCell, TableRow, Tabs, Text, View,
};
use mikui_core::platform::{PlatformEvent, TestPlatform, TimerToken};
use mikui_runtime::{AppTree, NodeId, NodeKind};

type Log<T> = Rc<RefCell<Vec<T>>>;

fn prop(tree: &AppTree, id: NodeId, name: &str) -> serde_json::Value {
    match &tree.get(id).unwrap().kind {
        NodeKind::Custom { props, .. } => props[name].clone(),
        _ => panic!("not a custom node"),
    }
}

/// Which of `nodes` are shown.
fn shown(screen: &Screen, nodes: &[NodeId]) -> Vec<bool> {
    let tree = screen.live.borrow();
    let shown = nodes
        .iter()
        .map(|&id| !tree.get(id).unwrap().resolved.hidden);
    shown.collect()
}

fn decided_checkbox(on: bool, mixed: bool, log: &Log<bool>) -> Checkbox {
    let log = Rc::clone(log);
    Checkbox::new()
        .checked(on)
        .indeterminate(mixed)
        .on_change(move |on| log.borrow_mut().push(on))
}

#[test]
fn a_decided_checkbox_reports_and_waits_for_the_view() {
    for (on, mixed) in [(false, false), (true, false), (false, true)] {
        let log = Log::default();
        let screen = Screen::new(decided_checkbox(on, mixed, &log));
        let id = checkboxes(&screen.live.borrow())[0];
        let before = marks(&screen);
        press_checkbox(&screen, id);
        press_checkbox(&screen, id);
        assert_eq!(*log.borrow(), [!on, !on], "each press asks for the same");
        assert_untouched(&screen, before);

        // A run beside it changes nothing either, and the next value shows.
        screen.run(decided_checkbox(on, mixed, &log)).unwrap();
        assert_untouched(&screen, before);
        screen.run(decided_checkbox(!on, false, &log)).unwrap();
        assert_eq!(checkboxes(&screen.live.borrow()), [id]);
        let fresh = screen.build(decided_checkbox(!on, false, &log));
        assert_like_fresh(&screen, &fresh, &[]);
    }
}

fn row(checkbox: Checkbox) -> TableRow {
    TableRow::new().cell(TableCell::new().child(checkbox))
}

#[test]
fn an_ignored_report_leaves_the_other_checkboxes_of_a_table_alone() {
    let header_log = Log::default();
    let table = |decided_header: bool, decided_rows: bool| {
        let log = Rc::clone(&header_log);
        let header = Checkbox::new()
            .select_all_rows()
            .on_change(move |on: bool| log.borrow_mut().push(on));
        let header = if decided_header {
            header.checked(false)
        } else {
            header
        };
        let member = || {
            let member = Checkbox::new().select_table_row();
            if decided_rows {
                member.checked(false)
            } else {
                member
            }
        };
        Table::new()
            .header(TableRow::new().cell(TableCell::header().child(header)))
            .row(row(member()))
            .row(row(member()))
    };
    for (decided_header, decided_rows) in [(true, false), (false, true), (true, true)] {
        header_log.borrow_mut().clear();
        let screen = Screen::new(table(decided_header, decided_rows));
        let ids = checkboxes(&screen.live.borrow());
        let before = marks(&screen);
        press_checkbox(&screen, ids[0]);
        press_checkbox(&screen, ids[0]);
        assert_eq!(*header_log.borrow(), [true, true]);
        let tree = screen.live.borrow();
        assert!(ids.iter().all(|&id| !checked(&tree, id)));
        drop(tree);
        if decided_header {
            assert_untouched(&screen, before);
        }
        // A row does not change a decided header.
        if decided_header && !decided_rows {
            for &row in &ids[1..] {
                press_checkbox(&screen, row);
            }
            let tree = screen.live.borrow();
            assert!(checked(&tree, ids[1]) && checked(&tree, ids[2]));
            assert!(!checked(&tree, ids[0]));
        }
    }
}

fn decided_accordion(multiple: bool, open: [bool; 3], log: &Log<Vec<bool>>) -> Accordion {
    let log = Rc::clone(log);
    let items = open.iter().enumerate();
    items
        .fold(Accordion::new(), |accordion, (index, &open)| {
            accordion.item(
                AccordionItem::new(format!("item {index}"))
                    .open(open)
                    .child(Text::new("in")),
            )
        })
        .multiple(multiple)
        .on_toggle(move |open| log.borrow_mut().push(open))
}

#[test]
fn an_ignored_press_leaves_every_item_of_a_decided_accordion_alone() {
    for multiple in [false, true] {
        let log = Log::default();
        let screen = Screen::new(decided_accordion(multiple, [true, false, false], &log));
        let before = marks(&screen);
        press_item(&screen, 1);
        press_item(&screen, 1);
        let wanted = [multiple, true, false];
        assert_eq!(*log.borrow(), [wanted, wanted]);
        assert_untouched(&screen, before);

        screen
            .run(decided_accordion(multiple, wanted, &log))
            .unwrap();
        assert_eq!(open_items(&screen), wanted);
        let fresh = screen.build(decided_accordion(multiple, wanted, &log));
        assert_like_fresh(&screen, &fresh, &[]);
        log.borrow_mut().clear();
        press_item(&screen, 1);
        assert_eq!(*log.borrow(), [[multiple, false, false]]);
    }
}

#[test]
fn one_decided_item_decides_its_group() {
    let screen = Screen::new(
        Accordion::new()
            .item(AccordionItem::new("a").open(true))
            .item(AccordionItem::new("b")),
    );
    let before = marks(&screen);
    press_item(&screen, 1);
    assert_eq!(open_items(&screen), [true, false]);
    assert_untouched(&screen, before);
}

fn decided_tabs(selected: usize, count: usize, log: &Log<usize>) -> Tabs {
    let log = Rc::clone(log);
    (0..count)
        .fold(Tabs::new(), |tabs, index| {
            tabs.tab(format!("tab {index}"), View::new())
        })
        .selected(selected)
        .on_change(move |index| log.borrow_mut().push(index))
}

#[test]
fn an_ignored_choice_leaves_decided_tabs_and_their_panels_alone() {
    let log = Log::default();
    let screen = Screen::new(decided_tabs(0, 3, &log));
    let (bar, panels) = {
        let tree = screen.live.borrow();
        let wrapper = tree.get(tree.root()).unwrap().children[0];
        let children = &tree.get(wrapper).unwrap().children;
        (children[0], children[1..].to_vec())
    };
    let before = marks(&screen);
    let press = |choose: fn(&mut AppTree, NodeId) -> Option<mikui_runtime::ActionId>| {
        let action = choose(&mut screen.live.borrow_mut(), bar);
        if let Some(action) = action {
            screen.live.borrow_mut().fire_action(action);
        }
    };
    press(|tree, bar| tabs::select(tree, bar, 2));
    press(tabs::select_next);
    press(tabs::select_previous);
    press(tabs::select_first);
    assert_eq!(*log.borrow(), [2, 1, 2], "the shown tab is no change");
    assert_untouched(&screen, before);

    screen.run(decided_tabs(2, 3, &log)).unwrap();
    assert_eq!(prop(&screen.live.borrow(), bar, "selected"), 2);
    assert_eq!(shown(&screen, &panels), [false, false, true]);
    assert_like_fresh(&screen, &screen.build(decided_tabs(2, 3, &log)), &[]);

    screen.run(decided_tabs(2, 2, &log)).unwrap();
    assert_eq!(prop(&screen.live.borrow(), bar, "selected"), 1);
    assert_eq!(shown(&screen, &panels[..2]), [false, true]);
}

#[derive(Clone, Copy, Debug)]
enum Form {
    Plain,
    Preview,
    Composed,
    Highlight,
}

fn collapsible(form: Form) -> Collapsible {
    match form {
        Form::Plain => Collapsible::new("More").child(Text::new("in")),
        Form::Preview => Collapsible::new("More").text_preview("a long preview", 6, "Less"),
        Form::Composed | Form::Highlight => Collapsible::composed(
            View::new()
                .child(CollapsibleTrigger::new(Button::new("More")))
                .child(CollapsibleContent::new().child(Text::new("in"))),
        )
        .highlight_open(matches!(form, Form::Highlight)),
    }
}

#[test]
fn a_decided_collapsible_reports_and_waits_for_the_view() {
    for form in [Form::Plain, Form::Preview, Form::Composed, Form::Highlight] {
        for open in [false, true] {
            let log = Log::default();
            let view = |open: bool| {
                let log = Rc::clone(&log);
                let report = move |open| log.borrow_mut().push(open);
                collapsible(form).open(open).on_toggle(report)
            };
            let screen = Screen::new(view(open));
            let before = marks(&screen);
            press_item(&screen, 0);
            press_item(&screen, 0);
            assert_eq!(*log.borrow(), [!open, !open], "{form:?}");
            assert_untouched(&screen, before);
            screen.run(view(open)).unwrap();
            assert_untouched(&screen, before);

            // The panel, the highlight and the preview follow the view.
            screen.run(view(!open)).unwrap();
            assert_eq!(open_items(&screen), [!open], "{form:?}");
            assert_like_fresh(&screen, &screen.build(view(!open)), &[]);
        }
    }
}

#[test]
fn a_started_collapsible_reports_its_new_state() {
    for form in [Form::Plain, Form::Preview, Form::Composed, Form::Highlight] {
        let log = Log::default();
        let reports = Rc::clone(&log);
        let report = move |open| reports.borrow_mut().push(open);
        let screen = Screen::new(collapsible(form).default_open(true).on_toggle(report));
        press_item(&screen, 0);
        press_item(&screen, 0);
        assert_eq!(*log.borrow(), [false, true], "{form:?}");
        assert_eq!(open_items(&screen), [true]);
    }
}

/// A start value does not reset what is shown, also when the application
/// decided it before. A decided one is shown at once.
#[test]
fn a_value_can_pass_from_the_component_to_the_application_and_back() {
    fn all(decided: Option<bool>) -> View {
        let index = usize::from(decided == Some(true));
        let (check, fold, item, tabs) = (
            Checkbox::new(),
            Collapsible::new("fold").child(Text::new("in")),
            AccordionItem::new("item").child(Text::new("in")),
            Tabs::new().tab("a", View::new()).tab("b", View::new()),
        );
        match decided {
            Some(on) => View::new()
                .child(check.checked(on))
                .child(fold.open(on))
                .child(Accordion::new().item(item.open(on)))
                .child(tabs.selected(index)),
            None => View::new()
                .child(check.default_checked(false))
                .child(fold.default_open(false))
                .child(Accordion::new().item(item.default_open(false)))
                .child(tabs.default_selected(0)),
        }
    }
    let screen = Screen::new(all(None));
    let states = |screen: &Screen| {
        let tree = screen.live.borrow();
        let bar = find(
            &tree,
            |kind| matches!(kind, NodeKind::Custom { type_name, .. } if type_name == "tabs"),
        );
        let mut states = vec![checked(&tree, checkboxes(&tree)[0])];
        states.push(prop(&tree, bar[0], "selected") == 1);
        drop(tree);
        states.extend(open_items(screen));
        states
    };
    for on in [true, false, true] {
        screen.run(all(Some(on))).unwrap();
        assert_eq!(states(&screen), [on; 4]);
        assert_like_fresh(&screen, &screen.build(all(Some(on))), &[]);
        screen.run(all(None)).unwrap();
        assert_eq!(states(&screen), [on; 4], "a start value counts once");
    }
}

/// Through a view on the test platform: the first press is ignored by the
/// application, the second one is taken over into its state.
#[test]
fn a_view_drives_a_decided_checkbox_from_its_state() {
    let app = Application::new();
    let on = app.state(false);
    let listens = app.state(false);
    let app = app.window(Window::new().view(move |_| {
        let status = if on.get() { "on" } else { "off" };
        let report = move |wanted| {
            if listens.get() {
                on.set(wanted);
            }
        };
        View::new()
            .child(Checkbox::new().checked(on.get()).on_change(report))
            .child(Text::new(status))
    }));
    let seen = Log::default();
    let shown = Rc::clone(&seen);
    let mut turn = 0;
    app.run_on(&mut TestPlatform::new(), move |mut cx| {
        if !matches!(cx.event, PlatformEvent::Started | PlatformEvent::Timer(_)) {
            return;
        }
        let id = cx.shared.window_ids()[0];
        let window = cx.windows.get_mut(id).expect("open");
        let node = checkboxes(&window.tree)[0];
        let status = texts(&window.tree)[0].1.clone();
        shown
            .borrow_mut()
            .push((checked(&window.tree, node), status));
        if turn < 3 {
            // Presses at turns 0 and 1; only the second one is listened to.
            listens.set(turn == 1);
            if turn < 2 {
                let action = checkbox::activate(&mut window.tree, node).expect("a handler");
                window.fire_action(node, action);
            }
            cx.platform.set_timer(Duration::ZERO, TimerToken::new(1));
        }
        turn += 1;
    })
    .expect("run");
    let expected = [(false, "off"), (false, "off"), (true, "on"), (true, "on")];
    assert_eq!(*seen.borrow(), expected.map(|(on, text)| (on, text.into())));
}
