//! A core application with views, states and tasks in the AppKit window. Each
//! case runs in a child process, as in `appkit_platform.rs`. The window is
//! assumed shown, so that it takes input where no window can be seen. The
//! graphics backend asks the window itself whether it is occluded, and gives
//! no drawable if so: the test answers that too. Where nothing is drawn all
//! the same, the case is skipped, and `MIKUI_REQUIRE_DISPLAY=1` makes that a
//! failure. No case writes to the user's pasteboard: those that copy bring a
//! clipboard of their own.

#[cfg(target_os = "macos")]
fn main() {
    cases::main();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("appkit_application: unsupported platform; nothing was checked");
}

#[cfg(target_os = "macos")]
#[path = "common/visible.rs"]
mod visible;

#[cfg(target_os = "macos")]
#[path = "common/ax.rs"]
#[allow(dead_code)]
mod ax;

#[cfg(target_os = "macos")]
mod cases {
    use std::cell::{Cell, RefCell};
    use std::ffi::{c_char, c_void, CStr};
    use std::future::poll_fn;
    use std::process::Command;
    use std::ptr;
    use std::rc::Rc;
    use std::sync::{mpsc, Arc, Mutex};
    use std::task::{Poll, Waker};
    use std::thread;
    use std::time::{Duration, Instant};

    use mikui_core::application::{Application, EventContext, Window};
    use mikui_core::components::{Button, Mikui, Text, TextField, View};
    use mikui_core::error::MikuiError;
    use mikui_core::geometry::Size;
    use mikui_core::platform::{PlatformEvent, PlatformHost, ShareRequest, TimerToken};
    use mikui_core::theme::ThemeMode;
    use mikui_graphics::appkit::AppKitTextWindow;
    use mikui_graphics::{
        __debug_measure_next_run, __debug_observe_next_appkit_run,
        __debug_run_application_on_appkit, run_application, DebugApp, DebugInput, FrameOutcome,
    };
    use mikui_native::appkit::{pasteboard_text, AppKitApplication, AppKitEvent, AppKitWindow};
    use mikui_native::{install_menu_bar, Menu, MenuBar, MenuItem};
    use mikui_runtime::{NodeId, NodeKind, TextFieldKind};

    use super::ax;
    use super::visible::{placed, report_visible, Bool, COVERED, UNPLACED};

    /// Names the case a child process runs.
    const CASE: &str = "MIKUI_APPKIT_CASE";
    /// How long a case may take before it fails.
    const DEADLINE: Duration = Duration::from_secs(90);
    /// The exit code of a case that could not run.
    const SKIPPED: i32 = 3;
    /// How long no frame is drawn before a case acts, and the time for what an
    /// input brings.
    const SETTLE: Duration = Duration::from_secs(1);
    /// The window has settled: it has its place, and [`SETTLE`] has passed since
    /// then and since its last frame. The host's own timer tokens are 0 and 1.
    const ACT: TimerToken = TimerToken::new(100);
    const CHECK: TimerToken = TimerToken::new(101);
    /// The shell's timer for the next turn that the app asked for.
    const TICK: TimerToken = TimerToken::new(0);
    /// The shell's timer for views that wait for a redraw that does not come.
    const PATIENCE: TimerToken = TimerToken::new(1);

    const CASES: &[(&str, fn())] = &[
        ("a_click_runs_the_view_once_and_draws_the_new_value", click),
        (
            "a_click_after_a_slow_start_draws_as_often",
            click_after_slow_start,
        ),
        (
            "a_click_waits_for_a_window_placed_late",
            click_after_late_place,
        ),
        ("a_task_woken_by_a_thread_draws_without_input", task),
        ("an_idle_window_runs_no_view_and_draws_no_frame", idle),
        ("two_quick_keys_both_reach_a_field_bound_to_a_state", typing),
        (
            "a_number_field_deletes_and_composes_after_a_refused_letter",
            number,
        ),
        (
            "a_number_field_in_a_text_window_keeps_what_the_tree_shows",
            number_in_text_window,
        ),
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
        (
            "a_wake_in_the_tracking_mode_of_a_menu_draws_before_it_ends",
            tracking,
        ),
        (
            "a_wake_in_the_tracking_mode_draws_at_a_changed_size",
            resizing,
        ),
        (
            "a_covered_window_runs_its_view_and_commands_and_draws_nothing",
            hidden,
        ),
        ("no_timer_fires_after_the_close", timers),
        (
            "a_replaced_tree_keeps_a_focus_set_since_the_last_frame",
            replaced,
        ),
        ("a_frame_that_does_not_settle_is_retried_once", retry),
        (
            "a_headless_run_runs_the_view_once_and_opens_no_window",
            headless,
        ),
        ("copy_goes_to_the_callers_clipboard", own_clipboard),
        ("a_cut_that_ends_later_deletes_the_selection", late_cut),
        ("a_paste_that_ends_later_arrives_in_the_field", late_paste),
        (
            "a_paste_that_is_ready_before_a_key_arrives_ahead_of_it",
            late_paste_before_a_key,
        ),
        (
            "queued_motion_and_a_ready_paste_both_go_before_a_key",
            late_paste_behind_motion,
        ),
        (
            "a_press_that_waits_with_a_paste_is_not_dropped",
            late_paste_with_a_press,
        ),
        (
            "a_paste_that_ends_during_a_retry_has_its_own_retry",
            late_paste_retried,
        ),
        (
            "a_paste_that_ends_after_the_focus_moved_changes_nothing",
            late_paste_elsewhere,
        ),
        (
            "a_rejected_paste_leaves_the_accessibility_tree",
            late_paste_rejected,
        ),
        (
            "a_paste_that_ends_after_the_close_changes_nothing",
            late_paste_closed,
        ),
        (
            "the_applications_handler_hears_of_a_lost_graphics_device",
            graphics_lost,
        ),
        (
            "the_first_frame_has_a_dark_systems_setting",
            dark_from_the_start,
        ),
        (
            "a_change_of_the_system_draws_one_frame_without_input",
            system_changes,
        ),
        (
            "a_window_pinned_to_light_ignores_a_dark_system",
            pinned_light,
        ),
        (
            "a_window_pinned_to_dark_ignores_a_light_system",
            pinned_dark,
        ),
        ("a_theme_set_after_the_start_stays", theme_set_later),
        (
            "a_covered_window_takes_the_systems_setting_when_it_shows",
            covered_change,
        ),
        (
            "a_press_at_a_change_of_the_system_arrives_before_the_frame",
            press_before_the_frame,
        ),
        (
            "a_press_at_a_change_of_the_system_arrives_after_the_frame",
            press_after_the_frame,
        ),
        (
            "a_change_seen_at_the_end_of_a_turn_has_its_own_retry",
            retried_after_waiting,
        ),
        (
            "a_change_seen_by_a_retried_frame_has_its_own_retry",
            retried_after_redraw,
        ),
        (
            "a_change_seen_with_the_input_of_a_retry_has_its_own_retry",
            retried_after_input,
        ),
        (
            "the_measuring_hook_gets_each_event_once_and_closes_the_window",
            measured,
        ),
        (
            "a_close_asked_by_the_hook_before_the_loop_runs_ends_the_run",
            measured_close_at_start,
        ),
        (
            "an_input_the_appkit_window_does_not_take_fails_the_run",
            measured_refused,
        ),
        (
            "a_headless_run_leaves_the_hooks_for_the_next_window",
            headless_leaves_the_hooks,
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
            assert!(placed(), "a place in this window can still change");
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
        on: impl FnMut(&mut Seen<'_, '_, '_>) + 'static,
    ) {
        run_hosted(application, None, assume_shown, on);
    }

    /// [`run_window`] with `host`'s clipboard in place of the pasteboard.
    fn run_hosted(
        application: Application,
        host: Option<Rc<dyn PlatformHost>>,
        assume_shown: bool,
        mut on: impl FnMut(&mut Seen<'_, '_, '_>) + 'static,
    ) {
        let (mut started, mut acted, mut settling) = (false, false, (0, false));
        __debug_run_application_on_appkit(application, host, move |context, app, window| {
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
            if seen.timer(ACT) && (!placed() || settling != (app.frames(), true)) {
                // Not yet for the case: a click could miss its target. A place
                // that this timer is the first to see has had no quiet time.
                settling = (app.frames(), placed());
                seen.after(SETTLE, ACT);
                return;
            }
            acted |= seen.timer(ACT);
            on(&mut seen);
            // Not from the start: the first frame of a cold machine is slow,
            // and AppKit can ask for another one after it. A redraw that draws
            // nothing does not count, or a case that must be skipped never is.
            let now = (app.frames(), placed());
            if !acted && now != settling {
                settling = now;
                seen.after(SETTLE, ACT);
            }
        })
        .expect("run");
    }

    /// How the window of a click starts.
    #[derive(Clone, Copy, PartialEq)]
    enum Start {
        Usual,
        SlowFrame,
        LatePlace,
    }

    fn click() {
        click_after_start(Start::Usual);
    }

    /// On a cold machine the first frame can take longer than [`SETTLE`], and
    /// AppKit can ask for another one, for a window that shows, after it.
    fn click_after_slow_start() {
        click_after_start(Start::SlowFrame);
    }

    /// The system can say where the window is long after its first frame.
    fn click_after_late_place() {
        UNPLACED.set(true);
        click_after_start(Start::LatePlace);
    }

    fn click_after_start(start: Start) {
        const PLACE: TimerToken = TimerToken::new(102);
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
        let (mut slow_frame, mut late_frame) = (start == Start::SlowFrame, false);
        let mut late_place = start == Start::LatePlace;
        run(application, move |seen| {
            if std::mem::take(&mut late_place) {
                seen.after(SETTLE * 5 / 2, PLACE);
            } else if seen.timer(PLACE) {
                UNPLACED.set(false);
            }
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

    fn post(window: &AppKitWindow, keys: &[(u16, &str)]) {
        for &(code, text) in keys {
            window.__debug_post_key(code, text);
        }
    }

    fn number_value(nodes: &mikui_runtime::AppTree) -> String {
        nodes
            .nodes()
            .find_map(|node| match &node.kind {
                NodeKind::TextField(field) => Some(field.value.clone()),
                _ => None,
            })
            .expect("a field")
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Range(usize, usize);

    /// The first responder of `window`: the text input view of the field.
    unsafe fn input_view(window: &AppKitWindow) -> Id {
        let get: unsafe extern "C" fn(Id, Id) -> Id =
            std::mem::transmute(objc_msgSend as *const ());
        get(window.as_raw().as_ptr(), selector(c"firstResponder"))
    }

    /// The text that input methods read from the view.
    fn native_document(window: &AppKitWindow) -> String {
        // SAFETY: an open window with a focused field, and each message has the
        // signature it is sent with.
        unsafe {
            let send = objc_msgSend as *const ();
            let part: unsafe extern "C" fn(Id, Id, Range, *mut Range) -> Id =
                std::mem::transmute(send);
            let mut actual = Range(0, 0);
            let name = selector(c"attributedSubstringForProposedRange:actualRange:");
            let attributed = part(input_view(window), name, Range(0, 100), &mut actual);
            if attributed.is_null() {
                return String::new();
            }
            let get: unsafe extern "C" fn(Id, Id) -> Id = std::mem::transmute(send);
            let text = get(attributed, selector(c"string"));
            let utf8 = get(text, selector(c"UTF8String"));
            CStr::from_ptr(utf8.cast()).to_string_lossy().into_owned()
        }
    }

    /// What an input method does to the view: mark `text`, or commit it.
    fn compose(window: &AppKitWindow, text: &str, commit: bool) {
        let text = std::ffi::CString::new(text).unwrap();
        // SAFETY: as in `native_document`.
        unsafe {
            let send = objc_msgSend as *const ();
            let string: unsafe extern "C" fn(Id, Id, *const c_char) -> Id =
                std::mem::transmute(send);
            let text = string(
                objc_getClass(c"NSString".as_ptr()),
                selector(c"stringWithUTF8String:"),
                text.as_ptr(),
            );
            let view = input_view(window);
            let none = Range(isize::MAX as usize, 0);
            if commit {
                let insert: unsafe extern "C" fn(Id, Id, Id, Range) = std::mem::transmute(send);
                insert(view, selector(c"insertText:replacementRange:"), text, none);
            } else {
                let mark: unsafe extern "C" fn(Id, Id, Id, Range, Range) =
                    std::mem::transmute(send);
                let name = selector(c"setMarkedText:selectedRange:replacementRange:");
                mark(view, name, text, Range(1, 0), none);
            }
        }
    }

    /// The steps after the field has the focus. Each checks the texts of the
    /// tree and of the native document, then acts.
    fn number_step(window: &AppKitWindow, step: usize, value: &str) -> bool {
        let check = |tree: &str, native: &str, what: &str| {
            let found = (value.to_owned(), native_document(window));
            assert_eq!(found, (tree.to_owned(), native.to_owned()), "{what}");
        };
        match step {
            // The letter is refused.
            0 => post(window, &[(18, "1"), (19, "2"), (0, "a")]),
            1 => {
                check("12", "12", "12a");
                post(window, &[(51, "\u{7f}")]);
            }
            2 => {
                check("1", "1", "Backspace");
                // A full-width digit is taken as its ASCII form.
                post(window, &[(18, "１")]);
            }
            3 => {
                check("11", "11", "a full-width digit");
                compose(window, "に", false);
            }
            4 => {
                check("11", "11に", "composing after it");
                compose(window, "2", true);
            }
            5 => {
                check("112", "112", "the commit");
                // The last key is typed before the letter's refusal is seen.
                post(window, &[(18, "1"), (0, "a"), (19, "2")]);
            }
            6 => {
                check("11212", "11212", "keys behind a refused letter");
                // Two edits before the app takes either. The second was made
                // on the text with the letter, and is dropped.
                compose(window, "a", true);
                compose(window, "2", true);
            }
            7 => {
                check("11212", "11212", "an edit behind a refused one");
                post(window, &[(20, "3")]);
            }
            _ => {
                check("112123", "112123", "the next key");
                return true;
            }
        }
        false
    }

    fn number() {
        const STEP: TimerToken = TimerToken::new(103);
        let application = Application::new();
        let text = application.state(String::new());
        let application = application.window(Window::new().view(move |_| {
            TextField::new("")
                .kind(TextFieldKind::Number)
                .value(text.get())
                .on_change(move |new| text.set(new))
        }));
        let mut step = 0;
        let done = Rc::new(Cell::new(false));
        let finished = Rc::clone(&done);
        run(application, move |seen| {
            if seen.timer(ACT) {
                seen.click("TextField");
                seen.after(SETTLE, STEP);
            } else if seen.timer(STEP) {
                let id = seen.context.shared.window_ids()[0];
                let value = number_value(&seen.context.windows.get_mut(id).expect("open").tree);
                if number_step(seen.window, step, &value) {
                    finished.set(true);
                    seen.window.close();
                } else {
                    step += 1;
                    seen.after(SETTLE, STEP);
                }
            }
        });
        assert!(done.get());
    }

    fn number_in_text_window() {
        let loop_ = AppKitApplication::launch().expect("an application");
        let window = AppKitWindow::new("Number", [100.0, 100.0], [320.0, 200.0]);
        window.__debug_assume_shown();
        report_visible(&window);
        let field = TextField::new("").kind(TextFieldKind::Number);
        let tree = Mikui::new().child(field).into_parts().0;
        let mut host = AppKitTextWindow::new(&window, tree, 1.0);
        let (mut drawn, mut step, mut done) = (false, 0, false);
        let mut due = Instant::now() + SETTLE;
        window.request_redraw();
        window.wake_after(SETTLE);
        loop_.run(&window, |event| {
            let idle = matches!(event, AppKitEvent::BeforeWaiting);
            drawn |= host.handle(event).expect("handled");
            if !idle || Instant::now() < due {
                return;
            }
            if !drawn {
                std::process::exit(SKIPPED);
            }
            if step == 0 {
                // Tab gives the field the focus.
                post(&window, &[(48, "\t")]);
            } else if number_step(&window, step - 1, &number_value(host.tree())) {
                done = true;
                window.close();
                return;
            }
            step += 1;
            due = Instant::now() + SETTLE;
            window.wake_after(SETTLE);
        });
        assert!(done, "closed at step {step}");
        // AppKit's observers of a window that was reported visible do not
        // survive its release: the process ends first.
        std::process::exit(0);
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

    type Id = *mut c_void;

    #[repr(C)]
    struct TimerContext {
        version: isize,
        info: *mut c_void,
        retain: *const c_void,
        release: *const c_void,
        description: *const c_void,
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        static kCFRunLoopDefaultMode: Id;
        fn CFRunLoopGetMain() -> Id;
        fn CFRunLoopRunInMode(mode: Id, seconds: f64, return_after_source: u8) -> i32;
        fn CFAbsoluteTimeGetCurrent() -> f64;
        fn CFRunLoopTimerCreate(
            allocator: Id,
            fire_date: f64,
            interval: f64,
            flags: usize,
            order: isize,
            callback: unsafe extern "C" fn(Id, *mut c_void),
            context: *mut TimerContext,
        ) -> Id;
        fn CFRunLoopAddTimer(run_loop: Id, timer: Id, mode: Id);
        fn CFRunLoopObserverCreate(
            allocator: Id,
            activities: usize,
            repeats: u8,
            order: isize,
            callback: unsafe extern "C" fn(Id, usize, *mut c_void),
            context: *mut ObserverContext,
        ) -> Id;
        fn CFRunLoopAddObserver(run_loop: Id, observer: Id, mode: Id);
        fn CFRelease(object: Id);
    }

    #[link(name = "AppKit", kind = "framework")]
    extern "C" {
        static NSEventTrackingRunLoopMode: Id;
        static NSAppearanceNameAqua: Id;
        static NSAppearanceNameDarkAqua: Id;
    }

    #[link(name = "objc")]
    extern "C" {
        fn objc_getClass(name: *const c_char) -> Id;
        fn sel_registerName(name: *const c_char) -> Id;
        fn objc_msgSend();
        fn object_getClass(object: Id) -> Id;
        fn object_setClass(object: Id, class: Id) -> Id;
        fn objc_allocateClassPair(superclass: Id, name: *const c_char, extra: usize) -> Id;
        fn objc_registerClassPair(class: Id);
        fn class_addMethod(class: Id, name: Id, imp: *const c_void, types: *const c_char) -> Bool;
    }

    fn selector(name: &CStr) -> Id {
        unsafe { sel_registerName(name.as_ptr()) }
    }

    unsafe fn query<R>(object: Id, name: &CStr) -> R {
        let send: unsafe extern "C" fn(Id, Id) -> R =
            std::mem::transmute(objc_msgSend as *const ());
        send(object, selector(name))
    }

    unsafe fn pass<A, R>(object: Id, name: &CStr, argument: A) -> R {
        let send: unsafe extern "C" fn(Id, Id, A) -> R =
            std::mem::transmute(objc_msgSend as *const ());
        send(object, selector(name), argument)
    }

    type Work = Option<Box<dyn FnOnce()>>;

    unsafe extern "C" fn work(_: Id, info: *mut c_void) {
        if let Some(work) = (*info.cast::<Work>()).take() {
            work();
        }
    }

    /// Run `then` from a timer of the run loop, outside the host's own
    /// callback: a loop nested in that callback gets no turn.
    fn outside_the_turn(then: impl FnOnce() + 'static) {
        outside_the_turn_in(Duration::ZERO, then);
    }

    /// [`outside_the_turn`], once the loop has had `delay` to fall asleep.
    fn outside_the_turn_in(delay: Duration, then: impl FnOnce() + 'static) {
        // Left in place: the process ends with its case.
        let info: &mut Work = Box::leak(Box::new(Some(Box::new(then))));
        let mut context = TimerContext {
            version: 0,
            info: ptr::from_mut(info).cast(),
            retain: ptr::null(),
            release: ptr::null(),
            description: ptr::null(),
        };
        // SAFETY: on the main thread; the info outlives the timer.
        unsafe {
            let due = CFAbsoluteTimeGetCurrent() + delay.as_secs_f64();
            let timer = CFRunLoopTimerCreate(ptr::null_mut(), due, 0.0, 0, 0, work, &mut context);
            CFRunLoopAddTimer(CFRunLoopGetMain(), timer, kCFRunLoopDefaultMode);
            CFRelease(timer);
        }
    }

    #[repr(C)]
    struct ObserverContext {
        version: isize,
        info: *mut c_void,
        retain: *const c_void,
        release: *const c_void,
        description: *const c_void,
    }

    unsafe extern "C" fn about_to_sleep(_: Id, _: usize, info: *mut c_void) {
        // The worker can be gone.
        let _ = (*info.cast::<mpsc::Sender<()>>()).send(());
    }

    /// Say through `sleeping` when the run loop is next about to sleep in
    /// `mode`, after whatever else observes it then.
    fn before_waiting_in(mode: Id, sleeping: mpsc::Sender<()>) {
        /// `kCFRunLoopBeforeWaiting`.
        const BEFORE_WAITING: usize = 1 << 5;
        // Left in place: the process ends with its case.
        let mut context = ObserverContext {
            version: 0,
            info: ptr::from_mut(Box::leak(Box::new(sleeping))).cast(),
            retain: ptr::null(),
            release: ptr::null(),
            description: ptr::null(),
        };
        // SAFETY: on the main thread; the info outlives the observer.
        unsafe {
            let observer = CFRunLoopObserverCreate(
                ptr::null_mut(),
                BEFORE_WAITING,
                0,
                isize::MAX,
                about_to_sleep,
                &mut context,
            );
            CFRunLoopAddObserver(CFRunLoopGetMain(), observer, mode);
            CFRelease(observer);
        }
    }

    /// What the last event left behind.
    #[derive(Clone, Copy, Default)]
    struct Last {
        runs: u32,
        frames: u64,
        /// The width of the tree's root.
        width: f32,
    }

    /// A task's change arrives while the loop runs in the tracking mode, as
    /// under an open menu; with `resize`, after the window changed its size.
    fn wake_while_tracking(resize: Option<[f64; 2]>) {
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
        let application =
            application.window(Window::new().size(Size::new(600.0, 400.0)).view(move |_| {
                ran.set(ran.get() + 1);
                View::new()
                    .class("w-full")
                    .child(Text::new(format!("count {}", count.get())))
            }));
        let last = Rc::new(Cell::new(Last::default()));
        // What the last event before the mode ended had left.
        let during = Rc::new(Cell::new(None::<Last>));
        let done = Rc::new(Cell::new(false));
        let checked = Rc::clone(&done);
        let mut before = Last::default();
        // The frames when the woken view ran, before its own frame.
        let mut at_run = None;
        run(application, move |seen| {
            let id = seen.context.shared.window_ids()[0];
            let tree = &seen.context.windows.get_mut(id).expect("open").tree;
            // The view's own node, as wide as the window.
            let view = tree.get(tree.root()).expect("root").children[0];
            last.set(Last {
                runs: runs.get(),
                frames: seen.app.frames(),
                width: seen.app.rect(view).map_or(0.0, |rect| rect[2]),
            });
            if before.runs > 0 && runs.get() > before.runs && at_run.is_none() {
                at_run = Some(seen.app.frames());
            }
            if seen.timer(ACT) {
                before = last.get();
                let (signal, last, during) = (signal.clone(), Rc::clone(&last), Rc::clone(&during));
                // The window is never freed once made.
                let window = ptr::from_ref(seen.window);
                outside_the_turn(move || {
                    if let Some(size) = resize {
                        // SAFETY: the platform keeps its window for good.
                        unsafe { &*window }.set_content_size(size);
                    }
                    // Not before the mode is about to sleep, so that entering
                    // it does not serve the wake.
                    let (sleeping, asleep) = mpsc::channel();
                    thread::spawn(move || {
                        if asleep.recv_timeout(SETTLE).is_ok() {
                            signal.set();
                        }
                    });
                    // SAFETY: a mode of AppKit.
                    before_waiting_in(unsafe { NSEventTrackingRunLoopMode }, sleeping);
                    // SAFETY: a mode of AppKit, run on the main thread.
                    unsafe { CFRunLoopRunInMode(NSEventTrackingRunLoopMode, 1.0, 0) };
                    during.set(Some(last.get()));
                });
                seen.after(Duration::from_secs(2), CHECK);
            } else if seen.timer(CHECK) {
                let during = during.get().expect("the mode ran");
                assert_eq!(during.runs - before.runs, 1, "view runs in the mode");
                assert!(seen.shows("count 1"));
                match resize {
                    None => assert_eq!(during.frames - before.frames, 1, "frames in the mode"),
                    Some([width, _]) => {
                        // The resize draws a frame of its own, before the wake.
                        let at_run = at_run.expect("the view ran");
                        assert!(during.frames > at_run, "no frame of the new value");
                        assert_eq!(before.width, 600.0);
                        assert_eq!(f64::from(during.width), width, "the frame's width");
                    }
                }
                checked.set(true);
                seen.window.close();
            }
        });
        assert!(done.get());
    }

    fn tracking() {
        wake_while_tracking(None);
    }

    /// A live resize needs a hand on the mouse. This has its run loop mode and
    /// a changed content size, not AppKit's own drag loop, its `inLiveResize`
    /// state, or the notifications that begin and end it.
    fn resizing() {
        wake_while_tracking(Some([500.0, 300.0]));
    }

    /// A clipboard that only records, so the computer's is left alone.
    #[derive(Default)]
    struct Clipboard(RefCell<Vec<String>>);

    impl PlatformHost for Clipboard {
        fn copy_to_clipboard(&self, text: &str) -> Result<(), MikuiError> {
            self.0.borrow_mut().push(text.to_owned());
            Ok(())
        }

        fn share(&self, _: ShareRequest) -> Result<(), MikuiError> {
            Ok(())
        }
    }

    thread_local! {
        static KEY_WINDOW: Cell<Id> = const { Cell::new(ptr::null_mut()) };
    }

    unsafe extern "C" fn key_window(_: Id, _: Id) -> Id {
        KEY_WINDOW.get()
    }

    /// An Edit menu whose items have nil targets, and `window` as the one
    /// their actions go to, which a window that was never key is not.
    struct EditMenu(Id);

    impl EditMenu {
        fn install(window: &AppKitWindow) -> Self {
            KEY_WINDOW.set(window.as_raw().as_ptr());
            // SAFETY: a subclass of the application's class that adds no
            // state, made once in this process, on the main thread.
            unsafe {
                let class = objc_getClass(c"NSApplication".as_ptr());
                let app: Id = query(class, c"sharedApplication");
                let name = c"MikuiKeyedTestApplication".as_ptr();
                let keyed = objc_allocateClassPair(object_getClass(app), name, 0);
                assert!(!keyed.is_null());
                let get = key_window as *const c_void;
                for method in [c"keyWindow", c"_keyWindow"] {
                    class_addMethod(keyed, selector(method), get, c"@@:".as_ptr());
                }
                objc_registerClassPair(keyed);
                object_setClass(app, keyed);
                install_menu_bar(
                    &MenuBar::new().menu(
                        Menu::new("Edit")
                            .item(MenuItem::copy("Copy"))
                            .item(MenuItem::select_all("Select All")),
                    ),
                );
                let bar: Id = query(app, c"mainMenu");
                let item: Id = pass(bar, c"itemAtIndex:", 0_isize);
                Self(query(item, c"submenu"))
            }
        }

        /// Choose an item as the user does; it must be enabled.
        fn choose(&self, index: isize) {
            // SAFETY: a live menu, on the main thread.
            unsafe {
                query::<()>(self.0, c"update");
                let item: Id = pass(self.0, c"itemAtIndex:", index);
                let enabled: Bool = query(item, c"isEnabled");
                assert!(enabled != Bool::from(false), "item {index}");
                pass::<_, ()>(self.0, c"performActionForItemAtIndex:", index);
            }
        }
    }

    const COPY: isize = 0;
    const SELECT_ALL: isize = 1;

    fn hidden() {
        const FOCUSED: TimerToken = TimerToken::new(102);
        const EDIT: TimerToken = TimerToken::new(103);
        const TYPE: TimerToken = TimerToken::new(104);
        const SELECT: TimerToken = TimerToken::new(105);
        const COPIED: TimerToken = TimerToken::new(106);
        let application = Application::new();
        let count = application.state(0_u32);
        let text = application.state(String::from("ab"));
        let runs = Rc::new(Cell::new(0_u32));
        let ran = Rc::clone(&runs);
        let application = application.window(Window::new().view(move |_| {
            ran.set(ran.get() + 1);
            View::new()
                .child(Text::new(format!("count {}", count.get())))
                .child(
                    TextField::new("")
                        .value(text.get())
                        .on_change(move |new| text.set(new)),
                )
        }));
        let clipboard = Rc::new(Clipboard::default());
        let done = Rc::new(Cell::new(false));
        let checked = Rc::clone(&done);
        let written = Rc::clone(&clipboard);
        // The view runs and the frames when the window was covered.
        let mut covered = None::<(u32, u64)>;
        let (mut again, mut waited) = (false, false);
        // Counted apart from the frames, which only a drawable adds to.
        let mut redraws = 0;
        let mut menu = None;
        run_hosted(application, Some(clipboard), false, move |seen| {
            if let Some((before, _)) = covered {
                redraws += u32::from(matches!(seen.context.event, PlatformEvent::Redraw(_)));
                if !again && runs.get() > before {
                    // The first change ran the view at once. This one waits
                    // for a redraw, which a covered window does not get.
                    again = true;
                    count.set(2);
                } else if seen.timer(PATIENCE) && !waited {
                    waited = true;
                    assert_eq!(runs.get() - before, 1, "the second run waits");
                }
            }
            if seen.timer(ACT) {
                menu = Some(EditMenu::install(seen.window));
                seen.click("TextField");
                seen.after(SETTLE, FOCUSED);
            } else if seen.timer(FOCUSED) {
                COVERED.set(true);
                covered = Some((runs.get(), seen.app.frames()));
                count.set(1);
                seen.after(SETTLE, EDIT);
            } else if seen.timer(EDIT) {
                let (before, _) = covered.expect("covered");
                assert!(waited, "no patience ran out");
                assert_eq!(runs.get() - before, 2, "view runs");
                assert!(seen.shows("count 2"));
                text.set("xy".into());
                seen.after(SETTLE, TYPE);
            } else if seen.timer(TYPE) {
                // The key code of C.
                seen.window.__debug_post_key(8, "c");
                seen.after(SETTLE, SELECT);
            } else if seen.timer(SELECT) {
                menu.as_ref().expect("installed").choose(SELECT_ALL);
                seen.after(SETTLE, COPIED);
            } else if seen.timer(COPIED) {
                menu.as_ref().expect("installed").choose(COPY);
                seen.after(SETTLE, CHECK);
            } else if seen.timer(CHECK) {
                // The field's text with what was typed into it.
                assert_eq!(*written.0.borrow(), ["xyc"]);
                assert_eq!(redraws, 0, "redraws");
                assert_eq!(seen.app.frames(), covered.expect("covered").1, "frames");
                checked.set(true);
                seen.window.close();
            }
        });
        assert!(done.get());
    }

    fn timers() {
        const SECOND: TimerToken = TimerToken::new(102);
        let application = Application::new().window(Window::new().child(Text::new("open")));
        let fired = Rc::new(RefCell::new(Vec::new()));
        let asked = Rc::new(Cell::new(false));
        let (log, closed) = (Rc::clone(&fired), Rc::clone(&asked));
        run(application, move |seen| {
            if seen.timer(ACT) {
                seen.after(Duration::from_millis(20), CHECK);
                seen.after(Duration::from_millis(20), SECOND);
                // Both are due when the next turn begins.
                thread::sleep(Duration::from_millis(100));
            } else if seen.timer(CHECK) {
                log.borrow_mut().push("first");
                seen.window.close();
            } else if seen.timer(SECOND) {
                log.borrow_mut().push("second");
            } else if matches!(seen.context.event, PlatformEvent::CloseRequested(_)) {
                closed.set(true);
            }
        });
        // Past anything the run could have left in the loop.
        // SAFETY: a mode of the run loop, on the main thread.
        unsafe { CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.5, 0) };
        assert_eq!(*fired.borrow(), ["first"]);
        assert!(asked.get(), "the application heard of the close");
    }

    /// A button's focus is in the interaction state alone; a field's is also
    /// in its tree, which would hide a lost one.
    fn replaced() {
        const PRESS: TimerToken = TimerToken::new(102);
        let application = Application::new().window(Window::new().child(Button::new("old")));
        let pressed = Rc::new(RefCell::new(Vec::new()));
        let done = Rc::new(Cell::new(false));
        let checked = Rc::clone(&done);
        let mut button = None;
        run(application, move |seen| {
            if seen.timer(ACT) {
                let press = |name: u8| {
                    let pressed = Rc::clone(&pressed);
                    move || pressed.borrow_mut().push(name)
                };
                let mut other = Mikui::new()
                    .child(Button::new("first").on_press(press(1)))
                    .child(Button::new("second").on_press(press(2)));
                let id = seen.context.shared.window_ids()[0];
                let window = seen.context.windows.get_mut(id).expect("open");
                std::mem::swap(&mut window.tree, other.tree_mut());
                window.interaction.bind(&window.tree);
                let second = window.tree.get(window.tree.root()).expect("root").children[1];
                window.interaction.focused_node = Some(second);
                button = Some(second);
                seen.context.platform.request_redraw(id);
                seen.after(SETTLE, PRESS);
            } else if seen.timer(PRESS) {
                let id = seen.context.shared.window_ids()[0];
                let window = seen.context.windows.get_mut(id).expect("open");
                assert_eq!(window.interaction.focused_node, button, "the focus");
                // The key code of Return.
                seen.window.__debug_post_key(36, "\r");
                seen.after(SETTLE, CHECK);
            } else if seen.timer(CHECK) {
                assert_eq!(*pressed.borrow(), [2]);
                checked.set(true);
                seen.window.close();
            }
        });
        assert!(done.get());
    }

    fn retry() {
        const UNCOVER: TimerToken = TimerToken::new(102);
        let application = Application::new().window(Window::new().child(Text::new("still")));
        let done = Rc::new(Cell::new(false));
        let checked = Rc::clone(&done);
        // Once the window gives no drawable: R for a redraw, T for the tick
        // at which the app's own slowing retries of an unseen frame are due.
        let mut log = None::<String>;
        let mut before = 0;
        run(application, move |seen| {
            if let Some(log) = &mut log {
                if matches!(seen.context.event, PlatformEvent::Redraw(_)) {
                    log.push('R');
                } else if seen.timer(TICK) {
                    log.push('T');
                }
            }
            let id = seen.context.shared.window_ids()[0];
            if seen.timer(ACT) {
                // The window still counts as shown, but gives no drawable.
                COVERED.set(true);
                (log, before) = (Some(String::new()), seen.app.frames());
                seen.context.platform.request_redraw(id);
                seen.after(SETTLE, UNCOVER);
            } else if seen.timer(UNCOVER) {
                let log = log.take().expect("covered");
                // One retry at once, and the next frame only at a tick. On a
                // slow machine a first, short tick can be due before the
                // retry; the later ones are longer.
                assert!(log.split('T').any(|frames| frames == "RR"), "{log:.40}");
                assert!(log.matches('R').count() < 30, "{log:.40}");
                assert_eq!(seen.app.frames(), before);
                COVERED.set(false);
                seen.context.platform.request_redraw(id);
                seen.after(SETTLE, CHECK);
            } else if seen.timer(CHECK) {
                assert_eq!(seen.app.frames(), before + 1);
                checked.set(true);
                seen.window.close();
            }
        });
        assert!(done.get());
    }

    fn headless() {
        // This process runs this case only, on one thread so far.
        std::env::set_var("HEADLESS", "1");
        let runs = Rc::new(Cell::new(0_u32));
        let ran = Rc::clone(&runs);
        let application = Application::new().window(Window::new().view(move |_| {
            ran.set(ran.get() + 1);
            Text::new("unseen")
        }));
        __debug_run_application_on_appkit(application, None, |_, _, _| panic!("a window"))
            .expect("run");
        assert_eq!(runs.get(), 1, "view runs");
        // A process launches once, so the run has not launched.
        assert!(AppKitApplication::launch().is_ok());
    }

    fn own_clipboard() {
        const FOCUSED: TimerToken = TimerToken::new(102);
        const COPIED: TimerToken = TimerToken::new(103);
        // Nothing else has this, so the pasteboard cannot hold it by chance.
        let text = format!("mikui-own-clipboard-{}", std::process::id());
        let field = TextField::new(text.clone());
        let application = Application::new().window(Window::new().child(field));
        let clipboard = Rc::new(Clipboard::default());
        let written = Rc::clone(&clipboard);
        let mut menu = None;
        run_hosted(application, Some(clipboard), true, move |seen| {
            if seen.timer(ACT) {
                menu = Some(EditMenu::install(seen.window));
                seen.click("TextField");
                seen.after(SETTLE, FOCUSED);
            } else if seen.timer(FOCUSED) {
                menu.as_ref().expect("installed").choose(SELECT_ALL);
                seen.after(SETTLE, COPIED);
            } else if seen.timer(COPIED) {
                menu.as_ref().expect("installed").choose(COPY);
                seen.after(SETTLE, CHECK);
            } else if seen.timer(CHECK) {
                seen.window.close();
            }
        });
        assert_ne!(pasteboard_text().as_ref(), Some(&text), "the pasteboard");
        assert_eq!(*written.0.borrow(), [text]);
    }

    /// A clipboard that answers when [`LateClipboard::answer`] is called.
    #[derive(Default)]
    struct LateClipboard {
        written: RefCell<Vec<String>>,
        waiting: RefCell<Vec<Box<dyn FnOnce()>>>,
    }

    impl LateClipboard {
        fn answer(&self) {
            let waiting = self.waiting.take();
            assert!(!waiting.is_empty(), "no call waits");
            for answer in waiting {
                answer();
            }
        }
    }

    impl PlatformHost for LateClipboard {
        fn copy_to_clipboard(&self, text: &str) -> Result<(), MikuiError> {
            self.written.borrow_mut().push(text.to_owned());
            Ok(())
        }

        fn copy_to_clipboard_then(
            &self,
            text: &str,
            done: Box<dyn FnOnce(Result<(), MikuiError>)>,
        ) {
            self.written.borrow_mut().push(text.to_owned());
            self.waiting
                .borrow_mut()
                .push(Box::new(move || done(Ok(()))));
        }

        fn paste_from_clipboard(&self, done: Box<dyn FnOnce(Result<String, MikuiError>)>) {
            self.waiting
                .borrow_mut()
                .push(Box::new(move || done(Ok("pasted".into()))));
        }

        fn share(&self, _: ShareRequest) -> Result<(), MikuiError> {
            Ok(())
        }
    }

    /// A key press with Command held, queued behind the events already there.
    fn command_key(window: &AppKitWindow, code: u16, key: &CStr) {
        #[repr(C)]
        struct Point(f64, f64);
        const KEY_DOWN: usize = 10;
        const COMMAND: usize = 1 << 20;
        // SAFETY: an open window, on the main thread, and each message has the
        // signature it is sent with.
        unsafe {
            let number: isize = query(window.as_raw().as_ptr(), c"windowNumber");
            let class = objc_getClass(c"NSString".as_ptr());
            let text: Id = pass(class, c"stringWithUTF8String:", key.as_ptr());
            let make: unsafe extern "C" fn(
                Id,
                Id,
                usize,
                Point,
                usize,
                f64,
                isize,
                Id,
                Id,
                Id,
                Bool,
                u16,
            ) -> Id = std::mem::transmute(objc_msgSend as *const ());
            let event = make(
                objc_getClass(c"NSEvent".as_ptr()),
                selector(c"keyEventWithType:location:modifierFlags:timestamp:windowNumber:context:characters:charactersIgnoringModifiers:isARepeat:keyCode:"),
                KEY_DOWN,
                Point(0.0, 0.0),
                COMMAND,
                0.0,
                number,
                ptr::null_mut(),
                text,
                text,
                Bool::from(false),
                code,
            );
            let app: Id = query(
                objc_getClass(c"NSApplication".as_ptr()),
                c"sharedApplication",
            );
            let post: unsafe extern "C" fn(Id, Id, Id, Bool) =
                std::mem::transmute(objc_msgSend as *const ());
            post(
                app,
                selector(c"postEvent:atStart:"),
                event,
                Bool::from(false),
            );
        }
    }

    /// The values of the tree's fields.
    fn field_values(seen: &mut Seen<'_, '_, '_>) -> Vec<String> {
        let id = seen.context.shared.window_ids()[0];
        let tree = &seen.context.windows.get_mut(id).expect("open").tree;
        tree.nodes()
            .filter_map(|node| match &node.kind {
                NodeKind::TextField(field) => Some(field.value.clone()),
                _ => None,
            })
            .collect()
    }

    /// The caret blinks each half second from the last edit or move, and draws a
    /// frame of its own. Steps of [`SETTLE`] would answer as it does, so the
    /// answer comes this much later, and [`ANSWERED`] ends before the next.
    const BETWEEN_BLINKS: Duration = Duration::from_millis(200);
    /// Long enough for the turns that a late result takes.
    const ANSWERED: Duration = Duration::from_millis(150);

    fn late_cut() {
        late_edit(c"x", 7, "");
    }

    fn late_paste() {
        late_edit(c"v", 9, "pasted");
    }

    /// Select all of a field bound to a state, press Command and `key`, and
    /// answer the clipboard in a later turn.
    fn late_edit(key: &'static CStr, code: u16, after: &'static str) {
        const FOCUSED: TimerToken = TimerToken::new(102);
        const SELECTED: TimerToken = TimerToken::new(103);
        const ASKED: TimerToken = TimerToken::new(104);
        let application = Application::new();
        let text = application.state(String::from("hello"));
        let runs = Rc::new(Cell::new(0_u32));
        let ran = Rc::clone(&runs);
        let application = application.window(Window::new().view(move |_| {
            ran.set(ran.get() + 1);
            TextField::new("")
                .value(text.get())
                .on_change(move |new| text.set(new))
        }));
        let clipboard = Rc::new(LateClipboard::default());
        let host = Rc::clone(&clipboard);
        let done = Rc::new(Cell::new(false));
        let checked = Rc::clone(&done);
        let mut before = (0, 0);
        run_hosted(application, Some(clipboard), true, move |seen| {
            if seen.timer(ACT) {
                seen.click("TextField");
                seen.after(SETTLE, FOCUSED);
            } else if seen.timer(FOCUSED) {
                command_key(seen.window, 0, c"a");
                seen.after(SETTLE, SELECTED);
            } else if seen.timer(SELECTED) {
                command_key(seen.window, code, key);
                seen.after(SETTLE + BETWEEN_BLINKS, ASKED);
            } else if seen.timer(ASKED) {
                assert_eq!(field_values(seen), ["hello"], "before the answer");
                before = (runs.get(), seen.app.frames());
                // From a timer the host does not hear of, as a real answer
                // comes: the wake is then all that brings a turn.
                let host = Rc::clone(&host);
                outside_the_turn(move || host.answer());
                seen.after(ANSWERED, CHECK);
            } else if seen.timer(CHECK) {
                assert_eq!(field_values(seen), [after]);
                assert_eq!(runs.get() - before.0, 1, "view runs");
                assert_eq!(seen.app.frames() - before.1, 1, "frames");
                assert_eq!(native_document(seen.window), after, "the text session");
                let root = seen.window.content_view().as_raw().as_ptr();
                let values: Vec<_> = ax::all(root).iter().map(ax::Element::value).collect();
                assert!(values.iter().any(|value| value == after), "{values:?}");
                if key == c"x" {
                    assert_eq!(*host.written.borrow(), ["hello"]);
                }
                checked.set(true);
                seen.window.close();
            }
        });
        assert!(done.get());
    }

    /// The type of the event AppKit took from its queue last.
    fn current_event_type() -> usize {
        // SAFETY: AppKit's names and classes, used on the main thread.
        unsafe {
            let class = objc_getClass(c"NSApplication".as_ptr());
            let app: Id = query(class, c"sharedApplication");
            let event: Id = query(app, c"currentEvent");
            if event.is_null() {
                0
            } else {
                query(event, c"type")
            }
        }
    }

    fn late_paste_before_a_key() {
        paste_and_type(false);
    }

    fn late_paste_behind_motion() {
        paste_and_type(true);
    }

    /// Select all of a field, paste, and have the answer ready when a key is
    /// next in AppKit's queue; with `motion`, while a motion of the pointer is
    /// captured and not yet applied.
    fn paste_and_type(motion: bool) {
        const FOCUSED: TimerToken = TimerToken::new(102);
        const SELECTED: TimerToken = TimerToken::new(103);
        const ASKED: TimerToken = TimerToken::new(104);
        const MOUSE_MOVED: usize = 5;
        let application = Application::new();
        let text = application.state(String::from("hello"));
        let application = application.window(Window::new().view(move |_| {
            TextField::new("")
                .value(text.get())
                .on_change(move |new| text.set(new))
        }));
        let clipboard = Rc::new(LateClipboard::default());
        let host = Rc::clone(&clipboard);
        let done = Rc::new(Cell::new(false));
        let checked = Rc::clone(&done);
        let mut armed = false;
        run_hosted(application, Some(clipboard), true, move |seen| {
            if seen.timer(ACT) {
                seen.click("TextField");
                seen.after(SETTLE, FOCUSED);
            } else if seen.timer(FOCUSED) {
                command_key(seen.window, 0, c"a");
                seen.after(SETTLE, SELECTED);
            } else if seen.timer(SELECTED) {
                command_key(seen.window, 9, c"v");
                seen.after(SETTLE + BETWEEN_BLINKS, ASKED);
            } else if seen.timer(ASKED) {
                assert_eq!(field_values(seen), ["hello"], "before the answer");
                if motion {
                    armed = true;
                    seen.window.__debug_post_mouse(MOUSE_MOVED, 1.0, 1.0);
                } else {
                    let host = Rc::clone(&host);
                    let window = ptr::from_ref(seen.window);
                    outside_the_turn(move || {
                        host.answer();
                        // SAFETY: the window of the run, which is open.
                        unsafe { &*window }.__debug_post_key(11, "b");
                    });
                }
                seen.after(SETTLE, CHECK);
            } else if armed
                && matches!(seen.context.event, PlatformEvent::Native(_))
                && current_event_type() == MOUSE_MOVED
            {
                armed = false;
                host.answer();
                seen.window.__debug_post_key(11, "b");
            } else if seen.timer(CHECK) {
                assert!(!armed, "the motion arrived");
                assert_eq!(field_values(seen), ["pastedb"]);
                assert_eq!(native_document(seen.window), "pastedb");
                checked.set(true);
                seen.window.close();
            }
        });
        assert!(done.get());
    }

    /// An assistive technology presses a button in the event in which the
    /// answer of a paste is ready. The press takes the focus from the field.
    fn late_paste_with_a_press() {
        const FOCUSED: TimerToken = TimerToken::new(102);
        const ASKED: TimerToken = TimerToken::new(103);
        let application = Application::new();
        let count = application.state(0_u32);
        let application = application.window(Window::new().view(move |_| {
            View::new().child(TextField::new("").value("first")).child(
                Button::new(format!("count {}", count.get()))
                    .on_press(move || count.update(|count| *count += 1)),
            )
        }));
        let clipboard = Rc::new(LateClipboard::default());
        let host = Rc::clone(&clipboard);
        let done = Rc::new(Cell::new(false));
        let checked = Rc::clone(&done);
        let mut armed = false;
        run_hosted(application, Some(clipboard), true, move |seen| {
            if seen.timer(ACT) {
                seen.click("TextField");
                seen.after(SETTLE, FOCUSED);
            } else if seen.timer(FOCUSED) {
                command_key(seen.window, 9, c"v");
                seen.after(SETTLE + BETWEEN_BLINKS, ASKED);
            } else if seen.timer(ASKED) {
                armed = true;
                let id = seen.context.shared.window_ids()[0];
                seen.context.platform.request_redraw(id);
            } else if armed && matches!(seen.context.event, PlatformEvent::Redraw(_)) {
                armed = false;
                let root = seen.window.content_view().as_raw().as_ptr();
                let button = ax::find(root, "count 0").expect("the button");
                host.answer();
                assert!(button.press(), "the element took the press");
                seen.after(SETTLE, CHECK);
            } else if seen.timer(CHECK) {
                assert!(seen.shows("count 1"), "the press");
                // The focus left the field before the answer was applied.
                assert_eq!(field_values(seen), ["first"]);
                checked.set(true);
                seen.window.close();
            }
        });
        assert!(done.get());
    }

    /// Whether `log`, of redraws `R` and ticks `T`, starts with two attempts: the
    /// retry that was waiting, and one for the change. On a slow machine a tick
    /// is due between them, and adds its own frame and retry to the second.
    fn two_attempts(log: &str) -> bool {
        let mut frames = log.split('T').map(str::len).skip_while(|count| *count == 0);
        match frames.next() {
            Some(2) => true,
            Some(1) => frames.next() == Some(3),
            _ => false,
        }
    }

    /// A paste is answered while a refused frame waits for its retry, which is
    /// refused too: the pasted text gets an attempt of its own.
    fn late_paste_retried() {
        const FOCUSED: TimerToken = TimerToken::new(102);
        const ASKED: TimerToken = TimerToken::new(103);
        const UNCOVER: TimerToken = TimerToken::new(104);
        let application = Application::new().window(Window::new().child(TextField::new("")));
        let clipboard = Rc::new(LateClipboard::default());
        let host = Rc::clone(&clipboard);
        let done = Rc::new(Cell::new(false));
        let checked = Rc::clone(&done);
        // As in `retried_change`, from the answer on.
        let mut log = None::<String>;
        let mut armed = false;
        run_hosted(application, Some(clipboard), true, move |seen| {
            let redraw = matches!(seen.context.event, PlatformEvent::Redraw(_));
            if let Some(log) = &mut log {
                if redraw {
                    log.push('R');
                } else if seen.timer(TICK) {
                    log.push('T');
                }
            }
            if armed && redraw {
                armed = false;
                host.answer();
                log = Some(String::new());
                seen.after(SETTLE, UNCOVER);
            }
            if seen.timer(ACT) {
                seen.click("TextField");
                seen.after(SETTLE, FOCUSED);
            } else if seen.timer(FOCUSED) {
                command_key(seen.window, 9, c"v");
                seen.after(SETTLE + BETWEEN_BLINKS, ASKED);
            } else if seen.timer(ASKED) {
                COVERED.set(true);
                armed = true;
                let id = seen.context.shared.window_ids()[0];
                seen.context.platform.request_redraw(id);
            } else if seen.timer(UNCOVER) {
                let log = log.clone().expect("answered");
                // The retry that was waiting, and one for the paste.
                assert!(two_attempts(&log), "{log:.40}");
                assert_eq!(field_values(seen), ["pasted"]);
                COVERED.set(false);
                let id = seen.context.shared.window_ids()[0];
                seen.context.platform.request_redraw(id);
                seen.after(SETTLE, CHECK);
            } else if seen.timer(CHECK) {
                checked.set(true);
                seen.window.close();
            }
        });
        assert!(done.get());
    }

    fn late_paste_elsewhere() {
        const FOCUSED: TimerToken = TimerToken::new(102);
        const ASKED: TimerToken = TimerToken::new(103);
        const MOVED: TimerToken = TimerToken::new(104);
        let application = Application::new().window(
            Window::new()
                .child(TextField::new("").value("first"))
                .child(TextField::new("").value("second")),
        );
        let clipboard = Rc::new(LateClipboard::default());
        let host = Rc::clone(&clipboard);
        let done = Rc::new(Cell::new(false));
        let checked = Rc::clone(&done);
        let mut values = Vec::new();
        run_hosted(application, Some(clipboard), true, move |seen| {
            if seen.timer(ACT) {
                seen.click("TextField");
                seen.after(SETTLE, FOCUSED);
            } else if seen.timer(FOCUSED) {
                command_key(seen.window, 9, c"v");
                seen.after(SETTLE, ASKED);
            } else if seen.timer(ASKED) {
                values = field_values(seen);
                // Tab gives the next field the focus.
                seen.window.__debug_post_key(48, "\t");
                seen.after(SETTLE, MOVED);
            } else if seen.timer(MOVED) {
                host.answer();
                seen.after(SETTLE, CHECK);
            } else if seen.timer(CHECK) {
                assert_eq!(field_values(seen), values);
                assert_eq!(values, ["first", "second"]);
                checked.set(true);
                seen.window.close();
            }
        });
        assert!(done.get());
    }

    /// The focus has moved to a button, which has no caret whose blink would
    /// draw a frame: what the rejected result did to the tree stays.
    fn late_paste_rejected() {
        const FOCUSED: TimerToken = TimerToken::new(102);
        const ASKED: TimerToken = TimerToken::new(103);
        const MOVED: TimerToken = TimerToken::new(104);
        let application = Application::new().window(
            Window::new()
                .child(TextField::new("").value("first"))
                .child(Button::new("press")),
        );
        let clipboard = Rc::new(LateClipboard::default());
        let host = Rc::clone(&clipboard);
        let done = Rc::new(Cell::new(false));
        let checked = Rc::clone(&done);
        run_hosted(application, Some(clipboard), true, move |seen| {
            let root = seen.window.content_view().as_raw().as_ptr();
            if seen.timer(ACT) {
                seen.click("TextField");
                seen.after(SETTLE, FOCUSED);
            } else if seen.timer(FOCUSED) {
                command_key(seen.window, 9, c"v");
                seen.after(SETTLE, ASKED);
            } else if seen.timer(ASKED) {
                // A click on another control takes the focus from the field.
                seen.click("Button");
                seen.after(SETTLE, MOVED);
            } else if seen.timer(MOVED) {
                assert!(ax::find(root, "press").is_some(), "before the answer");
                let host = Rc::clone(&host);
                outside_the_turn(move || host.answer());
                seen.after(SETTLE, CHECK);
            } else if seen.timer(CHECK) {
                assert_eq!(field_values(seen), ["first"]);
                assert!(ax::find(root, "press").is_some(), "the button");
                checked.set(true);
                seen.window.close();
            }
        });
        assert!(done.get());
    }

    fn late_paste_closed() {
        const FOCUSED: TimerToken = TimerToken::new(102);
        const ASKED: TimerToken = TimerToken::new(103);
        let application = Application::new();
        let text = application.state(String::from("kept"));
        let changes = Rc::new(RefCell::new(Vec::new()));
        let heard = Rc::clone(&changes);
        let application = application.window(Window::new().view(move |_| {
            let heard = Rc::clone(&heard);
            TextField::new("")
                .value(text.get())
                .on_change(move |new| heard.borrow_mut().push(new))
        }));
        let clipboard = Rc::new(LateClipboard::default());
        let host = Rc::clone(&clipboard);
        let closed = Rc::new(Cell::new(false));
        let checked = Rc::clone(&closed);
        run_hosted(application, Some(clipboard), true, move |seen| {
            if seen.timer(ACT) {
                seen.click("TextField");
                seen.after(SETTLE, FOCUSED);
            } else if seen.timer(FOCUSED) {
                command_key(seen.window, 9, c"v");
                seen.after(SETTLE, ASKED);
            } else if seen.timer(ASKED) {
                seen.window.close();
                host.answer();
                checked.set(true);
            }
        });
        assert!(closed.get());
        assert!(changes.borrow().is_empty(), "the field's handler");
    }

    fn graphics_lost() {
        let reasons = Rc::new(RefCell::new(Vec::<String>::new()));
        let heard = Rc::clone(&reasons);
        let application = Application::new()
            .on_graphics_lost(move |reason| heard.borrow_mut().push(reason.to_owned()))
            .window(Window::new().child(Text::new("shown")));
        let done = Rc::new(Cell::new(false));
        let checked = Rc::clone(&done);
        let told = Rc::clone(&reasons);
        // The attempts for a new device take some seconds.
        let (mut checks, mut after) = (0, false);
        run(application, move |seen| {
            if seen.timer(ACT) {
                seen.app.refuse_devices(true);
                seen.app.lose_device();
                seen.after(SETTLE, CHECK);
            } else if seen.timer(CHECK) {
                checks += 1;
                if after {
                    assert_eq!(told.borrow().len(), 1, "told once");
                    assert!(!told.borrow()[0].is_empty());
                    assert!(seen.app.device_lost());
                    assert!(!seen.window.is_closed());
                    checked.set(true);
                    seen.window.close();
                    return;
                }
                after = !told.borrow().is_empty();
                assert!(checks < 30, "the handler was not told");
                seen.after(SETTLE, CHECK);
            }
        });
        assert!(done.get());
    }

    /// Give this process the light or dark setting of a system that has it.
    /// The Mac's own setting stays as it is.
    fn set_system(dark: bool) {
        // SAFETY: AppKit's names and classes, used on the main thread.
        unsafe {
            let name = if dark {
                NSAppearanceNameDarkAqua
            } else {
                NSAppearanceNameAqua
            };
            let class = objc_getClass(c"NSAppearance".as_ptr());
            let appearance: Id = pass(class, c"appearanceNamed:", name);
            assert!(!appearance.is_null());
            let class = objc_getClass(c"NSApplication".as_ptr());
            let app: Id = query(class, c"sharedApplication");
            pass::<_, ()>(app, c"setAppearance:", appearance);
        }
    }

    /// Whether the app's theme and the background of its frames are dark.
    fn looks(seen: &Seen<'_, '_, '_>) -> (bool, bool) {
        (seen.app.is_dark(), seen.app.background_is_dark())
    }

    const DARK: (bool, bool) = (true, true);
    const LIGHT: (bool, bool) = (false, false);

    fn dark_from_the_start() {
        set_system(true);
        let application = Application::new().window(Window::new().child(Text::new("night")));
        let done = Rc::new(Cell::new(false));
        let checked = Rc::clone(&done);
        let mut first = None;
        run(application, move |seen| {
            if first.is_none() && seen.app.frames() > 0 {
                first = Some((seen.app.frames(), looks(seen)));
            }
            if seen.timer(ACT) {
                // AppKit can ask for another frame after it on a cold machine.
                assert_eq!(first, Some((1, DARK)), "the first frame");
                assert_eq!(looks(seen), DARK);
                checked.set(true);
                seen.window.close();
            }
        });
        assert!(done.get());
    }

    fn system_changes() {
        const DARKENED: TimerToken = TimerToken::new(102);
        const LIGHTENED: TimerToken = TimerToken::new(103);
        const STILL: TimerToken = TimerToken::new(104);
        set_system(false);
        let application = Application::new().window(Window::new().child(Text::new("dusk")));
        let done = Rc::new(Cell::new(false));
        let checked = Rc::clone(&done);
        let mut before = 0;
        // From a timer the host does not hear of, once all is quiet.
        let change = |dark| {
            outside_the_turn_in(Duration::from_millis(300), move || set_system(dark));
        };
        run(application, move |seen| {
            if seen.timer(ACT) {
                assert_eq!(looks(seen), LIGHT);
                before = seen.app.frames();
                change(true);
                seen.after(SETTLE, DARKENED);
            } else if seen.timer(DARKENED) {
                assert_eq!(seen.app.frames(), before + 1, "frames of the change");
                assert_eq!(looks(seen), DARK);
                change(false);
                seen.after(SETTLE, LIGHTENED);
            } else if seen.timer(LIGHTENED) {
                assert_eq!(seen.app.frames(), before + 2, "frames of the change back");
                assert_eq!(looks(seen), LIGHT);
                seen.after(SETTLE, STILL);
            } else if seen.timer(STILL) {
                assert_eq!(seen.app.frames(), before + 2, "frames since");
                checked.set(true);
                seen.window.close();
            }
        });
        assert!(done.get());
    }

    fn pinned_light() {
        pinned(ThemeMode::Light, true);
    }

    fn pinned_dark() {
        pinned(ThemeMode::Dark, false);
    }

    /// A window pinned to `mode` on a system whose setting is `system_dark`,
    /// which then changes and changes back.
    fn pinned(mode: ThemeMode, system_dark: bool) {
        const OTHER: TimerToken = TimerToken::new(102);
        const BACK: TimerToken = TimerToken::new(103);
        set_system(system_dark);
        let own = if system_dark { LIGHT } else { DARK };
        let application = Application::new()
            .appearance(mode)
            .window(Window::new().child(Text::new("pinned")));
        let done = Rc::new(Cell::new(false));
        let checked = Rc::clone(&done);
        let (mut before, mut redraws) = (None, 0);
        run(application, move |seen| {
            if before.is_some() {
                redraws += u32::from(matches!(seen.context.event, PlatformEvent::Redraw(_)));
            }
            if seen.timer(ACT) {
                assert_eq!(looks(seen), own);
                before = Some(seen.app.frames());
                set_system(!system_dark);
                seen.after(SETTLE, OTHER);
            } else if seen.timer(OTHER) {
                assert_eq!(looks(seen), own);
                set_system(system_dark);
                seen.after(SETTLE, BACK);
            } else if seen.timer(BACK) {
                assert_eq!(looks(seen), own);
                assert_eq!(Some(seen.app.frames()), before, "frames");
                assert_eq!(redraws, 0, "redraws");
                checked.set(true);
                seen.window.close();
            }
        });
        assert!(done.get());
    }

    fn theme_set_later() {
        const CLICKED: TimerToken = TimerToken::new(102);
        const CHANGED: TimerToken = TimerToken::new(103);
        const BACK: TimerToken = TimerToken::new(104);
        set_system(true);
        let application = Application::new();
        let count = application.state(0_u32);
        let application = application.window(Window::new().view(move |_| {
            Button::new(format!("count {}", count.get()))
                .on_press(move || count.update(|count| *count += 1))
        }));
        let done = Rc::new(Cell::new(false));
        let checked = Rc::clone(&done);
        run(application, move |seen| {
            if seen.timer(ACT) {
                assert_eq!(looks(seen), DARK);
                seen.app.set_dark_theme(false);
                seen.click("Button");
                seen.after(SETTLE, CLICKED);
            } else if seen.timer(CLICKED) {
                assert!(seen.shows("count 1"), "the view ran");
                assert_eq!(looks(seen), LIGHT);
                set_system(false);
                seen.after(SETTLE, CHANGED);
            } else if seen.timer(CHANGED) {
                set_system(true);
                seen.after(SETTLE, BACK);
            } else if seen.timer(BACK) {
                assert_eq!(looks(seen), LIGHT);
                checked.set(true);
                seen.window.close();
            }
        });
        assert!(done.get());
    }

    fn covered_change() {
        const UNCOVER: TimerToken = TimerToken::new(102);
        set_system(false);
        let application = Application::new().window(Window::new().child(Text::new("unseen")));
        let done = Rc::new(Cell::new(false));
        let checked = Rc::clone(&done);
        // The frames when the window was covered, and the redraws since.
        let mut covered = None::<(u64, u32)>;
        run_window(application, false, move |seen| {
            if let Some((_, redraws)) = &mut covered {
                *redraws += u32::from(matches!(seen.context.event, PlatformEvent::Redraw(_)));
            }
            if seen.timer(ACT) {
                COVERED.set(true);
                covered = Some((seen.app.frames(), 0));
                set_system(true);
                seen.after(SETTLE, UNCOVER);
            } else if seen.timer(UNCOVER) {
                let (before, redraws) = covered.take().expect("covered");
                assert_eq!((seen.app.frames(), redraws), (before, 0));
                assert!(seen.app.is_dark());
                COVERED.set(false);
                // As AppKit does when the window shows again.
                seen.window.request_redraw();
                seen.window.wake_for_retry();
                seen.after(SETTLE, CHECK);
            } else if seen.timer(CHECK) {
                assert_eq!(looks(seen), DARK);
                checked.set(true);
                seen.window.close();
            }
        });
        assert!(done.get());
    }

    /// The system turns dark, and an assistive technology presses the button in
    /// the same event: ahead of the frame of the change, or behind the last one.
    fn press_at_a_change(after_the_frame: bool) {
        const PRESS: TimerToken = TimerToken::new(102);
        set_system(false);
        let application = Application::new();
        let count = application.state(0_u32);
        let application = application.window(Window::new().view(move |_| {
            Button::new(format!("count {}", count.get()))
                .on_press(move || count.update(|count| *count += 1))
        }));
        let done = Rc::new(Cell::new(false));
        let checked = Rc::clone(&done);
        let mut armed = false;
        run(application, move |seen| {
            let mut press = false;
            if seen.timer(ACT) {
                assert_eq!(looks(seen), LIGHT);
                if after_the_frame {
                    armed = true;
                    let id = seen.context.shared.window_ids()[0];
                    seen.context.platform.request_redraw(id);
                } else {
                    seen.after(Duration::from_millis(50), PRESS);
                }
            } else if seen.timer(PRESS) {
                press = true;
            } else if armed && matches!(seen.context.event, PlatformEvent::Redraw(_)) {
                armed = false;
                press = true;
            } else if seen.timer(CHECK) {
                assert!(seen.shows("count 1"), "the press");
                assert_eq!(looks(seen), DARK);
                checked.set(true);
                seen.window.close();
            }
            if press {
                let root = seen.window.content_view().as_raw().as_ptr();
                let button = ax::find(root, "count 0").expect("the button");
                set_system(true);
                assert!(button.press(), "the element took the press");
                seen.after(SETTLE, CHECK);
            }
        });
        assert!(done.get());
    }

    fn press_before_the_frame() {
        press_at_a_change(false);
    }

    fn press_after_the_frame() {
        press_at_a_change(true);
    }

    /// The system turns dark while a refused frame waits for its retry, which
    /// is refused too: the new colours get an attempt of their own. `seen_by`
    /// picks the event, after the refused frame, at which the system changes.
    fn retried_change(seen_by: fn(&PlatformEvent) -> bool) {
        const UNCOVER: TimerToken = TimerToken::new(102);
        set_system(false);
        let application = Application::new().window(Window::new().child(Text::new("still")));
        let done = Rc::new(Cell::new(false));
        let checked = Rc::clone(&done);
        // R for a redraw since the change, T for a tick, at which the app's own
        // retries of an unseen frame are due.
        let mut log = None::<String>;
        let (mut armed, mut refused) = (false, false);
        run(application, move |seen| {
            let redraw = matches!(seen.context.event, PlatformEvent::Redraw(_));
            if let Some(log) = &mut log {
                if redraw {
                    log.push('R');
                } else if seen.timer(TICK) {
                    log.push('T');
                }
            }
            refused |= armed && redraw;
            if refused && log.is_none() && seen_by(seen.context.event) {
                armed = false;
                set_system(true);
                log = Some(String::new());
                seen.after(SETTLE, UNCOVER);
            }
            let id = seen.context.shared.window_ids()[0];
            if seen.timer(ACT) {
                COVERED.set(true);
                armed = true;
                seen.context.platform.request_redraw(id);
            } else if seen.timer(UNCOVER) {
                let log = log.clone().expect("changed");
                // The retry that was waiting, and one for the change.
                assert!(two_attempts(&log), "{log:.40}");
                COVERED.set(false);
                seen.context.platform.request_redraw(id);
                seen.after(SETTLE, CHECK);
            } else if seen.timer(CHECK) {
                assert_eq!(looks(seen), DARK);
                checked.set(true);
                seen.window.close();
            }
        });
        assert!(done.get());
    }

    /// The end of the turn of the refused frame sees the change.
    fn retried_after_waiting() {
        retried_change(|event| matches!(event, PlatformEvent::Redraw(_)));
    }

    /// The retried frame itself sees the change.
    fn retried_after_redraw() {
        retried_change(|event| matches!(event, PlatformEvent::Native(_)));
    }

    /// The input half of the retry's turn sees the change.
    fn retried_after_input() {
        retried_change(|event| *event == PlatformEvent::Waiting);
    }

    /// Who was told of an event, and its kind.
    #[derive(Debug, PartialEq)]
    enum Told {
        Observer(&'static str),
        Hook(&'static str),
    }

    /// The hook's name for `event`.
    fn kind(event: &PlatformEvent) -> &'static str {
        match event {
            PlatformEvent::Started => "started",
            PlatformEvent::Wake => "wake",
            PlatformEvent::Waiting => "waiting",
            PlatformEvent::Timer(_) => "timer",
            PlatformEvent::Redraw(_) => "redraw",
            PlatformEvent::CloseRequested(_) => "close",
            PlatformEvent::Native(_) => "native",
            _ => "other",
        }
    }

    fn measured() {
        let application = Application::new();
        let count = application.state(0_u32);
        let application = application
            .window(Window::new().view(move |_| Text::new(format!("count {}", count.get()))));
        let told = Rc::new(RefCell::new(Vec::new()));
        let drawn = Rc::new(Cell::new(false));
        let due = Rc::new(Cell::new(false));
        let (hooked, redrawn, close) = (Rc::clone(&told), Rc::clone(&drawn), Rc::clone(&due));
        __debug_measure_next_run(move |event| {
            hooked.borrow_mut().push(Told::Hook(event.kind));
            if event.kind == "redraw" && event.frame == Some(FrameOutcome::Drawn) {
                redrawn.set(true);
            }
            close.replace(false).then_some(DebugInput::Close)
        });
        let observed = Rc::clone(&told);
        run(application, move |seen| {
            observed
                .borrow_mut()
                .push(Told::Observer(kind(seen.context.event)));
            if seen.timer(ACT) {
                count.set(1);
                seen.after(SETTLE, CHECK);
            } else if seen.timer(CHECK) {
                due.set(true);
                // Only if the hook's answer does not close the window.
                seen.after(SETTLE, ACT);
            }
            if seen.timer(ACT) && seen.shows("count 1") {
                seen.window.close();
            }
        });
        assert!(drawn.get(), "no drawn frame was reported on a redraw");

        let told = told.borrow();
        for pair in told.chunks(2) {
            let [Told::Observer(seen), Told::Hook(reported)] = pair else {
                panic!("an event was not reported once: {pair:?}");
            };
            assert_eq!(seen, reported);
        }
        let closes = told.iter().filter(|told| **told == Told::Hook("close"));
        assert_eq!(closes.count(), 1);
        assert_eq!(told.last(), Some(&Told::Hook("close")));
    }

    fn measured_close_at_start() {
        let application = Application::new().window(Window::new().child(Text::new("shut")));
        let told = Rc::new(RefCell::new(Vec::new()));
        let hooked = Rc::clone(&told);
        __debug_measure_next_run(move |event| {
            hooked.borrow_mut().push(event.kind);
            (event.kind == "started").then_some(DebugInput::Close)
        });
        __debug_run_application_on_appkit(application, None, |_, _, _| {}).expect("run");
        assert_eq!(*told.borrow(), ["started", "close"]);
    }

    fn measured_refused() {
        let application = Application::new().window(Window::new().child(Text::new("open")));
        __debug_measure_next_run(|_| Some(DebugInput::Press));
        let error = __debug_run_application_on_appkit(application, None, |_, _, _| {})
            .expect_err("the AppKit window takes no press");
        assert!(error.to_string().contains("only Close"), "{error}");
    }

    fn headless_leaves_the_hooks() {
        let application = || Application::new().window(Window::new().child(Text::new("next")));
        let observed = Rc::new(Cell::new(false));
        let measured = Rc::new(Cell::new(false));
        let (seen, timed) = (Rc::clone(&observed), Rc::clone(&measured));
        __debug_observe_next_appkit_run(move |_, _, _| seen.set(true));
        __debug_measure_next_run(move |_| {
            timed.set(true);
            // So that the run with a window ends.
            Some(DebugInput::Close)
        });
        std::env::remove_var("MIKUI_APPKIT");

        std::env::set_var("HEADLESS", "1");
        run_application(application()).expect("a headless run");
        assert!(!observed.get() && !measured.get(), "no window, no hook");

        std::env::remove_var("HEADLESS");
        run_application(application()).expect("run");
        assert!(observed.get(), "the observer was not kept");
        assert!(measured.get(), "the measuring hook was not kept");
    }
}
