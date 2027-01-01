//! A core [`Application`] in this crate's window (ADR 0022). The window's tree
//! and interaction state live in the core's [`RunningWindow`]; a [`ShellHost`]
//! borrows them for one event at a time. Nothing here knows the window system.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Weak;
use std::time::{Duration, Instant};

use mikui_core::application::{Application, EventContext, RunningWindow};
use mikui_core::error::MikuiError;
#[cfg(native_shell)]
use mikui_core::platform::PlatformHost;
use mikui_core::platform::{Platform, PlatformEvent, TestPlatform, TimerToken, WindowId};

use super::*;

// Not named `winit`, which would hide the crate from the test modules.
#[cfg(winit_shell)]
#[path = "shell/winit.rs"]
mod on_winit;

#[cfg(all(target_os = "macos", feature = "appkit-host"))]
#[path = "shell/appkit.rs"]
mod on_appkit;

#[cfg(any(uikit_shell, all(test, native_shell)))]
#[path = "shell/uikit.rs"]
mod on_uikit;

#[cfg(all(target_os = "macos", feature = "appkit-host"))]
pub use on_appkit::{__debug_observe_next_appkit_run, __debug_run_application_on_appkit, DebugApp};

#[cfg(winit_shell)]
pub use on_winit::{
    __debug_backends_of_next_run, __debug_observe_next_run, __debug_run_application, DebugWindow,
};

#[cfg(all(test, winit_shell))]
use crate::winit_platform::{Native, Shared};
#[cfg(all(test, winit_shell))]
use on_winit::WinitHost;
/// The shell as the tests of the winit host name it.
#[cfg(all(test, winit_shell))]
type WinitShell = Shell<WinitHost>;

/// Run `application`, which has one window, in the window of this build: on
/// macOS with the `appkit-host` feature the owned AppKit window, and winit only
/// with `MIKUI_APPKIT=0` or `winit`; on iOS with `uikit-host` the owned UIKit
/// window, where this returns only for an error; else winit. With `HEADLESS` set, no window
/// opens and the content is laid out once.
///
/// # Errors
///
/// The application has no window or several, the event loop, the window or the
/// renderer fails, or a component type is not registered. `MIKUI_APPKIT` asks
/// for winit in a build without it. On winit, several windows are created
/// before they are refused.
#[cfg(native_shell)]
pub fn run_application(application: Application) -> Result<(), MikuiError> {
    run_in_window(application, None)
}

/// [`run_application`] with `host`'s clipboard. Without a host the AppKit
/// window uses the pasteboard, and on winit the clipboard shortcuts do
/// nothing.
///
/// # Errors
///
/// As [`run_application`].
#[cfg(native_shell)]
pub fn run_application_with_host(
    application: Application,
    host: Rc<dyn PlatformHost>,
) -> Result<(), MikuiError> {
    run_in_window(application, Some(host))
}

/// The one place that chooses the window.
#[cfg(native_shell)]
fn run_in_window(
    application: Application,
    host: Option<Rc<dyn PlatformHost>>,
) -> Result<(), MikuiError> {
    #[cfg(all(target_os = "macos", feature = "appkit-host"))]
    {
        // `HEADLESS` opens no window, whatever `MIKUI_APPKIT` says.
        if std::env::var_os("HEADLESS").is_some()
            || crate::high_level::appkit_selected(std::env::var("MIKUI_APPKIT").ok().as_deref())
                .map_err(MikuiError::initialization)?
        {
            return on_appkit::run_application_on_appkit(application, host);
        }
    }
    #[cfg(uikit_shell)]
    {
        on_uikit::run_application_on_uikit(application, host)
    }
    #[cfg(all(winit_shell, not(uikit_shell)))]
    {
        on_winit::run_on_winit(application, host)
    }
    #[cfg(not(any(winit_shell, uikit_shell)))]
    {
        drop((application, host));
        Err(MikuiError::initialization("this build has no winit"))
    }
}

/// Ends the sleep when the per-turn tick asks to run again.
const TICK: TimerToken = TimerToken::new(0);
/// Lets views go that waited for a redraw that did not come, as for a window
/// that is minimised or hidden on some systems.
const VIEWS: TimerToken = TimerToken::new(1);
const VIEWS_PATIENCE: Duration = Duration::from_millis(250);

/// What the debug windows of both hosts do to their app, for tests.
#[cfg(any(winit_shell, all(target_os = "macos", feature = "appkit-host")))]
mod debug {
    use super::WgpuApp;

    pub(super) fn lose_device(app: &WgpuApp) {
        app.application_renderer.__debug_lose_device();
    }

    pub(super) fn refuse_devices(app: &WgpuApp, refuse: bool) {
        app.application_renderer.__debug_refuse_devices(refuse);
    }

    pub(super) fn device_lost(app: &WgpuApp) -> bool {
        app.device_loss.lost()
    }
}

/// What differs between the window systems that run the shell.
pub(super) trait ShellHost {
    /// The app, for a moment: the shell swaps the tree through it. The shell
    /// holds no borrow of the app while the host runs, and the host must have
    /// let go of its own when it returns.
    fn with_app<R>(&mut self, run: impl FnOnce(&mut WgpuApp) -> R) -> R;
    /// The tree the app holds now replaced the one of the last loan.
    fn tree_replaced(&mut self) {
        self.with_app(WgpuApp::tree_replaced);
    }
    /// A view has run: what the last frame told a client is of the run before,
    /// also when nothing in the tree differs.
    fn views_ran(&mut self) {}
    /// Hand over what the window code asked for, with the tree in place.
    fn settle(&mut self, _: WindowId, _: &mut dyn Platform) {}
    fn start(&mut self, window: WindowId) -> Result<(), MikuiError>;
    /// A native event, a redraw, a resize or a neutral input.
    fn event(
        &mut self,
        window: WindowId,
        event: &PlatformEvent,
        outdated: &mut bool,
    ) -> Result<(), MikuiError>;
    /// The turn is over: when the app wants another, on its own clock.
    fn waiting(&mut self) -> Option<Instant>;
    fn close(&mut self);
    /// Leave an error for whoever ran the application.
    fn fail(&mut self, error: MikuiError);
}

/// The window host, built on an empty core.
pub(super) struct Shell<H: ShellHost> {
    host: H,
    /// The tree it was lent last.
    lent: Option<Weak<()>>,
    /// A wake changed the tree and nothing was drawn since: what the host knows
    /// of its layout, the hit areas included, is of the tree before.
    outdated: bool,
    /// A redraw was asked for a view and has not come.
    asked: bool,
    /// The application's light or dark setting as the app was told it last.
    appearance: Option<ThemeMode>,
}

/// Swaps the tree and the state back when dropped, also by a panic.
struct Lent<'a, H: ShellHost> {
    host: &'a mut H,
    window: &'a mut RunningWindow,
}

fn swap(host: &mut impl ShellHost, window: &mut RunningWindow) {
    host.with_app(|app| {
        if let Some(core) = &app.core {
            std::mem::swap(&mut window.tree, core.borrow_mut().tree_mut());
        }
        std::mem::swap(&mut window.interaction, &mut app.interaction);
    });
}

impl<H: ShellHost> Drop for Lent<'_, H> {
    fn drop(&mut self) {
        swap(self.host, self.window);
    }
}

impl<H: ShellHost> Shell<H> {
    pub(super) fn with_host(host: H) -> Self {
        Self {
            host,
            lent: None,
            outdated: false,
            asked: false,
            appearance: None,
        }
    }

    /// Run `run` on the host while its app holds `window`'s tree and state.
    /// Every call on the app goes through here.
    fn lend<R>(&mut self, window: &mut RunningWindow, run: impl FnOnce(&mut H) -> R) -> R {
        let tree = window.tree.identity();
        // The application may have replaced the tree and bound the state to
        // it, which the host's own check of the state cannot see.
        let replaced = self.lent.as_ref().is_some_and(|lent| !lent.ptr_eq(&tree));
        // The guard comes after the first swap. That one fails when the app is
        // already borrowed, and the guard would then fail too, while unwinding.
        swap(&mut self.host, window);
        let lent = Lent {
            host: &mut self.host,
            window,
        };
        if replaced {
            lent.host.tree_replaced();
        }
        // Only now: after a loan that failed, the next one still has to tell
        // the app of a new tree.
        self.lent = Some(tree);
        run(&mut *lent.host)
    }

    /// Tell the app the application's light or dark setting if it is not the
    /// one told last: at each event it would undo a theme set on the app since.
    /// Says whether it replaced one told before.
    fn follow_appearance(&mut self, window: &mut RunningWindow, mode: ThemeMode) -> bool {
        let told = self.appearance.replace(mode);
        if told == Some(mode) {
            return false;
        }
        self.lend(window, |host| host.with_app(|app| app.set_theme_mode(mode)));
        told.is_some()
    }

    /// [`lend`](Self::lend), then hand what the app asked of its window to
    /// `platform` while the tree is still in place. What ended since the last
    /// call is applied first.
    fn settled<R>(
        &mut self,
        window: &mut RunningWindow,
        platform: &mut dyn Platform,
        run: impl FnOnce(&mut H) -> R,
    ) -> R {
        let id = window.id();
        self.lend(window, |host| {
            host.settle(id, platform);
            let result = run(host);
            host.settle(id, platform);
            result
        })
    }

    pub(super) fn deliver(&mut self, context: &mut EventContext<'_>) {
        if *context.event == PlatformEvent::Started {
            if let Err(error) = one_window(context) {
                self.host.fail(error);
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
        // First before the host starts, so that the first frame has it. A
        // redraw draws a later change, which otherwise asks for one.
        if self.follow_appearance(window, context.shared.appearance())
            && !matches!(
                context.event,
                PlatformEvent::Redraw(_) | PlatformEvent::CloseRequested(_)
            )
        {
            context.platform.request_redraw(id);
        }
        let mut result = Ok(());
        match context.event {
            PlatformEvent::Started => {
                // Before the host makes the renderer that takes it.
                #[cfg(feature = "slug")]
                {
                    let smoothing = context.shared.text_smoothing();
                    self.lend(window, |host| {
                        host.with_app(|app| app.text_smoothing = smoothing);
                    });
                }
                result = self.settled(window, context.platform, |host| host.start(id));
            }
            PlatformEvent::Native(_)
            | PlatformEvent::Redraw(_)
            | PlatformEvent::Resized { .. }
            | PlatformEvent::Input { .. } => {
                if matches!(context.event, PlatformEvent::Redraw(_)) {
                    self.asked = false;
                    // They have run for this frame, so they wait for the next.
                    if window.take_views_ran() {
                        self.host.views_ran();
                        wait_for_redraw(window, context.platform);
                    }
                }
                let event = context.event;
                let mut outdated = self.outdated;
                result = self.settled(window, context.platform, |host| {
                    host.event(id, event, &mut outdated)
                });
                self.outdated = outdated;
            }
            PlatformEvent::CloseRequested(_) => self.lend(window, H::close),
            PlatformEvent::Wake => {
                // A clipboard call may be what woke the loop.
                self.settled(window, context.platform, |_| {});
                // A view or a task changed the tree, and no input will. A run
                // that changed nothing counts too, or the next wake runs the
                // view again within the same frame.
                let dirty = window.tree.is_dirty();
                self.outdated |= dirty;
                let ran = window.take_views_ran();
                if ran {
                    self.host.views_ran();
                }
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
                let next = self.settled(window, context.platform, H::waiting);
                if let Some(next) = next {
                    // Only now: handing over may have taken a while.
                    let now = self.host.with_app(|app| app.clock.now());
                    context
                        .platform
                        .set_timer(next.saturating_duration_since(now), TICK);
                }
            }
            _ => {}
        }
        if let Err(failure) = result {
            self.host.fail(failure);
        }
    }
}

/// Have `window`'s views wait for its next redraw, but not for ever.
fn wait_for_redraw(window: &mut RunningWindow, platform: &mut dyn Platform) {
    if window.wait_for_redraw() {
        platform.set_timer(VIEWS_PATIENCE, VIEWS);
    }
}

/// Where `node` was last laid out: left, top, width and height.
fn rect_of(app: &WgpuApp, node: NodeId) -> Option<[f32; 4]> {
    let layout = app.layouts.iter().find(|layout| layout.node == node)?;
    let rect = layout.rect;
    Some([
        rect.origin.x,
        rect.origin.y,
        rect.size.width,
        rect.size.height,
    ])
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

/// Lay the content out once on a loop without a window system.
pub(super) fn run_headless(
    host: impl ShellHost + 'static,
    application: Application,
) -> Result<(), MikuiError> {
    lay_out_once(host, application, |_| {})
}

/// [`run_headless`]; `seen` gets the app after the layout.
fn lay_out_once(
    host: impl ShellHost + 'static,
    application: Application,
    mut seen: impl FnMut(&WgpuApp) + 'static,
) -> Result<(), MikuiError> {
    let mut shell = Shell::with_host(host);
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
                .host
                .with_app(|app| app.set_initial_viewport(Size::new(size.width, size.height)));
        }
        shell.lend(window, |host| {
            host.with_app(|app| {
                app.rebuild_scene_from_tree();
                seen(app);
            });
        });
    })?;
    let failure = failure.borrow_mut().take();
    failure.map_or(Ok(()), Err)
}

#[cfg(all(test, winit_shell))]
#[path = "shell_platform_tests.rs"]
mod platform_tests;
#[cfg(all(test, winit_shell))]
#[path = "shell_preview_tests.rs"]
mod preview_tests;
#[cfg(all(test, winit_shell))]
#[path = "shell_views_tests.rs"]
mod views_tests;

#[cfg(test)]
#[path = "shell_host_tests.rs"]
mod host_tests;

#[cfg(all(test, winit_shell))]
mod tests {
    use std::cell::Cell;
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::time::Instant;

    use super::WinitShell as Shell;
    use super::*;
    use mikui_core::application::Window;
    use mikui_core::components::{Button, Text};

    fn host() -> WinitHost {
        WinitHost::new().expect("a host")
    }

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
            shell.lend_app(window, |app| {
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
                        shell.lend_app(window, |app| {
                            app.rebuild_scene_from_tree();
                            click(app);
                        });
                        assert_eq!(first.get(), 1);
                        // What a cursor move does.
                        shell.lend_app(window, |app| {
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
                        shell.lend_app(window, |app| {
                            assert!(
                                app.hit_test_entries().is_empty(),
                                "nothing of the old tree can be hit"
                            );
                        });
                    }
                    _ => {
                        shell.lend_app(window, |app| {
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
                shell.lend_app(window, |_| panic!("in the host"));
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
        let error = lay_out_once(host(), two(), |_| panic!("laid out")).expect_err("two");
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

    #[cfg(feature = "slug")]
    #[test]
    fn the_applications_text_smoothing_reaches_the_app() {
        use crate::TextSmoothing;

        for chosen in [TextSmoothing::Auto, TextSmoothing::Antialiased] {
            let mut platform = TestPlatform::new();
            platform.push_event(PlatformEvent::CloseRequested(WindowId::new(1)));
            let mut shell = Shell::new().expect("a host");
            let seen = Rc::new(Cell::new(None));
            let told = Rc::clone(&seen);
            Application::new()
                .text_smoothing(chosen)
                .window(Window::new().child(Text::new("a")))
                .run_on(&mut platform, move |mut context| {
                    shell.deliver(&mut context);
                    told.set(Some(shell.host.app.text_smoothing()));
                })
                .expect("run");
            assert_eq!(seen.get(), Some(chosen));
        }
    }

    #[test]
    fn a_headless_run_lays_out_at_the_windows_size() {
        let seen = Rc::new(Cell::new(None));
        let viewport = Rc::clone(&seen);
        let window = Window::new()
            .size(mikui_core::geometry::Size::new(320.0, 200.0))
            .child(Text::new("hello"));
        lay_out_once(host(), Application::new().window(window), move |app| {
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
            let _ = done.send(run_headless(host(), application).is_ok());
        });
        let ran = ended.recv_timeout(std::time::Duration::from_secs(30));
        assert_eq!(ran, Ok(true), "the run did not end");
    }
}
