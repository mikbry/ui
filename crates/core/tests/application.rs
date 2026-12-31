//! `Application` and `Window` on the test platform (#1238).

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use mikui_core::application::{Application, EventContext, RunningWindow, Window};
use mikui_core::components::{Button, Component, ScrollArea, Text, TextField, View};
use mikui_core::error::MikuiError;
use mikui_core::geometry::{Rect, Size};
use mikui_core::input::InputEvent;
use mikui_core::platform::{
    ApplicationState, CursorKind, Menu, MenuItemId, Platform, PlatformError, PlatformEvent,
    ShareRequest, TestPlatform, TimerToken, WakeHandle, WindowId, WindowOptions,
};
use mikui_core::state::{State, StateError};
use mikui_core::theme::ThemeMode;
use mikui_runtime::{NodeId, NodeKind};

fn form() -> Window {
    Window::new().child(
        View::new()
            .child(TextField::new("start"))
            .child(ScrollArea::new().child(Text::new("row"))),
    )
}

fn input(window: WindowId) -> PlatformEvent {
    PlatformEvent::Input {
        window,
        event: InputEvent::Focus,
    }
}

fn menu() -> PlatformEvent {
    PlatformEvent::Menu(MenuItemId::new(1))
}

fn find(window: &RunningWindow, wanted: fn(&NodeKind) -> bool) -> NodeId {
    let mut queue = vec![window.tree.root()];
    while let Some(id) = queue.pop() {
        let node = window.tree.get(id).expect("live node");
        if wanted(&node.kind) {
            return id;
        }
        queue.extend(&node.children);
    }
    panic!("no such node");
}

fn field(window: &RunningWindow) -> NodeId {
    find(window, |kind| matches!(kind, NodeKind::TextField(_)))
}

fn area(window: &RunningWindow) -> NodeId {
    find(window, |kind| matches!(kind, NodeKind::ScrollArea(_)))
}

/// Focus, scroll offset and field value.
fn state(window: &RunningWindow) -> (Option<NodeId>, Option<f32>, String) {
    let value = match &window.tree.get(field(window)).expect("field").kind {
        NodeKind::TextField(props) => props.value.clone(),
        other => panic!("not a field: {other:?}"),
    };
    (
        window.interaction.focused(&window.tree),
        window.interaction.scroll_offset(&window.tree, area(window)),
        value,
    )
}

#[test]
fn two_windows_keep_their_own_window_state() {
    let (first, second) = (WindowId::new(1), WindowId::new(2));
    let mut platform = TestPlatform::new();
    platform.push_event(input(first));
    platform.push_event(menu());

    let seen = Rc::new(RefCell::new(Vec::new()));
    let log = Rc::clone(&seen);
    Application::new()
        .window(form().title("one"))
        .window(form().title("two"))
        .run_on(&mut platform, move |mut cx: EventContext<'_>| {
            match cx.event {
                PlatformEvent::Input { .. } => {
                    assert!(cx.windows.get_mut(second).is_none(), "named window only");
                    let window = cx.windows.current().expect("named window");
                    assert_eq!(window.id(), first);
                    let (field, area) = (field(window), area(window));
                    window.interaction.focused_node = Some(field);
                    window.interaction.scroll_offsets.insert(area, 40.0);
                    assert!(window.tree.set_text_field_value(field, "edited", 6, None));
                }
                PlatformEvent::Menu(_) => {
                    assert!(cx.windows.current().is_none());
                    for id in cx.shared.window_ids().to_vec() {
                        let window = cx.windows.get_mut(id).expect("open");
                        log.borrow_mut().push((
                            window.options().title.clone(),
                            field(window),
                            state(window),
                        ));
                    }
                }
                _ => {}
            }
        })
        .expect("run");

    let seen = seen.borrow();
    let [one, two] = seen.as_slice() else {
        panic!("two windows: {seen:?}");
    };
    assert_eq!(one.1, two.1, "built the same way, so the ids are equal");
    assert_eq!(one.0, "one");
    assert_eq!(one.2, (Some(one.1), Some(40.0), "edited".to_string()));
    assert_eq!(two.0, "two");
    assert_eq!(two.2, (None, None, "start".to_string()));
}

#[test]
fn two_windows_share_the_application_state() {
    let (first, second) = (WindowId::new(1), WindowId::new(2));
    let mut platform = TestPlatform::new();
    platform.push_event(input(first));
    platform.push_event(input(second));

    let read = Rc::new(Cell::new(None));
    let log = Rc::clone(&read);
    let app = Application::new().window(form()).window(form());
    assert_eq!(app.shared().appearance(), ThemeMode::System);
    app.run_on(&mut platform, move |mut cx| {
        let Some(id) = cx.windows.current().map(|window| window.id()) else {
            return;
        };
        if id == first {
            cx.shared.set_appearance(ThemeMode::Dark);
        } else {
            log.set(Some(cx.shared.appearance()));
        }
    })
    .expect("run");
    assert_eq!(read.get(), Some(ThemeMode::Dark));
}

#[test]
fn closing_one_window_leaves_the_other_and_the_last_close_ends_the_loop() {
    let (first, second) = (WindowId::new(1), WindowId::new(2));
    let mut platform = TestPlatform::new();
    platform.push_event(PlatformEvent::CloseRequested(first));
    platform.push_event(input(first));
    platform.push_event(input(second));
    platform.push_event(PlatformEvent::CloseRequested(second));
    platform.push_event(menu());

    let seen = Rc::new(RefCell::new(Vec::new()));
    let log = Rc::clone(&seen);
    Application::new()
        .window(form())
        .window(form())
        .run_on(&mut platform, move |mut cx| {
            let current = cx.windows.current().map(|window| window.id());
            log.borrow_mut()
                .push((cx.event.clone(), current, cx.shared.window_ids().to_vec()));
        })
        .expect("run");

    assert_eq!(
        *seen.borrow(),
        vec![
            (PlatformEvent::Started, None, vec![first, second]),
            (
                PlatformEvent::CloseRequested(first),
                Some(first),
                vec![first, second]
            ),
            (input(second), Some(second), vec![second]),
            (
                PlatformEvent::CloseRequested(second),
                Some(second),
                vec![second]
            ),
        ],
    );
    assert_eq!(platform.window_count(), 0);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_wake_from_another_thread_arrives_once() {
    let mut platform = TestPlatform::new();
    let wakes = Rc::new(Cell::new(0));
    let count = Rc::clone(&wakes);
    let app = Application::new().window(form());
    assert!(app.shared().wake_handle().is_none());
    app.run_on(&mut platform, move |cx| match cx.event {
        PlatformEvent::Started => {
            let wake = cx.shared.wake_handle().expect("running").clone();
            std::thread::spawn(move || {
                wake.wake().expect("loop alive");
                wake.wake().expect("loop alive");
            })
            .join()
            .expect("thread");
        }
        PlatformEvent::Wake => count.set(count.get() + 1),
        _ => {}
    })
    .expect("run");
    assert_eq!(wakes.get(), 1);
}

/// The test platform, with a `create_window` that fails after `left` windows.
struct Limited {
    inner: TestPlatform,
    left: usize,
}

impl Platform for Limited {
    fn create_window(&mut self, options: &WindowOptions) -> Result<WindowId, PlatformError> {
        if self.left == 0 {
            return Err(PlatformError::Failed("no more windows".into()));
        }
        self.left -= 1;
        self.inner.create_window(options)
    }

    fn close_window(&mut self, id: WindowId) {
        self.inner.close_window(id);
    }

    fn run(&mut self, mut app: ApplicationState) -> Result<(), PlatformError> {
        assert!(app.deliver(self, PlatformEvent::Started).is_break());
        Ok(())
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

    fn set_ime_area(&mut self, id: WindowId, caret: Rect, enabled: bool) {
        self.inner.set_ime_area(id, caret, enabled);
    }

    fn set_cursor(&mut self, id: WindowId, cursor: CursorKind) {
        self.inner.set_cursor(id, cursor);
    }

    fn set_timer(&mut self, delay: Duration, token: TimerToken) {
        self.inner.set_timer(delay, token);
    }

    fn set_menu(&mut self, id: Option<WindowId>, menu: &Menu) {
        self.inner.set_menu(id, menu);
    }

    fn share(&mut self, request: &ShareRequest) -> Result<(), PlatformError> {
        self.inner.share(request)
    }
}

#[test]
fn a_window_that_cannot_be_created_returns_the_error_and_leaves_none_open() {
    let mut platform = Limited {
        inner: TestPlatform::new(),
        left: 1,
    };
    let error = Application::new()
        .window(form())
        .window(form())
        .run_on(&mut platform, |_| panic!("the handler must not run"))
        .expect_err("the second window fails");
    assert!(
        matches!(
            &error,
            MikuiError::Platform(PlatformError::Failed(why)) if why == "no more windows"
        ),
        "{error}"
    );
    assert_eq!(platform.inner.window_count(), 0);
}

struct Dropped(Rc<Cell<bool>>);

impl Drop for Dropped {
    fn drop(&mut self) {
        self.0.set(true);
    }
}

#[test]
fn a_window_holding_the_last_clone_closes_inside_its_own_event() {
    let dropped = Rc::new(Cell::new(false));
    let held = Dropped(Rc::clone(&dropped));
    let mut platform = TestPlatform::new();
    platform.push_event(PlatformEvent::CloseRequested(WindowId::new(1)));
    platform.push_event(menu());

    let observed = Rc::clone(&dropped);
    let checked = Rc::new(Cell::new(false));
    let check = Rc::clone(&checked);
    Application::new()
        .window(Window::new().child(Button::new("Hold").on_press(move || {
            let _ = &held;
        })))
        .window(form())
        .run_on(&mut platform, move |cx| match cx.event {
            PlatformEvent::CloseRequested(_) => assert!(!observed.get()),
            PlatformEvent::Menu(_) => {
                assert!(observed.get(), "dropped when its window closed");
                check.set(true);
            }
            _ => {}
        })
        .expect("run");
    assert!(checked.get());
}

struct Unregistered;
impl Component for Unregistered {}

#[test]
fn an_unregistered_component_is_an_error_before_anything_opens() {
    let mut platform = TestPlatform::new();
    let result = Application::new()
        .window(form())
        .window(Window::new().child(View::new().child(Unregistered)))
        .run_on(&mut platform, |_| panic!("the handler must not run"));
    assert!(matches!(result, Err(MikuiError::Initialization(_))));
    assert_eq!(platform.window_count(), 0);
}

#[test]
fn an_application_without_a_window_is_an_error() {
    let mut platform = TestPlatform::new();
    let result = Application::new().run_on(&mut platform, |_| {});
    assert!(matches!(result, Err(MikuiError::Initialization(_))));
}

#[test]
fn the_single_window_helper_states_the_count() {
    let count_error = |app: Application| match app.into_single_window() {
        Ok(_) => panic!("not one window"),
        Err(error) => error.to_string(),
    };
    assert!(count_error(Application::new()).contains("has 0"));
    let two = Application::new().window(form()).window(form());
    assert!(count_error(two).contains("has 2"));

    let size = Size::new(320.0, 200.0);
    let (options, core) = Application::new()
        .window(form().title("Only").size(size))
        .into_single_window()
        .expect("one window");
    assert_eq!(options.title, "Only");
    assert_eq!(options.size, Some(size));
    assert_eq!(core.children_len(), 1);
}

#[test]
fn a_failed_start_frees_the_application_states_after_the_windows() {
    struct ReadsOnDrop(State<u8>, Rc<Cell<Option<u8>>>);
    impl Drop for ReadsOnDrop {
        fn drop(&mut self) {
            self.1.set(self.0.try_get().ok());
        }
    }
    let app = Application::new();
    let state = app.state(7);
    let read = Rc::new(Cell::new(None));
    let probe = ReadsOnDrop(state, Rc::clone(&read));
    let mut platform = Limited {
        inner: TestPlatform::new(),
        left: 1,
    };
    app.window(Window::new().child(Button::new("first").on_press(move || {
        let _ = &probe;
    })))
    .window(form())
    .run_on(&mut platform, |_| {})
    .expect_err("the second window fails");

    assert_eq!(
        read.get(),
        Some(7),
        "the first window closed before the states"
    );
    assert_eq!(state.try_get(), Err(StateError::Closed));
}

#[test]
fn the_appearance_is_the_systems_until_the_application_chooses() {
    for (application, expected) in [
        (Application::new(), ThemeMode::System),
        (
            Application::new().appearance(ThemeMode::Light),
            ThemeMode::Light,
        ),
    ] {
        let mut platform = TestPlatform::new();
        platform.push_event(PlatformEvent::CloseRequested(WindowId::new(1)));
        let seen = Rc::new(Cell::new(None));
        let told = Rc::clone(&seen);
        application
            .window(Window::new())
            .run_on(&mut platform, move |context| {
                told.set(Some(context.shared.appearance()));
            })
            .expect("run");
        assert_eq!(seen.get(), Some(expected));
    }
}
