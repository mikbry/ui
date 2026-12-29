//! The shell's host on winit: what runs a core [`Application`] on
//! [`WinitPlatform`].

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use mikui_core::application::{Application, EventContext};
use mikui_core::error::MikuiError;
use mikui_core::platform::{Platform, PlatformEvent, PlatformHost, WindowId};

use super::super::*;
use super::{run_headless, Shell, ShellHost};
use crate::winit_platform::{DebugInput, Delivered, Measure, Native, Shared, WinitPlatform};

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

    fn start(&mut self, window: WindowId) -> Result<(), MikuiError> {
        let native = self.shared.borrow().window(window);
        let mut end = None;
        self.app
            .shell_resumed(|_| native.ok_or_else(|| "no window".into()), &mut end);
        ended(end)
    }

    fn event(
        &mut self,
        window: WindowId,
        _: &PlatformEvent,
        outdated: &mut bool,
    ) -> Result<(), MikuiError> {
        // What winit reported says more than the neutral event does.
        let native = self.shared.borrow_mut().native.take();
        match native {
            Some(Native::Window(native_id, event)) => {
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
                self.app.shell_window_event(native_id, event, &mut end);
                ended(end)
            }
            Some(Native::Resumed) => self.start(window),
            Some(Native::Suspended) => {
                self.app.set_surface_suspended(true);
                Ok(())
            }
            Some(Native::Typed(text)) => {
                self.app.debug_type(&text);
                Ok(())
            }
            // Nothing native behind it: only hand over what is due.
            None => Ok(()),
        }
    }

    fn waiting(&mut self) -> Option<Duration> {
        let next = self.app.on_about_to_wait_tick()?;
        Some(next.saturating_duration_since(self.app.clock.now()))
    }

    fn close(&mut self) {
        let native = self.shared.borrow_mut().native.take();
        if let Some(Native::Window(native_id, event)) = native {
            let mut end = None;
            self.app.shell_window_event(native_id, event, &mut end);
            if let Err(error) = ended(end) {
                self.fail(error);
            }
        }
        // The renderer goes before the platform closes its window.
        self.app.state = None;
    }

    fn fail(&mut self, error: MikuiError) {
        self.shared.borrow_mut().failure = Some(error);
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
        self.settled(window, platform, |host| run(&mut host.app))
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
        return run_headless(WinitHost::new()?, application);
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
    let mut host = WinitHost::new()?;
    if let Some(handler) = application.take_graphics_lost() {
        host.app = host.app.on_graphics_lost(handler);
    }
    if let Some(backends) = BACKENDS.take() {
        host.app.application_renderer.instance(|| {
            let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
            descriptor.backends = backends;
            wgpu::Instance::new(descriptor)
        });
    }
    let shared = platform.shared();
    host.shared = Rc::clone(&shared);
    let mut shell = Shell::with_host(host);
    let result = application.run_on(platform, move |mut context| {
        shell.deliver(&mut context);
        observe(&mut context, &shell.host.app);
    });
    let failure = shared.borrow_mut().failure.take();
    match failure {
        Some(failure) => Err(failure),
        None => result,
    }
}
