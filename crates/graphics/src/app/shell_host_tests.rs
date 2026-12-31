//! The common part of the shell, with a host that needs no window system.

use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};

use mikui_core::application::Window;
use mikui_core::components::Text;

use super::*;

/// A host that shares its app, as one driven by system callbacks does.
struct SharedHost(Rc<RefCell<WgpuApp>>);

impl SharedHost {
    fn new() -> Self {
        let core = mikui_core::components::Mikui::new();
        let app = crate::high_level::Mikui::from_core(core)
            .expect("a host")
            .into_app();
        Self(Rc::new(RefCell::new(app)))
    }
}

impl ShellHost for SharedHost {
    fn with_app<R>(&mut self, run: impl FnOnce(&mut WgpuApp) -> R) -> R {
        run(&mut self.0.borrow_mut())
    }
    fn start(&mut self, _: WindowId) -> Result<(), MikuiError> {
        Ok(())
    }
    fn event(&mut self, _: WindowId, _: &PlatformEvent, _: &mut bool) -> Result<(), MikuiError> {
        Ok(())
    }
    fn waiting(&mut self) -> Option<Instant> {
        None
    }
    fn close(&mut self) {}
    fn fail(&mut self, _: MikuiError) {}
}

#[test]
fn a_shared_app_is_free_on_loan_and_a_panic_there_gives_the_tree_back() {
    let mut shell = Shell::with_host(SharedHost::new());
    let checked = Rc::new(Cell::new(false));
    let done = Rc::clone(&checked);
    Application::new()
        .window(Window::new().child(Text::new("hello")))
        .run_on(&mut TestPlatform::new(), move |mut context| {
            if *context.event != PlatformEvent::Started {
                return;
            }
            let id = context.shared.window_ids()[0];
            let window = context.windows.get_mut(id).expect("open");
            let tree = window.tree.identity();
            let focused = window.tree.root();
            window.interaction.focused_node = Some(focused);
            let result = catch_unwind(AssertUnwindSafe(|| {
                shell.lend(window, |host| {
                    let app = host.0.borrow_mut();
                    let lent = app.core.as_ref().expect("core").borrow();
                    assert!(lent.tree().identity().ptr_eq(&tree), "lent");
                    assert_eq!(app.interaction.focused_node, Some(focused));
                    panic!("with the app borrowed");
                });
            }));
            let panic = result.expect_err("panicked");
            assert_eq!(
                panic.downcast_ref::<&str>(),
                Some(&"with the app borrowed"),
                "the loan itself went through"
            );
            assert!(window.tree.identity().ptr_eq(&tree));
            assert_eq!(window.interaction.focused_node, Some(focused));
            done.set(true);
        })
        .expect("run");
    assert!(checked.get());
}

/// With the guard armed too early, the second panic ends the whole process.
#[test]
fn a_loan_of_a_borrowed_app_panics_once_and_changes_nothing() {
    let host = SharedHost::new();
    let app = Rc::clone(&host.0);
    let mut shell = Shell::with_host(host);
    let checked = Rc::new(Cell::new(false));
    let done = Rc::clone(&checked);
    Application::new()
        .window(Window::new().child(Text::new("hello")))
        .run_on(&mut TestPlatform::new(), move |mut context| {
            if *context.event != PlatformEvent::Started {
                return;
            }
            let id = context.shared.window_ids()[0];
            let window = context.windows.get_mut(id).expect("open");
            let tree = window.tree.identity();
            let held = app.borrow_mut();
            let result = catch_unwind(AssertUnwindSafe(|| shell.lend(window, |_| ())));
            assert!(result.is_err(), "the app was borrowed");
            assert!(shell.lent.is_none(), "a failed loan is not remembered");
            drop(held);
            assert!(window.tree.identity().ptr_eq(&tree));
            shell.lend(window, |host| {
                let app = host.0.borrow();
                let lent = app.core.as_ref().expect("core").borrow();
                assert!(lent.tree().identity().ptr_eq(&tree), "the next loan works");
            });
            assert!(window.tree.identity().ptr_eq(&tree));
            done.set(true);
        })
        .expect("run");
    assert!(checked.get());
}

/// A host that notes the runs it is told of and the redraws it gets.
struct NotingHost(SharedHost, Rc<RefCell<Vec<&'static str>>>);

impl ShellHost for NotingHost {
    fn with_app<R>(&mut self, run: impl FnOnce(&mut WgpuApp) -> R) -> R {
        self.0.with_app(run)
    }
    fn views_ran(&mut self) {
        self.1.borrow_mut().push("ran");
    }
    fn start(&mut self, _: WindowId) -> Result<(), MikuiError> {
        Ok(())
    }
    fn event(
        &mut self,
        _: WindowId,
        event: &PlatformEvent,
        _: &mut bool,
    ) -> Result<(), MikuiError> {
        if matches!(event, PlatformEvent::Redraw(_)) {
            self.1.borrow_mut().push("redraw");
        }
        Ok(())
    }
    fn waiting(&mut self) -> Option<Instant> {
        None
    }
    fn close(&mut self) {}
    fn fail(&mut self, _: MikuiError) {}
}

/// The second change comes while the views wait for their redraw, so that run
/// is told at the redraw itself, before the host draws.
#[test]
fn the_host_hears_of_every_run_before_it_draws() {
    let heard = Rc::new(RefCell::new(Vec::new()));
    let host = NotingHost(SharedHost::new(), Rc::clone(&heard));
    let mut shell = Shell::with_host(host);
    let application = Application::new();
    let count = application.state(0);
    let shown = count;
    let application =
        application.window(Window::new().view(move |_| Text::new(format!("{}", shown.get()))));
    // Queued ahead of the redraw that the first one asks for.
    let mut platform = TestPlatform::new();
    platform.push_event(PlatformEvent::Wake);
    platform.push_event(PlatformEvent::Wake);
    let mut wakes = 0;
    application
        .run_on(&mut platform, move |mut context| {
            let started = *context.event == PlatformEvent::Started;
            let wake = *context.event == PlatformEvent::Wake;
            shell.deliver(&mut context);
            if started {
                count.set(1);
            } else if wake {
                wakes += 1;
                if wakes == 1 {
                    count.set(2);
                }
            }
        })
        .expect("run");
    let heard = heard.borrow();
    assert_eq!(heard[..3], ["ran", "ran", "redraw"], "{heard:?}");
}

/// A host whose hand-over takes 30 ms, and that wants a turn in 100 ms.
struct SlowHost {
    shared: SharedHost,
    passed: Rc<Cell<Duration>>,
}

impl ShellHost for SlowHost {
    fn with_app<R>(&mut self, run: impl FnOnce(&mut WgpuApp) -> R) -> R {
        self.shared.with_app(run)
    }
    fn settle(&mut self, _: WindowId, _: &mut dyn Platform) {
        self.passed
            .set(self.passed.get() + Duration::from_millis(30));
    }
    fn start(&mut self, _: WindowId) -> Result<(), MikuiError> {
        Ok(())
    }
    fn event(&mut self, _: WindowId, _: &PlatformEvent, _: &mut bool) -> Result<(), MikuiError> {
        Ok(())
    }
    fn waiting(&mut self) -> Option<Instant> {
        self.with_app(|app| Some(app.clock.now() + Duration::from_millis(100)))
    }
    fn close(&mut self) {}
    fn fail(&mut self, _: MikuiError) {}
}

#[test]
fn a_slow_hand_over_does_not_put_off_the_next_turn() {
    let passed = Rc::new(Cell::new(Duration::ZERO));
    let shared = SharedHost::new();
    let (start, time) = (Instant::now(), Rc::clone(&passed));
    shared.0.borrow_mut().clock = Clock(Some(Rc::new(move || start + time.get())));
    let mut shell = Shell::with_host(SlowHost { shared, passed });
    let mut platform = TestPlatform::new();
    platform.push_event(PlatformEvent::Waiting);
    let fired = Rc::new(Cell::new(0));
    let count = Rc::clone(&fired);
    Application::new()
        .window(Window::new().child(Text::new("hello")))
        .run_on(&mut platform, move |mut context| match *context.event {
            PlatformEvent::Waiting => shell.deliver(&mut context),
            PlatformEvent::Timer(TICK) => count.set(count.get() + 1),
            _ => {}
        })
        .expect("run");
    assert_eq!(fired.get(), 1);
    assert_eq!(platform.now(), Duration::from_millis(70));
}
