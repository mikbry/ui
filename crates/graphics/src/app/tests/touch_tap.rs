//! A finger that taps a control, through the app's window events.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use mikui_core::components::select::{list_touched, SelectOption};
use mikui_core::components::{
    Button, Checkbox, Combobox, Component, DropdownMenu, LowerToTree, MenuEntry, Mikui, ScrollArea,
    SegmentedSelect, Select, Switch, TabItem, Tabs, Text, ToastPlacement, ToastViewport, View,
};
use mikui_core::headless::toast::{ToastTarget, ToastVariant};
use mikui_core::headless::{PanelLimits, Resizable, ResizableOrientation};
use mikui_core::platform::window_event::{ElementState, MouseButton, WindowEvent};
use mikui_runtime::NodeId;

use crate::app::{Clock, WgpuApp};
use crate::bridge::WgpuRendererRegistry;
use crate::platform::{DeviceId, PhysicalPosition, Touch, TouchPhase};
use crate::render::RenderOutcome;
use crate::types::{Point, Size};

mod both_hosts;
mod look;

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
    let touch = contact(app, phase, finger, point);
    app.own_window_event(WindowEvent::Touch(touch), &mut None);
}

/// The same touch on a host without the events of winit.
fn own_touch(app: &mut WgpuApp, phase: TouchPhase, finger: u64, point: Point) {
    let touch = contact(app, phase, finger, point);
    app.handle_touch(&touch);
}

type SendTouch = fn(&mut WgpuApp, TouchPhase, u64, Point);

const HOSTS: [(&str, SendTouch); 2] = [("winit", touch), ("own", own_touch)];

fn contact(app: &WgpuApp, phase: TouchPhase, finger: u64, point: Point) -> Touch {
    let scale = app.cursor_scale_factor();
    Touch {
        device_id: DeviceId::dummy(),
        phase,
        location: PhysicalPosition::new(point.x as f64 * scale, point.y as f64 * scale),
        force: None,
        id: finger,
    }
}

fn tap(app: &mut WgpuApp, point: Point) {
    tap_with(app, 1, point);
}

fn tap_with(app: &mut WgpuApp, finger: u64, point: Point) {
    touch(app, TouchPhase::Started, finger, point);
    touch(app, TouchPhase::Ended, finger, point);
}

fn mouse_to(app: &mut WgpuApp, point: Point) {
    let scale = app.cursor_scale_factor();
    let position = PhysicalPosition::new(point.x as f64 * scale, point.y as f64 * scale);
    let device_id = DeviceId::dummy();
    let event = WindowEvent::CursorMoved {
        device_id,
        position,
    };
    app.own_window_event(event, &mut None);
}

fn mouse(app: &mut WgpuApp, state: ElementState) {
    let event = WindowEvent::MouseInput {
        device_id: DeviceId::dummy(),
        state,
        button: MouseButton::Left,
    };
    app.own_window_event(event, &mut None);
}

/// Two buttons, and which of them were pressed.
fn a_and_b(first: impl Component + 'static) -> (WgpuApp, Rc<RefCell<Vec<char>>>) {
    let pressed = Rc::new(RefCell::new(Vec::new()));
    let button = |name: char| {
        let pressed = Rc::clone(&pressed);
        Button::new(name.to_string()).on_press(move || pressed.borrow_mut().push(name))
    };
    let column = View::new().class("flex flex-col").child(first);
    let app = app(column.child(button('A')).child(button('B')));
    (app, pressed)
}

/// The controls that can be hit, in the order of the tree.
fn controls(app: &WgpuApp) -> Vec<(NodeId, Point)> {
    let hits = app.hit_tests.iter().filter(|hit| !hit.disabled);
    let mut controls: Vec<_> = hits.map(|hit| (hit.node, hit.rect.center())).collect();
    // A small control has a second entry, for the finger.
    controls.dedup_by_key(|(id, _)| *id);
    controls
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
fn a_tap_selects_a_tab_when_it_is_lifted_and_a_disabled_one_not() {
    use mikui_core::components::tabs;

    let chosen = Rc::new(RefCell::new(Vec::new()));
    let log = Rc::clone(&chosen);
    let mut app = app(Tabs::new()
        .tab("A", Text::new("first"))
        .tab("B", Text::new("second"))
        .item(TabItem::new("C").content(Text::new("third")).disabled(true))
        .on_change(move |index| log.borrow_mut().push(index)));
    let triggers = {
        let core = app.core().unwrap().borrow();
        let tree = core.tree();
        let tabs = tree.get(tree.root()).unwrap().children[0];
        tabs::read(tree, tabs).unwrap().triggers
    };
    let center = |app: &WgpuApp, at: usize| {
        let layout = app.layouts.iter().find(|l| l.node == triggers[at]);
        layout.unwrap().rect.center()
    };
    let second = center(&app, 1);
    let away = moved(second, 0., 200.);

    touch(&mut app, TouchPhase::Started, 1, second);
    touch(&mut app, TouchPhase::Moved, 1, away);
    touch(&mut app, TouchPhase::Ended, 1, away);
    assert!(chosen.borrow().is_empty());
    assert_eq!(app.interaction.focused_node, None);

    touch(&mut app, TouchPhase::Started, 1, second);
    assert!(chosen.borrow().is_empty());
    touch(&mut app, TouchPhase::Ended, 1, second);
    assert_eq!(*chosen.borrow(), [1]);
    assert_eq!(app.interaction.focused_node, Some(triggers[1]));

    let third = center(&app, 2);
    tap(&mut app, third);
    assert_eq!(*chosen.borrow(), [1]);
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
    let start = Instant::now();
    let passed = Rc::new(Cell::new(Duration::ZERO));
    let read = Rc::clone(&passed);
    app.clock = Clock(Some(Rc::new(move || start + read.get())));
    touch(&mut app, TouchPhase::Started, 1, point);
    passed.set(Duration::from_millis(100));
    app.owner_tick();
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

#[test]
fn a_third_finger_does_not_press_while_the_second_is_still_down() {
    let (count, press) = counter();
    let mut app = app(Button::new("Add").on_press(press));
    let (_, point) = controls(&app)[0];
    let empty = moved(point, 300.0, 300.0);
    touch(&mut app, TouchPhase::Started, 1, empty);
    touch(&mut app, TouchPhase::Started, 2, empty);
    touch(&mut app, TouchPhase::Ended, 1, empty);
    touch(&mut app, TouchPhase::Started, 3, point);
    assert_eq!(app.armed_node, None, "nor does it look pressed");
    touch(&mut app, TouchPhase::Ended, 3, point);
    assert_eq!(count.get(), 0);

    touch(&mut app, TouchPhase::Ended, 2, empty);
    tap_with(&mut app, 4, point);
    assert_eq!(count.get(), 1);

    // An end that never came holds up taps until the window loses the focus.
    touch(&mut app, TouchPhase::Started, 5, empty);
    app.own_window_event(WindowEvent::Focused(false), &mut None);
    tap_with(&mut app, 6, point);
    assert_eq!(count.get(), 2);
}

/// Windows reports a pen that hovers as moves, with no start and no end.
#[test]
fn a_pen_that_hovers_does_not_hold_up_taps() {
    let (count, press) = counter();
    let mut app = app(Button::new("Add").on_press(press));
    let (_, point) = controls(&app)[0];
    let empty = moved(point, 300.0, 300.0);
    touch(&mut app, TouchPhase::Moved, 1, empty);
    tap_with(&mut app, 2, point);
    assert_eq!(count.get(), 1);

    // Also when it hovers on after it was lifted.
    tap_with(&mut app, 1, empty);
    touch(&mut app, TouchPhase::Moved, 1, empty);
    tap_with(&mut app, 2, point);
    assert_eq!(count.get(), 2);

    // A contact that moves is still down.
    touch(&mut app, TouchPhase::Started, 1, empty);
    touch(&mut app, TouchPhase::Moved, 1, empty);
    tap_with(&mut app, 2, point);
    assert_eq!(count.get(), 2);
}

#[test]
fn a_finger_that_slides_over_a_control_of_parts_chooses_none() {
    let (chosen, choose) = counter();
    let segments = SegmentedSelect::new().option("One").option("Two");
    let mut app = app(segments.on_change(move |_| choose()));
    let (_, middle) = controls(&app)[0];
    let (from, to) = (moved(middle, 20.0, 0.0), moved(middle, -20.0, 0.0));
    touch(&mut app, TouchPhase::Started, 1, from);
    touch(&mut app, TouchPhase::Moved, 1, to);
    // Also back where it began.
    touch(&mut app, TouchPhase::Moved, 1, from);
    touch(&mut app, TouchPhase::Ended, 1, from);
    assert_eq!(chosen.get(), 0);
    tap(&mut app, from);
    assert_eq!(chosen.get(), 1);
}

#[test]
fn a_control_that_comes_under_a_held_finger_is_not_pressed() {
    let (mut app, pressed) = a_and_b(View::new().class("h-0 shrink-0"));
    let (a, b) = (controls(&app)[0].1, controls(&app)[1].1);
    touch(&mut app, TouchPhase::Started, 1, b);
    {
        let mut core = app.core.as_ref().unwrap().borrow_mut();
        let tree = core.tree_mut();
        let column = tree.get(tree.root()).unwrap().children[0];
        let spacer = tree.get(column).unwrap().children[0];
        tree.set_class(spacer, "h-9 shrink-0").unwrap();
    }
    app.rebuild_scene_from_tree();
    assert!((controls(&app)[0].1.y - b.y).abs() < b.y - a.y, "A moved");
    touch(&mut app, TouchPhase::Ended, 1, b);
    assert!(pressed.borrow().is_empty());
}

#[test]
fn a_page_that_is_replaced_under_a_held_finger_is_not_pressed() {
    let (count, press) = counter();
    let mut app = app(Button::new("Next"));
    let (_, point) = controls(&app)[0];
    touch(&mut app, TouchPhase::Started, 1, point);
    let page = Mikui::new().child(Button::new("Delete").on_press(press));
    *app.core.as_ref().unwrap().borrow_mut() = page;
    app.rebuild_scene_from_tree();
    touch(&mut app, TouchPhase::Ended, 1, point);
    assert_eq!(count.get(), 0);
    tap(&mut app, point);
    assert_eq!(count.get(), 1);
}

#[test]
fn a_combobox_row_that_comes_under_a_held_finger_is_not_chosen() {
    let (count, choose) = counter();
    let mut fruit = Combobox::new("Fruit").on_select(move |_| choose());
    for i in 0..30 {
        fruit = fruit.item(format!("Item {i}"));
    }
    let mut app = app(fruit);
    let (_, editor) = controls(&app)[0];
    tap(&mut app, editor);
    app.rebuild_scene_from_tree();
    let row = moved(editor, 0.0, 80.0);
    assert!(app.over_combobox_popup(row));
    touch(&mut app, TouchPhase::Started, 1, row);
    assert!(app.combobox_wheel(row, crate::WheelDelta::Lines(3.0)));
    app.rebuild_scene_from_tree();
    touch(&mut app, TouchPhase::Ended, 1, row);
    assert_eq!(count.get(), 0);
    tap(&mut app, row);
    assert_eq!(count.get(), 1);
}

#[test]
fn a_mouse_that_rests_clicks_where_it_is_after_a_tap() {
    let (mut app, pressed) = a_and_b(View::new());
    let (a, b) = (controls(&app)[0].1, controls(&app)[1].1);
    mouse_to(&mut app, a);
    tap(&mut app, b);
    mouse(&mut app, ElementState::Pressed);
    mouse(&mut app, ElementState::Released);
    assert_eq!(*pressed.borrow(), ['B', 'A']);
}

#[test]
fn a_finger_does_not_end_what_the_mouse_holds() {
    let (mut app, pressed) = a_and_b(View::new());
    let (a, b) = (controls(&app)[0].1, controls(&app)[1].1);
    mouse_to(&mut app, a);
    mouse(&mut app, ElementState::Pressed);
    tap(&mut app, b);
    touch(&mut app, TouchPhase::Started, 1, b);
    touch(&mut app, TouchPhase::Cancelled, 1, b);
    mouse(&mut app, ElementState::Released);
    assert_eq!(*pressed.borrow(), ['A']);
    tap(&mut app, b);
    assert_eq!(*pressed.borrow(), ['A', 'B']);
}

/// Returns where a finger meets the divider.
fn add_divider(app: &mut WgpuApp) -> Point {
    let root = app.core.as_ref().unwrap().borrow().tree().root();
    let half = PanelLimits {
        min: 10.0,
        max: 90.0,
    };
    let model = Resizable::new(ResizableOrientation::Horizontal, 50.0, half, half).unwrap();
    let split = app
        .mount_resizable(root, "w-96 h-24 shrink-0", model, false, |_, _, _, _| {})
        .unwrap();
    app.rebuild_scene_from_tree();
    let divider = controls(app).into_iter().find(|(id, _)| *id == split);
    divider.expect("a divider").1
}

/// Returns where a finger closes the Toast.
fn add_toast(app: &mut WgpuApp) -> Point {
    let mount = {
        let mut core = app.core.as_ref().unwrap().borrow_mut();
        let registry = core.registry().clone();
        let tree = core.tree_mut();
        let root = tree.root();
        ToastViewport::new(ToastPlacement::BottomRight)
            .lower_to_tree(tree, root, &registry)
            .unwrap()
    };
    let id = app.push_toast(mount, ToastVariant::Info, "Saved", None);
    let id = id.expect("a Toast");
    app.update_frame();
    app.handle_render_outcome_for_redraw(RenderOutcome::Drawn);
    let layout = app.toast_stack(mount).unwrap().layout();
    let mut regions = layout.hit_regions.iter();
    let close = regions.find(|hit| hit.target == ToastTarget::Dismiss(id));
    close.expect("a close control").rect.center()
}

/// Plays a finger on a button and a second one at a place that `add` makes, then
/// lifts them in both orders, through the events of winit and through the touches
/// of a host without them. `as_expected` looks at the place, once the second
/// finger is down and once both are lifted.
fn a_finger_beside(add: fn(&mut WgpuApp) -> Point, as_expected: fn(&WgpuApp, bool) -> bool) {
    use TouchPhase::{Ended, Started};
    let mut wrong = Vec::new();
    for (host, send) in HOSTS {
        for first_up in [1, 2] {
            let (count, press) = counter();
            let mut app = app(Button::new("Add").on_press(press));
            let (button, point) = controls(&app)[0];
            let beside = add(&mut app);
            send(&mut app, Started, 1, point);
            assert_eq!(app.armed_node, Some(button));
            send(&mut app, Started, 2, beside);
            assert!(as_expected(&app, true), "{host}: both are down");
            let looks_pressed = app.armed_node.is_some();
            for finger in [first_up, 3 - first_up] {
                let at = if finger == 1 { point } else { beside };
                send(&mut app, Ended, finger, at);
            }
            assert!(as_expected(&app, false), "{host}: both are lifted");
            if looks_pressed || count.get() != 0 {
                wrong.push((host, first_up, looks_pressed, count.get()));
            }
            // With both gone, a tap is a tap again.
            let before = count.get();
            send(&mut app, Started, 3, point);
            send(&mut app, Ended, 3, point);
            assert_eq!(count.get(), before + 1);
        }
    }
    assert!(wrong.is_empty(), "host, first up, look, presses: {wrong:?}");
}

#[test]
fn a_second_finger_on_a_toast_ends_the_tap_of_the_first() {
    // Only a finger that the Toast took closes it.
    a_finger_beside(add_toast, |app, down| {
        down || {
            let core = app.core.as_ref().unwrap().borrow();
            let root = core.tree().get(core.tree().root()).unwrap();
            let mount = *root.children.last().unwrap();
            app.toast_stack(mount)
                .is_none_or(|stack| stack.stack().active().is_empty())
        }
    });
}

#[test]
fn a_second_finger_on_a_divider_ends_the_tap_of_the_first() {
    // Nor does it drag the divider, as the first one holds a control.
    a_finger_beside(add_divider, |app, _| app.resizable_input.press.is_none());
}

#[test]
fn a_finger_lifted_while_another_drags_a_divider_is_forgotten() {
    let (count, press) = counter();
    let mut app = app(Button::new("Add").on_press(press));
    let (_, button) = controls(&app)[0];
    let divider = add_divider(&mut app);
    let empty = Point::new(700.0, 500.0);
    touch(&mut app, TouchPhase::Started, 1, empty);
    touch(&mut app, TouchPhase::Started, 2, divider);
    assert!(app.resizable_input.press.is_some());
    touch(&mut app, TouchPhase::Ended, 1, empty);
    touch(&mut app, TouchPhase::Ended, 2, divider);
    tap_with(&mut app, 3, button);
    assert_eq!(count.get(), 1);
}

#[test]
fn a_select_knows_whether_a_finger_opened_it() {
    for finger in [true, false] {
        let item = SelectOption::new("a", "Apple");
        let mut app = app(Select::new().aria_label("Fruit").item(item));
        let (select, point) = controls(&app)[0];
        if finger {
            tap(&mut app, point);
        } else {
            mouse_to(&mut app, point);
            mouse(&mut app, ElementState::Pressed);
            mouse(&mut app, ElementState::Released);
        }
        assert!(app.open_list().is_some());
        let core = app.core.as_ref().unwrap().borrow();
        assert_eq!(list_touched(core.tree(), select), finger);
    }
}

#[test]
fn a_cancelled_touch_leaves_no_hover_where_the_pointer_follows_the_finger() {
    let mut app = app(Button::new("Add").class("hover:bg-card").on_press(|| {}));
    let (_, point) = controls(&app)[0];
    mouse_to(&mut app, point);
    touch(&mut app, TouchPhase::Started, 1, point);
    touch(&mut app, TouchPhase::Cancelled, 1, point);
    assert_eq!(app.hovered_node, None);
}
