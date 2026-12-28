//! A core [`Application`] on the winit platform (ADR 0022). The window's tree
//! and interaction state live in the core's [`RunningWindow`]; this host borrows
//! them for one event at a time.

use std::sync::Weak;
use std::time::Duration;

use mikui_core::application::{Application, EventContext, RunningWindow};
use mikui_core::error::MikuiError;
use mikui_core::platform::{
    Platform, PlatformEvent, PlatformHost, TestPlatform, TimerToken, WindowId,
};

use super::*;
use crate::winit_platform::{DebugInput, Delivered, Measure, Native, Shared, WinitPlatform};

/// Ends the sleep when the per-turn tick asks to run again.
const TICK: TimerToken = TimerToken::new(0);
/// Lets views go that waited for a redraw that did not come, as for a window
/// that is minimised or hidden on some systems.
const VIEWS: TimerToken = TimerToken::new(1);
const VIEWS_PATIENCE: Duration = Duration::from_millis(250);

/// The window host, built on an empty core.
struct Shell {
    app: WgpuApp,
    /// The tree it was lent last.
    lent: Option<Weak<()>>,
    /// A wake changed the tree and nothing was drawn since: what the host knows
    /// of its layout, the hit areas included, is of the tree before.
    outdated: bool,
    /// A redraw was asked for a view and has not come.
    asked: bool,
}

/// Swaps the tree and the state back when dropped, also by a panic.
struct Lent<'a> {
    app: &'a mut WgpuApp,
    window: &'a mut RunningWindow,
}

impl Lent<'_> {
    fn swap(&mut self) {
        if let Some(core) = &self.app.core {
            std::mem::swap(&mut self.window.tree, core.borrow_mut().tree_mut());
        }
        std::mem::swap(&mut self.window.interaction, &mut self.app.interaction);
    }
}

impl Drop for Lent<'_> {
    fn drop(&mut self) {
        self.swap();
    }
}

impl Shell {
    fn new() -> Result<Self, MikuiError> {
        Self::for_platform(std::env::consts::OS)
    }

    fn for_platform(platform: &'static str) -> Result<Self, MikuiError> {
        let core = mikui_core::components::Mikui::new();
        let mut app = crate::high_level::Mikui::from_core(core)?.into_app();
        app.outbox = Some(Rc::default());
        app.ime_platform = platform;
        // Wayland delivers the end of a session after the next one's start, so
        // a hosted window waits a turn. The extra turn does X11 no harm.
        app.ime_events_trail = platform == "linux";
        Ok(Self {
            app,
            lent: None,
            outdated: false,
            asked: false,
        })
    }

    /// Run `run` on the host while it holds `window`'s tree and state. Every
    /// call on the host goes through here.
    fn lend<R>(&mut self, window: &mut RunningWindow, run: impl FnOnce(&mut WgpuApp) -> R) -> R {
        let tree = window.tree.identity();
        // The application may have replaced the tree and bound the state to
        // it, which the host's own check of the state cannot see.
        let replaced = self.lent.as_ref().is_some_and(|lent| !lent.ptr_eq(&tree));
        self.lent = Some(tree);
        let mut lent = Lent {
            app: &mut self.app,
            window,
        };
        lent.swap();
        if replaced {
            lent.app.tree_replaced();
        }
        run(&mut *lent.app)
    }

    /// [`lend`](Self::lend), then hand what the host asked of its window to
    /// `platform` while the tree is still in place. What ended since the last
    /// call is applied first.
    fn act<R>(
        &mut self,
        window: &mut RunningWindow,
        platform: &mut dyn Platform,
        run: impl FnOnce(&mut WgpuApp) -> R,
    ) -> R {
        let id = window.id();
        self.lend(window, |app| {
            app.hand_over(id, platform);
            let result = run(app);
            app.hand_over(id, platform);
            result
        })
    }

    fn handle(&mut self, context: &mut EventContext<'_>, shared: &RefCell<Shared>) {
        if *context.event == PlatformEvent::Started {
            if let Err(error) = one_window(context) {
                shared.borrow_mut().failure = Some(error);
                return;
            }
        }
        let id = match *context.event {
            PlatformEvent::Started
            | PlatformEvent::Wake
            | PlatformEvent::Waiting
            | PlatformEvent::Timer(VIEWS) => context.shared.window_ids().first().copied(),
            PlatformEvent::Native(id)
            | PlatformEvent::Redraw(id)
            | PlatformEvent::Resized { window: id, .. }
            | PlatformEvent::Input { window: id, .. }
            | PlatformEvent::CloseRequested(id) => Some(id),
            _ => None,
        };
        let Some(id) = id else { return };
        let Some(window) = context.windows.get_mut(id) else {
            return;
        };
        let mut end = None;
        match context.event {
            PlatformEvent::Started => {
                let native = shared.borrow().window(id);
                self.act(window, context.platform, |app| {
                    app.shell_resumed(|_| native.ok_or_else(|| "no window".into()), &mut end);
                });
            }
            PlatformEvent::Native(_)
            | PlatformEvent::Redraw(_)
            | PlatformEvent::Resized { .. }
            | PlatformEvent::Input { .. } => {
                if matches!(context.event, PlatformEvent::Redraw(_)) {
                    self.asked = false;
                    // They have run for this frame, so they wait for the next.
                    if window.take_views_ran() {
                        wait_for_redraw(window, context.platform);
                    }
                }
                let native = shared.borrow_mut().native.take();
                match native {
                    Some(Native::Window(native_id, event)) => {
                        let presses = matches!(
                            event,
                            WindowEvent::MouseInput { .. } | WindowEvent::Touch(_)
                        );
                        let draws = matches!(event, WindowEvent::RedrawRequested);
                        let refresh = self.outdated && presses;
                        self.outdated &= !(presses || draws);
                        self.act(window, context.platform, |app| {
                            if refresh {
                                app.rebuild_scene_from_tree();
                            }
                            app.shell_window_event(native_id, event, &mut end);
                        });
                    }
                    Some(Native::Resumed) => {
                        let native = shared.borrow().window(id);
                        self.act(window, context.platform, |app| {
                            app.shell_resumed(
                                |_| native.ok_or_else(|| "no window".into()),
                                &mut end,
                            );
                        });
                    }
                    Some(Native::Suspended) => {
                        self.act(window, context.platform, |app| {
                            app.set_surface_suspended(true);
                        });
                    }
                    Some(Native::Typed(text)) => {
                        self.act(window, context.platform, |app| app.debug_type(&text));
                    }
                    // Nothing native behind it: only hand over what is due.
                    None => self.act(window, context.platform, |_| {}),
                }
            }
            PlatformEvent::CloseRequested(_) => {
                let native = shared.borrow_mut().native.take();
                self.lend(window, |app| {
                    if let Some(Native::Window(native_id, event)) = native {
                        app.shell_window_event(native_id, event, &mut end);
                    }
                    // The renderer goes before the platform closes its window.
                    app.state = None;
                });
            }
            PlatformEvent::Wake => {
                // A clipboard call may be what woke the loop.
                self.act(window, context.platform, |_| {});
                // A view or a task changed the tree, and no input will. A run
                // that changed nothing counts too, or the next wake runs the
                // view again within the same frame.
                let dirty = window.tree.is_dirty();
                self.outdated |= dirty;
                let ran = window.take_views_ran();
                if ran || window.views_waiting() {
                    if !std::mem::replace(&mut self.asked, true) {
                        context.platform.request_redraw(id);
                        wait_for_redraw(window, context.platform);
                    }
                } else if dirty {
                    context.platform.request_redraw(id);
                }
            }
            PlatformEvent::Timer(VIEWS) => {
                self.asked = false;
                if window.release_views() {
                    // Fails only once the loop is gone.
                    let _ = context.platform.wake_handle().wake();
                }
            }
            PlatformEvent::Waiting => {
                let next = self.act(window, context.platform, |app| app.on_about_to_wait_tick());
                if let Some(next) = next {
                    let now = self.app.clock.now();
                    context
                        .platform
                        .set_timer(next.saturating_duration_since(now), TICK);
                }
            }
            _ => {}
        }
        let failure = match end {
            Some(ShellEnd::Start(error)) => Some(MikuiError::initialization(error)),
            Some(ShellEnd::Render(error)) => Some(MikuiError::rendering(error)),
            // The core closes the window and ends the loop itself.
            Some(ShellEnd::Close) | None => None,
        };
        if let Some(failure) = failure {
            shared.borrow_mut().failure = Some(failure);
        }
    }
}

/// Have `window`'s views wait for its next redraw, but not for ever.
fn wait_for_redraw(window: &mut RunningWindow, platform: &mut dyn Platform) {
    if window.wait_for_redraw() {
        platform.set_timer(VIEWS_PATIENCE, VIEWS);
    }
}

/// The host shows one window. The core does not tell how many an application
/// declares, so this is known only once they exist.
fn one_window(context: &EventContext<'_>) -> Result<(), MikuiError> {
    match context.shared.window_ids().len() {
        1 => Ok(()),
        count => Err(MikuiError::initialization(format!(
            "this platform takes exactly one window; the application has {count}"
        ))),
    }
}

/// Run `application`, which has one window, on winit. With `HEADLESS` set,
/// its content is laid out once and no window opens.
///
/// # Errors
///
/// The application has no window or several, the event loop, the window or the
/// renderer fails, or a component type is not registered. Several windows are
/// created before they are refused.
pub fn run_application(application: Application) -> Result<(), MikuiError> {
    run_on_winit(application, None)
}

/// [`run_application`] with `host`'s clipboard. Without a host the clipboard
/// shortcuts do nothing.
///
/// # Errors
///
/// As [`run_application`].
pub fn run_application_with_host(
    application: Application,
    host: Rc<dyn PlatformHost>,
) -> Result<(), MikuiError> {
    run_on_winit(application, Some(host))
}

fn run_on_winit(
    application: Application,
    host: Option<Rc<dyn PlatformHost>>,
) -> Result<(), MikuiError> {
    if std::env::var_os("HEADLESS").is_some() {
        return run_headless(application);
    }
    let mut platform = WinitPlatform::new();
    if let Some(host) = host {
        platform.set_platform_host(host);
    }
    if let Some(measure) = MEASURE.with(RefCell::take) {
        platform.measure(measure);
    }
    match OBSERVER.with(RefCell::take) {
        Some(mut observe) => {
            platform.__debug_hide_windows();
            let shared = platform.shared();
            run_shell(application, &mut platform, move |context, app| {
                observe(
                    context,
                    &DebugWindow {
                        app,
                        shared: &shared,
                    },
                );
            })
        }
        None => run_shell(application, &mut platform, |_, _| {}),
    }
}

impl WgpuApp {
    /// What the text of a key press does to the focused field.
    fn debug_type(&mut self, text: &str) {
        let key = winit::keyboard::PhysicalKey::Unidentified(
            winit::keyboard::NativeKeyCode::Unidentified,
        );
        if self.apply_focused_text_field_logical_key(key, None, Some(text)) {
            self.rebuild_scene_from_tree();
            self.redraw_window();
        }
    }
}

/// The window of an observed run, for tests.
#[doc(hidden)]
pub struct DebugWindow<'a> {
    app: &'a WgpuApp,
    shared: &'a RefCell<Shared>,
}

impl DebugWindow<'_> {
    /// Where `node` was last laid out: left, top, width and height.
    pub fn rect(&self, node: NodeId) -> Option<[f32; 4]> {
        let layout = self.app.layouts.iter().find(|layout| layout.node == node)?;
        let rect = layout.rect;
        Some([
            rect.origin.x,
            rect.origin.y,
            rect.size.width,
            rect.size.height,
        ])
    }

    /// Lose the graphics device as a driver loss does.
    pub fn lose_device(&self) {
        self.app.application_renderer.__debug_lose_device();
    }

    /// Give no new graphics device until called with `false`.
    pub fn refuse_devices(&self, refuse: bool) {
        self.app.application_renderer.__debug_refuse_devices(refuse);
    }

    /// Whether the window has no graphics device.
    pub fn device_lost(&self) -> bool {
        self.app.device_loss.lost()
    }

    /// The frames presented so far.
    pub fn frames(&self) -> u64 {
        self.app.presented_frame_count
    }

    /// The window's device, while it has one.
    pub fn device(&self) -> Option<wgpu::Device> {
        self.app.application_renderer.device()
    }

    /// Deliver `input` once the loop has finished the event at hand.
    pub fn send(&self, input: DebugInput) {
        self.shared.borrow_mut().debug_input.push_back(input);
    }
}

type Observer = Box<dyn FnMut(&mut EventContext<'_>, &DebugWindow<'_>)>;

thread_local! {
    static OBSERVER: RefCell<Option<Observer>> = const { RefCell::new(None) };
}

/// Hide the window of the next [`run_application`] on this thread, and let
/// `observe` see each event after the host has handled it, for tests.
#[doc(hidden)]
pub fn __debug_observe_next_run(
    observe: impl FnMut(&mut EventContext<'_>, &DebugWindow<'_>) + 'static,
) {
    OBSERVER.with(|next| *next.borrow_mut() = Some(Box::new(observe)));
}

thread_local! {
    static MEASURE: RefCell<Option<Measure>> = const { RefCell::new(None) };
}

/// Time each event of the next [`run_application`] on this thread. The window
/// is shown as usual. The input `measure` returns is delivered next.
#[doc(hidden)]
pub fn __debug_measure_next_run(measure: impl FnMut(&Delivered) -> Option<DebugInput> + 'static) {
    MEASURE.with(|next| *next.borrow_mut() = Some(Box::new(measure)));
}

thread_local! {
    static BACKENDS: Cell<Option<wgpu::Backends>> = const { Cell::new(None) };
}

/// Draw the next [`run_application`] on this thread with these backends only,
/// for tests.
#[doc(hidden)]
pub fn __debug_backends_of_next_run(backends: wgpu::Backends) {
    BACKENDS.set(Some(backends));
}

/// [`run_application`] on a given platform. `observe` sees each event after
/// the host has handled it, for tests.
#[doc(hidden)]
pub fn __debug_run_application(
    application: Application,
    platform: &mut WinitPlatform,
    mut observe: impl FnMut(&mut EventContext<'_>) + 'static,
) -> Result<(), MikuiError> {
    run_shell(application, platform, move |context, _| observe(context))
}

fn run_shell(
    mut application: Application,
    platform: &mut WinitPlatform,
    mut observe: impl FnMut(&mut EventContext<'_>, &WgpuApp) + 'static,
) -> Result<(), MikuiError> {
    let mut shell = Shell::new()?;
    if let Some(handler) = application.take_graphics_lost() {
        shell.app = shell.app.on_graphics_lost(handler);
    }
    if let Some(backends) = BACKENDS.take() {
        shell.app.application_renderer.instance(|| {
            let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
            descriptor.backends = backends;
            wgpu::Instance::new(descriptor)
        });
    }
    let shared = platform.shared();
    let cell = Rc::clone(&shared);
    let result = application.run_on(platform, move |mut context| {
        shell.handle(&mut context, &cell);
        observe(&mut context, &shell.app);
    });
    let failure = shared.borrow_mut().failure.take();
    match failure {
        Some(failure) => Err(failure),
        None => result,
    }
}

/// Lay the content out once on a loop without a window system.
fn run_headless(application: Application) -> Result<(), MikuiError> {
    lay_out_once(application, |_| {})
}

/// [`run_headless`]; `seen` gets the host after the layout.
fn lay_out_once(
    application: Application,
    mut seen: impl FnMut(&WgpuApp) + 'static,
) -> Result<(), MikuiError> {
    let mut shell = Shell::new()?;
    let failure = Rc::new(RefCell::new(None));
    let reported = Rc::clone(&failure);
    let mut platform = TestPlatform::new();
    // Queued events go before wakes, so tasks that keep waking the loop
    // cannot hold it open. The id is that of its first window.
    platform.push_event(PlatformEvent::CloseRequested(WindowId::new(1)));
    application.run_on(&mut platform, move |mut context| {
        if *context.event != PlatformEvent::Started {
            return;
        }
        if let Err(error) = one_window(&context) {
            *reported.borrow_mut() = Some(error);
            return;
        }
        let id = context.shared.window_ids()[0];
        let Some(window) = context.windows.get_mut(id) else {
            return;
        };
        if let Some(size) = window.options().size {
            shell
                .app
                .set_initial_viewport(Size::new(size.width, size.height));
        }
        shell.lend(window, |app| {
            app.rebuild_scene_from_tree();
            seen(app);
        });
    })?;
    let failure = failure.borrow_mut().take();
    failure.map_or(Ok(()), Err)
}

#[cfg(test)]
#[path = "shell_platform_tests.rs"]
mod platform_tests;
#[cfg(test)]
#[path = "shell_preview_tests.rs"]
mod preview_tests;
#[cfg(test)]
#[path = "shell_views_tests.rs"]
mod views_tests;

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::time::Instant;

    use super::*;
    use mikui_core::application::Window;
    use mikui_core::components::{Button, Text};

    fn button(pressed: &Rc<Cell<u32>>) -> Button {
        let pressed = Rc::clone(pressed);
        Button::new("press").on_press(move || pressed.set(pressed.get() + 1))
    }

    fn click(app: &mut WgpuApp) {
        let rect = app
            .hit_test_entries()
            .first()
            .expect("something to hit")
            .rect;
        let cursor = crate::types::Point::new(
            rect.origin.x + rect.size.width / 2.0,
            rect.origin.y + rect.size.height / 2.0,
        );
        app.handle_mouse_press(cursor, Instant::now());
        app.handle_mouse_release(cursor);
    }

    /// Run a window with one child, calling `each` for every event that names
    /// it or starts the application, with `events` queued after the start.
    fn run(
        child: Button,
        events: &[fn(WindowId) -> PlatformEvent],
        mut each: impl FnMut(&mut Shell, &mut RunningWindow, usize) + 'static,
    ) {
        let mut platform = TestPlatform::new();
        for event in events {
            platform.push_event(event(WindowId::new(1)));
        }
        let mut shell = Shell::new().expect("a host");
        let mut step = 0;
        Application::new()
            .window(Window::new().child(child))
            .run_on(&mut platform, move |mut context| {
                let id = context.shared.window_ids()[0];
                let window = context.windows.get_mut(id).expect("open");
                each(&mut shell, window, step);
                step += 1;
            })
            .expect("run");
    }

    #[test]
    fn the_host_lays_out_and_hits_the_running_windows_own_tree() {
        let (old, new) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
        let steps = Rc::new(Cell::new(0));
        let (first, second, done) = (Rc::clone(&old), Rc::clone(&new), Rc::clone(&steps));
        let lent_tree = |shell: &mut Shell, window: &mut RunningWindow| {
            shell.lend(window, |app| {
                app.core().expect("core").borrow().tree().identity()
            })
        };
        run(
            button(&old),
            &[PlatformEvent::Native, PlatformEvent::Redraw],
            move |shell, window, step| {
                match step {
                    0 => {
                        // Lent, not copied: the host sees the very same tree.
                        let tree = window.tree.identity();
                        assert!(lent_tree(shell, window).ptr_eq(&tree));
                        assert!(window.tree.identity().ptr_eq(&tree), "given back");
                        shell.lend(window, |app| {
                            app.rebuild_scene_from_tree();
                            click(app);
                        });
                        assert_eq!(first.get(), 1);
                        // What a cursor move does.
                        shell.lend(window, |app| {
                            let rect = app.hit_test_entries()[0].rect;
                            app.pointer.update_cursor_raw(
                                f64::from(rect.origin.x + rect.size.width / 2.0),
                                f64::from(rect.origin.y + rect.size.height / 2.0),
                            );
                            app.update_hovered_node();
                        });
                        assert!(
                            window.interaction.hovered_node.is_some(),
                            "the input reached the window's own state"
                        );
                    }
                    1 => {
                        // Between two events the application replaces the tree
                        // and binds the state to it.
                        let mut other = mikui_core::components::Mikui::new()
                            .child(Text::new("above"))
                            .child(button(&second));
                        std::mem::swap(&mut window.tree, other.tree_mut());
                        window.interaction.bind(&window.tree);
                        shell.lend(window, |app| {
                            assert!(
                                app.hit_test_entries().is_empty(),
                                "nothing of the old tree can be hit"
                            );
                        });
                    }
                    _ => {
                        shell.lend(window, |app| {
                            app.rebuild_scene_from_tree();
                            click(app);
                        });
                        assert_eq!((first.get(), second.get()), (1, 1));
                    }
                }
                done.set(step + 1);
            },
        );
        assert_eq!(steps.get(), 3);
    }

    #[test]
    fn a_panic_on_loan_gives_the_tree_and_the_state_back() {
        let checked = Rc::new(Cell::new(false));
        let done = Rc::clone(&checked);
        run(button(&Rc::default()), &[], move |shell, window, _| {
            let tree = window.tree.identity();
            let focused = window.tree.root();
            window.interaction.focused_node = Some(focused);
            let result = catch_unwind(AssertUnwindSafe(|| {
                shell.lend(window, |_| panic!("in the host"));
            }));
            assert!(result.is_err());
            assert!(window.tree.identity().ptr_eq(&tree));
            assert_eq!(window.interaction.focused_node, Some(focused));
            done.set(true);
        });
        assert!(checked.get());
    }

    #[test]
    fn a_wake_asks_for_a_redraw_only_of_a_dirty_tree() {
        for dirty in [true, false] {
            let mut platform = TestPlatform::new();
            let mut shell = Shell::new().expect("a host");
            let cell = RefCell::new(Shared::default());
            let requests = Rc::new(Cell::new(None));
            let seen = Rc::clone(&requests);
            Application::new()
                .window(Window::new().child(Text::new("hello")))
                .run_on(&mut platform, move |mut context| {
                    let id = context.shared.window_ids()[0];
                    match context.event {
                        PlatformEvent::Started => {
                            let window = context.windows.get_mut(id).expect("open");
                            if dirty {
                                window.tree.mark_dirty();
                            } else {
                                window.tree.clear_dirty();
                            }
                            context.platform.wake_handle().wake().expect("open");
                        }
                        PlatformEvent::Wake => {
                            shell.handle(&mut context, &cell);
                            seen.set(Some(id));
                        }
                        _ => {}
                    }
                })
                .expect("run");
            let id = requests.get().expect("woken");
            let window = platform.window(id).expect("open");
            assert_eq!(window.redraw_requests, usize::from(dirty));
        }
    }

    #[test]
    fn the_host_takes_the_native_event_behind_every_form() {
        use mikui_core::input::InputEvent;
        let window = WindowId::new(1);
        let forms = [
            PlatformEvent::Native(window),
            PlatformEvent::Redraw(window),
            PlatformEvent::Resized {
                window,
                size: mikui_core::geometry::Size::new(10.0, 10.0),
            },
            PlatformEvent::Input {
                window,
                event: InputEvent::Blur,
            },
        ];
        let count = forms.len();
        let mut platform = TestPlatform::new();
        for form in forms {
            platform.push_event(form);
        }
        let taken = Rc::new(Cell::new(0));
        let seen = Rc::clone(&taken);
        let mut shell = Shell::new().expect("a host");
        let cell = RefCell::new(Shared::default());
        Application::new()
            .window(Window::new().child(Text::new("hello")))
            .run_on(&mut platform, move |mut context| {
                if *context.event == PlatformEvent::Started {
                    return;
                }
                cell.borrow_mut().native = Some(Native::Suspended);
                shell.handle(&mut context, &cell);
                assert!(cell.borrow().native.is_none(), "{:?}", context.event);
                seen.set(seen.get() + 1);
            })
            .expect("run");
        assert_eq!(taken.get(), count);
    }

    #[test]
    fn a_window_that_cannot_start_leaves_the_error_for_the_loop() {
        let mut shell = Shell::new().expect("a host");
        let cell = Rc::new(RefCell::new(Shared::default()));
        let shared = Rc::clone(&cell);
        Application::new()
            .window(Window::new().child(Text::new("hello")))
            .run_on(&mut TestPlatform::new(), move |mut context| {
                // The platform has no winit window for this id.
                shell.handle(&mut context, &shared);
            })
            .expect("the test loop does not look at the cell");
        let failure = cell.borrow_mut().failure.take().expect("left");
        assert!(
            failure.to_string().contains("failed to create window"),
            "{failure}"
        );
    }

    #[test]
    fn several_windows_are_refused_by_the_host() {
        let two = || {
            Application::new()
                .window(Window::new())
                .window(Window::new())
        };
        let error = lay_out_once(two(), |_| panic!("laid out")).expect_err("two");
        assert!(error.to_string().contains("has 2"), "{error}");

        let mut shell = Shell::new().expect("a host");
        let cell = Rc::new(RefCell::new(Shared::default()));
        let shared = Rc::clone(&cell);
        two()
            .run_on(&mut TestPlatform::new(), move |mut context| {
                shell.handle(&mut context, &shared);
            })
            .expect("run");
        let failure = cell.borrow_mut().failure.take().expect("left");
        assert!(failure.to_string().contains("has 2"), "{failure}");
    }

    #[test]
    fn a_headless_run_lays_out_at_the_windows_size() {
        let seen = Rc::new(Cell::new(None));
        let viewport = Rc::clone(&seen);
        let window = Window::new()
            .size(mikui_core::geometry::Size::new(320.0, 200.0))
            .child(Text::new("hello"));
        lay_out_once(Application::new().window(window), move |app| {
            viewport.set(Some(app.scene().viewport));
        })
        .expect("run");
        assert_eq!(seen.get(), Some(Size::new(320.0, 200.0)));
    }

    #[test]
    fn a_headless_run_ends_while_a_task_keeps_waking_it() {
        let (done, ended) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let application = Application::new().window(Window::new());
            application.spawn(std::future::poll_fn(|context| {
                context.waker().wake_by_ref();
                std::task::Poll::<()>::Pending
            }));
            let _ = done.send(run_headless(application).is_ok());
        });
        let ran = ended.recv_timeout(std::time::Duration::from_secs(30));
        assert_eq!(ran, Ok(true), "the run did not end");
    }
}
