//! A view of the window host runs at most once for a frame, however often the
//! loop wakes.

use std::cell::Cell;
use std::time::Duration;

use super::*;
use mikui_core::application::Window;
use mikui_core::components::Text;
use mikui_core::platform::{
    ApplicationState, CursorKind, Menu, PlatformError, ShareRequest, WakeHandle, WindowOptions,
};

/// Far later than anything the host sets.
const END: TimerToken = TimerToken::new(100);

/// A [`TestPlatform`] that loses the redraws the host asks for, and holds its
/// timer for waiting views back: the test says when that time has passed, as
/// the test loop would jump to it at once.
struct Losing<'a> {
    inner: &'a mut dyn Platform,
    patience: &'a Cell<Option<Duration>>,
}

impl Platform for Losing<'_> {
    fn create_window(&mut self, options: &WindowOptions) -> Result<WindowId, PlatformError> {
        self.inner.create_window(options)
    }
    fn close_window(&mut self, id: WindowId) {
        self.inner.close_window(id);
    }
    fn run(&mut self, app: ApplicationState) -> Result<(), PlatformError> {
        self.inner.run(app)
    }
    fn wake_handle(&self) -> WakeHandle {
        self.inner.wake_handle()
    }
    fn clipboard_read(&mut self, done: Box<dyn FnOnce(Result<String, PlatformError>)>) {
        self.inner.clipboard_read(done);
    }
    fn clipboard_write(&mut self, text: &str, done: Box<dyn FnOnce(Result<(), PlatformError>)>) {
        self.inner.clipboard_write(text, done);
    }
    fn set_ime_area(&mut self, id: WindowId, caret: mikui_core::geometry::Rect, on: bool) {
        self.inner.set_ime_area(id, caret, on);
    }
    fn set_cursor(&mut self, id: WindowId, cursor: CursorKind) {
        self.inner.set_cursor(id, cursor);
    }
    fn set_timer(&mut self, delay: Duration, token: TimerToken) {
        if token == VIEWS {
            self.patience.set(Some(delay));
        } else {
            self.inner.set_timer(delay, token);
        }
    }
    fn set_menu(&mut self, id: Option<WindowId>, menu: &Menu) {
        self.inner.set_menu(id, menu);
    }
    fn share(&mut self, request: &ShareRequest) -> Result<(), PlatformError> {
        self.inner.share(request)
    }
    fn request_redraw(&mut self, _: WindowId) {}
}

#[derive(Default)]
struct Seen {
    wakes: Cell<u32>,
    redraws: Cell<u32>,
    runs: Cell<u32>,
    shown: Cell<u32>,
    written: Cell<u32>,
}

fn shown(window: &RunningWindow) -> u32 {
    let text = window.tree.nodes().find_map(|node| match &node.kind {
        NodeKind::Text(text) => text.content.parse().ok(),
        _ => None,
    });
    text.expect("a number")
}

/// Change a state after each of the first `changes` wakes. With `every`, a
/// redraw is served after that many wakes; without, none ever is, and the
/// host's timer fires once the changes are over.
fn run(changes: u32, every: Option<u32>) -> Rc<Seen> {
    let seen = Rc::new(Seen::default());
    let application = Application::new();
    let value = application.state(0_u32);
    let runs = Rc::clone(&seen);
    let window = Window::new().view(move |_| {
        runs.runs.set(runs.runs.get() + 1);
        Text::new(value.get().to_string())
    });
    let mut shell = Shell::new().expect("a host");
    let cell = RefCell::new(Shared::default());
    let noted = Rc::clone(&seen);
    let patience = Cell::new(None);
    application
        .window(window)
        .run_on(&mut TestPlatform::new(), move |mut context| {
            let id = context.shared.window_ids()[0];
            let window = context.windows.get_mut(id).expect("open");
            match context.event {
                PlatformEvent::Started => value.set(1),
                PlatformEvent::Wake => {
                    let wakes = noted.wakes.get() + 1;
                    noted.wakes.set(wakes);
                    if wakes < changes {
                        value.update(|value| *value += 1);
                    }
                    if every.is_some_and(|every| wakes % every == 0) {
                        context.platform.request_redraw(id);
                    }
                    if wakes == changes && every.is_none() {
                        let delay = patience.get().expect("the host set a timer");
                        assert_eq!(delay, Duration::from_millis(250));
                        context.platform.set_timer(delay, VIEWS);
                        context.platform.set_timer(Duration::from_secs(10), END);
                    }
                }
                PlatformEvent::Redraw(_) => {
                    noted.redraws.set(noted.redraws.get() + 1);
                    if noted.wakes.get() == changes {
                        context.platform.set_timer(Duration::from_secs(10), END);
                    } else {
                        // Changes go on, also right after a frame.
                        value.update(|value| *value += 1);
                    }
                }
                PlatformEvent::Timer(END) => {
                    noted.shown.set(shown(window));
                    noted.written.set(value.get());
                }
                _ => {}
            }
            let mut losing = Losing {
                inner: context.platform,
                patience: &patience,
            };
            shell.handle(
                &mut EventContext {
                    platform: &mut losing,
                    shared: context.shared,
                    event: context.event,
                    windows: context.windows,
                },
                &cell,
            );
        })
        .expect("run");
    seen
}

#[test]
fn a_thousand_wakes_run_the_view_once_for_each_frame() {
    let seen = run(1000, Some(100));
    assert_eq!(seen.wakes.get(), 1000);
    assert_eq!(seen.redraws.get(), 10);
    // Besides the run that opened the window.
    let runs = seen.runs.get() - 1;
    assert!(runs <= seen.redraws.get() + 1, "{runs} runs");
    assert!(seen.written.get() >= 1000);
    assert_eq!(seen.shown.get(), seen.written.get());
}

#[test]
fn a_redraw_that_never_comes_still_shows_the_last_value() {
    let seen = run(50, None);
    assert_eq!(seen.redraws.get(), 0);
    assert_eq!(seen.shown.get(), 50);
    // Besides the run that opened the window: the first wake and the timer's.
    assert_eq!(seen.runs.get() - 1, 2);
    // One wake for the timer, and then the idle window gets none.
    assert_eq!(seen.wakes.get(), 51);
}
