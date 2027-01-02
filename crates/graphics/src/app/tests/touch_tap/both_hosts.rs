//! What a finger does and does not press (#1479), on a winit window and on a
//! window of our own, as on an iPhone.

use std::time::{Duration, Instant};

use mikui_core::components::context_menu::{ContextEntry, RICH_CONTEXT_TRIGGER};
use mikui_core::components::hover_card;
use mikui_core::components::{ContextMenu, HoverCard, Menubar, MenubarMenu, Tooltip};
use mikui_runtime::NodeKind;
use TouchPhase::{Cancelled, Ended, Moved, Started};

use super::*;
use crate::app::Clock;

const EMPTY: Point = Point { x: 700.0, y: 500.0 };

type Make = fn(Count) -> WgpuApp;

fn count_up(count: Count) -> impl Fn() + 'static {
    move || count.set(count.get() + 1)
}

/// One control that counts its presses, inside a Scroll Area with more content
/// than it shows.
const CONTROLS: [(&str, Make); 3] = [
    ("button", |count| {
        let add = Button::new("Add").class("hover:bg-card");
        scrolled(add.on_press(count_up(count)))
    }),
    ("switch", |count| {
        let press = count_up(count);
        scrolled(Switch::new().on_change(move |_| press()))
    }),
    ("checkbox", |count| {
        let press = count_up(count);
        scrolled(Checkbox::new().on_change(move |_| press()))
    }),
];

fn scrolled(control: impl Component + 'static) -> WgpuApp {
    app(ScrollArea::new()
        .class("w-48 h-72 shrink-0")
        .child(View::new().class("h-150 shrink-0").child(control)))
}

/// Calls `play` with each control on each host: its name, the host's way to send
/// a touch, the app, where the control is, and its presses.
fn each_control(play: impl Fn(&str, SendTouch, &mut WgpuApp, Point, &Cell<usize>)) {
    for (host, send) in HOSTS {
        for (name, make) in CONTROLS {
            let count = Count::default();
            let mut app = make(Rc::clone(&count));
            let (_, point) = *controls(&app).last().expect("a control");
            play(&format!("{name}, {host}"), send, &mut app, point, &count);
        }
    }
}

fn assert_untouched(app: &WgpuApp, name: &str) {
    let looks = (app.armed_node, app.hovered_node);
    assert_eq!(looks, (None, None), "{name}: pressed, hovered");
}

/// Lets the time of `app` pass only as the returned function says, and runs
/// its idle turn then.
fn held_clock(app: &mut WgpuApp) -> impl Fn(&mut WgpuApp) {
    let start = Instant::now();
    let passed = Rc::new(Cell::new(Duration::ZERO));
    let read = Rc::clone(&passed);
    app.clock = Clock(Some(Rc::new(move || start + read.get())));
    move |app| {
        passed.set(passed.get() + Duration::from_millis(100));
        app.owner_tick();
    }
}

#[test]
fn a_tap_presses_once_and_leaves_no_hover() {
    each_control(|name, send, app, point, count| {
        let pass = held_clock(app);
        for taps in 1..=2 {
            send(app, Started, 1, point);
            send(app, Ended, 1, point);
            assert_eq!(count.get(), taps, "{name}");
            assert_eq!(app.hovered_node, None, "{name}");
            pass(app);
            assert_untouched(app, name);
            assert!(!app.pointer.is_cursor_present(), "{name}");
        }
    });
}

#[test]
fn a_finger_that_pans_from_a_control_presses_nothing() {
    each_control(|name, send, app, point, count| {
        let area = app.scroll_area_ids()[0];
        let pass = held_clock(app);
        send(app, Started, 1, point);
        pass(app);
        // A checkbox has no pressed look.
        let has_look = !name.starts_with("checkbox");
        assert_eq!(app.armed_node.is_some(), has_look, "{name}: pressed");
        send(app, Moved, 1, moved(point, 0.0, -40.0));
        assert!(app.interaction.scroll_offsets[&area] > 0.0, "{name}");
        assert_untouched(app, name);
        // Also lifted where it began.
        send(app, Moved, 1, point);
        send(app, Ended, 1, point);
        assert_eq!(count.get(), 0, "{name}");
        assert_untouched(app, name);
    });
}

#[test]
fn a_finger_that_is_cancelled_or_lifted_outside_presses_nothing() {
    each_control(|name, send, app, point, count| {
        send(app, Started, 1, point);
        send(app, Cancelled, 1, point);
        assert_untouched(app, name);
        // With a move before the lift, and without one.
        send(app, Started, 1, point);
        send(app, Moved, 1, EMPTY);
        send(app, Ended, 1, EMPTY);
        assert_untouched(app, name);
        send(app, Started, 1, point);
        send(app, Ended, 1, EMPTY);
        assert_untouched(app, name);
        assert_eq!(count.get(), 0, "{name}");
    });
}

#[test]
fn a_second_finger_presses_nothing_and_neither_does_the_first() {
    each_control(|name, send, app, point, count| {
        for (first, second) in [(EMPTY, point), (point, EMPTY), (point, point)] {
            for first_up in [1, 2] {
                send(app, Started, 1, first);
                send(app, Started, 2, second);
                assert_untouched(app, name);
                for finger in [first_up, 3 - first_up] {
                    let at = if finger == 1 { first } else { second };
                    send(app, Ended, finger, at);
                }
                assert_eq!(count.get(), 0, "{name}");
                assert_untouched(app, name);
            }
        }
        send(app, Started, 1, point);
        send(app, Ended, 1, point);
        assert_eq!(count.get(), 1, "{name}: a tap is a tap again");
    });
}

/// Opens a menu with one entry and returns where the entry is, or nothing when
/// no menu is open.
struct MenuCase {
    name: &'static str,
    make: Make,
    open: fn(&mut WgpuApp, SendTouch),
    entry: fn(&WgpuApp) -> Option<Point>,
}

fn tap_by(app: &mut WgpuApp, send: SendTouch, point: Point) {
    send(app, Started, 1, point);
    send(app, Ended, 1, point);
}

fn context_trigger(app: &WgpuApp) -> NodeId {
    let core = app.core.as_ref().unwrap().borrow();
    let mut nodes = core.tree().nodes();
    let trigger = nodes.find(|node| {
        matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == RICH_CONTEXT_TRIGGER)
    });
    trigger.expect("a trigger").id
}

const MENUS: [MenuCase; 3] = [
    MenuCase {
        name: "dropdown menu",
        make: |count| {
            let entries = [MenuEntry::new("Copy").on_select(count_up(count))];
            app(DropdownMenu::new(Button::new("Menu")).entries(entries))
        },
        open: |app, send| {
            let (_, trigger) = controls(app)[0];
            tap_by(app, send, trigger);
        },
        entry: |app| {
            let (trigger, _) = controls(app)[0];
            let entry = controls(app).into_iter().find(|(id, _)| *id != trigger);
            entry.map(|(_, point)| point)
        },
    },
    MenuCase {
        name: "context menu",
        make: |count| {
            let press = count_up(count);
            app(ContextMenu::new("Target")
                .entries([ContextEntry::new("Copy")])
                .on_select(move |_| press()))
        },
        // No finger opens one.
        open: |app, _| {
            let trigger = context_trigger(app);
            let layout = app.layouts.iter().find(|l| l.node == trigger);
            let point = layout.expect("a trigger").rect.center();
            mouse_to(app, point);
            for state in [ElementState::Pressed, ElementState::Released] {
                let event = WindowEvent::MouseInput {
                    device_id: DeviceId::dummy(),
                    state,
                    button: MouseButton::Right,
                };
                app.own_window_event(event, &mut None);
            }
            let device_id = DeviceId::dummy();
            app.own_window_event(WindowEvent::CursorLeft { device_id }, &mut None);
        },
        entry: |app| {
            let open = app.rich_menus.open_context_menu(context_trigger(app))?;
            Some(open.root.rows[0].center())
        },
    },
    MenuCase {
        name: "menubar",
        make: |count| {
            let press = count_up(count);
            app(Menubar::new("Commands")
                .menu(MenubarMenu::new("File").item("Copy"))
                .on_select(move |_| press()))
        },
        open: |app, send| {
            let bar = app.hit_tests[0].rect;
            tap_by(app, send, Point::new(bar.origin.x + 16.0, bar.center().y));
        },
        entry: |app| Some(app.menubars.popup.as_ref()?.rows.center()),
    },
];

#[test]
fn a_tap_chooses_an_entry_of_each_menu_once() {
    for (host, send) in HOSTS {
        for menu in &MENUS {
            let name = format!("{}, {host}", menu.name);
            let count = Count::default();
            let mut app = (menu.make)(Rc::clone(&count));
            (menu.open)(&mut app, send);
            let entry = (menu.entry)(&app).unwrap_or_else(|| panic!("{name}: open"));
            assert_untouched(&app, &name);

            // Cancelled, or moved away and back: nothing, and the menu stays.
            send(&mut app, Started, 1, entry);
            send(&mut app, Cancelled, 1, entry);
            send(&mut app, Started, 1, entry);
            send(&mut app, Moved, 1, EMPTY);
            send(&mut app, Moved, 1, entry);
            send(&mut app, Ended, 1, entry);
            assert_eq!(count.get(), 0, "{name}");
            assert_eq!((menu.entry)(&app), Some(entry), "{name}: still open");

            tap_by(&mut app, send, entry);
            assert_eq!(count.get(), 1, "{name}");
            assert_eq!((menu.entry)(&app), None, "{name}: closed");
            assert_untouched(&app, &name);
            tap_by(&mut app, send, entry);
            assert_eq!(count.get(), 1, "{name}: gone");
        }
    }
}

/// What opens under a mouse that rests does not open where a finger was.
#[test]
fn a_tap_opens_nothing_that_waits_for_a_hover() {
    type MakeApp = fn() -> WgpuApp;
    let cases: [(&str, MakeApp); 2] = [
        ("tooltip", || {
            app(Tooltip::new("Saves it").trigger(Button::new("Save").on_press(|| {})))
        }),
        ("hover card", || {
            app(HoverCard::new("Profile").content("Card"))
        }),
    ];
    for (name, make) in cases {
        let opened = |by: &dyn Fn(&mut WgpuApp, Point)| {
            let mut app = make();
            let start = Instant::now();
            let passed = Rc::new(Cell::new(Duration::ZERO));
            let read = Rc::clone(&passed);
            app.clock = Clock(Some(Rc::new(move || start + read.get())));
            app.owner_tick();
            app.rebuild_scene_from_tree();
            let before = app.scene.primitives.len();
            let (_, point) = controls(&app)[0];
            by(&mut app, point);
            for _ in 0..4 {
                app.owner_tick();
                passed.set(passed.get() + Duration::from_secs(1));
            }
            app.owner_tick();
            app.rebuild_scene_from_tree();
            app.scene.primitives.len() > before
        };
        assert!(opened(&mouse_to), "{name}: a mouse that rests opens it");
        for (host, send) in HOSTS {
            let by_finger = |app: &mut WgpuApp, point| tap_by(app, send, point);
            assert!(!opened(&by_finger), "{name}, {host}");
        }
    }
}

/// The keyboard opens the card, also when Tab comes back to the trigger that a
/// finger focused.
#[test]
fn tab_opens_the_hover_card_that_a_tap_left_closed() {
    for (host, send) in HOSTS {
        let mut app = app(HoverCard::new("Profile").content("Card"));
        let pass = held_clock(&mut app);
        let opens = |app: &mut WgpuApp| {
            for _ in 0..20 {
                pass(app);
            }
            let core = app.core.as_ref().unwrap().borrow();
            let trigger = hover_card::all_trigger_ids(core.tree())[0];
            hover_card::is_hover_card_open(core.tree(), trigger)
        };
        let (_, point) = controls(&app)[0];
        tap_by(&mut app, send, point);
        assert!(!opens(&mut app), "{host}: after a tap");
        app.apply_tab_press(false);
        assert!(opens(&mut app), "{host}: after Tab");
    }
}

/// A Toast and a divider take the second finger, so the content never sees it.
#[test]
fn a_second_finger_on_a_toast_or_a_divider_ends_a_pan_that_has_not_begun() {
    type Add = fn(&mut WgpuApp) -> Point;
    let places: [(&str, Add); 2] = [("toast", add_toast), ("divider", add_divider)];
    for (host, send) in HOSTS {
        for (place, add) in places {
            for begun in [false, true] {
                let name = format!("{place}, {host}, begun: {begun}");
                let mut app = scrolled(Button::new("Add").on_press(|| {}));
                let area = app.scroll_area_ids()[0];
                let beside = add(&mut app);
                let offset = |app: &WgpuApp| {
                    let offsets = &app.interaction.scroll_offsets;
                    offsets.get(&area).copied().unwrap_or(0.0)
                };
                let start = app.scroll_viewports[&area].rect.center();
                send(&mut app, Started, 1, start);
                if begun {
                    send(&mut app, Moved, 1, moved(start, 0.0, -20.0));
                }
                assert_eq!(offset(&app) > 0.0, begun, "{name}");
                let before = offset(&app);
                send(&mut app, Started, 2, beside);
                let drags = app.resizable_input.press.is_some();
                assert_eq!(drags, place == "divider", "{name}");
                // A divider that is dragged takes the moves of both.
                send(&mut app, Ended, 2, beside);
                send(&mut app, Moved, 1, moved(start, 0.0, -60.0));
                assert_eq!(offset(&app) > before, begun, "{name}");
            }
        }
    }
}

#[test]
fn a_suspended_surface_forgets_its_fingers() {
    each_control(|name, send, app, point, count| {
        for (taps, late_end) in [false, true].into_iter().enumerate() {
            send(app, Started, 1, point);
            app.set_surface_suspended(true);
            assert_untouched(app, name);
            app.set_surface_suspended(false);
            send(app, Moved, 1, moved(point, 0.0, -40.0));
            let mut offsets = app.interaction.scroll_offsets.values();
            assert!(offsets.all(|&offset| offset == 0.0), "{name}: pans");
            if late_end {
                send(app, Ended, 1, point);
            }
            assert_eq!(count.get(), taps, "{name}: late end {late_end}");
            send(app, Started, 2, point);
            send(app, Ended, 2, point);
            assert_eq!(count.get(), taps + 1, "{name}: a tap is a tap again");
        }
    });
}
