//! When the UIKit window draws, on a loop and a window that only record.

use std::cell::Cell;
use std::time::Duration;

use mikui_core::application::Window;
use mikui_core::components::{Button, ScrollArea, Text, View};

use super::*;
use crate::platform::{Touch, TouchPhase};
use crate::uikit_platform::{touch, Turn};

const PHONE: ([u32; 2], f64) = ([1179, 2556], 3.0);

struct FakeWindow {
    surface: Cell<([u32; 2], f64)>,
    foreground: Cell<bool>,
    dark: Cell<bool>,
    redraw: Cell<bool>,
    touches: RefCell<Vec<Touch>>,
    wake_at: Cell<Option<Instant>>,
}

impl FakeWindow {
    fn shown() -> &'static Self {
        Box::leak(Box::new(Self {
            surface: Cell::new(PHONE),
            foreground: Cell::new(true),
            dark: Cell::new(false),
            redraw: Cell::new(true),
            touches: RefCell::default(),
            wake_at: Cell::new(None),
        }))
    }
}

impl UiWindow for FakeWindow {
    fn surface(&self) -> ([u32; 2], f64) {
        self.surface.get()
    }
    fn is_foreground(&self) -> bool {
        self.foreground.get()
    }
    fn prefers_dark(&self) -> bool {
        self.dark.get()
    }
    fn take_redraw_request(&self) -> bool {
        self.redraw.replace(false)
    }
    fn take_touches(&self) -> Vec<Touch> {
        self.touches.take()
    }
    fn wake_at(&self, at: Option<Instant>) {
        self.wake_at.set(at);
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Frame {
    size: [u32; 2],
    viewport: Size,
    dark: bool,
    /// Whether a control looks pressed.
    pressed: bool,
}

thread_local! {
    static FRAMES: RefCell<Vec<Frame>> = const { RefCell::new(Vec::new()) };
    static OUTCOME: Cell<RenderOutcome> = const { Cell::new(RenderOutcome::Drawn) };
    static FAILURE: RefCell<Option<String>> = const { RefCell::new(None) };
    static TURN: RefCell<Option<Turn<FakeWindow>>> = const { RefCell::new(None) };
}

#[derive(Default)]
struct Recorder;

impl Painter<FakeWindow> for Recorder {
    fn paint(
        &mut self,
        app: &WgpuApp,
        _: &'static FakeWindow,
        size: [u32; 2],
    ) -> Result<RenderOutcome, MikuiError> {
        FRAMES.with_borrow_mut(|frames| {
            frames.push(Frame {
                size,
                viewport: app.scene().viewport,
                dark: *app.theme() == crate::theme::WgpuTheme::dark(),
                pressed: app.armed_node.is_some(),
            });
        });
        Ok(OUTCOME.get())
    }
    fn watch_device(&mut self, _: &WgpuApp, _: bool) -> bool {
        false
    }
    fn take_failure(&mut self) -> Option<String> {
        None
    }
}

/// The loop: it takes a turn when it is signalled, or its one timer is due.
struct Loop {
    window: &'static FakeWindow,
    signalled: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Loop {
    fn start(application: Application) -> Self {
        let window = FakeWindow::shown();
        let signalled = std::sync::Arc::<std::sync::atomic::AtomicBool>::default();
        let signal = std::sync::Arc::clone(&signalled);
        let platform = UIKitPlatform::new(
            move || signal.store(true, std::sync::atomic::Ordering::SeqCst),
            Box::new(|turn| TURN.set(Some(turn))),
            |error| FAILURE.set(Some(error.to_string())),
        );
        run_with::<_, Recorder>(application, None, platform).expect("run");
        let started = Self { window, signalled };
        started.turn();
        started
    }

    fn turn(&self) {
        let mut turn = TURN.take().expect("launched");
        turn(self.window);
        TURN.set(Some(turn));
    }

    /// Serve the loop until it sleeps with nothing due for `rest`. Returns the
    /// frames drawn and the turns taken.
    fn settle(&self, rest: Duration) -> (Vec<Frame>, usize) {
        let end = Instant::now() + rest;
        let mut turns = 0;
        loop {
            let now = Instant::now();
            let due = self.window.wake_at.get().is_some_and(|at| at <= now);
            let signalled = self
                .signalled
                .swap(false, std::sync::atomic::Ordering::SeqCst);
            if signalled || due {
                self.turn();
                turns += 1;
                assert!(turns < 200, "the loop spins");
            } else if now >= end {
                return (FRAMES.take(), turns);
            } else {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }

    /// What the system does for a change: ask for a frame and wake the loop.
    fn change(&self) {
        self.window.redraw.set(true);
        self.turn();
    }
}

const REST: Duration = Duration::from_millis(30);

fn hello() -> Application {
    Application::new().window(Window::new().child(Text::new("hello")))
}

#[test]
fn the_first_frame_has_the_size_in_points_and_an_idle_app_asks_for_no_more() {
    let ui = Loop::start(hello());
    let (frames, _) = ui.settle(REST);
    assert!(!frames.is_empty());
    assert_eq!(frames[0].size, PHONE.0);
    assert_eq!(frames[0].viewport, Size::new(393.0, 852.0));

    let (frames, turns) = ui.settle(Duration::from_millis(300));
    assert_eq!((frames.len(), turns), (0, 0));
    assert_eq!(ui.window.wake_at.get(), None);
}

#[test]
fn a_rotation_and_a_dark_system_are_in_the_next_frame() {
    let ui = Loop::start(hello());
    ui.settle(REST);

    ui.window.surface.set(([2556, 1179], 3.0));
    ui.change();
    let (frames, _) = ui.settle(REST);
    assert_eq!(frames[0].viewport, Size::new(852.0, 393.0));
    assert!(!frames[0].dark);

    ui.window.dark.set(true);
    ui.change();
    let (frames, _) = ui.settle(REST);
    assert!(frames[0].dark);
}

#[test]
fn nothing_is_drawn_in_the_background_and_the_return_draws() {
    let ui = Loop::start(hello());
    ui.settle(REST);

    ui.window.foreground.set(false);
    ui.change();
    let (frames, turns) = ui.settle(REST);
    assert_eq!((frames.len(), turns), (0, 0));

    ui.window.foreground.set(true);
    ui.change();
    assert!(!ui.settle(REST).0.is_empty());
}

#[test]
fn a_frame_that_was_skipped_is_tried_again() {
    OUTCOME.set(RenderOutcome::Skipped);
    let ui = Loop::start(hello());
    assert!(!FRAMES.take().is_empty());
    OUTCOME.set(RenderOutcome::Drawn);
    assert!(!ui.settle(Duration::from_millis(300)).0.is_empty());
    assert_eq!(ui.settle(REST).0.len(), 0);
}

/// The screen can still show the frame from before the application left.
#[test]
fn a_frame_skipped_on_the_return_to_the_foreground_is_tried_again() {
    let ui = Loop::start(hello());
    ui.settle(REST);
    ui.window.foreground.set(false);
    ui.change();
    ui.settle(REST);

    OUTCOME.set(RenderOutcome::Skipped);
    ui.window.foreground.set(true);
    ui.change();
    assert!(!FRAMES.take().is_empty());
    OUTCOME.set(RenderOutcome::Drawn);
    assert!(!ui.settle(Duration::from_millis(300)).0.is_empty());
    assert_eq!(ui.settle(REST).0.len(), 0);
}

#[test]
fn a_state_that_changes_draws_a_frame() {
    let kept = Rc::new(RefCell::new(None));
    let given = Rc::clone(&kept);
    let ui = Loop::start(Application::new().window(Window::new().view(
        move |cx: mikui_core::application::Cx| {
            let count = cx.state(|| 0);
            *given.borrow_mut() = Some(count);
            Text::new(format!("{}", count.get()))
        },
    )));
    ui.settle(REST);
    let count = (*kept.borrow()).expect("the view ran");
    count.set(1);
    assert!(!ui.settle(REST).0.is_empty());
}

#[test]
fn a_second_window_is_refused_with_its_reason() {
    Loop::start(hello().window(Window::new().child(Text::new("two"))));
    let failure = FAILURE.take().expect("a failure");
    assert!(failure.contains("one window"), "{failure}");
}

/// The view of the counter example, with its button at the top left.
fn counting(kept: Rc<Cell<i32>>) -> Application {
    Application::new().window(Window::new().view(move |cx: mikui_core::application::Cx| {
        let count = cx.state(|| 0);
        kept.set(count.get());
        Button::new(format!("{}", count.get()))
            .class("w-96")
            .on_press(move || count.set(count.get() + 1))
    }))
}

#[test]
fn a_finger_presses_a_button_and_its_look_and_its_effect_are_drawn() {
    let count = Rc::new(Cell::new(0));
    let ui = Loop::start(counting(Rc::clone(&count)));
    ui.settle(REST);
    let middle = [100.0, 18.0];
    for taps in 1..=2 {
        ui.window
            .touches
            .replace(vec![touch(7, TouchPhase::Started, middle)]);
        ui.turn();
        assert!(!ui.settle(REST).0.is_empty(), "it looks pressed");
        assert_eq!(count.get(), taps - 1);
        ui.window
            .touches
            .replace(vec![touch(7, TouchPhase::Ended, middle)]);
        ui.turn();
        assert!(!ui.settle(REST).0.is_empty());
        assert_eq!(count.get(), taps);
    }
    // Both ends of a quick tap in one turn, then a finger the system took.
    let quick = [TouchPhase::Started, TouchPhase::Ended];
    let taken = [TouchPhase::Started, TouchPhase::Cancelled];
    for phases in [quick, taken] {
        let touches = phases.map(|phase| touch(7, phase, middle));
        ui.window.touches.replace(touches.to_vec());
        ui.turn();
        ui.settle(REST);
        assert_eq!(count.get(), 3);
    }
}

/// [`counting`] with its button inside a Scroll Area that scrolls.
fn counting_in_area(kept: Rc<Cell<i32>>) -> Application {
    Application::new().window(Window::new().view(move |cx: mikui_core::application::Cx| {
        let count = cx.state(|| 0);
        kept.set(count.get());
        let button = Button::new(format!("{}", count.get()))
            .class("w-96")
            .on_press(move || count.set(count.get() + 1));
        ScrollArea::new()
            .class("w-full h-72 shrink-0")
            .child(View::new().class("h-150 shrink-0").child(button))
    }))
}

/// The loop wakes itself for the look: nobody here calls its tick.
#[test]
fn a_finger_where_a_scroll_can_start_gets_its_look_from_the_loop() {
    let count = Rc::new(Cell::new(0));
    let ui = Loop::start(counting_in_area(Rc::clone(&count)));
    ui.settle(REST);
    let middle = [100.0, 18.0];
    // Longer than the wait, and than the look after a tap.
    let rest = Duration::from_millis(200);
    let play = |phases: &[TouchPhase]| {
        let touches = phases.iter().map(|&phase| touch(7, phase, middle));
        ui.window.touches.replace(touches.collect());
        ui.turn();
        ui.settle(rest).0
    };

    let frames = play(&[TouchPhase::Started]);
    assert!(frames.last().is_some_and(|frame| frame.pressed), "held");
    let frames = play(&[TouchPhase::Ended]);
    assert!(frames.last().is_some_and(|frame| !frame.pressed));
    assert_eq!(count.get(), 1);

    let frames = play(&[TouchPhase::Started, TouchPhase::Ended]);
    assert_eq!(count.get(), 2);
    assert!(frames.iter().any(|frame| frame.pressed), "a short tap");
    assert!(frames.last().is_some_and(|frame| !frame.pressed));
    // The style's own transition can outlast the look.
    ui.settle(rest);
    assert_eq!(ui.settle(rest), (Vec::new(), 0));
    assert_eq!(ui.window.wake_at.get(), None);
}

#[test]
fn a_finger_presses_nothing_while_another_is_down() {
    let count = Rc::new(Cell::new(0));
    let ui = Loop::start(counting(Rc::clone(&count)));
    ui.settle(REST);
    let (button, empty) = ([100.0, 18.0], [100.0, 600.0]);
    let play = |touches: &[Touch]| {
        ui.window.touches.replace(touches.to_vec());
        ui.turn();
        ui.settle(REST);
    };
    play(&[
        touch(1, TouchPhase::Started, empty),
        touch(2, TouchPhase::Started, empty),
        touch(1, TouchPhase::Ended, empty),
    ]);
    let tap = [TouchPhase::Started, TouchPhase::Ended].map(|phase| touch(3, phase, button));
    play(&tap);
    assert_eq!(count.get(), 0);
    play(&[touch(2, TouchPhase::Ended, empty)]);
    play(&tap);
    assert_eq!(count.get(), 1);
}

#[test]
fn a_finger_that_was_down_when_the_window_left_is_forgotten() {
    let count = Rc::new(Cell::new(0));
    let ui = Loop::start(counting(Rc::clone(&count)));
    ui.settle(REST);
    let play = |touches: &[Touch]| {
        ui.window.touches.replace(touches.to_vec());
        ui.turn();
        ui.settle(REST);
    };
    play(&[touch(1, TouchPhase::Started, [100.0, 600.0])]);
    for foreground in [false, true] {
        ui.window.foreground.set(foreground);
        ui.change();
        ui.settle(REST);
    }
    play(&[TouchPhase::Started, TouchPhase::Ended].map(|phase| touch(2, phase, [100.0, 18.0])));
    assert_eq!(count.get(), 1);
}

/// A touch is in points, and a Toast reads it with the scale of its last frame.
#[test]
fn a_finger_on_a_toast_meets_it_at_the_scale_of_a_phone() {
    use mikui_core::components::{LowerToTree, ToastPlacement, ToastViewport};
    use mikui_core::headless::toast::{ToastTarget, ToastVariant};

    let platform = UIKitPlatform::<FakeWindow>::new(|| {}, Box::new(|_| {}), |_| {});
    let shared = platform.shared();
    shared.borrow_mut().window = Some(FakeWindow::shown());
    let mut host = UIKitHost::<_, Recorder>::new(Rc::clone(&shared)).expect("a host");
    let count = Rc::new(Cell::new(0));
    let mount = {
        let core = Rc::clone(host.app.borrow().core().expect("a tree"));
        let mut core = core.borrow_mut();
        let registry = core.registry().clone();
        let tree = core.tree_mut();
        let root = tree.root();
        let presses = Rc::clone(&count);
        Button::new("Add")
            .on_press(move || presses.set(presses.get() + 1))
            .lower_to_tree(tree, root, &registry)
            .expect("a button");
        ToastViewport::new(ToastPlacement::BottomRight)
            .lower_to_tree(tree, root, &registry)
            .expect("a place for Toasts")
    };
    host.redraw().expect("a frame");
    let id = host
        .app
        .borrow_mut()
        .push_toast(mount, ToastVariant::Info, "Saved", None)
        .expect("a Toast");
    host.redraw().expect("a frame");

    let close = {
        let app = host.app.borrow();
        let stack = app.toast_stack(mount).expect("a stack");
        let mut regions = stack.layout().hit_regions.iter();
        let region = regions.find(|hit| hit.target == ToastTarget::Dismiss(id));
        region.expect("a close control").rect.center()
    };
    // Past a third of the view: read with the wrong scale it is elsewhere.
    assert!(close.y > 800.0, "{close:?}");
    let mut tap = |at: [f64; 2]| {
        shared.borrow_mut().touches = [TouchPhase::Started, TouchPhase::Ended]
            .map(|phase| touch(1, phase, at))
            .to_vec();
        let window = WindowId::new(1);
        host.event(window, &PlatformEvent::Native(window), &mut false)
            .expect("touches");
        host.redraw().expect("a frame");
        let app = host.app.borrow();
        let left = app.toast_stack(mount);
        left.map_or(0, |stack| stack.stack().active().len())
    };
    assert_eq!(tap([20.0, 18.0]), 1);
    assert_eq!(count.get(), 1);
    assert_eq!(tap([f64::from(close.x), f64::from(close.y)]), 0);
    assert_eq!(count.get(), 1);
}
