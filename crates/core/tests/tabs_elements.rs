//! `Tabs` when its view runs again, and where its elements lie.

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::{assert_untouched, below, marks, Screen};
use mikui_core::components::view_input::{ViewEvent, ViewInput, ViewResponse};
use mikui_core::components::{
    tabs, ButtonIconPosition, TabItem, Tabs, TabsOrientation, TabsReading, Text,
};
use mikui_layout::{LeafMeasure, Measured, Point, Size};
use mikui_runtime::view_geometry::ElementAttributes;
use mikui_runtime::{AppTree, ButtonVariant, NodeId, ResolvedStyle, TextVariant};

type Log = Rc<RefCell<Vec<usize>>>;

fn named(labels: &[&str], log: &Log) -> Tabs {
    let log = Rc::clone(log);
    labels
        .iter()
        .fold(Tabs::new(), |tabs, label| {
            tabs.tab(*label, Text::new(format!("{label} panel")))
        })
        .on_change(move |index| log.borrow_mut().push(index))
}

fn wrapper(screen: &Screen) -> NodeId {
    let tree = screen.live.borrow();
    tree.get(tree.root()).unwrap().children[0]
}

fn reading(screen: &Screen) -> TabsReading {
    tabs::read(&screen.live.borrow(), wrapper(screen)).unwrap()
}

/// The labels of the selected tab and of the tab stop.
fn chosen(screen: &Screen) -> [Option<String>; 2] {
    let reading = reading(screen);
    [reading.selected, reading.tab_stop].map(|at| at.map(|at| reading.labels[at].clone()))
}

fn labels(selected: &str, stop: &str) -> [Option<String>; 2] {
    [Some(selected.into()), Some(stop.into())]
}

fn send(screen: &Screen, at: usize, key: Option<&str>) {
    let (root, trigger) = (wrapper(screen), reading(screen).triggers[at]);
    let event = match key {
        Some(key) => ViewEvent::Key(trigger, key),
        None => ViewEvent::Activate(trigger),
    };
    ViewInput::dispatch(&mut screen.live.borrow_mut(), root, event, 840.);
    let response = screen.live.borrow().binding::<ViewResponse>(root).cloned();
    if let Some(notify) = response.and_then(|response| response.take_notification()) {
        notify();
    }
}

/// Every `aria-controls` and `aria-labelledby` names the element that it means,
/// by the ids of the live nodes.
fn assert_ids(screen: &Screen) {
    let reading = reading(screen);
    let tree = screen.live.borrow();
    let at = |id, name: &str| {
        let attributes = &tree.presentation::<ElementAttributes>(id).unwrap().0;
        let found = attributes.iter().find(|(key, _)| *key == name);
        found.map(|(_, value)| value.clone())
    };
    for (index, (&trigger, &panel)) in reading.triggers.iter().zip(&reading.panels).enumerate() {
        let id = at(trigger, "id").unwrap();
        assert!(id.ends_with(&format!("-{}-{}", trigger.index(), trigger.generation())));
        let Some(panel) = panel else { continue };
        assert_eq!(at(panel, "aria-labelledby"), Some(id));
        let controls = at(panel, "id").filter(|_| reading.selected == Some(index));
        assert_eq!(at(trigger, "aria-controls"), controls);
        assert_eq!(
            tree.get(panel).unwrap().resolved.hidden,
            reading.selected != Some(index)
        );
    }
}

#[test]
fn the_selection_and_the_tab_stop_follow_their_tabs() {
    let log = Log::default();
    let screen = Screen::new(named(&["a", "b", "c"], &log));
    send(&screen, 1, None);
    send(&screen, 1, Some("ArrowRight"));
    assert_eq!(chosen(&screen), labels("b", "c"));
    for names in [
        &["c", "a", "b"][..],
        &["new", "c", "a", "b"],
        &["b", "new", "c"],
    ] {
        screen.run(named(names, &log)).unwrap();
        assert_eq!(chosen(&screen), labels("b", "c"), "{names:?}");
        assert_ids(&screen);
    }
    // The input of the new run works, and reports to its handler.
    log.borrow_mut().clear();
    send(&screen, 2, Some("Enter"));
    assert_eq!(*log.borrow(), [2]);
    assert_eq!(chosen(&screen), labels("c", "c"));
    assert_ids(&screen);
}

#[test]
fn a_tab_that_is_gone_leaves_its_place() {
    let log = Log::default();
    let screen = Screen::new(named(&["a", "b", "c"], &log));
    send(&screen, 2, None);
    screen.run(named(&["a", "b"], &log)).unwrap();
    assert_eq!(chosen(&screen), labels("b", "b"));
    // The place is at the end, on a disabled tab: the start rule.
    let screen = Screen::new(named(&["a", "b", "c"], &log));
    send(&screen, 2, None);
    let shorter = Tabs::new()
        .item(TabItem::new("x"))
        .item(TabItem::new("y").disabled(true));
    screen.run(shorter).unwrap();
    assert_eq!(chosen(&screen), labels("x", "x"));
}

#[test]
fn equal_labels_are_told_apart_by_their_order() {
    let log = Log::default();
    let screen = Screen::new(named(&["a", "b", "a"], &log));
    send(&screen, 2, None);
    screen.run(named(&["x", "a", "a", "b"], &log)).unwrap();
    assert_eq!(reading(&screen).selected, Some(2));
    assert_eq!(reading(&screen).tab_stop, Some(2));
}

fn decided(names: &[&str], selected: usize, log: &Log) -> Tabs {
    named(names, log).selected(selected)
}

#[test]
fn a_decided_selection_takes_the_tab_stop_only_when_it_changes() {
    let log = Log::default();
    let names = ["a", "b", "c"];
    let screen = Screen::new(decided(&names, 0, &log));
    send(&screen, 1, Some("ArrowRight"));
    assert_eq!(chosen(&screen), labels("a", "c"));
    screen.run(decided(&names, 0, &log)).unwrap();
    assert_eq!(chosen(&screen), labels("a", "c"), "unchanged");
    // The same tab at another place is no change either.
    screen.run(decided(&["c", "a", "b"], 1, &log)).unwrap();
    assert_eq!(chosen(&screen), labels("a", "c"), "moved");
    screen.run(decided(&names, 1, &log)).unwrap();
    assert_eq!(chosen(&screen), labels("b", "b"), "changed");
    assert_ids(&screen);
    // A disabled tab does not take the stop.
    let with_disabled = Tabs::new()
        .item(TabItem::new("a"))
        .item(TabItem::new("b"))
        .item(TabItem::new("c").disabled(true))
        .selected(2);
    screen.run(with_disabled).unwrap();
    assert_eq!(chosen(&screen), labels("c", "b"));
    // And the component goes on from the decided value.
    screen.run(named(&names, &log)).unwrap();
    assert_eq!(chosen(&screen), labels("c", "b"));
}

#[test]
fn a_disabled_group_keeps_the_stop_for_later() {
    let log = Log::default();
    let screen = Screen::new(named(&["a", "b"], &log));
    send(&screen, 0, Some("ArrowRight"));
    screen.run(named(&["a", "b"], &log).disabled(true)).unwrap();
    assert_eq!(reading(&screen).tab_stop, None);
    screen.run(named(&["a", "b"], &log)).unwrap();
    assert_eq!(chosen(&screen), labels("a", "b"));
}

#[test]
fn a_run_that_changes_nothing_leaves_the_tree_alone() {
    let log = Log::default();
    let screen = Screen::new(named(&["a", "b"], &log));
    send(&screen, 1, None);
    let before = marks(&screen);
    screen.run(named(&["a", "b"], &log)).unwrap();
    assert_untouched(&screen, before);
}

/// Words are 8 wide a character on lines of 20.
struct Fixed;

impl LeafMeasure for Fixed {
    fn measure_text(
        &self,
        content: &str,
        _: TextVariant,
        _: &ResolvedStyle,
        _: Option<f32>,
    ) -> Measured {
        Measured::new(content.chars().count() as f32 * 8.0, 20.0)
    }
    fn measure_button(
        &self,
        _: &str,
        _: ButtonVariant,
        _: &ResolvedStyle,
        _: Option<f32>,
    ) -> Measured {
        Measured::new(0.0, 0.0)
    }
    fn measure_text_field(&self, _: &str, _: &str, _: &ResolvedStyle, _: Option<f32>) -> Measured {
        Measured::new(0.0, 0.0)
    }
}

/// `[x, y, width, height]` of every node, in the window.
fn boxes(tree: &AppTree) -> impl Fn(NodeId) -> [f32; 4] {
    let layout = mikui_layout::compute_layout(tree, Size::new(800., 600.), &Fixed);
    let found: std::collections::HashMap<_, _> = below(tree, tree.root())
        .into_iter()
        .filter_map(|id| {
            let rect = layout.get(id)?;
            let Point { x, y, .. } = rect.origin;
            Some((id, [x, y, rect.size.width, rect.size.height]))
        })
        .collect();
    move |id| found[&id]
}

fn three_looks(orientation: TabsOrientation) -> Tabs {
    // Only the box of an icon matters here.
    let icon = || mikui_vector::Document {
        width: None,
        height: None,
        view_box: None,
        shapes: Vec::new(),
    };
    // Taller than the list, when the orientation is vertical.
    let tall = mikui_core::components::View::new().class("h-40");
    Tabs::new()
        .orientation(orientation)
        .item(TabItem::new("ab").content(tall))
        .item(TabItem::new("cd").icon(icon()))
        .item(TabItem::new("ef").icon_at(ButtonIconPosition::Start, icon()))
}

#[test]
fn a_horizontal_tabs_is_a_row_of_triggers_above_the_panel() {
    let screen = Screen::new(three_looks(TabsOrientation::Horizontal));
    let reading = reading(&screen);
    let tree = screen.live.borrow();
    let at = boxes(&tree);
    // Padding 3; triggers 25 high, centred in the 26 between.
    let [first, plain, start] = [0, 1, 2].map(|index| at(reading.triggers[index]));
    assert_eq!(first, [3., 3.5, 30., 25.]);
    assert_eq!(plain, [33., 3.5, 52., 25.]);
    assert_eq!(start, [85., 3.5, 50., 25.]);
    assert_eq!(at(reading.list), [0., 0., 138., 32.]);
    let label = tree.get(reading.triggers[0]).unwrap().children[0];
    assert_eq!(at(label), [10., 6., 16., 20.]);
    assert_eq!(at(reading.panels[0].unwrap()), [0., 40., 800., 160.]);
}

#[test]
fn a_vertical_tabs_is_a_column_of_triggers_beside_the_panel() {
    let screen = Screen::new(three_looks(TabsOrientation::Vertical));
    let reading = reading(&screen);
    let tree = screen.live.borrow();
    let at = boxes(&tree);
    // As wide as the widest, which has the plain icon.
    assert_eq!(at(reading.triggers[0]), [3., 3., 52., 26.]);
    assert_eq!(at(reading.triggers[1]), [3., 29., 52., 26.]);
    assert_eq!(at(reading.triggers[2]), [3., 55., 52., 26.]);
    let [x, y, width, _] = at(reading.list);
    assert_eq!([x, y, width], [0., 0., 58.]);
    assert_eq!(at(reading.panels[0].unwrap()), [66., 0., 734., 160.]);
    // Start justified.
    let label = tree.get(reading.triggers[0]).unwrap().children[0];
    assert_eq!(at(label)[0], 10.);
}

#[test]
fn the_list_of_a_vertical_tabs_is_as_high_as_its_triggers() {
    let screen = Screen::new(three_looks(TabsOrientation::Vertical));
    let reading = reading(&screen);
    let tree = screen.live.borrow();
    assert_eq!(boxes(&tree)(reading.list)[3], 84.);
}

#[test]
fn a_click_on_decided_tabs_reports_once_and_moves_only_the_stop() {
    let log = Log::default();
    let screen = Screen::new(decided(&["a", "b"], 0, &log));
    send(&screen, 1, None);
    assert_eq!(*log.borrow(), [1]);
    assert_eq!(chosen(&screen), labels("a", "b"));
    assert_ids(&screen);
}

#[test]
fn triggers_do_not_shrink_in_a_window_narrower_than_the_list() {
    let screen = Screen::new(three_looks(TabsOrientation::Horizontal));
    let reading = reading(&screen);
    let tree = screen.live.borrow();
    let layout = mikui_layout::compute_layout(&tree, Size::new(100., 600.), &Fixed);
    let width = |id| layout.get(id).unwrap().size.width;
    let widths = [0, 1, 2].map(|index| width(reading.triggers[index]));
    assert_eq!(widths, [30., 52., 50.]);
    // The list's own box is held to the window: the layout cannot say
    // `width: fit-content` without that limit.
    assert_eq!(width(reading.list), 100.);
}
