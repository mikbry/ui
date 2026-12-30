//! A core application with views, states and tasks in the AppKit window. Each
//! case runs in a child process, as in `appkit_platform.rs`. The window is
//! assumed shown, so that it takes input where no window can be seen. The
//! graphics backend asks the window itself whether it is occluded, and gives
//! no drawable if so: the test answers that too. Where nothing is drawn all
//! the same, the case is skipped, and `MIKUI_REQUIRE_DISPLAY=1` makes that a
//! failure.

#[cfg(target_os = "macos")]
fn main() {
    cases::main();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("appkit_application: unsupported platform; nothing was checked");
}

#[cfg(target_os = "macos")]
mod cases {
    use std::cell::{Cell, RefCell};
    use std::ffi::{c_char, c_void};
    use std::future::poll_fn;
    use std::process::Command;
    use std::rc::Rc;
    use std::sync::{Arc, Mutex};
    use std::task::{Poll, Waker};
    use std::thread;
    use std::time::{Duration, Instant};

    use mikui_core::application::{Application, EventContext, Window};
    use mikui_core::components::{Button, Text, TextField};
    use mikui_core::platform::{PlatformEvent, TimerToken};
    use mikui_graphics::{__debug_run_application_on_appkit, DebugApp};
    use mikui_native::appkit::AppKitWindow;
    use mikui_runtime::{NodeId, NodeKind};

    /// Names the case a child process runs.
    const CASE: &str = "MIKUI_APPKIT_CASE";
    /// How long a case may take before it fails.
    const DEADLINE: Duration = Duration::from_secs(90);
    /// The exit code of a case that could not run.
    const SKIPPED: i32 = 3;
    /// How long no frame is drawn before a case acts, and the time for what an
    /// input brings.
    const SETTLE: Duration = Duration::from_secs(1);
    /// The window has settled: [`SETTLE`] has passed since its last frame. The
    /// host's own timer tokens are 0 and 1.
    const ACT: TimerToken = TimerToken::new(100);
    const CHECK: TimerToken = TimerToken::new(101);

    const CASES: &[(&str, fn())] = &[
        ("a_click_runs_the_view_once_and_draws_the_new_value", click),
        (
            "a_click_after_a_slow_start_draws_as_often",
            click_after_slow_start,
        ),
        ("a_task_woken_by_a_thread_draws_without_input", task),
        ("an_idle_window_runs_no_view_and_draws_no_frame", idle),
        ("two_quick_keys_both_reach_a_field_bound_to_a_state", typing),
        (
            "keys_typed_into_a_covered_window_arrive_when_it_shows",
            covered,
        ),
        (
            "a_frame_the_system_refuses_is_drawn_again_in_the_next_turn",
            refused,
        ),
        (
            "closing_the_window_ends_the_run_and_drops_a_waiting_task",
            close,
        ),
    ];

    pub fn main() {
        if let Ok(case) = std::env::var(CASE) {
            let (_, run) = CASES
                .iter()
                .find(|(name, _)| *name == case)
                .expect("a case of this file");
            run();
            return;
        }
        let filter = std::env::args().skip(1).find(|arg| !arg.starts_with('-'));
        let mut failed = 0;
        for (name, _) in CASES {
            if filter.as_deref().is_none_or(|filter| name.contains(filter)) {
                failed += usize::from(!child(name));
            }
        }
        if failed > 0 {
            std::process::exit(1);
        }
    }

    /// Run one case in a child process.
    fn child(name: &str) -> bool {
        let mut child = Command::new(std::env::current_exe().expect("this binary"))
            .env(CASE, name)
            .env_remove("HEADLESS")
            .spawn()
            .expect("a child process");
        let deadline = Instant::now() + DEADLINE;
        loop {
            if let Some(status) = child.try_wait().expect("the child's status") {
                if status.code() == Some(SKIPPED) {
                    println!("test {name} ... skipped, the window draws nothing");
                    return std::env::var("MIKUI_REQUIRE_DISPLAY").as_deref() != Ok("1");
                }
                if status.success() {
                    println!("test {name} ... ok");
                } else {
                    println!("test {name} ... FAILED: {status}");
                }
                return status.success();
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                println!("test {name} ... FAILED: not done after {DEADLINE:?}");
                return false;
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    type Id = *mut c_void;

    #[link(name = "objc")]
    extern "C" {
        fn object_getClass(object: Id) -> Id;
        fn object_setClass(object: Id, class: Id) -> Id;
        fn objc_allocateClassPair(superclass: Id, name: *const c_char, extra: usize) -> Id;
        fn objc_registerClassPair(class: Id);
        fn class_addMethod(class: Id, name: Id, imp: *const c_void, types: *const c_char) -> i8;
        fn sel_registerName(name: *const c_char) -> Id;
    }

    thread_local! {
        static COVERED: Cell<bool> = const { Cell::new(false) };
    }

    /// NSWindowOcclusionStateVisible, unless the case covers the window.
    unsafe extern "C" fn occlusion(_: Id, _: Id) -> usize {
        usize::from(!COVERED.get()) << 1
    }

    unsafe extern "C" fn key(_: Id, _: Id) -> i8 {
        1
    }

    /// Have AppKit's own `occlusionState` of `window` say visible, and
    /// `isKeyWindow` yes.
    fn report_visible(window: &AppKitWindow) {
        let window = window.as_raw().as_ptr();
        // SAFETY: a subclass of the window's class that adds no state, made
        // once in this process, on the main thread.
        unsafe {
            let name = c"MikuiVisibleTestWindow".as_ptr();
            let class = objc_allocateClassPair(object_getClass(window), name, 0);
            assert!(!class.is_null());
            let selector = sel_registerName(c"occlusionState".as_ptr());
            class_addMethod(class, selector, occlusion as *const c_void, c"Q@:".as_ptr());
            let selector = sel_registerName(c"isKeyWindow".as_ptr());
            class_addMethod(class, selector, key as *const c_void, c"B@:".as_ptr());
            objc_registerClassPair(class);
            object_setClass(window, class);
        }
    }

    /// The observer's view of one event.
    struct Seen<'a, 'b, 'c> {
        context: &'a mut EventContext<'b>,
        app: &'a DebugApp<'c>,
        window: &'a AppKitWindow,
    }

    impl Seen<'_, '_, '_> {
        fn after(&mut self, delay: Duration, token: TimerToken) {
            self.context.platform.set_timer(delay, token);
        }

        fn timer(&self, token: TimerToken) -> bool {
            *self.context.event == PlatformEvent::Timer(token)
        }

        /// The first node of the running tree that `wanted` picks.
        fn node(&mut self, wanted: impl Fn(&NodeKind) -> bool) -> Option<NodeId> {
            let id = self.context.shared.window_ids()[0];
            let tree = &self.context.windows.get_mut(id).expect("open").tree;
            let node = tree.nodes().find(|node| wanted(&node.kind));
            node.map(|node| node.id)
        }

        /// Whether the tree holds `text`.
        fn shows(&mut self, text: &str) -> bool {
            let quoted = format!("\"{text}\"");
            self.node(|kind| format!("{kind:?}").contains(&quoted))
                .is_some()
        }

        /// Click the middle of the control whose kind is named `control`.
        fn click(&mut self, control: &str) {
            let node = self
                .node(|kind| format!("{kind:?}").starts_with(control))
                .expect("the control");
            let [x, y, width, height] = self.app.rect(node).expect("laid out");
            self.window
                .__debug_post_click(f64::from(x + width / 2.0), f64::from(y + height / 2.0));
        }
    }

    /// Run `application` until `on` closes its window. `on` also gets the
    /// events after the close.
    fn run(application: Application, on: impl FnMut(&mut Seen<'_, '_, '_>) + 'static) {
        run_window(application, true, on);
    }

    /// [`run`]; without `assume_shown` only AppKit's answers say the window
    /// shows, so that a case can cover it.
    fn run_window(
        application: Application,
        assume_shown: bool,
        mut on: impl FnMut(&mut Seen<'_, '_, '_>) + 'static,
    ) {
        let (mut started, mut acted, mut drawn) = (false, false, 0);
        __debug_run_application_on_appkit(application, move |context, app, window| {
            let mut seen = Seen {
                context,
                app,
                window,
            };
            if !std::mem::replace(&mut started, true) {
                if assume_shown {
                    window.__debug_assume_shown();
                }
                report_visible(window);
                seen.after(SETTLE, ACT);
            }
            if seen.timer(ACT) && app.frames() == 0 {
                std::process::exit(SKIPPED);
            }
            acted |= seen.timer(ACT);
            on(&mut seen);
            // Not from the start: the first frame of a cold machine is slow,
            // and AppKit can ask for another one after it. A redraw that draws
            // nothing does not count, or a case that must be skipped never is.
            if !acted && app.frames() > drawn {
                drawn = app.frames();
                seen.after(SETTLE, ACT);
            }
        })
        .expect("run");
    }

    fn click() {
        click_after_start(false);
    }

    /// On a cold machine the first frame can take longer than [`SETTLE`], and
    /// AppKit can ask for another one, for a window that shows, after it.
    fn click_after_slow_start() {
        click_after_start(true);
    }

    fn click_after_start(slow: bool) {
        let application = Application::new();
        let count = application.state(0_u32);
        let runs = Rc::new(Cell::new(0_u32));
        let (ran, value) = (Rc::clone(&runs), count);
        let application = application.window(Window::new().view(move |_| {
            ran.set(ran.get() + 1);
            Button::new(format!("count {}", value.get()))
                .on_press(move || value.update(|count| *count += 1))
        }));
        let done = Rc::new(Cell::new(false));
        let checked = Rc::clone(&done);
        // The view runs and the frames at the click, then at its view run.
        let (mut before, mut at_run) = ((0, 0), None);
        let (mut slow_frame, mut late_frame) = (slow, false);
        run(application, move |seen| {
            if slow_frame && matches!(seen.context.event, PlatformEvent::Redraw(_)) {
                slow_frame = false;
                late_frame = true;
                thread::sleep(SETTLE * 2);
            } else if late_frame && *seen.context.event == PlatformEvent::Waiting {
                late_frame = false;
                let id = seen.context.shared.window_ids()[0];
                seen.context.platform.request_redraw(id);
            }
            if seen.timer(ACT) {
                assert!(seen.shows("count 0"));
                before = (runs.get(), seen.app.frames());
                seen.click("Button");
                seen.after(SETTLE, CHECK);
            } else if before.0 > 0 && runs.get() > before.0 && at_run.is_none() {
                at_run = Some(seen.app.frames());
            } else if seen.timer(CHECK) {
                assert_eq!(runs.get() - before.0, 1, "view runs");
                let at_run = at_run.expect("the view ran");
                assert_eq!(seen.app.frames() - at_run, 1, "frames of the new value");
                // The press and the release are two events, each with a frame.
                assert_eq!(seen.app.frames() - before.1, 2, "frames of the click");
                assert!(seen.shows("count 1"));
                checked.set(true);
                seen.window.close();
            }
        });
        assert!(done.get());
    }

    /// A flag another thread sets, waking whoever waits for it.
    #[derive(Clone, Default)]
    struct Signal(Arc<Mutex<(bool, Option<Waker>)>>);

    impl Signal {
        async fn wait(self) {
            poll_fn(move |context| {
                let mut signal = self.0.lock().expect("not poisoned");
                if signal.0 {
                    return Poll::Ready(());
                }
                signal.1 = Some(context.waker().clone());
                Poll::Pending
            })
            .await;
        }

        fn set(&self) {
            let waker = {
                let mut signal = self.0.lock().expect("not poisoned");
                signal.0 = true;
                signal.1.take()
            };
            if let Some(waker) = waker {
                waker.wake();
            }
        }
    }

    fn task() {
        let application = Application::new();
        let count = application.state(0_u32);
        let signal = Signal::default();
        let (waited, value) = (signal.clone(), count);
        let _task = application.spawn(async move {
            waited.wait().await;
            value.set(1);
        });
        let runs = Rc::new(Cell::new(0_u32));
        let ran = Rc::clone(&runs);
        let application = application.window(Window::new().view(move |_| {
            ran.set(ran.get() + 1);
            Text::new(format!("count {}", count.get()))
        }));
        let done = Rc::new(Cell::new(false));
        let checked = Rc::clone(&done);
        let mut before = (0, 0);
        run(application, move |seen| {
            if seen.timer(ACT) {
                before = (runs.get(), seen.app.frames());
                let signal = signal.clone();
                thread::spawn(move || signal.set());
                seen.after(SETTLE, CHECK);
            } else if seen.timer(CHECK) {
                assert_eq!(runs.get() - before.0, 1, "view runs");
                assert_eq!(seen.app.frames() - before.1, 1, "frames");
                assert!(seen.shows("count 1"));
                checked.set(true);
                seen.window.close();
            }
        });
        assert!(done.get());
    }

    fn idle() {
        let application = Application::new();
        let count = application.state(0_u32);
        let runs = Rc::new(Cell::new(0_u32));
        let ran = Rc::clone(&runs);
        let application = application.window(Window::new().view(move |_| {
            ran.set(ran.get() + 1);
            Button::new(format!("count {}", count.get()))
        }));
        let done = Rc::new(Cell::new(false));
        let checked = Rc::clone(&done);
        let mut before = (0, 0);
        run(application, move |seen| {
            if seen.timer(ACT) {
                before = (runs.get(), seen.app.frames());
                seen.after(Duration::from_secs(1), CHECK);
            } else if seen.timer(CHECK) {
                assert_eq!((runs.get(), seen.app.frames()), before);
                checked.set(true);
                seen.window.close();
            }
        });
        assert!(done.get());
    }

    fn typing() {
        const FOCUSED: TimerToken = TimerToken::new(102);
        let application = Application::new();
        let text = application.state(String::new());
        let application = application.window(Window::new().view(move |_| {
            TextField::new("")
                .value(text.get())
                .on_change(move |new| text.set(new))
        }));
        let changes = Rc::new(RefCell::new(Vec::new()));
        let seen_changes = Rc::clone(&changes);
        run(application, move |seen| {
            if seen.timer(ACT) {
                seen.click("TextField");
                seen.after(SETTLE, FOCUSED);
            } else if seen.timer(FOCUSED) {
                // The key codes of A and B.
                seen.window.__debug_post_key(0, "a");
                seen.window.__debug_post_key(11, "b");
                seen.after(SETTLE, CHECK);
            } else if seen.timer(CHECK) {
                assert!(seen.shows("ab"), "the field's text");
                seen_changes.borrow_mut().push(text.get());
                seen.window.close();
            }
        });
        assert_eq!(*changes.borrow(), ["ab"]);
    }

    fn covered() {
        const FOCUSED: TimerToken = TimerToken::new(102);
        const UNCOVER: TimerToken = TimerToken::new(103);
        let application = Application::new();
        let text = application.state(String::new());
        let application = application.window(Window::new().view(move |_| {
            TextField::new("")
                .value(text.get())
                .on_change(move |new| text.set(new))
        }));
        let done = Rc::new(Cell::new(false));
        let checked = Rc::clone(&done);
        run_window(application, false, move |seen| {
            if seen.timer(ACT) {
                seen.click("TextField");
                seen.after(SETTLE, FOCUSED);
            } else if seen.timer(FOCUSED) {
                COVERED.set(true);
                seen.window.__debug_post_key(0, "a");
                // Longer than a blink of the caret, which changes the tree.
                seen.after(Duration::from_millis(1600), UNCOVER);
            } else if seen.timer(UNCOVER) {
                COVERED.set(false);
                // As AppKit does when the window shows again.
                seen.window.request_redraw();
                seen.window.wake_for_retry();
                seen.after(SETTLE, CHECK);
            } else if seen.timer(CHECK) {
                assert!(seen.shows("a"), "the field's text");
                checked.set(true);
                seen.window.close();
            }
        });
        assert!(done.get());
    }

    fn refused() {
        let application = Application::new();
        let count = application.state(0_u32);
        let application = application
            .window(Window::new().view(move |_| Text::new(format!("count {}", count.get()))));
        let done = Rc::new(Cell::new(false));
        let checked = Rc::clone(&done);
        // The frames at the start, and the turns that ended between the
        // refusal and the next redraw.
        let (mut before, mut turns, mut drawn_after) = (0, None, None);
        run(application, move |seen| {
            if seen.timer(ACT) {
                before = seen.app.frames();
                // The host goes on as if the window showed, so it draws, and
                // the graphics backend gets no drawable.
                COVERED.set(true);
                count.set(1);
                seen.after(SETTLE, CHECK);
            } else if COVERED.get() && matches!(seen.context.event, PlatformEvent::Redraw(_)) {
                assert_eq!(seen.app.frames(), before, "the frame was refused");
                turns = Some(0);
                COVERED.set(false);
            } else if matches!(seen.context.event, PlatformEvent::Redraw(_)) {
                drawn_after = drawn_after.or(turns);
            } else if *seen.context.event == PlatformEvent::Waiting {
                turns = turns.map(|turns| turns + 1);
            } else if seen.timer(CHECK) {
                // The app's own retry waits for a timer, which takes a turn more.
                assert_eq!(drawn_after, Some(1), "turns until the next redraw");
                assert_eq!(seen.app.frames() - before, 1, "drawn again, unasked");
                assert!(seen.shows("count 1"));
                checked.set(true);
                seen.window.close();
            }
        });
        assert!(done.get());
    }

    fn close() {
        struct Dropped(Rc<Cell<bool>>);
        impl Drop for Dropped {
            fn drop(&mut self) {
                self.0.set(true);
            }
        }
        let application = Application::new().window(Window::new().child(Text::new("open")));
        let dropped = Rc::new(Cell::new(false));
        let guard = Dropped(Rc::clone(&dropped));
        let _task = application.spawn(async move {
            let _guard = guard;
            Signal::default().wait().await;
        });
        let asked = Rc::new(Cell::new(false));
        let (closed, waiting) = (Rc::clone(&asked), Rc::clone(&dropped));
        run(application, move |seen| {
            if seen.timer(ACT) {
                assert!(!waiting.get(), "the task waits");
                seen.window.close();
            } else if matches!(seen.context.event, PlatformEvent::CloseRequested(_)) {
                closed.set(true);
            }
        });
        assert!(asked.get());
        assert!(dropped.get(), "the task went with the run");
    }
}
