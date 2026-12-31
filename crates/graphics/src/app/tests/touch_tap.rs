//! A finger that taps a control, through the app's window events.

use std::cell::Cell;
use std::rc::Rc;

use mikui_core::components::{
    Button, Checkbox, Component, DropdownMenu, MenuEntry, Mikui, ScrollArea, Switch, View,
};
use mikui_runtime::NodeId;
use winit::event::WindowEvent;

use crate::app::WgpuApp;
use crate::bridge::WgpuRendererRegistry;
use crate::platform::{DeviceId, PhysicalPosition, Touch, TouchPhase};
use crate::types::{Point, Size};

type Count = Rc<Cell<usize>>;

fn counter() -> (Count, impl Fn() + 'static) {
    let count = Count::default();
    let seen = Rc::clone(&count);
    (count, move || seen.set(seen.get() + 1))
}

fn app(child: impl Component + 'static) -> WgpuApp {
    let core = Mikui::new().child(child);
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.resize_scene_viewport(Size::new(800.0, 600.0));
    app.rebuild_scene_from_tree();
    app
}

fn touch(app: &mut WgpuApp, phase: TouchPhase, finger: u64, point: Point) {
    let scale = app.cursor_scale_factor();
    let location = PhysicalPosition::new(point.x as f64 * scale, point.y as f64 * scale);
    let event = WindowEvent::Touch(Touch {
        device_id: DeviceId::dummy(),
        phase,
        location,
        force: None,
        id: finger,
    });
    app.own_window_event(event, &mut None);
}

fn tap(app: &mut WgpuApp, point: Point) {
    tap_with(app, 1, point);
}

fn tap_with(app: &mut WgpuApp, finger: u64, point: Point) {
    touch(app, TouchPhase::Started, finger, point);
    touch(app, TouchPhase::Ended, finger, point);
}

/// The controls that can be hit, in the order of the tree.
fn controls(app: &WgpuApp) -> Vec<(NodeId, Point)> {
    let hits = app.hit_tests.iter().filter(|hit| !hit.disabled);
    hits.map(|hit| (hit.node, hit.rect.center())).collect()
}

fn moved(from: Point, x: f32, y: f32) -> Point {
    Point::new(from.x + x, from.y + y)
}

#[test]
fn a_tap_presses_a_button_a_switch_and_a_checkbox_once() {
    let (pressed, press) = counter();
    let mut button = app(Button::new("Add").on_press(press));
    let (switched, switch) = counter();
    let mut switch = app(Switch::new().on_change(move |_| switch()));
    let (checked, check) = counter();
    let mut checkbox = app(Checkbox::new().on_change(move |_| check()));
    for (app, count) in [
        (&mut button, pressed),
        (&mut switch, switched),
        (&mut checkbox, checked),
    ] {
        for taps in 1..=2 {
            let (_, point) = controls(app)[0];
            tap(app, point);
            assert_eq!(count.get(), taps);
        }
    }
}

#[test]
fn a_tap_opens_a_menu_and_another_chooses_an_entry_once() {
    let (chosen, choose) = counter();
    let entries = [MenuEntry::new("Copy").on_select(choose)];
    let mut app = app(DropdownMenu::new(Button::new("Menu")).entries(entries));
    let (trigger, point) = controls(&app)[0];
    tap(&mut app, point);
    let entry = controls(&app).into_iter().find(|(id, _)| *id != trigger);
    let (entry, point) = entry.expect("the menu is open");
    tap(&mut app, point);
    assert_eq!(chosen.get(), 1);
    assert!(controls(&app).iter().all(|(id, _)| *id != entry), "closed");
}

#[test]
fn the_control_looks_pressed_under_the_finger_and_nothing_hovers_after() {
    let (count, press) = counter();
    let mut app = app(Button::new("Add").class("hover:bg-card").on_press(press));
    let (button, point) = controls(&app)[0];
    touch(&mut app, TouchPhase::Started, 1, point);
    assert_eq!((app.armed_node, count.get()), (Some(button), 0));
    // A finger trembles.
    let trembled = moved(point, 3.0, -3.0);
    touch(&mut app, TouchPhase::Moved, 1, trembled);
    assert_eq!(app.armed_node, Some(button));
    touch(&mut app, TouchPhase::Ended, 1, trembled);
    assert_eq!(count.get(), 1);
    assert_eq!((app.armed_node, app.hovered_node), (None, None));
}

#[test]
fn a_finger_that_pans_from_a_button_presses_nothing() {
    let (count, press) = counter();
    let mut app = app(ScrollArea::new().class("w-48 h-72 shrink-0").child(
        View::new()
            .class("h-150 shrink-0")
            .child(Button::new("Add").on_press(press)),
    ));
    let area = app.scroll_area_ids()[0];
    let (button, point) = *controls(&app).last().expect("a button");
    touch(&mut app, TouchPhase::Started, 1, point);
    assert_eq!(app.armed_node, Some(button));
    touch(&mut app, TouchPhase::Moved, 1, moved(point, 0.0, -40.0));
    assert!(app.interaction.scroll_offsets[&area] > 0.0);
    assert_eq!(app.armed_node, None, "it looks pressed no more");
    // Also back where it began.
    touch(&mut app, TouchPhase::Moved, 1, point);
    touch(&mut app, TouchPhase::Ended, 1, point);
    assert_eq!((app.armed_node, count.get()), (None, 0));
}

#[test]
fn a_cancelled_touch_and_a_finger_lifted_outside_press_nothing() {
    let (count, press) = counter();
    let mut app = app(Button::new("Add").on_press(press));
    let (_, point) = controls(&app)[0];
    touch(&mut app, TouchPhase::Started, 1, point);
    touch(&mut app, TouchPhase::Cancelled, 1, point);
    assert_eq!((app.armed_node, count.get()), (None, 0));

    let outside = moved(point, 300.0, 300.0);
    touch(&mut app, TouchPhase::Started, 1, point);
    touch(&mut app, TouchPhase::Moved, 1, outside);
    assert_eq!(app.armed_node, None);
    touch(&mut app, TouchPhase::Ended, 1, outside);
    assert_eq!(count.get(), 0);

    touch(&mut app, TouchPhase::Started, 1, point);
    app.own_window_event(WindowEvent::Focused(false), &mut None);
    touch(&mut app, TouchPhase::Ended, 1, point);
    assert_eq!((app.armed_node, count.get()), (None, 0));
}

#[test]
fn a_second_finger_does_not_press_and_ends_the_tap_of_the_first() {
    let (count, press) = counter();
    let mut app = app(Button::new("Add").on_press(press));
    let (_, point) = controls(&app)[0];
    touch(&mut app, TouchPhase::Started, 1, moved(point, 300.0, 300.0));
    tap_with(&mut app, 2, point);
    touch(&mut app, TouchPhase::Ended, 1, moved(point, 300.0, 300.0));
    assert_eq!(count.get(), 0);

    touch(&mut app, TouchPhase::Started, 1, point);
    touch(&mut app, TouchPhase::Started, 2, moved(point, 300.0, 300.0));
    assert_eq!(app.armed_node, None);
    touch(&mut app, TouchPhase::Ended, 1, point);
    touch(&mut app, TouchPhase::Ended, 2, moved(point, 300.0, 300.0));
    assert_eq!(count.get(), 0);

    // With both gone, a tap is a tap again.
    tap(&mut app, point);
    assert_eq!(count.get(), 1);
}
