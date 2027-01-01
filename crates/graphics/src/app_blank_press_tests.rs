//! A press on a blank place in a native window, and a right press on a tab.

use super::{pointer, Mouse};
use crate::app::tabs_panel_focus_tests::{key, open};
use crate::app::WgpuApp;
use crate::platform::{ElementState, KeyCode};
use crate::Point;
use mikui_core::components::slider;
use mikui_core::components::tabs::{self, TabsReading};
use mikui_core::components::{Button, Mikui, Slider, TabItem, Tabs, Text, TextField};
use mikui_runtime::NodeId;
use std::cell::Cell;
use std::rc::Rc;

/// No part of the page is here.
const OUTSIDE: Point = Point::new(590., 590.);

struct Window {
    app: WgpuApp,
    /// Before, the Slider, the text field, the Tabs and After.
    top: Vec<NodeId>,
    changes: Rc<Cell<u32>>,
}

fn window(activate: bool) -> Window {
    let changes = Rc::new(Cell::new(0));
    let count = Rc::clone(&changes);
    let core = Mikui::new()
        .child(Button::new("Before").on_press(|| {}))
        .child(Slider::new())
        .child(TextField::new(""))
        .child(
            Tabs::new()
                .tab("Alpha", Text::new("first"))
                .tab("Beta", Text::new("second"))
                .item(TabItem::new("Gamma").disabled(true))
                .activate_on_focus(activate)
                .on_change(move |_| count.set(count.get() + 1)),
        )
        .child(Button::new("After").on_press(|| {}));
    let tree = core.tree();
    let top = tree.get(tree.root()).unwrap().children.clone();
    Window {
        app: open(core),
        top,
        changes,
    }
}

impl Window {
    fn read(&self) -> TabsReading {
        tabs::read(self.app.core().unwrap().borrow().tree(), self.top[3]).unwrap()
    }

    fn center(&self, id: NodeId) -> Point {
        let found = self.app.layouts.iter().find(|l| l.node == id).unwrap();
        found.rect.center()
    }

    /// The padding of the list, above the first tab.
    fn padding(&self) -> Point {
        let trigger = self.read().triggers[0];
        let core = self.app.core().unwrap().borrow();
        let list = core.tree().get(trigger).unwrap().parent.unwrap();
        let found = self.app.layouts.iter().find(|l| l.node == list).unwrap();
        Point::new(found.rect.center().x, found.rect.origin.y + 1.)
    }

    fn send(&mut self, at: Point, button: Mouse, state: ElementState) {
        pointer(&mut self.app, at, button, state);
        self.app.rebuild_scene_from_tree();
    }

    fn down(&mut self, at: Point) {
        self.send(at, Mouse::Left, ElementState::Pressed);
    }

    fn up(&mut self, at: Point) {
        self.send(at, Mouse::Left, ElementState::Released);
    }

    fn click(&mut self, at: Point) {
        self.down(at);
        self.up(at);
    }

    fn focused(&self) -> Option<NodeId> {
        self.app.focused_node()
    }

    fn tab(&mut self, shift: bool) -> Option<NodeId> {
        key(&mut self.app, KeyCode::Tab, shift);
        self.focused()
    }
}

#[test]
fn other_controls_keep_the_focus_until_the_release() {
    for padding in [false, true] {
        for stops in 1..=3 {
            let mut w = window(false);
            for _ in 0..stops {
                w.tab(false);
            }
            let held = w.focused().unwrap();
            match stops {
                1 => assert_eq!(held, w.top[0]),
                2 => {
                    let core = w.app.core().unwrap().borrow();
                    assert!(slider::thumb(core.tree(), held).is_some());
                }
                _ => assert_eq!(held, w.top[2]),
            }
            let at = if padding { w.padding() } else { OUTSIDE };
            w.down(at);
            assert_eq!(w.focused(), Some(held), "{stops} {padding}");
            w.up(at);
            assert_eq!(w.focused(), None, "{stops} {padding}");
        }
    }
}

#[test]
fn a_tab_or_a_panel_loses_the_focus_on_the_way_down() {
    let mut w = window(false);
    let trigger = w.read().triggers[1];
    w.click(w.center(trigger));
    assert_eq!(w.focused(), Some(trigger));
    w.down(OUTSIDE);
    assert_eq!(w.focused(), None);
    w.up(OUTSIDE);

    let panel = w.read().panels[1].unwrap();
    w.click(w.center(trigger));
    assert_eq!(w.tab(false), Some(panel));
    w.down(w.padding());
    assert_eq!(w.focused(), None);
}

#[test]
fn tab_goes_on_from_a_blank_press_in_the_tabs() {
    let mut w = window(false);
    let read = w.read();
    let (first, second) = (read.triggers[0], read.panels[0].unwrap());
    for (reverse, wanted) in [(false, first), (true, w.top[2])] {
        w.click(w.center(first));
        w.click(w.padding());
        assert_eq!(w.tab(reverse), Some(wanted), "{reverse}");
    }
    // A disabled tab takes no focus, and Tab goes on from its list.
    let disabled = read.triggers[2];
    w.click(w.center(disabled));
    assert_eq!(w.focused(), None);
    assert_eq!(w.tab(false), Some(first));
    // From the panel, past the panel itself.
    w.click(w.center(first));
    w.click(w.center(second));
    assert_eq!(w.tab(false), Some(w.top[4]));
    // Outside the Tabs, nothing is remembered.
    w.click(w.center(first));
    w.click(OUTSIDE);
    assert_eq!(w.tab(false), Some(w.top[0]));
}

#[test]
fn a_right_press_on_a_tab_moves_the_focus_and_the_stop_and_selects_nothing() {
    let mut w = window(true);
    let trigger = w.read().triggers[1];
    let at = w.center(trigger);
    w.send(at, Mouse::Right, ElementState::Pressed);
    w.send(at, Mouse::Right, ElementState::Released);
    assert_eq!(w.focused(), Some(trigger));
    let read = w.read();
    assert_eq!((read.selected, read.tab_stop), (Some(0), Some(1)));
    assert_eq!(w.changes.get(), 0);
}

#[test]
fn a_right_press_on_a_disabled_tab_does_what_a_left_press_does() {
    let [left, right] = [Mouse::Left, Mouse::Right].map(|button| {
        let mut w = window(true);
        let read = w.read();
        w.click(w.center(read.triggers[0]));
        let at = w.center(read.triggers[2]);
        w.send(at, button, ElementState::Pressed);
        w.send(at, button, ElementState::Released);
        let read = w.read();
        let focused = read.triggers.iter().position(|&id| Some(id) == w.focused());
        (focused, read.selected, read.tab_stop, w.changes.get())
    });
    assert_eq!(left, right);
}
