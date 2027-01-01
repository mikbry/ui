//! A chosen option or tab stays chosen when a view runs again with another
//! order.

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::*;
use mikui_core::components::{select, tabs, Select, SelectOption, Tabs, Text};
use mikui_runtime::{AppTree, NodeId, NodeKind};

type Log = Rc<RefCell<Vec<String>>>;

#[derive(Clone, Copy, Debug)]
enum Form {
    /// `Select::new().option(label)`.
    Custom,
    /// `Select::native(..).option(label)`, whose value is only the position.
    NativeLabels,
    /// `Select::native(..).item(SelectOption::new(value, label))`.
    NativeValues,
}

const FORMS: [Form; 3] = [Form::Custom, Form::NativeLabels, Form::NativeValues];

/// `options` are labels, or `value=label` for `NativeValues`.
fn fruit(form: Form, options: &[&str], log: &Log) -> Select {
    let (index, value) = (log.clone(), log.clone());
    let start = match form {
        Form::Custom => Select::new(),
        _ => Select::native("Fruit"),
    };
    options
        .iter()
        .fold(start, |select, option| match form {
            Form::NativeValues => {
                let (value, label) = option.split_once('=').unwrap_or((option, option));
                select.item(SelectOption::new(value, label))
            }
            _ => select.option(*option),
        })
        .on_change(move |at| index.borrow_mut().push(format!("index {at}")))
        .on_value_change(move |v| value.borrow_mut().push(format!("value {v}")))
}

fn props(screen: &Screen, kind: &str) -> (NodeId, serde_json::Value) {
    let tree = screen.live.borrow();
    let found =
        below(&tree, tree.root())
            .into_iter()
            .find_map(|id| match &tree.get(id).unwrap().kind {
                NodeKind::Custom { type_name, props } if type_name == kind => {
                    Some((id, props.clone()))
                }
                _ => None,
            });
    found.expect("the node")
}

fn chosen(screen: &Screen) -> String {
    select::trigger_label(&props(screen, "select").1).to_owned()
}

fn act(screen: &Screen, act: impl FnOnce(&mut AppTree, NodeId) -> Option<mikui_runtime::ActionId>) {
    let id = props(screen, "select").0;
    let action = act(&mut screen.live.borrow_mut(), id);
    if let Some(action) = action {
        screen.live.borrow_mut().fire_action(action);
    }
}

fn pick(screen: &Screen, index: usize) {
    act(screen, |tree, id| select::select(tree, id, index));
}

#[test]
fn a_chosen_option_stays_chosen_when_the_options_move() {
    for form in FORMS {
        let log = Log::default();
        let screen = Screen::new(fruit(form, &["Apple", "Pear", "Plum"], &log));
        pick(&screen, 1);
        log.borrow_mut().clear();
        for options in [
            &["Plum", "Apple", "Pear"][..],
            &["Fig", "Plum", "Apple", "Pear"],
            &["Pear", "Fig"],
        ] {
            screen.run(fruit(form, options, &log)).unwrap();
            assert_eq!(chosen(&screen), "Pear", "{form:?} {options:?}");
        }
        assert!(log.borrow().is_empty(), "{form:?}: {:?}", log.borrow());
        pick(&screen, 1);
        assert_eq!(log.borrow()[0], "index 1", "{form:?}");
    }
}

#[test]
fn an_option_with_a_value_is_followed_by_it() {
    let log = Log::default();
    let form = Form::NativeValues;
    // Values that read like positions are still values.
    let screen = Screen::new(fruit(form, &["1=Apple", "0=Pear"], &log));
    pick(&screen, 1);
    screen
        .run(fruit(form, &["0=Poire", "1=Pomme"], &log))
        .unwrap();
    assert_eq!(chosen(&screen), "Poire");
}

#[test]
fn an_open_list_keeps_its_highlight_and_choice() {
    for form in FORMS {
        let log = Log::default();
        let screen = Screen::new(fruit(form, &["Apple", "Pear", "Plum"], &log));
        pick(&screen, 1);
        log.borrow_mut().clear();
        act(&screen, select::open);
        act(&screen, select::highlight_next);
        screen
            .run(fruit(form, &["Fig", "Plum", "Apple", "Pear"], &log))
            .unwrap();
        let (_, after) = props(&screen, "select");
        assert_eq!(after["open"], true);
        assert_eq!(
            (&after["selected"], &after["highlighted"]),
            (&serde_json::json!(3), &serde_json::json!(1)),
            "{form:?}"
        );
        assert!(log.borrow().is_empty());
        act(&screen, select::confirm);
        assert_eq!(chosen(&screen), "Plum", "{form:?}");
    }
}

#[test]
fn equal_labels_are_told_apart_by_their_order() {
    for form in [Form::Custom, Form::NativeLabels] {
        let log = Log::default();
        let screen = Screen::new(fruit(form, &["Pear", "Apple", "Pear"], &log));
        pick(&screen, 2);
        log.borrow_mut().clear();
        screen
            .run(fruit(form, &["Fig", "Pear", "Apple", "Pear"], &log))
            .unwrap();
        assert_eq!(props(&screen, "select").1["selected"], 3, "{form:?}");
        // Fewer of them than before: the last one.
        screen.run(fruit(form, &["Pear", "Apple"], &log)).unwrap();
        assert_eq!(props(&screen, "select").1["selected"], 0, "{form:?}");
        // As many as before, so the same choices under other names: the
        // position stays.
        screen.run(fruit(form, &["Fig", "Plum"], &log)).unwrap();
        assert_eq!(chosen(&screen), "Fig", "{form:?}");
        pick(&screen, 1);
        log.borrow_mut().clear();
        screen.run(fruit(form, &["Kiwi"], &log)).unwrap();
        // Gone: a native menu takes the last one of a shorter list. A real
        // Select has no choice left, as in the reference.
        let after = match form {
            Form::Custom => "",
            _ => "Kiwi",
        };
        assert_eq!(chosen(&screen), after, "{form:?}");
        assert!(log.borrow().is_empty());
    }
}

fn pages(labels: &[&str]) -> Tabs {
    labels.iter().fold(Tabs::new(), |tabs, label| {
        tabs.tab(*label, Text::new(format!("{label} panel")))
    })
}

fn pages_root(screen: &Screen) -> NodeId {
    let tree = screen.live.borrow();
    let found = below(&tree, tree.root())
        .into_iter()
        .find(|&id| tabs::part(&tree, id) == Some(tabs::TabsPart::Root));
    found.expect("the node")
}

/// The label of the selected tab and the texts of the shown panels.
fn page(screen: &Screen) -> (String, Vec<String>) {
    let root = pages_root(screen);
    let tree = screen.live.borrow();
    let reading = tabs::read(&tree, root).unwrap();
    let label = reading.labels[reading.selected.unwrap()].clone();
    let shown = texts(&tree)
        .into_iter()
        .filter(|(id, _)| {
            let panel = tree.get(*id).unwrap().parent.unwrap();
            reading.panels.contains(&Some(panel)) && !tree.get(panel).unwrap().resolved.hidden
        })
        .map(|(_, text)| text);
    (label, shown.collect())
}

fn select_tab(screen: &Screen, index: usize) {
    let id = pages_root(screen);
    tabs::select(&mut screen.live.borrow_mut(), id, index);
}

#[test]
fn a_chosen_tab_stays_with_its_panel_when_the_tabs_move() {
    let screen = Screen::new(pages(&["a", "b", "c"]));
    select_tab(&screen, 1);
    for labels in [&["c", "a", "b"][..], &["new", "c", "a", "b"], &["b", "new"]] {
        screen.run(pages(labels)).unwrap();
        assert_eq!(
            page(&screen),
            ("b".into(), vec!["b panel".into()]),
            "{labels:?}"
        );
    }
}

#[test]
fn a_start_tab_stays_too_and_a_decided_one_stays_a_position() {
    let screen = Screen::new(pages(&["a", "b"]).default_selected(1));
    screen
        .run(pages(&["new", "a", "b"]).default_selected(1))
        .unwrap();
    assert_eq!(page(&screen).0, "b");

    let screen = Screen::new(pages(&["a", "b"]).selected(1));
    screen.run(pages(&["new", "a", "b"]).selected(1)).unwrap();
    assert_eq!(page(&screen), ("a".into(), vec!["a panel".into()]));
}
