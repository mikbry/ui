//! The shell's host on winit: what runs a core [`Application`] on
//! [`WinitPlatform`].

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use mikui_core::application::{Application, EventContext};
use mikui_core::error::MikuiError;
use mikui_core::platform::{Platform, PlatformEvent, PlatformHost, WindowId};

use super::super::*;
use super::{debug, rect_of, run_headless, Shell, ShellHost};
use crate::winit_platform::{self as on_loop, DebugInput, WinitPlatform};

/// What winit reported for the event at hand. Whoever runs the loop hands it
/// to the host: the host does not know the loop.
#[derive(Clone, Debug)]
pub(in crate::app) enum Native {
    /// An event of this host's window.
    Window(WindowEvent),
    Resumed,
    Suspended,
    /// Text of a key press that a test sent.
    Typed(String),
}

/// What the host and whoever runs the loop share.
#[derive(Default)]
pub(in crate::app) struct Shared {
    /// Set while the event it belongs to is delivered.
    pub(in crate::app) native: Option<Native>,
    /// The host cannot return an error: it leaves it here for the loop.
    pub(in crate::app) failure: Option<MikuiError>,
}

impl Native {
    /// What the platform reported, for the host.
    fn of(report: mikui_core::platform::WindowReport) -> Option<Self> {
        use mikui_core::platform::WindowReport;
        Some(match report {
            WindowReport::Event(event) => Self::Window(event),
            WindowReport::Resumed => Self::Resumed,
            WindowReport::Suspended => Self::Suspended,
            WindowReport::Typed(text) => Self::Typed(text),
            _ => return None,
        })
    }
}

/// The app, and what it shares with the platform.
pub(super) struct WinitHost {
    pub(super) app: WgpuApp,
    shared: Rc<RefCell<Shared>>,
}

impl WinitHost {
    pub(super) fn new() -> Result<Self, MikuiError> {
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
            shared: Rc::default(),
        })
    }
}

/// What the window code could not do, as the run reports it.
fn ended(end: Option<ShellEnd>) -> Result<(), MikuiError> {
    match end {
        Some(ShellEnd::Start(error)) => Err(MikuiError::initialization(error)),
        Some(ShellEnd::Render(error)) => Err(MikuiError::rendering(error)),
        // The core closes the window and ends the loop itself.
        Some(ShellEnd::Close) | None => Ok(()),
    }
}

impl ShellHost for WinitHost {
    fn with_app<R>(&mut self, run: impl FnOnce(&mut WgpuApp) -> R) -> R {
        run(&mut self.app)
    }

    fn settle(&mut self, window: WindowId, platform: &mut dyn Platform) {
        self.app.hand_over(window, platform);
    }

    fn start(&mut self, _: WindowId) -> Result<(), MikuiError> {
        self.open(None)
    }

    fn start_on(
        &mut self,
        window: WindowId,
        platform: &mut dyn Platform,
    ) -> Result<(), MikuiError> {
        self.open(platform.host_window(window))
    }

    fn event(
        &mut self,
        window: WindowId,
        _: &PlatformEvent,
        outdated: &mut bool,
    ) -> Result<(), MikuiError> {
        let native = self.shared.borrow_mut().native.take();
        self.reported(window, native, outdated, None)
    }

    fn event_on(
        &mut self,
        window: WindowId,
        _: &PlatformEvent,
        outdated: &mut bool,
        platform: &mut dyn Platform,
    ) -> Result<(), MikuiError> {
        // What the window system reported says more than the neutral event
        // does. A test hands it over in the cell.
        let native = self.shared.borrow_mut().native.take();
        let native = native.or_else(|| platform.take_window_report().and_then(Native::of));
        self.reported(window, native, outdated, Some(platform))
    }

    fn waiting(&mut self) -> Option<Instant> {
        self.app.on_about_to_wait_tick()
    }

    fn close(&mut self) {
        let native = self.shared.borrow_mut().native.take();
        self.closed(native);
    }

    fn close_on(&mut self, platform: &mut dyn Platform) {
        let native = self.shared.borrow_mut().native.take();
        let native = native.or_else(|| platform.take_window_report().and_then(Native::of));
        self.closed(native);
    }

    fn fail(&mut self, error: MikuiError) {
        self.shared.borrow_mut().failure = Some(error);
    }
}

impl WinitHost {
    /// Start in `window`, which the platform opened.
    fn open(
        &mut self,
        window: Option<Rc<dyn mikui_core::platform::HostWindow>>,
    ) -> Result<(), MikuiError> {
        let mut end = None;
        self.app
            .host_resumed(|| window.ok_or_else(|| "no window".into()), &mut end);
        ended(end)
    }

    /// What the window system reported for an event of `window`.
    fn reported(
        &mut self,
        window: WindowId,
        native: Option<Native>,
        outdated: &mut bool,
        platform: Option<&mut dyn Platform>,
    ) -> Result<(), MikuiError> {
        let native = match native {
            Some(Native::Window(event)) => Some(event),
            Some(Native::Resumed) => {
                return match platform {
                    Some(platform) => self.start_on(window, platform),
                    None => self.start(window),
                }
            }
            Some(Native::Suspended) => {
                self.app.set_surface_suspended(true);
                return Ok(());
            }
            Some(Native::Typed(text)) => {
                self.app.debug_type(&text);
                return Ok(());
            }
            // Nothing native behind it: only hand over what is due.
            None => None,
        };
        match native {
            Some(event) => {
                let presses = matches!(
                    event,
                    WindowEvent::MouseInput { .. } | WindowEvent::Touch(_)
                );
                let draws = matches!(event, WindowEvent::RedrawRequested);
                let refresh = *outdated && presses;
                *outdated &= !(presses || draws);
                if refresh {
                    self.app.rebuild_scene_from_tree();
                }
                let mut end = None;
                self.app.host_window_event(event, &mut end);
                ended(end)
            }
            None => Ok(()),
        }
    }

    fn closed(&mut self, native: Option<Native>) {
        let mut end = None;
        if let Some(Native::Window(event)) = native {
            self.app.host_window_event(event, &mut end);
            if let Err(error) = ended(end) {
                self.fail(error);
            }
        }
        // The renderer goes before the platform closes its window.
        self.app.state = None;
    }
}

/// The winit host as its tests drive it.
#[cfg(test)]
impl Shell<WinitHost> {
    pub(super) fn new() -> Result<Self, MikuiError> {
        WinitHost::new().map(Self::with_host)
    }

    pub(super) fn for_platform(platform: &'static str) -> Result<Self, MikuiError> {
        WinitHost::for_platform(platform).map(Self::with_host)
    }

    /// [`lend`](Self::lend), for a test that wants the app.
    pub(super) fn lend_app<R>(
        &mut self,
        window: &mut mikui_core::application::RunningWindow,
        run: impl FnOnce(&mut WgpuApp) -> R,
    ) -> R {
        self.lend(window, |host| run(&mut host.app))
    }

    /// [`settled`](Self::settled), for a test that wants the app.
    pub(super) fn act<R>(
        &mut self,
        window: &mut mikui_core::application::RunningWindow,
        platform: &mut dyn Platform,
        run: impl FnOnce(&mut WgpuApp) -> R,
    ) -> R {
        self.settled(window, platform, |host, _| run(&mut host.app))
    }

    /// Deliver an event while the host shares `shared` with the platform.
    pub(super) fn handle(&mut self, context: &mut EventContext<'_>, shared: &RefCell<Shared>) {
        let cell = Rc::clone(&self.host.shared);
        std::mem::swap(&mut *cell.borrow_mut(), &mut *shared.borrow_mut());
        self.deliver(context);
        std::mem::swap(&mut *cell.borrow_mut(), &mut *shared.borrow_mut());
    }
}

/// Run `application`, which has one window, on winit. With `HEADLESS` set,
/// its content is laid out once and no window opens.
// With the UIKit window as well, `run_in_window` takes that one.
#[cfg_attr(uikit_shell, allow(dead_code))]
pub(super) fn run_on_winit(
    application: Application,
    host: Option<Rc<dyn PlatformHost>>,
) -> Result<(), MikuiError> {
    if std::env::var_os("HEADLESS").is_some() {
        return run_headless(WinitHost::new()?, application);
    }
    let mut platform = WinitPlatform::new();
    if let Some(host) = host {
        platform.set_platform_host(host);
    }
    if let Some(measure) = mikui_native::loop_parts::measure::take() {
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
        let key = PhysicalKey::Unidentified(
            mikui_core::platform::window_event::NativeKeyCode::Unidentified,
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
    shared: &'a RefCell<on_loop::Shared>,
}

impl DebugWindow<'_> {
    /// Where `node` was last laid out: left, top, width and height.
    pub fn rect(&self, node: NodeId) -> Option<[f32; 4]> {
        rect_of(self.app, node)
    }

    /// Lose the graphics device as a driver loss does.
    pub fn lose_device(&self) {
        debug::lose_device(self.app);
    }

    /// Give no new graphics device until called with `false`.
    pub fn refuse_devices(&self, refuse: bool) {
        debug::refuse_devices(self.app, refuse);
    }

    /// Whether the window has no graphics device.
    pub fn device_lost(&self) -> bool {
        debug::device_lost(self.app)
    }

    /// The frames presented so far.
    pub fn frames(&self) -> u64 {
        self.app.presented_frame_count
    }

    /// The window's device, while it has one.
    pub fn device(&self) -> Option<wgpu::Device> {
        self.app.application_renderer().device()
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

/// Hide the window of the next [`run_application`](crate::run_application) on this thread, and let
/// `observe` see each event after the host has handled it, for tests.
#[doc(hidden)]
pub fn __debug_observe_next_run(
    observe: impl FnMut(&mut EventContext<'_>, &DebugWindow<'_>) + 'static,
) {
    OBSERVER.with(|next| *next.borrow_mut() = Some(Box::new(observe)));
}

thread_local! {
    static BACKENDS: Cell<Option<wgpu::Backends>> = const { Cell::new(None) };
}

/// Draw the next [`run_application`](crate::run_application) on this thread with these backends only,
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

/// Run `application`, which has one window, on `platform`. `renderers` makes
/// the renderer of the window that the platform gives
/// ([`Platform::host_window`]); what the window system reports reaches the
/// application through [`Platform::take_window_report`].
///
/// So an application runs in a window of any platform that gives both, and
/// is drawn by any renderer: on the
/// [`TestPlatform`](mikui_core::platform::TestPlatform) that gives windows
/// (`with_windows`), without a window system, with a renderer that keeps
/// what it is given.
///
/// # Errors
///
/// The application has no window or several, the platform gives no window
/// for it, `renderers` makes no renderer, the platform's loop fails, or a
/// component type is not registered.
pub fn run_application_on(
    application: Application,
    platform: &mut dyn Platform,
    renderers: Box<dyn crate::window_renderer::WindowRenderers>,
) -> Result<(), MikuiError> {
    let mut host = WinitHost::new()?;
    host.app.window_renderers = renderers;
    run_host(application, platform, host, |_, _| {})
}

fn run_shell(
    application: Application,
    platform: &mut dyn Platform,
    observe: impl FnMut(&mut EventContext<'_>, &WgpuApp) + 'static,
) -> Result<(), MikuiError> {
    run_host(application, platform, WinitHost::new()?, observe)
}

fn run_host(
    mut application: Application,
    platform: &mut dyn Platform,
    mut host: WinitHost,
    mut observe: impl FnMut(&mut EventContext<'_>, &WgpuApp) + 'static,
) -> Result<(), MikuiError> {
    if let Some(handler) = application.take_graphics_lost() {
        host.app = host.app.on_graphics_lost(handler);
    }
    if let Some(backends) = BACKENDS.take() {
        host.app.application_renderer().instance(|| {
            let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
            descriptor.backends = backends;
            wgpu::Instance::new(descriptor)
        });
    }
    let failure = Rc::new(RefCell::new(None));
    let left = Rc::clone(&failure);
    let mut shell = Shell::with_host(host);
    let result = application.run_on(platform, move |mut context| {
        // The host asks the platform for what the window system reported.
        // On an error that the host left the loop ends.
        shell.deliver(&mut context);
        let failed = shell.host.shared.borrow_mut().failure.take();
        if let Some(failed) = failed {
            *left.borrow_mut() = Some(failed);
            context.platform.stop();
        }
        observe(&mut context, &shell.host.app);
    });
    let failure = failure.borrow_mut().take();
    match failure {
        Some(failure) => Err(failure),
        None => result,
    }
}
