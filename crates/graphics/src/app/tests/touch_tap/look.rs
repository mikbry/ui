//! When a finger's control looks pressed (#1479): late where the finger can
//! start a scroll, at once where nothing scrolls.

use std::time::{Duration, Instant};

use TouchPhase::{Cancelled, Ended, Moved, Started};

use super::*;
use crate::app::Clock;

type Tick = fn(&mut WgpuApp) -> Option<Instant>;

/// The idle turn of each kind of window, and the deadline it returns.
const TICKS: [(&str, Tick); 2] = [
    ("owner tick", |app| app.owner_tick().1),
    ("about to wait", |app| app.on_about_to_wait_tick()),
];

/// The time of an app, which only the test moves.
#[derive(Clone)]
struct Time {
    start: Instant,
    passed: Rc<Cell<Duration>>,
}

impl Time {
    fn of(app: &mut WgpuApp) -> Self {
        let time = Self {
            start: Instant::now(),
            passed: Rc::default(),
        };
        let read = time.clone();
        app.clock = Clock(Some(Rc::new(move || read.now())));
        time
    }

    fn now(&self) -> Instant {
        self.start + self.passed.get()
    }

    fn pass(&self, ms: u64) {
        self.passed
            .set(self.passed.get() + Duration::from_millis(ms));
    }

    fn after(&self, ms: u64) -> Option<Instant> {
        Some(self.now() + Duration::from_millis(ms))
    }
}

/// Nothing waits, and no frame is asked for.
#[track_caller]
fn assert_rests(app: &mut WgpuApp, time: &Time, name: &str) {
    // Past every transition of a look that was taken away.
    for _ in 0..3 {
        time.pass(1000);
        app.owner_tick();
    }
    assert_eq!(app.owner_tick(), (false, None), "{name}");
    assert_eq!(app.on_about_to_wait_tick(), None, "{name}");
}

fn area(content: impl Component + 'static) -> ScrollArea {
    ScrollArea::new()
        .class("w-48 h-72 shrink-0")
        .child(View::new().class("h-150 shrink-0").child(content))
}

/// A button inside a Scroll Area that can scroll, the button, where it is and
/// its presses.
fn button_in_area() -> (WgpuApp, NodeId, Point, Count) {
    let (count, press) = counter();
    let app = app(area(Button::new("Add").on_press(press)));
    let (button, point) = *controls(&app).last().expect("a button");
    (app, button, point, count)
}

#[test]
fn the_look_comes_after_a_hundred_milliseconds_of_rest() {
    for (host, send) in HOSTS {
        for (turn, tick) in TICKS {
            let name = format!("{host}, {turn}");
            let (mut app, button, point, count) = button_in_area();
            let time = Time::of(&mut app);
            send(&mut app, Started, 1, point);
            assert_eq!(app.armed_node, None, "{name}");
            assert_eq!(tick(&mut app), time.after(100), "{name}");
            time.pass(99);
            assert_eq!(tick(&mut app), time.after(1), "{name}");
            assert_eq!(app.armed_node, None, "{name}: early");
            time.pass(1);
            assert_eq!(tick(&mut app), None, "{name}");
            assert_eq!(app.armed_node, Some(button), "{name}");
            // Shown while the finger was down: nothing stays after the lift.
            send(&mut app, Ended, 1, point);
            assert_eq!((app.armed_node, count.get()), (None, 1), "{name}");
            assert_rests(&mut app, &time, &name);
        }
    }
}

#[test]
fn a_finger_that_trembles_gets_the_look_no_sooner_and_no_later() {
    for (host, send) in HOSTS {
        let (mut app, button, point, _) = button_in_area();
        let time = Time::of(&mut app);
        send(&mut app, Started, 1, point);
        time.pass(60);
        send(&mut app, Moved, 1, moved(point, 3.0, -3.0));
        app.owner_tick();
        assert_eq!(app.armed_node, None, "{host}");
        time.pass(40);
        app.owner_tick();
        assert_eq!(app.armed_node, Some(button), "{host}");
        assert_rests(&mut app, &time, host);
    }
}

#[test]
fn a_finger_that_pans_within_the_wait_never_shows_the_look() {
    for (host, send) in HOSTS {
        let (mut app, _, point, count) = button_in_area();
        let time = Time::of(&mut app);
        let scrolled = app.scroll_area_ids()[0];
        send(&mut app, Started, 1, point);
        time.pass(99);
        assert_eq!(app.owner_tick().1, time.after(1), "{host}");
        assert_eq!(app.armed_node, None, "{host}");
        send(&mut app, Moved, 1, moved(point, 0.0, -40.0));
        assert!(app.interaction.scroll_offsets[&scrolled] > 0.0, "{host}");
        assert_eq!(app.armed_node, None, "{host}");
        time.pass(1);
        assert_eq!(app.owner_tick().1, None, "{host}");
        assert_eq!(app.armed_node, None, "{host}");
        send(&mut app, Ended, 1, moved(point, 0.0, -40.0));
        assert_eq!((app.armed_node, count.get()), (None, 0), "{host}");
        assert_rests(&mut app, &time, host);
    }
}

#[test]
fn a_short_tap_presses_at_the_lift_and_looks_pressed_for_a_moment() {
    for (host, send) in HOSTS {
        for (turn, tick) in TICKS {
            let name = format!("{host}, {turn}");
            let (mut app, button, point, count) = button_in_area();
            let time = Time::of(&mut app);
            send(&mut app, Started, 1, point);
            time.pass(30);
            send(&mut app, Ended, 1, point);
            assert_eq!((app.armed_node, count.get()), (Some(button), 1), "{name}");
            assert_eq!(app.hovered_node, None, "{name}");
            assert_eq!(tick(&mut app), time.after(100), "{name}");
            time.pass(99);
            tick(&mut app);
            assert_eq!(app.armed_node, Some(button), "{name}");
            time.pass(1);
            assert_eq!(tick(&mut app), None, "{name}");
            assert_eq!(app.armed_node, None, "{name}");
            assert_rests(&mut app, &time, &name);
        }
    }
}

#[test]
fn the_look_of_a_short_tap_ends_with_a_new_touch_and_with_the_window() {
    for (host, send) in HOSTS {
        let (mut app, button, point, _) = button_in_area();
        let time = Time::of(&mut app);
        for lost_focus in [false, true] {
            send(&mut app, Started, 1, point);
            send(&mut app, Ended, 1, point);
            assert_eq!(app.armed_node, Some(button), "{host}");
            if lost_focus {
                app.forget_fingers();
            } else {
                send(&mut app, Started, 2, EMPTY);
            }
            assert_eq!(app.armed_node, None, "{host}, {lost_focus}");
            send(&mut app, Cancelled, 2, EMPTY);
            assert_rests(&mut app, &time, host);
        }
    }
}

const EMPTY: Point = Point { x: 700.0, y: 500.0 };

#[test]
fn a_tap_that_ends_its_wait_otherwise_never_shows_the_look() {
    type End = fn(&mut WgpuApp, SendTouch, Point);
    let ends: [(&str, End); 4] = [
        ("cancelled", |app, send, point| {
            send(app, Cancelled, 1, point)
        }),
        ("second finger", |app, send, _| send(app, Started, 2, EMPTY)),
        ("lost focus", |app, _, _| app.forget_fingers()),
        ("replaced tree", |app, _, _| {
            let page = Mikui::new().child(area(Button::new("Delete")));
            *app.core.as_ref().unwrap().borrow_mut() = page;
            app.rebuild_scene_from_tree();
        }),
    ];
    for (host, send) in HOSTS {
        for (end, play) in ends {
            let name = format!("{end}, {host}");
            let (mut app, _, point, count) = button_in_area();
            let time = Time::of(&mut app);
            send(&mut app, Started, 1, point);
            time.pass(50);
            play(&mut app, send, point);
            time.pass(100);
            assert_eq!(app.owner_tick().1, None, "{name}");
            assert_eq!(app.armed_node, None, "{name}");
            send(&mut app, Ended, 1, point);
            assert_eq!((app.armed_node, count.get()), (None, 0), "{name}");
            assert_rests(&mut app, &time, &name);
        }
    }
}

/// A button whose press changes the page it is on, as `act` does.
fn button_that(act: fn(&mut Mikui)) -> (WgpuApp, NodeId, Point, Count) {
    let count = Count::default();
    let seen = Rc::clone(&count);
    let page: Rc<RefCell<Option<Rc<RefCell<Mikui>>>>> = Rc::default();
    let held = Rc::clone(&page);
    let app = app(area(Button::new("Add").on_press(move || {
        seen.set(seen.get() + 1);
        act(&mut held.borrow().as_ref().expect("a page").borrow_mut());
    })));
    *page.borrow_mut() = app.core.clone();
    let (button, point) = *controls(&app).last().expect("a button");
    (app, button, point, count)
}

#[test]
fn a_press_that_changes_the_page_keeps_the_look_and_one_that_replaces_it_not() {
    for (host, send) in HOSTS {
        let (mut app, button, point, count) = button_that(|page| page.tree_mut().mark_dirty());
        let time = Time::of(&mut app);
        send(&mut app, Started, 1, point);
        send(&mut app, Ended, 1, point);
        assert_eq!((app.armed_node, count.get()), (Some(button), 1), "{host}");
        time.pass(100);
        app.owner_tick();
        assert_eq!(app.armed_node, None, "{host}");
        assert_rests(&mut app, &time, host);

        let (mut app, _, point, count) =
            button_that(|page| *page = Mikui::new().child(area(Button::new("Delete"))));
        let time = Time::of(&mut app);
        send(&mut app, Started, 1, point);
        send(&mut app, Ended, 1, point);
        assert_eq!((app.armed_node, count.get()), (None, 1), "{host}");
        assert_rests(&mut app, &time, host);
    }
}

#[test]
fn a_mouse_that_presses_within_the_wait_keeps_its_own_look() {
    for (host, send) in HOSTS {
        let (mut app, pressed) = a_and_b(area(Button::new("In").on_press(|| {})));
        let all = controls(&app);
        let (inside, outside) = (all[0].1, all[1]);
        let time = Time::of(&mut app);
        send(&mut app, Started, 1, inside);
        mouse_to(&mut app, outside.1);
        mouse(&mut app, ElementState::Pressed);
        assert_eq!(app.armed_node, Some(outside.0), "{host}");
        time.pass(100);
        app.owner_tick();
        assert_eq!(app.armed_node, Some(outside.0), "{host}");
        mouse(&mut app, ElementState::Released);
        assert_eq!(*pressed.borrow(), ['A'], "{host}");
        assert_rests(&mut app, &time, host);
    }
}

#[test]
fn where_nothing_can_scroll_the_look_comes_at_once() {
    type Make = fn() -> WgpuApp;
    let fits: Make = || {
        app(ScrollArea::new()
            .class("w-48 h-72 shrink-0")
            .child(Button::new("Add").on_press(|| {})))
    };
    let none: Make = || app(Button::new("Add").on_press(|| {}));
    for (host, send) in HOSTS {
        for (name, make) in [("no area", none), ("content that fits", fits)] {
            let mut app = make();
            let time = Time::of(&mut app);
            let (button, point) = *controls(&app).last().expect("a button");
            send(&mut app, Started, 1, point);
            assert_eq!(app.armed_node, Some(button), "{name}, {host}");
            assert_eq!(app.owner_tick().1, None, "{name}, {host}");
            send(&mut app, Ended, 1, point);
            assert_eq!(app.armed_node, None, "{name}, {host}");
            assert_rests(&mut app, &time, name);
        }
    }
}

#[test]
fn the_look_waits_wherever_an_area_can_scroll() {
    type Make = fn() -> WgpuApp;
    let cases: [(&str, Make); 3] = [
        ("a fitting area inside one that scrolls", || {
            app(area(
                ScrollArea::new()
                    .class("w-40 h-36 shrink-0")
                    .child(Button::new("Add").on_press(|| {})),
            ))
        }),
        ("an area at its end", || {
            let button = Button::new("Add").class("shrink-0").on_press(|| {});
            let mut app = app(area(
                View::new()
                    .class("flex flex-col")
                    .child(View::new().class("h-141 shrink-0"))
                    .child(button),
            ));
            let scrolled = app.scroll_area_ids()[0];
            app.interaction.scroll_offsets.insert(scrolled, 10_000.0);
            app.rebuild_scene_from_tree();
            app
        }),
        ("an area that scrolls sideways", || {
            app(ScrollArea::new()
                .horizontal_scrollbar()
                .class("w-48 h-72 shrink-0")
                .child(
                    View::new()
                        .class("w-150 h-9 shrink-0")
                        .child(Button::new("Add").on_press(|| {})),
                ))
        }),
    ];
    for (host, send) in HOSTS {
        for (name, make) in cases {
            let mut app = make();
            let time = Time::of(&mut app);
            let (button, point) = *controls(&app).last().expect("a button");
            send(&mut app, Started, 1, point);
            assert_eq!(app.armed_node, None, "{name}, {host}");
            time.pass(100);
            app.owner_tick();
            assert_eq!(app.armed_node, Some(button), "{name}, {host}");
            assert_rests(&mut app, &time, name);
        }
    }
}

#[test]
fn a_second_finger_within_the_wait_does_not_drag_a_divider() {
    for (host, send) in HOSTS {
        let (mut app, _, point, count) = button_in_area();
        let divider = add_divider(&mut app);
        let time = Time::of(&mut app);
        send(&mut app, Started, 1, point);
        assert_eq!(app.armed_node, None, "{host}: it waits");
        send(&mut app, Started, 2, divider);
        assert!(app.resizable_input.press.is_none(), "{host}");
        time.pass(100);
        app.owner_tick();
        assert_eq!(app.armed_node, None, "{host}");
        send(&mut app, Ended, 1, point);
        send(&mut app, Ended, 2, divider);
        assert_eq!(count.get(), 0, "{host}");
        assert_rests(&mut app, &time, host);
    }
}

#[test]
fn escape_ends_the_look_until_the_finger_is_lifted() {
    for (host, send) in HOSTS {
        // Within the wait, and once the look is there.
        for rested in [30, 100] {
            let name = format!("{host}, after {rested} ms");
            let (mut app, button, point, count) = button_in_area();
            let time = Time::of(&mut app);
            send(&mut app, Started, 1, point);
            time.pass(rested);
            app.owner_tick();
            assert_eq!(app.armed_node.is_some(), rested == 100, "{name}");
            app.apply_escape_press();
            send(&mut app, Moved, 1, moved(point, 3.0, -3.0));
            assert_eq!(app.armed_node, None, "{name}: it trembles");
            time.pass(100);
            assert_eq!(app.owner_tick().1, None, "{name}");
            let armed = (app.armed_node, app.pointer.armed());
            assert_eq!(armed, (None, None), "{name}");
            send(&mut app, Ended, 1, point);
            assert_eq!((app.armed_node, count.get()), (None, 1), "{name}");
            // The next touch has its look again.
            send(&mut app, Started, 2, point);
            time.pass(100);
            app.owner_tick();
            assert_eq!(app.armed_node, Some(button), "{name}");
            assert_rests(&mut app, &time, &name);
        }
    }
}

#[test]
fn a_short_tap_looks_pressed_also_when_a_mouse_clicked_meanwhile() {
    for (host, send) in HOSTS {
        let (mut app, pressed) = a_and_b(area(Button::new("In").on_press(|| {})));
        let all = controls(&app);
        let (inside, outside) = (all[0], all[1].1);
        let time = Time::of(&mut app);
        send(&mut app, Started, 1, inside.1);
        mouse_to(&mut app, outside);
        mouse(&mut app, ElementState::Pressed);
        mouse(&mut app, ElementState::Released);
        assert_eq!(*pressed.borrow(), ['A'], "{host}");
        send(&mut app, Ended, 1, inside.1);
        assert_eq!(app.armed_node, Some(inside.0), "{host}");
        time.pass(100);
        app.owner_tick();
        assert_eq!(app.armed_node, None, "{host}");
        assert_rests(&mut app, &time, host);
    }
}

#[test]
fn nothing_waits_where_no_look_can_show() {
    for (host, send) in HOSTS {
        let (checked, check) = counter();
        let mut checkbox = app(area(Checkbox::new().on_change(move |_| check())));
        let on_checkbox = controls(&checkbox).last().expect("a checkbox").1;
        let (mut blank, _, _, pressed) = button_in_area();
        let area = blank.scroll_area_ids()[0];
        let on_blank = blank.scroll_viewports[&area].rect.center();
        for (name, app, point, count, presses) in [
            ("checkbox", &mut checkbox, on_checkbox, checked, 1),
            ("blank", &mut blank, on_blank, pressed, 0),
        ] {
            let time = Time::of(app);
            send(app, Started, 1, point);
            assert_eq!(app.owner_tick().1, None, "{name}, {host}: down");
            send(app, Ended, 1, point);
            assert_eq!(app.owner_tick().1, None, "{name}, {host}: lifted");
            assert_eq!((app.armed_node, count.get()), (None, presses), "{name}");
            assert_rests(app, &time, name);
        }
    }
}
