//! Clicks, keys and layout of `Tabs` in a native window.

use std::cell::RefCell;
use std::rc::Rc;

use super::tabs_panel_focus_tests::{key, open};
use super::WgpuApp;
use crate::platform::KeyCode;
use crate::scene::Primitive;
use crate::types::{Rect, Size};
use mikui_core::components::tabs::{self, TabsReading};
use mikui_core::components::{Mikui, TabItem, Tabs, TabsOrientation, Text, View};
use mikui_runtime::NodeId;

type Log = Rc<RefCell<Vec<usize>>>;

fn three(log: &Log) -> Tabs {
    let log = Rc::clone(log);
    Tabs::new()
        .tab("A", Text::new("first panel"))
        .tab("B", Text::new("second panel"))
        .tab("C", Text::new("third panel"))
        .on_change(move |index| log.borrow_mut().push(index))
}

fn wrapper(app: &WgpuApp) -> NodeId {
    let core = app.core().unwrap().borrow();
    let tree = core.tree();
    tree.get(tree.root()).unwrap().children[0]
}

fn read(app: &WgpuApp) -> TabsReading {
    let wrapper = wrapper(app);
    tabs::read(app.core().unwrap().borrow().tree(), wrapper).unwrap()
}

fn rect(app: &WgpuApp, node: NodeId) -> Rect {
    let layout = app.layouts.iter().find(|layout| layout.node == node);
    layout.expect("a layout").rect
}

fn click(app: &mut WgpuApp, at: usize) {
    let point = rect(app, read(app).triggers[at]).center();
    app.handle_mouse_press(point, std::time::Instant::now());
    app.handle_mouse_release(point);
    app.rebuild_scene_from_tree();
}

fn painted(app: &WgpuApp) -> Vec<&str> {
    app.scene
        .primitives
        .iter()
        .filter_map(|primitive| match primitive {
            Primitive::Text(text) if text.content.ends_with("panel") => Some(&*text.content),
            _ => None,
        })
        .collect()
}

#[test]
fn a_click_on_a_tab_selects_it_and_swaps_the_painted_panel() {
    let log = Log::default();
    let mut app = open(Mikui::new().child(three(&log)));
    assert_eq!(painted(&app), ["first panel"]);
    click(&mut app, 2);
    assert_eq!(read(&app).selected, Some(2));
    assert_eq!(painted(&app), ["third panel"]);
    assert_eq!(*log.borrow(), [2]);
}

#[test]
fn a_disabled_tab_or_group_takes_no_click() {
    let log = Log::default();
    for view in [
        three(&log).disabled(true),
        Tabs::new()
            .tab("A", View::new())
            .item(TabItem::new("B").disabled(true)),
    ] {
        let mut app = open(Mikui::new().child(view));
        click(&mut app, 1);
        assert_eq!(read(&app).selected, Some(0));
    }
    assert!(log.borrow().is_empty());
}

/// The list takes the press itself: what it lies over does not get it.
#[test]
fn a_disabled_list_stops_a_press() {
    for disabled in [true, false] {
        let app = open(Mikui::new().child(three(&Log::default()).disabled(disabled)));
        let read = read(&app);
        let at = rect(&app, read.triggers[1]).center();
        let hit = crate::pointer::hit_entry(&app.hit_tests, at).expect("a hit");
        let node = if disabled {
            read.list
        } else {
            read.triggers[1]
        };
        assert_eq!((hit.node, hit.disabled), (node, disabled));
    }
}

#[test]
fn a_new_tree_does_not_go_on_from_a_press_on_the_last_one() {
    let mut app = open(Mikui::new().child(three(&Log::default())));
    let list = rect(&app, read(&app).list);
    let blank = crate::types::Point::new(list.origin.x + 1.0, list.center().y);
    app.handle_mouse_press(blank, std::time::Instant::now());
    app.handle_mouse_release(blank);
    assert!(app.tab_place.is_some());
    app.tree_replaced();
    assert_eq!(app.tab_place, None);
}

#[test]
fn keys_reach_the_tabs_of_an_open_dialog() {
    use mikui_core::components::{alert_dialog, dialog, Dialog};
    let mut core = Mikui::new().child(Dialog::new("Open", "Title").child(three(&Log::default())));
    let tree = core.tree_mut();
    let ids: Vec<_> = tree.nodes().map(|node| node.id).collect();
    let trigger = ids.iter().copied().find(|&id| dialog::is_dialog(tree, id));
    let root = ids
        .iter()
        .copied()
        .find(|&id| tabs::part(tree, id) == Some(tabs::TabsPart::Root))
        .unwrap();
    assert!(alert_dialog::open_alert_dialog(tree, trigger.unwrap()));
    let mut app = open(core);
    let read = |app: &WgpuApp| tabs::read(app.core().unwrap().borrow().tree(), root).unwrap();
    let triggers = read(&app).triggers;
    for _ in 0..4 {
        if app.focused_node() == Some(triggers[0]) {
            break;
        }
        key(&mut app, KeyCode::Tab, false);
    }
    for (code, at, selected) in [
        (KeyCode::ArrowRight, 1, 0),
        (KeyCode::Enter, 1, 1),
        (KeyCode::End, 2, 1),
        (KeyCode::Space, 2, 2),
        (KeyCode::Home, 0, 2),
    ] {
        key(&mut app, code, false);
        assert_eq!(app.focused_node(), Some(triggers[at]), "{code:?}");
        assert_eq!(read(&app).selected, Some(selected), "{code:?}");
    }
}

#[test]
fn home_and_end_move_the_focus_and_enter_or_space_selects() {
    let log = Log::default();
    let mut app = open(Mikui::new().child(three(&log)));
    let triggers = read(&app).triggers;
    key(&mut app, KeyCode::Tab, false);
    assert_eq!(app.focused_node(), Some(triggers[0]));
    for (code, at, selected) in [
        (KeyCode::End, 2, 0),
        (KeyCode::Enter, 2, 2),
        (KeyCode::Home, 0, 2),
        (KeyCode::Space, 0, 0),
    ] {
        key(&mut app, code, false);
        assert_eq!(app.focused_node(), Some(triggers[at]), "{code:?}");
        assert_eq!(read(&app).selected, Some(selected), "{code:?}");
    }
    assert_eq!(*log.borrow(), [2, 0]);
}

#[test]
fn left_and_right_move_the_focus_in_a_vertical_list_too() {
    let view = three(&Log::default()).orientation(TabsOrientation::Vertical);
    let mut app = open(Mikui::new().child(view));
    let triggers = read(&app).triggers;
    key(&mut app, KeyCode::Tab, false);
    for (code, at) in [(KeyCode::ArrowRight, 1), (KeyCode::ArrowLeft, 0)] {
        key(&mut app, code, false);
        assert_eq!(app.focused_node(), Some(triggers[at]), "{code:?}");
        assert_eq!(read(&app).selected, Some(0), "{code:?}");
    }
}

#[test]
fn a_size_class_on_tabs_sizes_the_wrapper_without_stretching_the_list() {
    let sizes = |class: &str| {
        let view = Tabs::new()
            .tab("A", View::new())
            .tab("B", View::new())
            .class(class);
        let app = open(Mikui::new().child(view));
        let list = rect(&app, read(&app).list).size;
        (rect(&app, wrapper(&app)).size, list)
    };
    let (_, natural) = sizes("");
    let (wrapper, list) = sizes("w-96 h-16");
    assert_eq!(wrapper, Size::new(384.0, 64.0));
    assert_eq!(list, natural);
    assert!(list.width < wrapper.width);
}
