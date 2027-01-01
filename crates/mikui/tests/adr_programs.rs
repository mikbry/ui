//! The four programs of ADR 0026. `examples/counter.rs` and each file in
//! `adr_programs/` is one block of the ADR, word for word. Their views run here
//! on the test platform, with the state set up as their `main` does.

mod markdown;

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use markdown::{lf, rust_blocks};
use mikui_core::application::{Application, EventContext, RunningWindow};
#[cfg(not(target_arch = "wasm32"))]
use mikui_core::geometry::Rect;
#[cfg(not(target_arch = "wasm32"))]
use mikui_core::platform::{
    ApplicationState, CursorKind, Menu, PlatformError, ShareRequest, WakeHandle, WindowId,
    WindowOptions,
};
use mikui_core::platform::{Platform, PlatformEvent, TestPlatform, TimerToken};
use mikui_runtime::{AppTree, NodeId, NodeKind};

const ADR: &str = include_str!("../../../docs/architecture/0026-state-views-and-async.md");

#[test]
fn the_programs_are_the_blocks_of_the_adr() {
    let adr = lf(ADR);
    let (_, section) = adr
        .split_once("\n### Four programs\n")
        .expect("the section");
    let (section, _) = section.split_once("\n### ").expect("the next section");
    let programs = [
        (
            "examples/counter.rs",
            include_str!("../examples/counter.rs"),
        ),
        (
            "tests/adr_programs/live_table.rs",
            include_str!("adr_programs/live_table.rs"),
        ),
        (
            "tests/adr_programs/two_windows.rs",
            include_str!("adr_programs/two_windows.rs"),
        ),
        (
            "tests/adr_programs/user.rs",
            include_str!("adr_programs/user.rs"),
        ),
    ];
    let blocks = rust_blocks(section);
    assert_eq!(blocks.len(), programs.len(), "each block needs a program");
    for (block, (path, program)) in blocks.iter().zip(programs) {
        assert!(*block == lf(program), "the ADR and {path} differ");
    }
}

/// The example is the program with its own `fetch_user`, which the tests
/// replace with a controlled one.
#[test]
fn the_user_example_is_the_program_and_its_request() {
    let example = lf(include_str!("../examples/user.rs"));
    let example: String = example
        .split_inclusive('\n')
        .skip_while(|line| line.starts_with("//!"))
        .filter(|&line| line != "#[cfg(not(target_arch = \"wasm32\"))]\n")
        .collect();
    let program = lf(include_str!("adr_programs/user.rs"));
    let program: String = program
        .split_inclusive('\n')
        .skip_while(|line| line.starts_with("//"))
        .collect();
    let rest = example
        .strip_prefix(&program)
        .expect("examples/user.rs and tests/adr_programs/user.rs differ");
    assert!(rest.contains("\nfn fetch_user("), "no `fetch_user`");
}

/// One thing to wait for: it is asked again until it is done.
type Step = Box<dyn FnMut(&mut EventContext<'_>) -> bool>;

fn step(step: impl FnMut(&mut EventContext<'_>) -> bool + 'static) -> Step {
    Box::new(step)
}

/// Take the steps in order, with a turn of the application between two calls,
/// then end it.
fn drive(app: Application, platform: &mut dyn Platform, steps: Vec<Step>) {
    let total = steps.len();
    let done = Rc::new(Cell::new(0));
    let taken = Rc::clone(&done);
    let mut steps = steps.into_iter().peekable();
    let mut turns = 0;
    app.run_on(platform, move |mut cx| {
        if !matches!(cx.event, PlatformEvent::Started | PlatformEvent::Timer(_)) {
            return;
        }
        turns += 1;
        assert!(turns < 20_000, "stuck at step {}", taken.get());
        // A turn for the wake of what the step before did.
        if turns % 3 == 0 && steps.peek_mut().is_some_and(|step| step(&mut cx)) {
            steps.next();
            taken.set(taken.get() + 1);
        }
        if steps.peek().is_some() {
            // For the threads of a program.
            #[cfg(not(target_arch = "wasm32"))]
            std::thread::sleep(Duration::from_millis(1));
            cx.platform.set_timer(Duration::ZERO, TimerToken::new(1));
        }
    })
    .expect("run");
    assert_eq!(done.get(), total, "not every step ran");
}

/// The open window at `at`, in the order of declaration.
fn window<'a>(cx: &'a mut EventContext<'_>, at: usize) -> &'a mut RunningWindow {
    let id = cx.shared.window_ids()[at];
    cx.windows.get_mut(id).expect("open")
}

fn nodes(tree: &AppTree) -> Vec<NodeId> {
    let mut found = Vec::new();
    let mut pending = vec![tree.root()];
    while let Some(id) = pending.pop() {
        found.push(id);
        pending.extend(tree.get(id).expect("a node").children.iter().rev());
    }
    found
}

/// The texts on screen, in their order.
fn texts(window: &RunningWindow) -> Vec<String> {
    let nodes = nodes(&window.tree).into_iter();
    nodes
        .filter_map(|id| match &window.tree.get(id)?.kind {
            NodeKind::Text(text) => Some(text.content.clone()),
            _ => None,
        })
        .collect()
}

fn press(window: &mut RunningWindow, label: &str) {
    let pressed = nodes(&window.tree)
        .into_iter()
        .find_map(|id| match &window.tree.get(id)?.kind {
            NodeKind::Button(button) if button.label == label => Some((id, button.on_press?)),
            _ => None,
        });
    let (node, action) = pressed.unwrap_or_else(|| panic!("no button {label}"));
    window.fire_action(node, action);
}

/// A [`TestPlatform`] whose application can be asked to close a window.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
struct Closer {
    platform: TestPlatform,
    close: Rc<Cell<Option<WindowId>>>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Platform for Closer {
    fn run(&mut self, mut app: ApplicationState) -> Result<(), PlatformError> {
        let close = Rc::clone(&self.close);
        self.platform
            .run(ApplicationState::new(move |platform, event| {
                let flow = app.deliver(platform, event);
                match close.take() {
                    Some(id) if flow.is_continue() => {
                        app.deliver(platform, PlatformEvent::CloseRequested(id))
                    }
                    _ => flow,
                }
            }))
    }

    // The application is given the platform inside, so only `run` is called.
    fn create_window(&mut self, _: &WindowOptions) -> Result<WindowId, PlatformError> {
        unreachable!()
    }
    fn close_window(&mut self, _: WindowId) {
        unreachable!()
    }
    fn wake_handle(&self) -> WakeHandle {
        unreachable!()
    }
    fn clipboard_read(&mut self, _: Box<dyn FnOnce(Result<String, PlatformError>)>) {
        unreachable!()
    }
    fn clipboard_write(&mut self, _: &str, _: Box<dyn FnOnce(Result<(), PlatformError>)>) {
        unreachable!()
    }
    fn set_ime_area(&mut self, _: WindowId, _: Rect, _: bool) {
        unreachable!()
    }
    fn set_cursor(&mut self, _: WindowId, _: CursorKind) {
        unreachable!()
    }
    fn set_timer(&mut self, _: Duration, _: TimerToken) {
        unreachable!()
    }
    fn set_menu(&mut self, _: Option<WindowId>, _: &Menu) {
        unreachable!()
    }
    fn share(&mut self, _: &ShareRequest) -> Result<(), PlatformError> {
        unreachable!()
    }
}

#[allow(dead_code)]
mod counter {
    include!("../examples/counter.rs");

    mod runs {
        use super::super::*;
        use super::counter;

        #[test]
        fn the_counter_counts() {
            let app = Application::new().window(mikui::Window::new().view(counter));
            drive(
                app,
                &mut TestPlatform::new(),
                vec![
                    step(|cx| {
                        assert_eq!(texts(window(cx, 0)), ["0"]);
                        press(window(cx, 0), "Add");
                        true
                    }),
                    step(|cx| {
                        assert_eq!(texts(window(cx, 0)), ["1"]);
                        press(window(cx, 0), "Add");
                        press(window(cx, 0), "Add");
                        true
                    }),
                    step(|cx| texts(window(cx, 0)) == ["3"]),
                ],
            );
        }

        /// Returns before anything opens, so it is safe to call here. The
        /// Graphics windows do run views: `winit_state.rs` runs this program.
        #[cfg(any(mikui_renderer = "web", mikui_renderer = "console"))]
        #[test]
        fn a_window_without_the_loop_does_not_run_a_view_yet() {
            let error = super::main().expect_err("no loop").to_string();
            assert!(error.contains("no loop to run a view again"), "{error}");
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[allow(dead_code)]
mod live_table {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc::Receiver;
    use std::sync::Mutex;

    static SNAPSHOTS: Mutex<Option<Receiver<Vec<Quote>>>> = Mutex::new(None);
    /// How often the thread has asked for a snapshot.
    static READS: AtomicUsize = AtomicUsize::new(0);

    fn read_quotes(within: std::time::Duration) -> Option<Vec<Quote>> {
        READS.fetch_add(1, Ordering::SeqCst);
        let snapshots = SNAPSHOTS.lock().expect("one reader");
        snapshots.as_ref()?.recv_timeout(within).ok()
    }

    include!("adr_programs/live_table.rs");

    mod runs {
        use std::sync::mpsc::channel;
        use std::time::Instant;

        use super::super::*;
        use super::*;
        use mikui_core::application::Application;

        fn quotes(of: &[(u64, &str, f64)]) -> Vec<Quote> {
            of.iter()
                .map(|&(id, symbol, price)| Quote {
                    id,
                    symbol: symbol.into(),
                    price,
                })
                .collect()
        }

        fn node_of(window: &RunningWindow, symbol: &str) -> NodeId {
            let found = nodes(&window.tree).into_iter().find(|&id| {
                matches!(&window.tree.get(id).expect("a node").kind,
                    NodeKind::Text(text) if text.content == symbol)
            });
            found.expect("a row")
        }

        /// Wait until the thread has handed over all that was sent: it asks
        /// once more for each.
        fn handed_over(reads: usize, sent: usize) {
            let deadline = Instant::now() + Duration::from_secs(20);
            while READS.load(Ordering::SeqCst) < reads + sent {
                assert!(Instant::now() < deadline, "the thread does not read");
                std::thread::sleep(Duration::from_millis(1));
            }
        }

        #[test]
        fn the_table_follows_the_thread_until_the_application_ends() {
            let (send, snapshots) = channel();
            *SNAPSHOTS.lock().expect("unused") = Some(snapshots);
            let app = Application::new();
            let quotes_state = app.state(Vec::new());
            let feed = quotes_state.remote();
            let thread = std::thread::spawn(move || {
                while !feed.is_closed() {
                    if let Some(snapshot) = read_quotes(Duration::from_millis(500)) {
                        let _ = feed.set(snapshot); // fails only when closed
                    }
                }
            });
            let view = move |cx| quotes_table(cx, quotes_state);
            let app = app.window(mikui::Window::new().title("Quotes").view(view));
            let first = send.clone();
            let kept = Rc::new(Cell::new(None));
            let before = Rc::clone(&kept);
            drive(
                app,
                &mut TestPlatform::new(),
                vec![
                    step(move |_| {
                        first
                            .send(quotes(&[(1, "AAA", 1.0), (2, "BBB", 2.0)]))
                            .is_ok()
                    }),
                    step(move |cx| {
                        let window = window(cx, 0);
                        if texts(window) != ["AAA", "1.00", "BBB", "2.00"] {
                            return false;
                        }
                        before.set(Some((node_of(window, "AAA"), node_of(window, "BBB"))));
                        // Three snapshots before the next turn.
                        while READS.load(Ordering::SeqCst) < 2 {
                            std::thread::sleep(Duration::from_millis(1));
                        }
                        let reads = READS.load(Ordering::SeqCst);
                        for price in [3.0, 4.0] {
                            send.send(quotes(&[(3, "CCC", price)])).expect("read");
                        }
                        send.send(quotes(&[(2, "BBB", 5.0), (1, "AAA", 6.0)]))
                            .expect("read");
                        handed_over(reads, 3);
                        true
                    }),
                    step(move |cx| {
                        let window = window(cx, 0);
                        // A read that ran out of time can end the wait early.
                        if texts(window) != ["BBB", "5.00", "AAA", "6.00"] {
                            return false;
                        }
                        let now = (node_of(window, "AAA"), node_of(window, "BBB"));
                        assert_eq!(Some(now), kept.get(), "a row lost its node");
                        true
                    }),
                ],
            );
            let deadline = Instant::now() + Duration::from_secs(20);
            while !thread.is_finished() {
                assert!(Instant::now() < deadline, "the thread goes on");
                std::thread::sleep(Duration::from_millis(1));
            }
            thread.join().expect("the thread");
        }
    }
}

#[allow(dead_code)]
mod two_windows {
    include!("adr_programs/two_windows.rs");

    mod runs {
        use super::super::*;
        use super::*;
        use mikui_core::application::Application;

        fn type_text(window: &mut RunningWindow, text: &str) {
            let field = nodes(&window.tree).into_iter().find(|&id| {
                matches!(
                    window.tree.get(id).expect("a node").kind,
                    NodeKind::TextField(_)
                )
            });
            let field = field.expect("a field");
            window.tree.edit_text_field(field, text, text.len(), None);
            while let Some((action, value)) = window.tree.take_action_report() {
                window.fire_action_with(field, action, value);
            }
        }

        fn field_text(window: &RunningWindow) -> (String, usize) {
            let found =
                nodes(&window.tree)
                    .into_iter()
                    .find_map(|id| match &window.tree.get(id)?.kind {
                        NodeKind::TextField(field) => Some((field.value.clone(), field.caret)),
                        _ => None,
                    });
            found.expect("a field")
        }

        #[test]
        fn both_windows_follow_an_edit_and_the_zoom_is_the_previews() {
            let app = Application::new();
            let document = app.state(Document {
                title: "Notes".into(),
                text: String::new(),
            });
            let app = app
                .window(
                    mikui::Window::new()
                        .title("Editor")
                        .view(move |_cx| editor(document)),
                )
                .window(
                    mikui::Window::new()
                        .title("Preview")
                        .view(move |cx| preview(cx, document)),
                );
            let kept = Rc::new(Cell::new(None));
            let before = Rc::clone(&kept);
            drive(
                app,
                &mut TestPlatform::new(),
                vec![
                    step(|cx| {
                        assert_eq!(texts(window(cx, 1)), ["Notes at 100 %: "]);
                        type_text(window(cx, 0), "Hello");
                        true
                    }),
                    step(move |cx| {
                        assert_eq!(texts(window(cx, 1)), ["Notes at 100 %: Hello"]);
                        assert_eq!(field_text(window(cx, 0)), ("Hello".into(), 5));
                        let editor = &window(cx, 0).tree;
                        before.set(editor.subtree_revision(editor.root()));
                        press(window(cx, 1), "Larger");
                        true
                    }),
                    step(move |cx| {
                        assert_eq!(texts(window(cx, 1)), ["Notes at 110 %: Hello"]);
                        let editor = &window(cx, 0).tree;
                        assert_eq!(editor.subtree_revision(editor.root()), kept.get());
                        document.update(|document| document.text = "Bye".into());
                        true
                    }),
                    // A change from elsewhere reaches both, and keeps the zoom.
                    step(|cx| {
                        assert_eq!(texts(window(cx, 1)), ["Notes at 110 %: Bye"]);
                        assert_eq!(field_text(window(cx, 0)), ("Bye".into(), 3));
                        true
                    }),
                ],
            );
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[allow(dead_code)]
mod user {
    use std::sync::mpsc::{Receiver, Sender};
    use std::sync::Mutex;

    /// Where `fetch_user` says what it does, and where its answers come from.
    static EVENTS: Mutex<Option<Sender<String>>> = Mutex::new(None);
    static ANSWERS: Mutex<Option<Receiver<Result<String, String>>>> = Mutex::new(None);

    fn tell(event: String) {
        if let Some(events) = EVENTS.lock().expect("events").as_ref() {
            let _ = events.send(event);
        }
    }

    fn fetch_user(id: i32, stop: &mikui::Stop) -> Result<String, String> {
        tell(format!("begin {id}"));
        loop {
            if stop.is_set() {
                tell(format!("stop {id}"));
                return Err("stopped".into());
            }
            let answers = ANSWERS.lock().expect("answers");
            let answers = answers.as_ref().expect("a test");
            if let Ok(answer) = answers.recv_timeout(std::time::Duration::from_millis(1)) {
                return answer;
            }
        }
    }

    include!("adr_programs/user.rs");

    mod runs {
        use std::sync::mpsc::channel;

        use super::super::*;
        use super::*;
        use mikui_core::application::Application;

        #[test]
        fn the_request_loads_reloads_is_replaced_and_stops_with_its_window() {
            let (events, seen) = channel();
            let (answer, answers) = channel();
            *EVENTS.lock().expect("unused") = Some(events);
            *ANSWERS.lock().expect("unused") = Some(answers);
            let app = Application::new().window(mikui::Window::new().view(user));
            let mut platform = Closer::default();
            let close = Rc::clone(&platform.close);
            let seen = Rc::new(seen);

            // What shows, once the threads have said `events`, in any order.
            let at = |events: &[&'static str], shown: [&'static str; 2]| {
                let seen = Rc::clone(&seen);
                let mut missing = events.to_vec();
                move |cx: &mut EventContext<'_>| {
                    while let Ok(said) = seen.try_recv() {
                        let event = missing.iter().position(|event| *event == said);
                        missing.remove(event.unwrap_or_else(|| panic!("{said}")));
                    }
                    missing.is_empty() && texts(window(cx, 0)) == shown
                }
            };
            let then = |label: &'static str| {
                step(move |cx| {
                    press(window(cx, 0), label);
                    true
                })
            };
            let give = |reply: Result<&str, &str>| {
                let answer = answer.clone();
                let reply = reply.map(str::to_owned).map_err(str::to_owned);
                step(move |_| answer.send(reply.clone()).is_ok())
            };
            let shows = |shown: [&'static str; 2]| step(move |cx| texts(window(cx, 0)) == shown);
            let steps = vec![
                step(at(&["begin 1"], ["", "Loading"])),
                give(Ok("Ada")),
                shows(["Ada", ""]),
                then("Reload"),
                step(at(&["begin 1"], ["Ada", "Loading"])),
                give(Err("offline")),
                shows(["Ada", "Error: offline"]),
                then("User 2"),
                step(at(&["begin 2"], ["", "Loading"])),
                // A newer request takes the place of the running one.
                then("User 1"),
                step(at(&["stop 2", "begin 1"], ["", "Loading"])),
                give(Ok("Grace")),
                shows(["Grace", ""]),
                then("User 2"),
                step(at(&["begin 2"], ["", "Loading"])),
                step(move |cx| {
                    close.set(Some(cx.shared.window_ids()[0]));
                    true
                }),
            ];
            drive(app, &mut platform, steps);
            let stopped = seen.recv_timeout(Duration::from_secs(20));
            assert_eq!(stopped.as_deref(), Ok("stop 2"));
        }
    }
}
