//! The NSAccessibility tree of the AppKit window after runs of a view: what the
//! live elements answer and post. Each case runs in a child process, as in
//! `appkit_application.rs`. State changes come from a task or a client's own
//! action, never from the test writing the tree. Where nothing is drawn the
//! case is skipped, and `MIKUI_REQUIRE_DISPLAY=1` makes that a failure.

#[cfg(target_os = "macos")]
fn main() {
    cases::main();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("appkit_view_accessibility: unsupported platform; nothing was checked");
}

#[cfg(target_os = "macos")]
#[path = "common/visible.rs"]
mod visible;

#[cfg(target_os = "macos")]
#[path = "common/ax.rs"]
mod ax;

#[cfg(target_os = "macos")]
mod cases {
    use std::cell::{Cell, RefCell};
    use std::future::poll_fn;
    use std::process::Command;
    use std::rc::Rc;
    use std::sync::{Arc, Mutex};
    use std::task::{Poll, Waker};
    use std::thread;
    use std::time::{Duration, Instant};

    use mikui_core::application::{Application, EventContext, Window};
    use mikui_core::components::{Button, Text, TextField, View};
    use mikui_core::platform::{PlatformEvent, TimerToken};
    use mikui_graphics::{__debug_run_application_on_appkit, DebugApp};
    use mikui_native::appkit::AppKitWindow;
    use mikui_runtime::{NodeId, NodeKind};

    use super::ax::{self, Element, Id, Range};
    use super::visible::{placed, report_visible};

    /// Names the case a child process runs.
    const CASE: &str = "MIKUI_APPKIT_AX_CASE";
    /// How long a case may take before it fails.
    const DEADLINE: Duration = Duration::from_secs(90);
    /// The exit code of a case that could not run.
    const SKIPPED: i32 = 3;
    /// Time for the frames of a window, and for what an input brings.
    const SETTLE: Duration = Duration::from_millis(700);
    /// Time for the first frame, before the window counts as one that draws
    /// nothing.
    const FIRST_FRAME: Duration = Duration::from_secs(20);
    const STEP: TimerToken = TimerToken::new(100);
    const FOCUS_CHANGED: &str = "AXFocusedUIElementChanged";

    const CASES: &[(&str, fn())] = &[
        ("rows_added_changed_and_removed_reach_the_native_tree", rows),
        (
            "focus_on_an_unchanged_row_stays_and_is_not_announced",
            keeps,
        ),
        (
            "a_removed_focused_control_is_not_the_focused_element",
            loses,
        ),
        ("a_press_between_a_run_and_its_frame_is_dropped", press),
        (
            "a_write_beside_a_dropped_press_arrives_once",
            press_and_write,
        ),
        (
            "a_press_on_a_button_that_the_run_removes_does_nothing",
            gone,
        ),
        (
            "a_press_never_reaches_the_row_that_took_the_place_of_its_own",
            another,
        ),
        (
            "a_press_never_follows_a_swap_that_changes_only_the_handlers",
            swapped,
        ),
        ("a_written_field_keeps_its_value_and_selection", field),
        ("a_composition_goes_on_over_a_run", composition),
        ("a_run_without_a_visible_change_posts_nothing", quiet),
        ("a_changed_label_never_leaves_the_tree_empty", full),
        ("elements_of_a_closed_window_answer_and_do_nothing", closed),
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
            let signal = self.clone();
            thread::spawn(move || {
                let waker = {
                    let mut signal = signal.0.lock().expect("not poisoned");
                    signal.0 = true;
                    signal.1.take()
                };
                if let Some(waker) = waker {
                    waker.wake();
                }
            });
        }
    }

    type Rows = Vec<(u32, &'static str)>;

    const START: &[(u32, &str)] = &[(1, "alpha"), (2, "beta"), (3, "gamma"), (4, "delta")];

    /// What a run of the task changes.
    #[derive(Clone, Copy, PartialEq)]
    enum Change {
        /// Row 2 goes, row 3 is renamed and row 5 comes.
        Rows,
        /// Row 1 is renamed.
        Rename,
        /// Row 2 goes.
        Remove,
        /// Row 2 goes from a list without keys, where each button reads
        /// "Delete".
        RemoveUnkeyed,
        /// Rows 1 and 2 change places in a list without keys that shows only
        /// the buttons, so nothing but their handlers differs.
        SwapUnkeyed,
        /// State the view reads and does not show.
        Unseen,
        /// The title above the table.
        Title,
    }

    /// The application: a title, a keyed list with a button in each row, and
    /// a text field. A task makes `change` when `go` is set.
    struct Fixture {
        application: Application,
        go: Signal,
        runs: Rc<Cell<u32>>,
        presses: Rc<RefCell<Vec<u32>>>,
        writes: Rc<RefCell<Vec<String>>>,
    }

    fn fixture(change: Change) -> Fixture {
        let application = Application::new();
        let rows = application.state::<Rows>(START.to_vec());
        let title = application.state(0_u32);
        let unseen = application.state(0_u32);
        let text = application.state(String::new());
        let go = Signal::default();
        let waited = go.clone();
        let _task = application.spawn(async move {
            waited.wait().await;
            match change {
                Change::Rows => rows.update(|rows| {
                    rows.remove(1);
                    rows[1].1 = "GAMMA";
                    rows.push((5, "epsilon"));
                }),
                Change::Rename => rows.update(|rows| rows[0].1 = "ALPHA"),
                Change::Remove | Change::RemoveUnkeyed => rows.update(|rows| {
                    rows.remove(1);
                }),
                Change::SwapUnkeyed => rows.update(|rows| rows.swap(0, 1)),
                Change::Unseen => unseen.set(1),
                Change::Title => title.set(1),
            }
        });
        let runs = Rc::new(Cell::new(0));
        let presses = Rc::new(RefCell::new(Vec::new()));
        let writes = Rc::new(RefCell::new(Vec::new()));
        let (ran, pressed, written) = (Rc::clone(&runs), Rc::clone(&presses), Rc::clone(&writes));
        let application = application.window(Window::new().view(move |cx| {
            ran.set(ran.get() + 1);
            let _ = unseen.get();
            let pressed = Rc::clone(&pressed);
            let written = Rc::clone(&written);
            // A keyed list: each row has a place of its own.
            let list = rows
                .get()
                .into_iter()
                .fold(View::new(), |list, (id, name)| {
                    let pressed = Rc::clone(&pressed);
                    if matches!(change, Change::RemoveUnkeyed | Change::SwapUnkeyed) {
                        let delete = Button::new("Delete");
                        let delete = delete.on_press(move || pressed.borrow_mut().push(id));
                        if change == Change::SwapUnkeyed {
                            return list.child(delete);
                        }
                        return list.child(View::new().child(Text::new(name)).child(delete));
                    }
                    list.child(cx.component(u64::from(id), move |_| {
                        let pressed = Rc::clone(&pressed);
                        View::new().child(Text::new(name)).child(
                            Button::new(format!("press {id}"))
                                .on_press(move || pressed.borrow_mut().push(id)),
                        )
                    }))
                });
            View::new()
                .child(Text::new(format!("title {}", title.get())))
                .child(list)
                .child(
                    TextField::new("")
                        .accessible_name("Field")
                        .value(text.get())
                        .on_change(move |new| {
                            written.borrow_mut().push(new.clone());
                            text.set(new);
                        }),
                )
        }));
        Fixture {
            application,
            go,
            runs,
            presses,
            writes,
        }
    }

    /// The observer's view of one event.
    struct Seen<'a, 'b, 'c> {
        context: &'a mut EventContext<'b>,
        app: &'a DebugApp<'c>,
        window: &'a AppKitWindow,
    }

    impl Seen<'_, '_, '_> {
        fn root(&self) -> Id {
            self.window.content_view().as_raw().as_ptr()
        }

        fn element(&self, name: &str) -> Element {
            ax::find(self.root(), name).unwrap_or_else(|| {
                let all: Vec<_> = ax::all(self.root()).iter().map(Element::name).collect();
                panic!("no element {name} in {all:?}")
            })
        }

        fn absent(&self, name: &str) -> bool {
            ax::find(self.root(), name).is_none()
        }

        /// The node of the button with this label.
        fn button(&mut self, label: &str) -> NodeId {
            let id = self.context.shared.window_ids()[0];
            let tree = &self.context.windows.get_mut(id).expect("open").tree;
            let quoted = format!("\"{label}\"");
            let node = tree.nodes().find(|node| {
                matches!(node.kind, NodeKind::Button(_))
                    && format!("{:?}", node.kind).contains(&quoted)
            });
            node.unwrap_or_else(|| panic!("no button {label}")).id
        }

        fn focused_node(&mut self) -> Option<NodeId> {
            let id = self.context.shared.window_ids()[0];
            let window = self.context.windows.get_mut(id).expect("open");
            window.interaction.focused_node
        }

        /// Where on the screen the button `label` was laid out.
        fn laid_out(&mut self, label: &str) -> [f64; 4] {
            let node = self.button(label);
            let [x, y, width, height] = self.app.rect(node).expect("laid out").map(f64::from);
            let [left, bottom, ..] = ax::frame_of(self.window.as_raw().as_ptr(), c"frame");
            let content = self.window.content_view().metrics().logical_size[1];
            [left + x, bottom + content - y - height, width, height]
        }

        /// The element of the button `label` is where the button is.
        fn assert_placed(&mut self, element: &Element, label: &str) {
            let (actual, expected) = (element.frame(), self.laid_out(label));
            assert!(
                actual
                    .iter()
                    .zip(expected)
                    .all(|(a, b)| (a - b).abs() < 0.5),
                "{label}: {actual:?}, laid out at {expected:?}"
            );
        }
    }

    /// Run `application`. `on` sees every event once the window shows, with the
    /// number of the step when its timer fired; it schedules nothing itself.
    /// The first step waits until the window has its place and one `SETTLE` has
    /// passed without a frame; then a step comes each `SETTLE` until `on` closes
    /// the window.
    fn run(
        application: Application,
        mut on: impl FnMut(&mut Seen<'_, '_, '_>, Option<u32>) + 'static,
    ) {
        let mut started: Option<Instant> = None;
        let mut step = 0;
        let mut settling = (0, false);
        __debug_run_application_on_appkit(application, None, move |context, app, window| {
            let since = started.map(|at| at.elapsed());
            if since.is_none() {
                started = Some(Instant::now());
                window.__debug_assume_shown();
                report_visible(window);
                context.platform.set_timer(SETTLE, STEP);
            }
            let mut now = None;
            if *context.event == PlatformEvent::Timer(STEP) {
                let drawn = app.frames() > 0;
                if !drawn && since.is_some_and(|since| since >= FIRST_FRAME) {
                    std::process::exit(SKIPPED);
                }
                context.platform.set_timer(SETTLE, STEP);
                let before = std::mem::replace(&mut settling, (app.frames(), placed()));
                // The first frame of a cold machine is slow, and AppKit can ask
                // for another one after it.
                if step > 0 || (drawn && placed() && before == settling) {
                    now = Some(step);
                    step += 1;
                }
            }
            on(
                &mut Seen {
                    context,
                    app,
                    window,
                },
                now,
            );
        })
        .expect("run");
    }

    /// Run the steps only, and check that the last of them closed the window.
    fn steps(
        application: Application,
        last: u32,
        mut on: impl FnMut(&mut Seen<'_, '_, '_>, u32) + 'static,
    ) {
        let done = Rc::new(Cell::new(false));
        let checked = Rc::clone(&done);
        run(application, move |seen, step| {
            let Some(step) = step else { return };
            on(seen, step);
            if step == last {
                checked.set(true);
                seen.window.close();
            }
        });
        assert!(done.get(), "every step ran");
    }

    fn rows() {
        const KEPT: [&str; 6] = ["alpha", "press 1", "press 3", "delta", "press 4", "Field"];
        let Fixture {
            application,
            go,
            runs,
            ..
        } = fixture(Change::Rows);
        let mut before = Vec::new();
        let mut old = Vec::new();
        let mut ran = 0;
        steps(application, 1, move |seen, step| {
            if step == 0 {
                assert!(seen.absent("epsilon") && seen.absent("GAMMA"));
                before = KEPT.map(|name| seen.element(name)).into();
                old = ["beta", "press 2", "gamma"]
                    .map(|name| seen.element(name))
                    .into();
                seen.assert_placed(&before[4], "press 4");
                ran = runs.get();
                go.set();
                return;
            }
            assert_eq!(runs.get() - ran, 1, "view runs");
            for name in ["epsilon", "press 5", "GAMMA"] {
                seen.element(name);
            }
            for name in ["beta", "press 2", "gamma"] {
                assert!(seen.absent(name), "{name} is still there");
            }
            let all = ax::all(seen.root());
            // The text of a row that stays may change in place or be replaced.
            assert!(!all.contains(&old[0]) && !all.contains(&old[1]), "removed");
            for (name, element) in KEPT.iter().zip(&before) {
                assert_eq!(seen.element(name), *element, "{name} is another object");
                assert_eq!(element.name().as_deref(), Some(*name));
            }
            for (at, label) in [(1, "press 1"), (2, "press 3"), (4, "press 4")] {
                seen.assert_placed(&before[at], label);
            }
        });
    }

    /// Focus the element `name` as a client does.
    fn focus(seen: &Seen<'_, '_, '_>, name: &str) {
        seen.element(name).focus();
    }

    /// The element that says it is focused. The window's own
    /// `accessibilityFocusedUIElement` is AppKit's and names the window.
    fn focused(seen: &Seen<'_, '_, '_>) -> Option<Element> {
        let mut own: Vec<_> = ax::all(seen.root())
            .into_iter()
            .filter(Element::is_focused)
            .collect();
        assert!(own.len() < 2, "several focused elements");
        own.pop()
    }

    fn keeps() {
        let Fixture {
            application,
            go,
            runs,
            ..
        } = fixture(Change::Rows);
        let mut before = None;
        let mut ran = 0;
        steps(application, 2, move |seen, step| match step {
            0 => focus(seen, "press 4"),
            1 => {
                let element = focused(seen).expect("a focused element");
                assert_eq!(element, seen.element("press 4"));
                before = Some(element);
                ran = runs.get();
                ax::forget();
                go.set();
            }
            _ => {
                assert_eq!(runs.get() - ran, 1, "view runs");
                seen.element("epsilon");
                assert_eq!(focused(seen), before, "the focused element");
                assert_eq!(ax::posted(FOCUS_CHANGED), 0, "focus notifications");
            }
        });
    }

    fn loses() {
        let Fixture {
            application,
            go,
            runs,
            ..
        } = fixture(Change::Remove);
        let mut removed = None;
        let mut ran = 0;
        steps(application, 2, move |seen, step| match step {
            0 => focus(seen, "press 2"),
            1 => {
                removed = focused(seen);
                assert_eq!(removed, Some(seen.element("press 2")));
                ran = runs.get();
                go.set();
            }
            _ => {
                assert_eq!(runs.get() - ran, 1, "view runs");
                assert!(seen.absent("press 2"));
                let now = focused(seen);
                assert_ne!(now, removed, "the removed element has the focus");
                let held = seen.focused_node().map(|node| {
                    ["press 1", "press 3", "press 4"]
                        .into_iter()
                        .find(|label| seen.button(label) == node)
                        .expect("the focus is on a button that stays")
                });
                let said = now.and_then(|element| element.name());
                assert_eq!(said.as_deref(), held, "the tree and the interaction");
            }
        });
    }

    /// Press the button of row 2 at the wake that ran the view, before its
    /// frame, and give back what the handlers heard. With `write`, a client
    /// also writes the text field, which is applied before that frame.
    ///
    /// The press is dropped: a run matches nodes without a key by position, so
    /// the element may stand for another one by then.
    fn press_between(change: Change, write: Option<&'static str>) -> Vec<u32> {
        let Fixture {
            application,
            go,
            runs,
            presses,
            writes,
        } = fixture(change);
        let heard = Rc::clone(&presses);
        let done = Rc::new(Cell::new(false));
        let checked = Rc::clone(&done);
        // The button, the view runs and the frames when the task was set off.
        let mut waiting: Option<(Element, u32, u64)> = None;
        let mut pressed = false;
        run(application, move |seen, step| match step {
            Some(0) => {
                let button = if change == Change::RemoveUnkeyed {
                    let mut all = ax::all(seen.root()).into_iter();
                    let mut next = |name: &str| {
                        all.find(|element| element.name().as_deref() == Some(name))
                            .expect("an element of row 2")
                    };
                    next("beta");
                    next("Delete")
                } else {
                    seen.element("press 2")
                };
                waiting = Some((button, runs.get(), seen.app.frames()));
                ax::watch(seen.root());
                go.set();
            }
            Some(_) => {
                assert!(pressed, "no wake came before the frame");
                assert!(seen.app.frames() > waiting.as_ref().expect("set").2);
                let (samples, least) = ax::watched();
                assert!(samples > 0, "the run loop had no turn");
                assert!(least > 0, "the native tree was empty");
                assert_eq!(*writes.borrow(), Vec::from_iter(write), "the write");
                checked.set(true);
                seen.window.close();
            }
            None => {
                if let Some((button, ran, frames)) = &waiting {
                    let wake = *seen.context.event == PlatformEvent::Wake;
                    if wake && !pressed && runs.get() > *ran {
                        assert_eq!(seen.app.frames(), *frames, "a frame came first");
                        assert!(button.press(), "the element took the press");
                        if let Some(text) = write {
                            seen.element("Field").set_value(text);
                        }
                        pressed = true;
                    }
                }
            }
        });
        assert!(done.get());
        let heard = heard.borrow().clone();
        heard
    }

    fn press() {
        assert_eq!(press_between(Change::Rename, None), [0_u32; 0]);
    }

    fn press_and_write() {
        assert_eq!(press_between(Change::Rename, Some("hello")), [0_u32; 0]);
    }

    fn gone() {
        assert_eq!(press_between(Change::Remove, None), [0_u32; 0]);
    }

    fn another() {
        assert_eq!(press_between(Change::RemoveUnkeyed, None), [0_u32; 0]);
    }

    /// The press before the frame reaches nobody. The one after it reaches the
    /// row that is there now, so the run did not shut later presses out.
    fn swapped() {
        let Fixture {
            application,
            go,
            runs,
            presses,
            ..
        } = fixture(Change::SwapUnkeyed);
        let second = |seen: &Seen<'_, '_, '_>| {
            ax::all(seen.root())
                .into_iter()
                .filter(|element| element.name().as_deref() == Some("Delete"))
                .nth(1)
                .expect("the button of the second row")
        };
        let done = Rc::new(Cell::new(false));
        let checked = Rc::clone(&done);
        let mut waiting: Option<(Element, u32, u64)> = None;
        let mut pressed = false;
        run(application, move |seen, step| match step {
            Some(0) => {
                waiting = Some((second(seen), runs.get(), seen.app.frames()));
                go.set();
            }
            Some(1) => {
                assert!(pressed, "no wake came before the frame");
                assert!(seen.app.frames() > waiting.as_ref().expect("set").2);
                assert_eq!(*presses.borrow(), [0_u32; 0], "the overtaken press");
                assert!(second(seen).press(), "the element took the press");
            }
            Some(_) => {
                assert_eq!(*presses.borrow(), [1], "the press after the frame");
                checked.set(true);
                seen.window.close();
            }
            None => {
                let Some((button, ran, frames)) = &waiting else {
                    return;
                };
                let wake = *seen.context.event == PlatformEvent::Wake;
                if wake && !pressed && runs.get() > *ran {
                    assert_eq!(seen.app.frames(), *frames, "a frame came first");
                    assert!(button.press(), "the element took the press");
                    pressed = true;
                }
            }
        });
        assert!(done.get(), "every step ran");
    }

    fn field() {
        let Fixture {
            application,
            go,
            runs,
            writes,
            ..
        } = fixture(Change::Rows);
        let selected = Range {
            location: 1,
            length: 3,
        };
        let mut before = None;
        let mut ran = 0;
        steps(application, 3, move |seen, step| match step {
            0 => seen.element("Field").set_value("hello world"),
            1 => {
                assert_eq!(*writes.borrow(), ["hello world"], "the state follows");
                assert_eq!(seen.element("Field").value(), "hello world");
                seen.element("Field").set_selection(selected);
            }
            2 => {
                let element = seen.element("Field");
                assert_eq!(element.selection(), selected);
                before = Some(element);
                ran = runs.get();
                go.set();
            }
            _ => {
                assert_eq!(runs.get() - ran, 1, "view runs");
                seen.element("epsilon");
                let element = before.as_ref().expect("set");
                assert_eq!(seen.element("Field"), *element, "another object");
                assert_eq!(element.value(), "hello world");
                assert_eq!(element.selection(), selected);
                assert_eq!(writes.borrow().len(), 1, "written once");
            }
        });
    }

    fn composition() {
        let Fixture {
            application,
            go,
            runs,
            writes,
            ..
        } = fixture(Change::Rows);
        let mut ran = 0;
        steps(application, 4, move |seen, step| {
            let window = seen.window.as_raw().as_ptr();
            match step {
                0 => focus(seen, "Field"),
                1 => ax::mark(window, "に"),
                2 => {
                    assert!(ax::marked(window).is_some(), "no composition");
                    ran = runs.get();
                    go.set();
                }
                3 => {
                    assert_eq!(runs.get() - ran, 1, "view runs");
                    seen.element("epsilon");
                    let marked = ax::marked(window).expect("the marked text is gone");
                    assert_eq!(marked.length, 1);
                    assert!(writes.borrow().is_empty(), "committed early");
                    ax::insert(window, "日");
                }
                _ => {
                    assert_eq!(*writes.borrow(), ["日"], "the commit");
                    assert_eq!(ax::marked(window), None);
                    assert_eq!(seen.element("Field").value(), "日");
                }
            }
        });
    }

    fn quiet() {
        let Fixture {
            application,
            go,
            runs,
            ..
        } = fixture(Change::Unseen);
        let mut ran = (0, 0);
        steps(application, 1, move |seen, step| {
            if step == 0 {
                ran = (runs.get(), seen.app.frames());
                ax::forget();
                go.set();
                return;
            }
            assert_eq!(runs.get() - ran.0, 1, "view runs");
            assert!(seen.app.frames() > ran.1, "a frame of the run");
            assert_eq!(ax::all_posted(), Vec::<String>::new());
        });
    }

    fn full() {
        let Fixture {
            application,
            go,
            runs,
            ..
        } = fixture(Change::Title);
        let mut ran = 0;
        steps(application, 1, move |seen, step| {
            if step == 0 {
                seen.element("title 0");
                ran = runs.get();
                ax::watch(seen.root());
                go.set();
                return;
            }
            let (samples, least) = ax::watched();
            assert_eq!(runs.get() - ran, 1, "view runs");
            seen.element("title 1");
            assert!(samples > 0, "the run loop had no turn");
            assert!(least > 0, "the native tree was empty");
        });
    }

    fn closed() {
        let Fixture {
            application,
            presses,
            ..
        } = fixture(Change::Unseen);
        let kept: Rc<RefCell<Vec<Element>>> = Rc::default();
        let held = Rc::clone(&kept);
        let after = Rc::new(Cell::new(0));
        let asked = Rc::clone(&after);
        let answer = |elements: &[Element]| {
            for element in elements {
                let _ = (element.name(), element.value(), element.frame());
                assert!(!element.is_focused());
                assert!(!element.press(), "a closed window took a press");
            }
        };
        run(application, move |seen, step| {
            if step == Some(0) {
                *held.borrow_mut() = ax::all(seen.root());
                assert!(held.borrow().len() > 8, "the elements of the window");
                seen.window.close();
            } else if seen.window.is_closed() {
                answer(&held.borrow());
                asked.set(asked.get() + 1);
            }
        });
        assert!(after.get() > 0, "no event after the close");
        answer(&kept.borrow());
        assert_eq!(*presses.borrow(), [0_u32; 0]);
    }
}
