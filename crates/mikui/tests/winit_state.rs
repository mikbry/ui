//! State, views and async work of ADR 0026 in real hidden windows on winit.
//! The programs import `mikui` only; the harness drives their window with the
//! input a user would give.
//!
//! winit makes one event loop in a process, and some systems want it on the
//! main thread, so each case runs in a child process of this binary. On Linux
//! this needs a display, and every system needs a GPU adapter. Without them the
//! test says that it was skipped, and `MIKUI_REQUIRE_DISPLAY=1` makes that a
//! failure.

#[cfg(all(
    feature = "wgpu",
    any(
        target_os = "windows",
        target_os = "linux",
        all(target_os = "macos", feature = "macos-winit")
    )
))]
fn main() {
    cases::main();
}

#[cfg(not(all(
    feature = "wgpu",
    any(
        target_os = "windows",
        target_os = "linux",
        all(target_os = "macos", feature = "macos-winit")
    )
)))]
fn main() {
    println!("winit_state: no winit window in this build; nothing was checked");
}

/// The example, with the view under test.
#[cfg(all(
    feature = "wgpu",
    any(
        target_os = "windows",
        target_os = "linux",
        all(target_os = "macos", feature = "macos-winit")
    )
))]
#[path = "../examples/live_table.rs"]
#[allow(dead_code)]
mod live_table;

#[cfg(all(
    feature = "wgpu",
    any(
        target_os = "windows",
        target_os = "linux",
        all(target_os = "macos", feature = "macos-winit")
    )
))]
mod cases {
    use std::cell::Cell;
    use std::process::Command;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{mpsc, Arc, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};

    use mikui::MikuiError;
    use mikui_core::application::EventContext;
    use mikui_core::platform::{PlatformEvent, TimerToken};
    use mikui_graphics::winit_platform::DebugInput;
    use mikui_graphics::DebugWindow;
    use mikui_runtime::{AppTree, NodeId, NodeKind};

    use super::live_table;

    /// Names the case a child process runs.
    const CASE: &str = "MIKUI_WINIT_CASE";
    /// How long a case may take before it fails.
    const DEADLINE: Duration = Duration::from_secs(90);
    /// How long one step may wait for what it expects.
    const PATIENCE: Duration = Duration::from_secs(30);
    /// Brings the loop back to a step that waits.
    const AGAIN: TimerToken = TimerToken::new(100);

    const CASES: &[(&str, fn())] = &[
        ("state_a_view_a_row_a_resource_and_a_task", parts),
        ("a_remote_update_wakes_a_sleeping_window", remote),
        ("the_live_table_keeps_what_the_user_left", table),
        ("a_shorter_list_clamps_the_scroll_offset", shorter),
        ("a_request_runs_without_a_runtime", request),
        ("a_request_runs_beside_tokio", beside_tokio),
    ];

    pub fn main() {
        if let Ok(name) = std::env::var(CASE) {
            let (_, case) = CASES
                .iter()
                .find(|(known, _)| *known == name)
                .expect("a case of that name");
            case();
            return;
        }
        if cfg!(target_os = "linux")
            && std::env::var_os("DISPLAY").is_none()
            && std::env::var_os("WAYLAND_DISPLAY").is_none()
        {
            assert!(!required(), "winit_state: a display is required");
            println!("winit_state: skipped, no display");
            return;
        }
        let failed: Vec<_> = CASES
            .iter()
            .filter(|(name, _)| !passes(name))
            .map(|(name, _)| *name)
            .collect();
        assert!(failed.is_empty(), "winit_state failed: {failed:?}");
    }

    fn required() -> bool {
        std::env::var("MIKUI_REQUIRE_DISPLAY").as_deref() == Ok("1")
    }

    fn passes(name: &str) -> bool {
        let mut child = Command::new(std::env::current_exe().expect("this binary"))
            .env(CASE, name)
            // macOS opens the winit window only when asked.
            .env("MIKUI_APPKIT", "winit")
            .env_remove("HEADLESS")
            .spawn()
            .expect("a child process");
        let deadline = Instant::now() + DEADLINE;
        loop {
            if let Some(status) = child.try_wait().expect("the child's status") {
                let result = if status.success() { "ok" } else { "FAILED" };
                println!("test {name} ... {result}");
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

    /// The window as a step sees it.
    struct Window<'a, 'b> {
        context: &'a mut EventContext<'b>,
        host: &'a DebugWindow<'a>,
    }

    impl Window<'_, '_> {
        fn tree(&mut self) -> &AppTree {
            let id = self.context.shared.window_ids()[0];
            &self.context.windows.get_mut(id).expect("open").tree
        }

        fn find(&mut self, is: impl Fn(&NodeKind) -> bool) -> Option<NodeId> {
            let tree = self.tree();
            let mut nodes = tree.nodes();
            nodes.find(|node| is(&node.kind)).map(|node| node.id)
        }

        fn field(&mut self) -> Option<NodeId> {
            self.find(|kind| matches!(kind, NodeKind::TextField(_)))
        }

        fn area(&mut self) -> Option<NodeId> {
            self.find(|kind| matches!(kind, NodeKind::ScrollArea(_)))
        }

        fn button(&mut self, label: &str) -> Option<NodeId> {
            self.find(|kind| matches!(kind, NodeKind::Button(button) if button.label == label))
        }

        /// The texts on screen, in their order.
        fn texts(&mut self) -> Vec<String> {
            let tree = self.tree();
            let mut texts = Vec::new();
            let mut pending = vec![tree.root()];
            while let Some(id) = pending.pop() {
                let node = tree.get(id).expect("a node");
                if let NodeKind::Text(text) = &node.kind {
                    texts.push(text.content.clone());
                }
                pending.extend(node.children.iter().rev());
            }
            texts
        }

        fn shows(&mut self, wanted: &str) -> bool {
            self.texts().iter().any(|text| text == wanted)
        }

        /// The field's text and caret.
        fn typed(&mut self) -> (String, usize) {
            let id = self.field().expect("a field");
            match &self.tree().get(id).expect("there").kind {
                NodeKind::TextField(field) => (field.value.clone(), field.caret),
                _ => unreachable!(),
            }
        }

        /// The text field that typing goes to.
        fn focused(&mut self) -> Option<NodeId> {
            self.tree().focused_text_field()
        }

        fn offset(&mut self) -> f32 {
            let area = self.area().expect("a scroll area");
            let id = self.context.shared.window_ids()[0];
            let window = self.context.windows.get_mut(id).expect("open");
            let offset = window.interaction.scroll_offsets.get(&area);
            offset.copied().unwrap_or_default()
        }

        /// Move the pointer over `node`, `along` pixels from its left edge or
        /// to its middle.
        fn point_at(&mut self, node: NodeId, along: Option<f32>) {
            let [x, y, width, height] = self.host.rect(node).expect("laid out");
            self.host.send(DebugInput::Move {
                x: x + along.unwrap_or(width / 2.0),
                y: y + height / 2.0,
            });
        }

        fn click(&mut self, node: NodeId, along: Option<f32>) {
            self.point_at(node, along);
            self.host.send(DebugInput::Press);
            self.host.send(DebugInput::Release);
        }

        fn wheel(&mut self, lines: f32) {
            let area = self.area().expect("a scroll area");
            self.point_at(area, None);
            self.host.send(DebugInput::Wheel { lines });
        }

        /// Whether `node` can be hit, which needs a layout.
        fn laid_out(&mut self, node: Option<NodeId>) -> bool {
            node.is_some_and(|node| self.host.rect(node).is_some())
        }
    }

    /// What a step says.
    enum Then {
        /// Ask again at the next event, and bring one if none comes.
        Again,
        /// The same, but leave the loop alone.
        Wait,
        /// Go on to the next step.
        Next,
    }

    type Step = Box<dyn FnMut(&mut Window<'_, '_>) -> Then>;

    /// Wait until `done`.
    fn until(mut done: impl FnMut(&mut Window<'_, '_>) -> bool + 'static) -> Step {
        Box::new(move |window| {
            if done(window) {
                Then::Next
            } else {
                Then::Again
            }
        })
    }

    fn once(mut run: impl FnMut(&mut Window<'_, '_>) + 'static) -> Step {
        Box::new(move |window| {
            run(window);
            Then::Next
        })
    }

    /// Run `program`, which opens one window, and take the steps in its window.
    /// Then close it.
    fn drive(program: impl FnOnce() -> Result<(), MikuiError>, steps: Vec<Step>) {
        let total = steps.len();
        let done = Rc::new(Cell::new(0));
        let taken = Rc::clone(&done);
        let mut steps = steps.into_iter().peekable();
        let mut since = Instant::now();
        mikui_graphics::__debug_observe_next_run(move |context, host| {
            if context
                .windows
                .get_mut(context.shared.window_ids()[0])
                .is_none()
            {
                return;
            }
            // winit paints no hidden window on Windows.
            let unpainted =
                cfg!(target_os = "windows") && *context.event == PlatformEvent::Timer(AGAIN);
            if unpainted {
                host.send(DebugInput::Redraw);
            }
            let mut window = Window { context, host };
            let Some(step) = steps.peek_mut() else {
                return;
            };
            let then = step(&mut window);
            match then {
                Then::Next => {
                    steps.next();
                    taken.set(taken.get() + 1);
                    since = Instant::now();
                    if steps.peek().is_none() {
                        host.send(DebugInput::Close);
                        return;
                    }
                }
                Then::Again | Then::Wait => assert!(
                    since.elapsed() < PATIENCE,
                    "stuck at step {} of {total}",
                    taken.get()
                ),
            }
            if !matches!(then, Then::Wait) {
                let token = AGAIN;
                window
                    .context
                    .platform
                    .set_timer(Duration::from_millis(5), token);
            }
        });
        if let Err(error) = program() {
            let error = error.to_string();
            let no_gpu = error.contains("failed to initialize renderer");
            assert!(no_gpu && !required(), "run: {error}");
            println!("winit_state: skipped, {error}");
            return;
        }
        assert_eq!(done.get(), total, "not every step ran");
    }

    fn parts() {
        mod program {
            use mikui::prelude::*;

            fn view(cx: Cx, log: State<String>) -> impl Component {
                let count = cx.state(|| 0);
                let loaded = cx.resource(|| async { Ok::<_, String>("loaded".to_string()) });
                View::new()
                    .class("flex-1 gap-4 p-4")
                    .child(Text::new(format!("count {}", count.get())))
                    .child(Text::new(loaded.value().unwrap_or_default()))
                    .child(Text::new(log.get_text()))
                    .child(Button::new("Add").on_press(move || {
                        count.update(|count| *count += 1);
                        cx.spawn(async move { log.set("the task ran".into()) });
                    }))
                    .child(Table::new().rows(
                        cx,
                        [7_u64],
                        |id| *id,
                        move |cx, id| {
                            let seen = cx.state(|| 0);
                            let text = format!("row {id} at {} saw {}", count.get(), seen.get());
                            TableRow::new().cell(TableCell::text(text))
                        },
                    ))
            }

            trait GetText {
                fn get_text(&self) -> String;
            }

            impl GetText for State<String> {
                fn get_text(&self) -> String {
                    self.read(String::clone)
                }
            }

            pub fn main() -> Result<(), MikuiError> {
                let app = Application::new()?;
                let log = app.state(String::new());
                app.window(Window::new().view(move |cx| view(cx, log)))
                    .run()
            }
        }

        drive(
            program::main,
            vec![
                until(|window| {
                    let button = window.button("Add");
                    window.shows("loaded") && window.laid_out(button)
                }),
                once(|window| {
                    assert!(window.shows("count 0") && window.shows("row 7 at 0 saw 0"));
                    let add = window.button("Add").expect("there");
                    window.click(add, None);
                }),
                until(|window| {
                    window.shows("count 1")
                        && window.shows("row 7 at 1 saw 0")
                        && window.shows("the task ran")
                }),
            ],
        );
    }

    fn remote() {
        /// How soon a change has to show in a window that sleeps.
        const PROMPT: Duration = Duration::from_secs(2);
        let last_event = Arc::new(Mutex::new(Instant::now()));
        let sent = Arc::new(Mutex::new(None::<Instant>));
        let (quiet, noted) = (Arc::clone(&last_event), Arc::clone(&sent));
        let program = move || {
            use mikui::prelude::*;

            let app = Application::new()?;
            let value = app.state(0);
            let feed = value.remote();
            thread::spawn(move || {
                // Once no event comes, only the change can wake it. Less than the
                // second between two tries of a display that shows nothing.
                while quiet.lock().expect("not poisoned").elapsed() < Duration::from_millis(500) {
                    thread::sleep(Duration::from_millis(50));
                }
                *noted.lock().expect("not poisoned") = Some(Instant::now());
                feed.set(5).expect("open");
            });
            let view = move |_: Cx| Text::new(format!("value {}", value.get()));
            app.window(Window::new().view(view)).run()
        };
        drive(
            program,
            vec![Box::new(move |window| {
                *last_event.lock().expect("not poisoned") = Instant::now();
                if !window.shows("value 5") {
                    return Then::Wait;
                }
                let sent = sent.lock().expect("not poisoned").expect("sent");
                assert!(sent.elapsed() < PROMPT, "took {:?}", sent.elapsed());
                Then::Next
            })],
        );
    }

    /// How many times at least the thread changes the table.
    const UPDATES: u64 = 30;
    /// How many of them come after the user is done.
    const LAST: u64 = 10;

    /// What the thread of a table and its case tell each other.
    #[derive(Default)]
    struct Feed {
        /// The user is done: a slow machine takes as long as it needs.
        finish: AtomicBool,
        sent: AtomicU64,
        ended: AtomicBool,
    }

    /// The table of the example, changed ten times a second from when `start`
    /// says until a little after the user is done.
    fn fed_table(start: mpsc::Receiver<()>, state: Arc<Feed>) -> Result<(), MikuiError> {
        use mikui::prelude::*;

        let app = Application::new()?;
        let records = app.state(live_table::records());
        let feed = records.remote();
        thread::spawn(move || {
            if start.recv().is_err() {
                return; // The case leaves the table as it is.
            }
            let mut left = LAST;
            while left > 0 || state.sent.load(Ordering::SeqCst) < UPDATES {
                if state.finish.load(Ordering::SeqCst) {
                    left = left.saturating_sub(1);
                }
                thread::sleep(Duration::from_millis(100));
                if feed.update(live_table::change).is_err() {
                    return; // The case has failed and its window is gone.
                }
                state.sent.fetch_add(1, Ordering::SeqCst);
            }
            state.ended.store(true, Ordering::SeqCst);
        });
        let view = move |cx| live_table::table_view(cx, records);
        app.window(Window::new().view(view)).run()
    }

    /// How often the first record shown says it was updated.
    fn updates_shown(window: &mut Window<'_, '_>) -> u64 {
        let texts = window.texts();
        // Four headings, then name, price, updates and id.
        texts.get(6).and_then(|text| text.parse().ok()).unwrap_or(0)
    }

    fn table_ready(window: &mut Window<'_, '_>) -> bool {
        let (field, area) = (window.field(), window.area());
        window.laid_out(field) && window.laid_out(area) && window.texts().len() > 1000
    }

    /// Type `text` one character at a time, each once the one before shows.
    fn types(text: &'static str) -> impl Iterator<Item = Step> {
        text.char_indices().map(|(at, character)| {
            let mut sent = false;
            let typed = &text[..at + character.len_utf8()];
            until(move |window| {
                if !std::mem::replace(&mut sent, true) {
                    window.host.send(DebugInput::Type(character.to_string()));
                }
                window.typed().0 == typed
            })
        })
    }

    fn table() {
        const FILTER: &str = "item 1";
        let (start, started) = mpsc::channel();
        let feed = Arc::new(Feed::default());
        let fed = Arc::clone(&feed);
        let seen = Rc::new(std::cell::RefCell::new(Vec::new()));
        let left = Rc::new(Cell::new((0.0_f32, 0_usize)));

        let mut steps = vec![
            until(table_ready),
            once(move |window| {
                start.send(()).expect("waiting");
                window.wheel(4.0);
            }),
            until(|window| window.offset() > 0.0),
            once(|window| {
                let field = window.field().expect("there");
                window.click(field, Some(4.0));
            }),
            until(|window| window.focused().is_some() && window.focused() == window.field()),
        ];
        // Each character waits for an update that came after the one before.
        for step in types(FILTER) {
            let mut before = None;
            steps.push(until(move |window| {
                let shown = updates_shown(window);
                shown > *before.get_or_insert(shown)
            }));
            steps.push(step);
        }
        let (noted, flowing) = (Rc::clone(&left), Arc::clone(&feed));
        steps.extend([
            // Put the caret inside the text.
            once(|window| {
                let field = window.field().expect("there");
                window.click(field, Some(30.0));
            }),
            until(|window| window.typed().1 < FILTER.len()),
            once(move |window| {
                noted.set((window.offset(), window.typed().1));
                assert!(updates_shown(window) > 0, "nothing arrived meanwhile");
                flowing.finish.store(true, Ordering::SeqCst);
            }),
        ]);
        let values = Rc::clone(&seen);
        let (noted, all, last) = (Rc::clone(&left), Arc::clone(&feed), Arc::clone(&feed));
        steps.extend([
            until(move |window| {
                let shown = updates_shown(window);
                let mut values = values.borrow_mut();
                if values.last() != Some(&shown) {
                    values.push(shown);
                }
                all.ended.load(Ordering::SeqCst) && shown == all.sent.load(Ordering::SeqCst)
            }),
            once(move |window| {
                let (offset, caret) = noted.get();
                assert!(offset > 0.0);
                assert_eq!(window.offset(), offset, "the scroll offset");
                assert_eq!(window.focused(), window.field(), "the focus");
                assert_eq!(window.typed(), (FILTER.to_string(), caret));
                assert!(caret > 0 && caret < FILTER.len(), "caret {caret}");
                assert!(window.shows("Item 100") && !window.shows("Item 099"));
                // Every row has its late value.
                let sent = last.sent.load(Ordering::SeqCst).to_string();
                let texts = window.texts();
                let rows: Vec<_> = texts[4..].chunks(4).collect();
                assert_eq!(rows.len(), 100);
                assert!(rows.iter().all(|row| row[2] == sent));
            }),
        ]);
        drive(move || fed_table(started, fed), steps);
        if feed.ended.load(Ordering::SeqCst) {
            let values = seen.borrow();
            assert!(values.len() >= 3, "shown while they arrive: {values:?}");
        }
    }

    fn shorter() {
        let (_start, started) = mpsc::channel();
        let mut steps = vec![
            until(table_ready),
            once(|window| window.wheel(40.0)),
            until(|window| window.offset() > 100.0),
            once(|window| {
                let field = window.field().expect("there");
                window.click(field, Some(4.0));
            }),
            until(|window| window.focused().is_some()),
        ];
        steps.extend(types("item 299"));
        // One row does not fill the area, so there is nothing to scroll.
        steps.push(until(|window| {
            window.shows("Item 299") && !window.shows("Item 298") && window.offset() == 0.0
        }));
        drive(move || fed_table(started, Arc::default()), steps);
    }

    fn request() {
        mod program {
            include!("adr_programs/user.rs");

            fn fetch_user(id: i32, _: &Stop) -> Result<String, String> {
                std::thread::sleep(std::time::Duration::from_millis(200));
                Ok(format!("user {id}"))
            }

            pub fn run() -> Result<(), MikuiError> {
                main()
            }
        }

        drive(
            program::run,
            vec![
                until(|window| window.shows("Loading")),
                until(|window| window.shows("user 1") && !window.shows("Loading")),
            ],
        );
    }

    fn beside_tokio() {
        // The runtime's own thread does its waiting.
        let (handle, running) = mpsc::channel();
        thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build()
                .expect("a runtime");
            handle.send(runtime.handle().clone()).expect("waiting");
            runtime.block_on(std::future::pending::<()>());
        });
        let runtime = running.recv().expect("built");
        let program = move || {
            use mikui::prelude::*;

            mikui::run(move |cx: Cx| {
                let runtime = runtime.clone();
                let name = cx.resource(move || {
                    let answer = runtime.spawn(async {
                        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                        "from tokio".to_string()
                    });
                    async move { answer.await.map_err(|error| error.to_string()) }
                });
                let status = if name.loading() { "Loading" } else { "Done" };
                View::new()
                    .child(Text::new(name.value().unwrap_or_default()))
                    .child(Text::new(status))
            })
        };
        drive(
            program,
            vec![
                until(|window| window.shows("Loading")),
                until(|window| window.shows("from tokio") && window.shows("Done")),
            ],
        );
    }
}
