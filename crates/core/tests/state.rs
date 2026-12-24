//! States and their owners (ADR 0026).

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use mikui_core::application::{Application, Window};
use mikui_core::components::Button;
use mikui_core::error::MikuiError;
use mikui_core::platform::{PlatformEvent, TestPlatform, WindowId};
use mikui_core::state::{Engine, State, StateError, StateId, TaskError};

/// Writes its name to the log when dropped. It is neither `Clone`, `PartialEq`,
/// `Debug` nor `Send`.
struct Probe(Log, &'static str);

type Log = Rc<RefCell<Vec<&'static str>>>;

impl Drop for Probe {
    fn drop(&mut self) {
        self.0.borrow_mut().push(self.1);
    }
}

/// Runs a closure when dropped.
struct OnDrop(Option<Box<dyn FnOnce()>>);

impl OnDrop {
    fn new(run: impl FnOnce() + 'static) -> Self {
        Self(Some(Box::new(run)))
    }
}

impl Drop for OnDrop {
    fn drop(&mut self) {
        if let Some(run) = self.0.take() {
            run();
        }
    }
}

fn probe(log: &Log, name: &'static str) -> Probe {
    Probe(Rc::clone(log), name)
}

fn close(window: WindowId) -> PlatformEvent {
    PlatformEvent::CloseRequested(window)
}

#[test]
fn application_states_are_freed_when_the_application_ends_and_not_before() {
    let log = Log::default();
    let app = Application::new().window(Window::new());
    let state = app.state(probe(&log, "app"));
    let mut platform = TestPlatform::new();
    platform.push_event(PlatformEvent::Menu(mikui_core::platform::MenuItemId::new(
        1,
    )));

    let during = Rc::clone(&log);
    app.run_on(&mut platform, move |_| {
        state.read(|_| assert!(during.borrow().is_empty()));
    })
    .expect("run");

    assert_eq!(*log.borrow(), ["app"]);
    assert_eq!(state.try_read(|_| ()), Err(StateError::Closed));
}

#[test]
fn closing_one_window_frees_its_states_and_keeps_the_others() {
    let (first, second) = (WindowId::new(1), WindowId::new(2));
    let mut platform = TestPlatform::new();
    platform.push_event(close(first));
    platform.push_event(PlatformEvent::Menu(mikui_core::platform::MenuItemId::new(
        1,
    )));
    platform.push_event(close(second));

    let log = Log::default();
    let states = Rc::new(RefCell::new(Vec::new()));
    let seen = Rc::new(Cell::new(false));
    let (freed, kept, checked) = (Rc::clone(&log), Rc::clone(&states), Rc::clone(&seen));
    Application::new()
        .window(Window::new())
        .window(Window::new())
        .run_on(&mut platform, move |mut context| match context.event {
            PlatformEvent::Started => {
                for (id, name) in [(first, "first"), (second, "second")] {
                    let scope = context.windows.get_mut(id).expect("open").scope();
                    kept.borrow_mut().push(scope.state(probe(&freed, name)));
                }
            }
            PlatformEvent::Menu(_) => {
                let states: &Vec<State<Probe>> = &kept.borrow();
                assert_eq!(*freed.borrow(), ["first"]);
                assert_eq!(states[0].try_read(|_| ()), Err(StateError::Closed));
                assert_eq!(states[1].try_read(|_| ()), Ok(()));
                checked.set(true);
            }
            _ => {}
        })
        .expect("run");

    assert!(seen.get());
    assert_eq!(*log.borrow(), ["first", "second"]);
}

#[test]
fn closing_a_component_frees_its_children_first_and_nothing_else() {
    let app = Application::new();
    let log = Log::default();
    let parent = app.scope().child();
    let child = parent.child();
    let sibling = app.scope().child();
    let states = [
        parent.state(probe(&log, "parent")),
        child.state(probe(&log, "child")),
        sibling.state(probe(&log, "sibling")),
    ];

    parent.close();

    assert_eq!(*log.borrow(), ["child", "parent"]);
    assert!(parent.is_closed() && child.is_closed());
    assert!(!sibling.is_closed() && !app.scope().is_closed());
    assert_eq!(states[2].try_read(|_| ()), Ok(()));
    assert!(child.child().is_closed());
    assert!(matches!(child.try_state(1), Err(StateError::Closed)));
    parent.close();
    assert_eq!(log.borrow().len(), 2);
    drop(app);
    assert_eq!(*log.borrow(), ["child", "parent", "sibling"]);
}

#[test]
fn a_kept_handle_never_reaches_a_later_value_in_its_place() {
    let app = Application::new();
    let old_scope = app.scope().child();
    let old = old_scope.state(1);
    old_scope.close();
    let new = app.scope().child().state(2);

    let index = |state: &State<i32>| {
        let text = format!("{state:?}");
        let start = text.find("index: ").expect("shows its index");
        text[start..].split(',').next().map(str::to_string)
    };
    assert_eq!(index(&old), index(&new), "the place was reused");
    assert_eq!(old.try_get(), Err(StateError::Closed));
    assert_eq!(old.try_set(3), Err(StateError::Closed));
    assert_eq!(new.get(), 2);
}

#[test]
fn every_error_says_what_happened_and_what_to_do() {
    let texts = [
        (
            StateError::Closed,
            "the owner is closed, so use a handle whose owner is still open",
        ),
        (
            StateError::Full,
            "too many changes are waiting, so send again after the application has caught up",
        ),
        (
            StateError::OtherApplication,
            "the handle belongs to another application, so use it only in its own",
        ),
        (
            StateError::AlreadyBorrowed,
            "the state is already borrowed, so change it after that read or update returns",
        ),
    ];
    for (error, text) in texts {
        assert_eq!(error.to_string(), text);
    }
    assert_eq!(TaskError::Closed.to_string(), "the task's owner is closed");
    assert_eq!(TaskError::Cancelled.to_string(), "the task was cancelled");
    assert_eq!(
        TaskError::Replaced.to_string(),
        "a newer task of the same name replaced this one"
    );
    assert_eq!(
        TaskError::OtherApplication.to_string(),
        "the owner belongs to another application, so spawn only in its own"
    );
    assert_eq!(
        TaskError::Panicked("boom".into()).to_string(),
        "the task panicked: boom"
    );
}

#[test]
#[should_panic(expected = "the owner is closed")]
fn a_plain_call_on_a_closed_state_panics_with_the_errors_text() {
    let app = Application::new();
    let state = app.state(0);
    drop(app);
    state.get();
}

#[test]
fn applications_one_after_the_other_never_share_a_state() {
    let first = Application::new();
    let old = first.state("first");
    drop(first);
    let second = Application::new();
    let new = second.state("second");

    assert_eq!(old.try_get(), Err(StateError::Closed));
    assert_eq!(new.get(), "second");
}

#[test]
fn a_handle_used_in_another_applications_code_is_refused() {
    let first = Application::new();
    let second = Application::new().window(Window::new());
    let (of_first, of_second) = (first.state(1), second.state(2));
    let first_scope = first.scope();
    let checked = Rc::new(Cell::new(0));

    // In the second application's own code, a task of it, and its handler.
    let ran = Rc::clone(&checked);
    let check = move || {
        assert_eq!(of_first.try_get(), Err(StateError::OtherApplication));
        assert_eq!(of_first.try_set(9), Err(StateError::OtherApplication));
        assert!(matches!(
            first_scope.try_state(0),
            Err(StateError::OtherApplication)
        ));
        let dropped = Rc::new(Cell::new(false));
        let inside = Rc::clone(&dropped);
        let guard = OnDrop::new(move || inside.set(true));
        let task = first_scope.spawn(async move {
            let _guard = guard;
            panic!("never polled");
        });
        assert_eq!(task.result(), Some(Err(TaskError::OtherApplication)));
        assert!(dropped.get(), "the refused future is dropped at once");
        assert!(first_scope.child().is_closed());
        assert_eq!(of_second.get(), 2);
        ran.set(ran.get() + 1);
    };

    second.scope().run(check.clone()).expect("no panic");
    let in_task = check.clone();
    second.spawn(async move { in_task() });
    second
        .run_on(&mut TestPlatform::new(), move |context| {
            if *context.event == PlatformEvent::Started {
                check();
            }
        })
        .expect("run");

    assert_eq!(checked.get(), 3);
    assert_eq!(of_first.get(), 1, "no application is current again");
}

#[test]
fn applications_on_one_thread_take_turns_and_each_sees_its_own() {
    let (first, second) = (Engine::new(), Engine::new());
    let states = [&first, &second].map(|engine| engine.scope().state(Vec::new()));
    for (engine, state, name) in [(&first, states[0], 1), (&second, states[1], 2)] {
        engine.scope().spawn(async move {
            state.update(|seen| seen.push(name));
            Yield::default().await;
            state.update(|seen| seen.push(name));
        });
    }

    for engine in [&first, &second, &first, &second] {
        engine.turn();
    }

    assert_eq!(states[0].get(), [1, 1]);
    assert_eq!(states[1].get(), [2, 2]);
    first.close();
    assert_eq!(states[0].try_get(), Err(StateError::Closed));
    assert_eq!(states[1].get(), [2, 2]);
}

/// Pending once, and woken at once.
#[derive(Default)]
struct Yield(bool);

impl std::future::Future for Yield {
    type Output = ();

    fn poll(
        mut self: std::pin::Pin<&mut Self>,
        context: &mut std::task::Context<'_>,
    ) -> std::task::Poll<()> {
        if std::mem::replace(&mut self.0, true) {
            return std::task::Poll::Ready(());
        }
        context.waker().wake_by_ref();
        std::task::Poll::Pending
    }
}

#[test]
fn any_type_can_be_a_state_and_is_read_by_borrowing() {
    let app = Application::new();
    let log = Log::default();
    let state = app.state(probe(&log, "value"));
    let other = app.state(1);

    state.read(|outer| state.read(|inner| assert!(std::ptr::eq(outer, inner))));
    state.read(|_| {
        assert_eq!(
            state.try_set(probe(&log, "refused")),
            Err(StateError::AlreadyBorrowed)
        );
        assert_eq!(state.try_update(|_| ()), Err(StateError::AlreadyBorrowed));
    });
    state.update(|_| {
        assert_eq!(state.try_read(|_| ()), Err(StateError::AlreadyBorrowed));
        other.update(|value| *value += 1);
    });

    assert_eq!(*log.borrow(), ["refused"]);
    assert_eq!(other.get(), 2, "the same code reads the new value");
    state.set(probe(&log, "next"));
    assert_eq!(*log.borrow(), ["refused", "value"]);
}

#[test]
#[should_panic(expected = "already borrowed")]
fn a_plain_change_inside_a_read_panics() {
    let app = Application::new();
    let state = app.state(0);
    state.read(|_| state.set(1));
}

#[test]
fn a_replaced_value_is_dropped_after_the_change() {
    let app = Application::new();
    let state: State<Option<OnDrop>> = app.state(None);
    let read = Rc::new(Cell::new(None));
    let inside = Rc::clone(&read);
    state.set(Some(OnDrop::new(move || {
        inside.set(Some(state.try_read(Option::is_none)));
    })));

    state.set(None);

    assert_eq!(read.get(), Some(Ok(true)));
}

#[test]
fn a_value_being_read_while_its_owner_closes_lasts_until_the_read_ends() {
    let app = Application::new();
    let log = Log::default();
    let scope = app.scope().child();
    let state = scope.state(probe(&log, "value"));

    state.read(|_| {
        scope.close();
        assert!(log.borrow().is_empty());
    });

    assert_eq!(*log.borrow(), ["value"]);
}

#[test]
fn a_destructor_that_runs_at_teardown_sees_its_own_application() {
    let first = Application::new();
    let second = Application::new();
    let of_first = first.state(1);
    let seen = Rc::new(Cell::new(None));
    let inside = Rc::clone(&seen);
    second.state(OnDrop::new(move || inside.set(Some(of_first.try_get()))));

    first.scope().run(move || drop(second)).expect("no panic");

    assert_eq!(seen.get(), Some(Err(StateError::OtherApplication)));
}

#[test]
fn a_tree_callback_dropped_at_window_close_can_still_read_a_state() {
    for last in [true, false] {
        let app = Application::new();
        let state = app.state(3);
        let read = Rc::new(Cell::new(None));
        let inside = Rc::clone(&read);
        let guard = OnDrop::new(move || inside.set(Some(state.try_get())));
        let button = Button::new("go").on_press(move || {
            let _ = &guard;
        });
        let mut platform = TestPlatform::new();
        // Closed by the user, or torn down when the loop ends.
        if last {
            platform.push_event(close(WindowId::new(1)));
        }

        app.window(Window::new().child(button))
            .run_on(&mut platform, |_| {})
            .expect("run");

        assert_eq!(read.get(), Some(Ok(3)), "closed by the user: {last}");
    }
}

#[test]
fn a_tree_callback_dropped_at_window_close_can_still_read_its_windows_state() {
    for by_the_user in [true, false] {
        let kept: Rc<Cell<Option<State<u8>>>> = Rc::default();
        let read = Rc::new(Cell::new(None));
        let (state, inside) = (Rc::clone(&kept), Rc::clone(&read));
        let guard = OnDrop::new(move || inside.set(state.get().map(|state| state.try_get())));
        let button = Button::new("go").on_press(move || {
            let _ = &guard;
        });
        let mut platform = TestPlatform::new();
        if by_the_user {
            platform.push_event(close(WindowId::new(1)));
        }

        Application::new()
            .window(Window::new().child(button))
            .run_on(&mut platform, move |mut context| {
                if *context.event == PlatformEvent::Started {
                    let window = context.windows.get_mut(WindowId::new(1)).expect("open");
                    kept.set(Some(window.scope().state(4)));
                }
            })
            .expect("run");

        assert_eq!(read.get(), Some(Ok(4)), "closed by the user: {by_the_user}");
    }
}

#[test]
fn an_application_that_cannot_run_still_frees_its_states() {
    let log = Log::default();
    let app = Application::new();
    let state = app.state(probe(&log, "value"));

    app.run_on(&mut TestPlatform::new(), |_| {})
        .expect_err("no window");

    assert_eq!(*log.borrow(), ["value"]);
    assert_eq!(state.try_read(|_| ()), Err(StateError::Closed));
}

#[test]
fn a_handler_that_panics_still_frees_windows_before_the_application() {
    let app = Application::new();
    let state = app.state(3);
    let read = Rc::new(Cell::new(None));
    let inside = Rc::clone(&read);
    let guard = OnDrop::new(move || inside.set(Some(state.try_get())));
    let button = Button::new("go").on_press(move || {
        let _ = &guard;
    });

    let app = app.window(Window::new().child(button));
    let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        app.run_on(&mut TestPlatform::new(), |_| panic!("in the handler"))
    }));

    assert!(unwound.is_err());
    assert_eq!(read.get(), Some(Ok(3)));
    assert_eq!(state.try_get(), Err(StateError::Closed));
}

#[test]
fn a_single_window_platform_refuses_states_and_tasks() {
    let with_state = Application::new().window(Window::new());
    with_state.state(0);
    let with_task = Application::new().window(Window::new());
    with_task.spawn(async {});

    for app in [with_state, with_task] {
        match app.into_single_window() {
            Err(MikuiError::Initialization(text)) => assert!(text.contains("run_on"), "{text}"),
            Err(other) => panic!("{other}"),
            Ok(_) => panic!("accepted"),
        }
    }
    assert!(Application::new()
        .window(Window::new())
        .into_single_window()
        .is_ok());
}

#[test]
fn a_panic_in_scoped_code_closes_that_owner_only() {
    let app = Application::new();
    let broken = app.scope().child();
    let (lost, kept) = (broken.state(1), app.scope().child().state(2));

    assert_eq!(broken.run(|| 5), Ok(5));
    let panicked = broken.run(|| panic!("boom")).expect_err("it panicked");

    assert_eq!(panicked.message(), "boom");
    assert_eq!(lost.try_get(), Err(StateError::Closed));
    assert_eq!(kept.get(), 2);
}

#[test]
fn a_destructor_that_panics_does_not_skip_the_other_drops() {
    let app = Application::new();
    let log = Log::default();
    let scope = app.scope().child();
    let closed = scope.state(0);
    scope.state(probe(&log, "before"));
    // Uses a state of the owner that is closing, with a plain call.
    scope.state(OnDrop::new(move || closed.set(1)));
    scope.state(probe(&log, "after"));

    scope.close();

    assert_eq!(*log.borrow(), ["before", "after"]);
}

#[test]
fn the_untyped_engine_keeps_replaces_and_frees_a_value_once() {
    let engine = Engine::new();
    let other = Engine::new();
    let log = Log::default();
    let value = |name| -> Rc<dyn Any> { Rc::new(probe(&log, name)) };

    let id = engine.insert(engine.scope(), value("old")).expect("kept");
    assert!(engine.get(id).expect("live").downcast::<Probe>().is_ok());
    drop(engine.replace(id, value("new")).expect("live"));
    assert_eq!(*log.borrow(), ["old"]);

    let foreign = Err(StateError::OtherApplication);
    assert_eq!(other.get(id).map(drop), foreign);
    assert_eq!(other.replace(id, value("refused")).map(drop), foreign);
    let elsewhere = other.insert(engine.scope(), value("elsewhere"));
    assert_eq!(elsewhere.map(drop), foreign);
    let no_generation = StateId::new(engine.id(), id.index(), 0);
    assert_eq!(engine.get(no_generation).map(drop), Err(StateError::Closed));
    assert_eq!(*log.borrow(), ["old", "refused", "elsewhere"]);

    engine.close();
    engine.close();
    assert_eq!(engine.get(id).map(drop), Err(StateError::Closed));
    let late = engine.insert(engine.scope(), value("late"));
    assert_eq!(late.map(drop), Err(StateError::Closed));
    drop(engine);
    assert_eq!(
        *log.borrow(),
        ["old", "refused", "elsewhere", "new", "late"]
    );
}
