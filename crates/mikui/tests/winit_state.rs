//! State, views and async work of ADR 0026 in real windows: hidden ones on
//! winit, where the build has it, and on macOS the AppKit window too. The
//! programs import `mikui` only; the harness drives their window with the input
//! a user would give.
//!
//! An event loop is made once in a process, and some systems want it on the
//! main thread, so each case runs in a child process of this binary, once for
//! each window. An argument runs only the cases whose names contain it. On
//! Linux this needs a display, and every system needs a GPU adapter; on macOS
//! AppKit needs a GUI session. Without them the test says that it was skipped,
//! and `MIKUI_REQUIRE_DISPLAY=1` makes that a failure. The AppKit window is
//! opened as a program opens it, without `MIKUI_APPKIT`.

#[cfg(all(
    mikui_renderer = "graphics",
    any(target_os = "windows", target_os = "linux", target_os = "macos")
))]
fn main() {
    cases::main();
}

#[cfg(not(all(
    mikui_renderer = "graphics",
    any(target_os = "windows", target_os = "linux", target_os = "macos")
)))]
fn main() {
    println!("winit_state: no window in this build; nothing was checked");
}

/// The example, with the view under test.
#[cfg(all(
    mikui_renderer = "graphics",
    any(target_os = "windows", target_os = "linux", target_os = "macos")
))]
#[path = "../examples/live_table.rs"]
#[allow(dead_code)]
mod live_table;

#[cfg(all(mikui_renderer = "graphics", target_os = "macos"))]
#[path = "../../graphics/tests/common/visible.rs"]
mod visible;

#[cfg(all(
    mikui_renderer = "graphics",
    any(target_os = "windows", target_os = "linux", target_os = "macos")
))]
mod cases {
    use std::cell::Cell;
    use std::process::{Child, Command, ExitStatus};
    use std::rc::Rc;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{mpsc, Arc, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};

    use mikui::MikuiError;
    use mikui_core::application::EventContext;
    use mikui_core::platform::{PlatformEvent, TimerToken};
    #[cfg(target_os = "macos")]
    use mikui_graphics::DebugApp;
    #[cfg(any(not(target_os = "macos"), feature = "macos-winit"))]
    use mikui_graphics::{winit_platform::DebugInput, DebugWindow};
    #[cfg(target_os = "macos")]
    use mikui_native::appkit::AppKitWindow;
    use mikui_runtime::{AppTree, NodeId, NodeKind};

    use super::live_table;
    #[cfg(target_os = "macos")]
    use super::visible::{placed, report_visible};

    /// Names the case a child process runs.
    const CASE: &str = "MIKUI_WINIT_CASE";
    /// How long a case may take before it fails.
    const DEADLINE: Duration = Duration::from_secs(90);
    /// How long one step may wait for what it expects.
    const PATIENCE: Duration = Duration::from_secs(30);
    /// Brings the loop back to a step that waits.
    const AGAIN: TimerToken = TimerToken::new(100);
    /// Names the window of a child process.
    const WINDOW: &str = "MIKUI_WINIT_WINDOW";
    /// The windows of this build.
    const WINDOWS: &[&str] = &[
        #[cfg(any(not(target_os = "macos"), feature = "macos-winit"))]
        "winit",
        #[cfg(target_os = "macos")]
        "appkit",
    ];
    /// The exit code of a case that this machine cannot run.
    const SKIPPED: i32 = 3;
    /// The exit code of a case whose AppKit window drew nothing in time.
    #[cfg(target_os = "macos")]
    const NO_FRAME: i32 = 4;
    /// The child that says whether this machine can draw.
    #[cfg(target_os = "macos")]
    const PROBE: &str = "probe";
    /// How long the AppKit window has for its first frame.
    #[cfg(target_os = "macos")]
    const FIRST_FRAME: Duration = Duration::from_secs(20);
    #[cfg(target_os = "macos")]
    const DRAWN: TimerToken = TimerToken::new(101);

    const CASES: &[(&str, fn())] = &[
        ("state_a_view_a_row_a_resource_and_a_task", parts),
        ("the_counter_of_the_adr_runs", counter),
        ("the_live_table_of_the_adr_follows_its_thread", quotes),
        ("two_windows_are_refused_and_none_opens", two_windows),
        ("a_program_without_a_view_opens_draws_and_closes", no_view),
        #[cfg(target_os = "macos")]
        ("a_dark_appearance_reaches_the_window", dark),
        #[cfg(target_os = "macos")]
        ("a_light_appearance_reaches_the_window", light),
        #[cfg(target_os = "macos")]
        ("a_held_press_outlives_a_change_of_key_window", held),
        ("a_remote_update_wakes_a_sleeping_window", remote),
        ("the_live_table_keeps_what_the_user_left", table),
        ("a_shorter_list_clamps_the_scroll_offset", shorter),
        ("a_request_runs_without_a_runtime", request),
        ("a_request_runs_beside_tokio", beside_tokio),
        ("a_lost_device_leaves_the_window_as_it_was", lost_and_back),
        (
            "without_a_new_device_the_application_is_told_once",
            lost_for_good,
        ),
        #[cfg(target_os = "windows")]
        ("a_removed_device_is_replaced", removed),
    ];

    pub fn main() {
        if let Ok(name) = std::env::var(CASE) {
            #[cfg(target_os = "macos")]
            if name == PROBE {
                probe();
            }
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
        let wanted: Vec<_> = std::env::args()
            .skip(1)
            .filter(|argument| !argument.starts_with('-'))
            .collect();
        // macOS has two windows, so the name says which.
        let chosen: Vec<_> = CASES
            .iter()
            .flat_map(|(name, _)| WINDOWS.iter().map(move |window| (*name, *window)))
            .map(|(name, window)| {
                let label = if cfg!(target_os = "macos") {
                    format!("{name} [{window}]")
                } else {
                    name.to_string()
                };
                (label, name, window)
            })
            // Only the AppKit window says which theme it has.
            .filter(|(_, name, window)| {
                *window == "appkit" || !name.ends_with("reaches_the_window")
            })
            .filter(|(label, ..)| {
                wanted.is_empty() || wanted.iter().any(|part| label.contains(part))
            })
            .collect();
        assert!(
            !chosen.is_empty(),
            "winit_state: no case is named {wanted:?}"
        );
        let failed: Vec<_> = chosen
            .iter()
            .filter(|(label, name, window)| !passes(label, name, window))
            .map(|(label, ..)| label)
            .collect();
        assert!(failed.is_empty(), "winit_state failed: {failed:?}");
    }

    fn required() -> bool {
        std::env::var("MIKUI_REQUIRE_DISPLAY").as_deref() == Ok("1")
    }

    fn passes(label: &str, name: &str, window: &str) -> bool {
        let mut command = Command::new(std::env::current_exe().expect("this binary"));
        command
            .env(CASE, name)
            .env(WINDOW, window)
            .env_remove("HEADLESS")
            // The AppKit window is the default.
            .env_remove("MIKUI_APPKIT");
        if window == "winit" {
            // macOS opens the winit window only when asked.
            command.env("MIKUI_APPKIT", "winit");
        }
        let child = command.spawn().expect("a child process");
        let Some(status) = ended(child) else {
            println!("test {label} ... FAILED: not done after {DEADLINE:?}");
            return false;
        };
        if status.code() == Some(SKIPPED) {
            println!("test {label} ... skipped, this machine cannot run it");
            return !required();
        }
        #[cfg(target_os = "macos")]
        if status.code() == Some(NO_FRAME) {
            // A first redraw that got lost must not pass as a skip.
            if can_draw() {
                println!("test {label} ... FAILED: no frame, and this machine draws");
                return false;
            }
            println!("test {label} ... skipped, this machine draws nothing");
            return !required();
        }
        if status.success() {
            println!("test {label} ... ok");
        } else {
            // A crash says nothing itself: its code is all there is.
            println!("test {label} ... FAILED: {status}");
        }
        status.success()
    }

    /// How `child` ended, or `None` when it was not done in time: then it is
    /// killed and reaped.
    fn ended(mut child: Child) -> Option<ExitStatus> {
        let deadline = Instant::now() + DEADLINE;
        loop {
            if let Some(status) = child.try_wait().expect("the child's status") {
                return Some(status);
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// Whether this machine draws into an AppKit window at all, asked of a
    /// process of its own without the application's code.
    #[cfg(target_os = "macos")]
    fn can_draw() -> bool {
        let child = Command::new(std::env::current_exe().expect("this binary"))
            .env(CASE, PROBE)
            .spawn()
            .expect("a child process");
        let Some(status) = ended(child) else {
            panic!("the probe was not done after {DEADLINE:?}");
        };
        match status.code() {
            Some(0) => true,
            Some(SKIPPED) => false,
            _ => panic!("the probe failed: {status}"),
        }
    }

    /// Draw one empty frame into a window, and exit with what came of it.
    #[cfg(target_os = "macos")]
    fn probe() -> ! {
        use mikui_graphics::prelude::{Scene, Size};
        use mikui_graphics::render::AppKitRenderer;
        use mikui_graphics::{RenderOutcome, WgpuApp};
        use mikui_native::appkit::{AppKitApplication, AppKitEvent};

        let Ok(application) = AppKitApplication::launch() else {
            std::process::exit(SKIPPED);
        };
        let window = AppKitWindow::new("probe", [120.0; 2], [320.0, 200.0]);
        window.show();
        window.__debug_assume_shown();
        report_visible(&window);
        let app = WgpuApp::new(Scene::new(Size::new(320.0, 200.0)));
        let mut renderer = None;
        let deadline = Instant::now() + FIRST_FRAME;
        window.wake_after(Duration::from_millis(100));
        application.run(&window, |event| {
            if !matches!(event, AppKitEvent::BeforeWaiting) {
                return;
            }
            if renderer.is_none() {
                renderer = AppKitRenderer::for_appkit(&window).ok();
            }
            let drawn = renderer.as_mut().is_some_and(|renderer| {
                matches!(
                    renderer.render(app.scene(), app.text_system().as_ref()),
                    Ok(RenderOutcome::Drawn)
                )
            });
            if drawn {
                std::process::exit(0);
            }
            if Instant::now() >= deadline {
                std::process::exit(SKIPPED);
            }
            window.wake_after(Duration::from_millis(100));
        });
        std::process::exit(SKIPPED);
    }

    /// What a user does to the window.
    enum Input {
        /// Move the pointer to this point of the content, in logical pixels.
        Move {
            x: f32,
            y: f32,
        },
        Press,
        Release,
        /// Turn the wheel, towards the end of the content when positive.
        Wheel {
            lines: f32,
        },
        Type(String),
        /// Another window takes the keyboard. Nothing in a winit window.
        #[cfg(target_os = "macos")]
        ResignKey,
        /// For a system that does not paint a hidden window.
        Redraw,
        Close,
    }

    /// Where the pointer of an AppKit window is: its events say the place.
    #[cfg(target_os = "macos")]
    #[derive(Clone, Copy, Default)]
    struct Pointer {
        x: f64,
        y: f64,
        down: bool,
    }

    /// The window the program opened.
    enum Host<'a> {
        #[cfg(any(not(target_os = "macos"), feature = "macos-winit"))]
        Winit(&'a DebugWindow<'a>),
        #[cfg(target_os = "macos")]
        AppKit {
            app: &'a DebugApp<'a>,
            window: &'a AppKitWindow,
            pointer: &'a Cell<Pointer>,
        },
    }

    /// Ask both kinds of window the same.
    macro_rules! ask {
        ($host:expr, $app:ident => $ask:expr) => {
            match $host {
                #[cfg(any(not(target_os = "macos"), feature = "macos-winit"))]
                Host::Winit($app) => $ask,
                #[cfg(target_os = "macos")]
                Host::AppKit { app: $app, .. } => $ask,
            }
        };
    }

    impl Host<'_> {
        fn rect(&self, node: NodeId) -> Option<[f32; 4]> {
            ask!(self, app => app.rect(node))
        }

        fn frames(&self) -> u64 {
            ask!(self, app => app.frames())
        }

        fn lose_device(&self) {
            ask!(self, app => app.lose_device());
        }

        fn refuse_devices(&self, refuse: bool) {
            ask!(self, app => app.refuse_devices(refuse));
        }

        fn device_lost(&self) -> bool {
            ask!(self, app => app.device_lost())
        }

        #[cfg(target_os = "windows")]
        fn device(&self) -> Option<wgpu::Device> {
            let Host::Winit(host) = self;
            host.device()
        }

        /// Whether a frame was presented after the first `frames`. macOS
        /// presents no hidden winit window, so there it is not asked for.
        fn presented(&self, frames: u64) -> bool {
            match self {
                #[cfg(any(not(target_os = "macos"), feature = "macos-winit"))]
                Host::Winit(host) => cfg!(target_os = "macos") || host.frames() > frames,
                #[cfg(target_os = "macos")]
                Host::AppKit { app, .. } => app.frames() > frames,
            }
        }

        /// Whether a place in the window stays what it is.
        fn placed(&self) -> bool {
            match self {
                #[cfg(any(not(target_os = "macos"), feature = "macos-winit"))]
                Host::Winit(_) => true,
                #[cfg(target_os = "macos")]
                Host::AppKit { .. } => placed(),
            }
        }

        fn send(&self, input: Input) {
            match self {
                #[cfg(all(target_os = "macos", feature = "macos-winit"))]
                Host::Winit(_) if matches!(input, Input::ResignKey) => {}
                #[cfg(any(not(target_os = "macos"), feature = "macos-winit"))]
                Host::Winit(host) => host.send(match input {
                    Input::Move { x, y } => DebugInput::Move { x, y },
                    Input::Press => DebugInput::Press,
                    Input::Release => DebugInput::Release,
                    Input::Wheel { lines } => DebugInput::Wheel { lines },
                    Input::Type(text) => DebugInput::Type(text),
                    Input::Redraw => DebugInput::Redraw,
                    Input::Close => DebugInput::Close,
                    #[cfg(target_os = "macos")]
                    Input::ResignKey => unreachable!("handled above"),
                }),
                #[cfg(target_os = "macos")]
                Host::AppKit {
                    window, pointer, ..
                } => post(window, pointer, input),
            }
        }
    }

    /// Put `input` in AppKit's own queue.
    #[cfg(target_os = "macos")]
    fn post(window: &AppKitWindow, pointer: &Cell<Pointer>, input: Input) {
        let pointed = matches!(
            input,
            Input::Move { .. } | Input::Press | Input::Release | Input::Wheel { .. }
        );
        assert!(
            !pointed || placed(),
            "a place in this window can still change"
        );
        let mut at = pointer.get();
        match input {
            Input::Move { x, y } => {
                (at.x, at.y) = (f64::from(x), f64::from(y));
                // Moved, or dragged with the left button.
                window.__debug_post_mouse(if at.down { 6 } else { 5 }, at.x, at.y);
            }
            Input::Press | Input::Release => {
                at.down = matches!(input, Input::Press);
                window.__debug_post_mouse(if at.down { 1 } else { 2 }, at.x, at.y);
            }
            Input::Wheel { lines } => window.__debug_post_wheel(at.x, at.y, lines as i32),
            // One key press for each character.
            Input::Type(text) => {
                for character in text.chars() {
                    window.__debug_post_key(key_code(character), &character.to_string());
                }
            }
            Input::ResignKey => window.__debug_post_resigned_key(),
            // AppKit draws a window that shows.
            Input::Redraw => {}
            Input::Close => window.close(),
        }
        pointer.set(at);
    }

    /// The key that types `character` on a US keyboard, for what the cases type.
    #[cfg(target_os = "macos")]
    fn key_code(character: char) -> u16 {
        match character.to_ascii_lowercase() {
            'a' => 0,
            'b' => 11,
            'c' => 8,
            'd' => 2,
            'e' => 14,
            'f' => 3,
            'g' => 5,
            'h' => 4,
            'i' => 34,
            'm' => 46,
            't' => 17,
            'x' => 7,
            'y' => 16,
            '1' => 18,
            '2' => 19,
            '9' => 25,
            ' ' => 49,
            _ => panic!("no key for {character:?}"),
        }
    }

    /// The window as a step sees it.
    struct Window<'a, 'b> {
        context: &'a mut EventContext<'b>,
        host: Host<'a>,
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
            self.host.send(Input::Move {
                x: x + along.unwrap_or(width / 2.0),
                y: y + height / 2.0,
            });
        }

        fn click(&mut self, node: NodeId, along: Option<f32>) {
            self.point_at(node, along);
            self.host.send(Input::Press);
            self.host.send(Input::Release);
        }

        fn wheel(&mut self, lines: f32) {
            let area = self.area().expect("a scroll area");
            self.point_at(area, None);
            self.host.send(Input::Wheel { lines });
        }

        /// Whether `node` can be hit, which needs a layout and a window that has
        /// its place.
        fn laid_out(&mut self, node: Option<NodeId>) -> bool {
            self.host.placed() && node.is_some_and(|node| self.host.rect(node).is_some())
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

    /// The steps of a case, and how far it is.
    struct Run {
        steps: std::iter::Peekable<std::vec::IntoIter<Step>>,
        total: usize,
        done: Rc<Cell<usize>>,
        since: Instant,
        closed: bool,
    }

    impl Run {
        /// Take the next step, as far as the window allows, at this event.
        fn at(&mut self, context: &mut EventContext<'_>, host: Host<'_>) {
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
                host.send(Input::Redraw);
            }
            let mut window = Window { context, host };
            let Some(step) = self.steps.peek_mut() else {
                self.close(&mut window);
                return;
            };
            let then = step(&mut window);
            if !matches!(then, Then::Next) && self.since.elapsed() >= PATIENCE {
                // All there is to go by where nobody sees the window.
                panic!(
                    "stuck at step {} of {} after {} frames, showing {:?}",
                    self.done.get(),
                    self.total,
                    window.host.frames(),
                    window.texts()
                );
            }
            match then {
                Then::Next => {
                    self.steps.next();
                    self.done.set(self.done.get() + 1);
                    self.since = Instant::now();
                    if self.steps.peek().is_none() {
                        self.close(&mut window);
                        return;
                    }
                }
                Then::Again | Then::Wait => {}
            }
            if !matches!(then, Then::Wait) {
                let token = AGAIN;
                window
                    .context
                    .platform
                    .set_timer(Duration::from_millis(5), token);
            }
        }
    }

    impl Run {
        /// Close the window once the steps are done. A layout needs no frame,
        /// so an AppKit window is held until its first one.
        fn close(&mut self, window: &mut Window<'_, '_>) {
            #[cfg(target_os = "macos")]
            if matches!(window.host, Host::AppKit { .. }) && window.host.frames() == 0 {
                // The timer of the first frame ends the wait.
                window
                    .context
                    .platform
                    .set_timer(Duration::from_millis(5), AGAIN);
                return;
            }
            if !std::mem::replace(&mut self.closed, true) {
                window.host.send(Input::Close);
            }
        }
    }

    /// See the next run of this thread in the window of this process.
    fn observe(mut run: Run) {
        match std::env::var(WINDOW).expect("the parent names it").as_str() {
            #[cfg(any(not(target_os = "macos"), feature = "macos-winit"))]
            "winit" => mikui_graphics::__debug_observe_next_run(move |context, host| {
                run.at(context, Host::Winit(host));
            }),
            #[cfg(target_os = "macos")]
            "appkit" => {
                let mut started = false;
                let pointer = Cell::new(Pointer::default());
                mikui_graphics::__debug_observe_next_appkit_run(move |context, app, window| {
                    // Shown or not, the window takes input and draws.
                    if !std::mem::replace(&mut started, true) {
                        window.__debug_assume_shown();
                        report_visible(window);
                        context.platform.set_timer(FIRST_FRAME, DRAWN);
                    }
                    if *context.event == PlatformEvent::Timer(DRAWN) && app.frames() == 0 {
                        std::process::exit(NO_FRAME);
                    }
                    let pointer = &pointer;
                    run.at(
                        context,
                        Host::AppKit {
                            app,
                            window,
                            pointer,
                        },
                    );
                });
            }
            other => panic!("no window is named {other}"),
        }
    }

    /// Run `program`, which opens one window, and take the steps in its window.
    /// Then close it.
    fn drive(program: impl FnOnce() -> Result<(), MikuiError>, steps: Vec<Step>) {
        let total = steps.len();
        let done = Rc::new(Cell::new(0));
        observe(Run {
            steps: steps.into_iter().peekable(),
            total,
            done: Rc::clone(&done),
            since: Instant::now(),
            closed: false,
        });
        if let Err(error) = program() {
            let error = error.to_string();
            // The second is the AppKit window's, which starts at its first frame.
            let no_gpu = error.contains("failed to initialize renderer")
                || error.contains("request_adapter failed");
            // AppKit without a GUI session.
            let no_session = error.contains("AppKit rejected regular activation policy");
            assert!((no_gpu || no_session) && !required(), "run: {error}");
            println!("winit_state: skipped, {error}");
            // Not back to the case, which may count what did not happen.
            std::process::exit(SKIPPED);
        }
        assert_eq!(done.get(), total, "not every step ran");
    }

    /// A step that does `act`, then waits for `new` to show, and for a frame
    /// after the last event that still showed the old.
    fn then_a_frame(
        act: impl FnOnce(&mut Window<'_, '_>) + 'static,
        new: impl Fn(&mut Window<'_, '_>) -> bool + 'static,
    ) -> Step {
        let (mut act, mut before) = (Some(act), 0);
        until(move |window| {
            if let Some(act) = act.take() {
                before = window.host.frames();
                act(window);
                return false;
            }
            if !new(window) {
                before = window.host.frames();
                return false;
            }
            window.host.presented(before)
        })
    }

    fn counter() {
        mod program {
            include!("adr_programs/counter.rs");

            pub fn run() -> Result<(), MikuiError> {
                main()
            }
        }

        drive(
            program::run,
            vec![
                until(|window| {
                    let button = window.button("Add");
                    window.shows("0") && window.laid_out(button) && window.host.presented(0)
                }),
                then_a_frame(
                    |window| {
                        let add = window.button("Add").expect("there");
                        window.click(add, None);
                    },
                    |window| window.shows("1"),
                ),
            ],
        );
    }

    fn quotes() {
        mod program {
            use std::sync::mpsc::{channel, Receiver, Sender};
            use std::sync::Mutex;

            static SNAPSHOTS: Mutex<Option<Receiver<Vec<Quote>>>> = Mutex::new(None);

            fn read_quotes(within: std::time::Duration) -> Option<Vec<Quote>> {
                let snapshots = SNAPSHOTS.lock().expect("one reader");
                snapshots.as_ref()?.recv_timeout(within).ok()
            }

            include!("adr_programs/live_table.rs");

            /// What makes the thread of the program read a price.
            pub fn prices() -> Sender<f64> {
                let (prices, asked) = channel::<f64>();
                let (send, snapshots) = channel();
                *SNAPSHOTS.lock().expect("unused") = Some(snapshots);
                std::thread::spawn(move || {
                    for price in asked {
                        let quote = Quote {
                            id: 1,
                            symbol: "AAA".into(),
                            price,
                        };
                        if send.send(vec![quote]).is_err() {
                            return;
                        }
                    }
                });
                prices
            }

            pub fn run() -> Result<(), MikuiError> {
                main()
            }
        }

        let prices = program::prices();
        let second = prices.clone();
        drive(
            program::run,
            vec![
                until(|window| window.host.presented(0)),
                then_a_frame(
                    move |_| prices.send(1.0).expect("read"),
                    |window| window.shows("AAA") && window.shows("1.00"),
                ),
                then_a_frame(
                    move |_| second.send(2.0).expect("read"),
                    |window| window.shows("2.00"),
                ),
            ],
        );
    }

    fn two_windows() {
        mod program {
            include!("adr_programs/two_windows.rs");

            pub fn run() -> Result<(), MikuiError> {
                main()
            }
        }

        // A window that opened would call this.
        let opened = Rc::new(Cell::new(false));
        let seen = Rc::clone(&opened);
        observe(Run {
            steps: vec![once(move |_| seen.set(true))].into_iter().peekable(),
            total: 1,
            done: Rc::default(),
            since: Instant::now(),
            closed: false,
        });
        let error = program::run().expect_err("two windows").to_string();
        assert!(error.contains("exactly one window"), "{error}");
        assert!(error.contains("has 2"), "{error}");
        assert!(!opened.get(), "a window opened");
    }

    fn no_view() {
        use mikui::prelude::*;

        drive(
            || mikui::run(Text::new("here")),
            vec![until(|window| {
                let text = window.find(|kind| matches!(kind, NodeKind::Text(_)));
                window.shows("here") && window.laid_out(text) && window.host.presented(0)
            })],
        );
    }

    /// The appearance of a program reaches the app of its window.
    #[cfg(target_os = "macos")]
    fn pinned(mode: mikui_core::theme::ThemeMode, is_dark: bool) {
        use mikui::prelude::*;

        let program = move || {
            Application::new()?
                .appearance(mode)
                .window(Window::new().child(Text::new("here")))
                .run()
        };
        drive(
            program,
            vec![until(move |window| match &window.host {
                Host::AppKit { app, .. } => app.frames() > 0 && app.is_dark() == is_dark,
                #[cfg(feature = "macos-winit")]
                Host::Winit(_) => unreachable!("run in the AppKit window only"),
            })],
        );
    }

    #[cfg(target_os = "macos")]
    fn dark() {
        pinned(mikui_core::theme::ThemeMode::Dark, true);
    }

    #[cfg(target_os = "macos")]
    fn light() {
        pinned(mikui_core::theme::ThemeMode::Light, false);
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

    /// The first window of a machine can lose the key state while it starts.
    /// The cases take it as key, so that must not end a press.
    #[cfg(target_os = "macos")]
    fn held() {
        let program = || {
            use mikui::prelude::*;

            mikui::run(|cx: Cx| {
                let count = cx.state(|| 0);
                View::new()
                    .child(Text::new(format!("count {}", count.get())))
                    .child(Button::new("Add").on_press(move || count.update(|count| *count += 1)))
            })
        };
        let pressed = Rc::new(Cell::new(0));
        let before = Rc::clone(&pressed);
        drive(
            program,
            vec![
                until(|window| {
                    let button = window.button("Add");
                    window.laid_out(button)
                }),
                once(move |window| {
                    let add = window.button("Add").expect("there");
                    window.point_at(add, None);
                    window.host.send(Input::Press);
                    before.set(window.host.frames());
                }),
                // The press is applied with a frame of its own.
                until(move |window| window.host.presented(pressed.get())),
                once(|window| window.host.send(Input::ResignKey)),
                once(|window| window.host.send(Input::Release)),
                until(|window| window.shows("count 1")),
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
                    window.host.send(Input::Type(character.to_string()));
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

            use std::sync::mpsc::{channel, Receiver, Sender};
            use std::sync::Mutex;

            static ANSWERS: Mutex<Option<Receiver<()>>> = Mutex::new(None);

            fn fetch_user(id: i32, _: &Stop) -> Result<String, String> {
                let answers = ANSWERS.lock().expect("one request");
                let answered = answers.as_ref().expect("a case").recv();
                answered.map_err(|error| error.to_string())?;
                Ok(format!("user {id}"))
            }

            /// What answers the request.
            pub fn answers() -> Sender<()> {
                let (answer, answers) = channel();
                *ANSWERS.lock().expect("unused") = Some(answers);
                answer
            }

            pub fn run() -> Result<(), MikuiError> {
                main()
            }
        }

        let answer = program::answers();
        drive(
            program::run,
            vec![
                until(|window| window.shows("Loading") && window.host.presented(0)),
                then_a_frame(
                    move |_| answer.send(()).expect("waiting"),
                    |window| window.shows("user 1") && !window.shows("Loading"),
                ),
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

    /// The caret and the other end of the field's selection.
    fn selection(window: &mut Window<'_, '_>) -> (usize, Option<usize>) {
        let id = window.field().expect("a field");
        match &window.tree().get(id).expect("there").kind {
            NodeKind::TextField(field) => (field.caret, field.anchor),
            _ => unreachable!(),
        }
    }

    /// Drag over the field's text, from one place to another.
    fn drag(window: &mut Window<'_, '_>, from: f32, to: f32) {
        let field = window.field().expect("there");
        window.point_at(field, Some(from));
        window.host.send(Input::Press);
        window.point_at(field, Some(to));
        window.host.send(Input::Release);
    }

    /// A dialog with a text field, a list that scrolls and a button.
    fn form() -> Result<(), MikuiError> {
        use mikui::prelude::*;
        // The prelude's `Dialog` is the headless one.
        use mikui_core::components::Dialog;

        let app = Application::new()?;
        let pressed = app.state(0);
        let view = move |_: Cx| {
            let lines = (0..40).fold(View::new(), |lines, line| {
                lines.child(Text::new(format!("line {line}")))
            });
            View::new().class("p-4").child(
                Dialog::new("Open", "Notes")
                    .child(TextField::new(""))
                    .child(ScrollArea::new().class("h-24").child(lines))
                    .child(
                        Button::new("Count")
                            .on_press(move || pressed.update(|pressed| *pressed += 1)),
                    )
                    .child(Text::new(format!("pressed {}", pressed.get()))),
            )
        };
        app.window(Window::new().view(view)).run()
    }

    fn lost_and_back() {
        /// What the user left while there was no device.
        type Left = (
            (String, usize),
            (usize, Option<usize>),
            f32,
            Option<NodeId>,
            u64,
        );
        let left = Rc::new(std::cell::RefCell::new(None::<Left>));
        let trigger = |kind: &NodeKind| matches!(kind, NodeKind::Custom { type_name, .. } if type_name == "alert_dialog_trigger");
        let mut steps = vec![
            until(move |window| {
                let open = window.find(trigger);
                window.laid_out(open)
            }),
            once(move |window| {
                let open = window.find(trigger).expect("there");
                window.click(open, None);
            }),
            until(|window| {
                let field = window.field();
                window.laid_out(field)
            }),
            once(|window| {
                let field = window.field().expect("there");
                window.click(field, Some(4.0));
            }),
            until(|window| window.focused().is_some() && window.focused() == window.field()),
        ];
        steps.extend(types("abcdefgh"));
        let note = Rc::clone(&left);
        let scrolled = Rc::new(Cell::new(0.0_f32));
        let past = Rc::clone(&scrolled);
        steps.extend([
            once(|window| {
                drag(window, 12.0, 40.0);
                window.wheel(3.0);
            }),
            until(|window| selection(window).1.is_some() && window.offset() > 0.0),
            once(|window| {
                window.host.refuse_devices(true);
                window.host.lose_device();
            }),
            until(|window| window.host.device_lost()),
            once(move |window| {
                scrolled.set(window.offset());
                window.host.send(Input::Type("XY".into()));
                window.wheel(2.0);
            }),
            until(|window| window.typed().0.contains("XY")),
            once(|window| drag(window, 4.0, 30.0)),
            until(move |window| selection(window).1.is_some() && window.offset() > past.get()),
            once(move |window| {
                assert!(window.host.device_lost(), "typed and scrolled while lost");
                *note.borrow_mut() = Some((
                    window.typed(),
                    selection(window),
                    window.offset(),
                    window.focused(),
                    window.host.frames(),
                ));
                window.host.refuse_devices(false);
            }),
        ]);
        let noted = Rc::clone(&left);
        steps.extend([
            until(move |window| {
                let frames = noted.borrow().as_ref().expect("noted").4;
                !window.host.device_lost() && window.host.presented(frames)
            }),
            once(move |window| {
                let (typed, selected, offset, focused, _) = left.borrow().clone().expect("noted");
                assert_eq!(window.typed(), typed);
                assert_eq!(selection(window), selected);
                assert_eq!(window.offset(), offset, "the scroll offset");
                assert_eq!(window.focused(), focused);
                assert_eq!(window.focused(), window.field(), "the focus");
                let field = window.field();
                assert!(window.laid_out(field), "the dialog is open");
                let count = window.button("Count").expect("there");
                window.click(count, None);
            }),
            until(|window| window.shows("pressed 1")),
        ]);
        drive(form, steps);
    }

    fn lost_for_good() {
        /// How long the window is watched after the application was told.
        const AFTER: Duration = Duration::from_secs(2);
        let told = Rc::new(Cell::new(0));
        let count = Rc::clone(&told);
        let program = move || {
            use mikui::prelude::*;

            let app = Application::new()?;
            let why = app.state(String::new());
            let view = move |_: Cx| {
                let why = why.read(String::clone);
                View::new()
                    .child(Text::new("here"))
                    .child(Text::new(format!("told: {why}")))
            };
            app.on_graphics_lost(move |reason| {
                count.set(count.get() + 1);
                why.set(reason.into());
            })
            .window(Window::new().view(view))
            .run()
        };
        let mut since = None;
        let mut frames = 0;
        let calls = Rc::clone(&told);
        drive(
            program,
            vec![
                until(|window| window.shows("here") && window.host.presented(0)),
                once(|window| {
                    window.host.refuse_devices(true);
                    window.host.lose_device();
                }),
                // The handler changed a state, and the view ran for it.
                until(|window| {
                    window
                        .texts()
                        .iter()
                        .any(|text| text.contains("refused for a test"))
                }),
                until(move |window| {
                    let since = *since.get_or_insert_with(|| {
                        frames = window.host.frames();
                        Instant::now()
                    });
                    assert_eq!(calls.get(), 1);
                    assert!(window.host.device_lost());
                    assert_eq!(window.host.frames(), frames);
                    since.elapsed() >= AFTER
                }),
            ],
        );
        assert_eq!(told.get(), 1);
    }

    /// The device is removed for real, as by a driver that restarts, three
    /// times.
    ///
    /// Each time once the submitted work has finished. wgpu frees what a
    /// removed device held without a wait, and the software adapter, which the
    /// CI machines have, goes on drawing with it on threads of its own: an
    /// access violation in the adapter ends the process.
    #[cfg(target_os = "windows")]
    #[allow(unsafe_code)]
    fn removed() {
        use windows::core::Interface as _;
        use windows::Win32::Graphics::Direct3D12::ID3D12Device5;

        fn remove(device: wgpu::Device) {
            device
                .poll(wgpu::PollType::wait_indefinitely())
                .expect("the submitted work ends");
            // SAFETY: only the raw device is read, under wgpu's own guard.
            let hal = unsafe { device.as_hal::<wgpu::hal::api::Dx12>() }.expect("Direct3D 12");
            let raw: ID3D12Device5 = hal.raw_device().cast().expect("ID3D12Device5");
            // SAFETY: a live device, which may be removed at any time.
            unsafe { raw.RemoveDevice() };
            // Both go here: a device that is held stops the next one.
        }

        mikui_graphics::__debug_backends_of_next_run(wgpu::Backends::DX12);
        let program = || {
            use mikui::prelude::*;

            mikui::run(Text::new("here"))
        };
        let mut steps = vec![until(|window| window.host.frames() > 0)];
        for _ in 0..3 {
            let mut frames = 0;
            steps.extend([
                once(|window| remove(window.host.device().expect("a device"))),
                until(move |window| {
                    if window.host.device_lost() {
                        frames = window.host.frames();
                        return false;
                    }
                    // A frame on the new device, after the loss was seen.
                    frames > 0 && window.host.frames() > frames
                }),
            ]);
        }
        drive(program, steps);
    }
}
