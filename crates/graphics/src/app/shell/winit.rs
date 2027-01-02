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
    Window(winit::window::WindowId, WindowEvent),
    Resumed,
    Suspended,
    /// Text of a key press that a test sent.
    Typed(String),
}

/// Gives the window of the loop with an id.
type Windows = Box<dyn Fn(WindowId) -> Option<Arc<Window>>>;

/// What the host and whoever runs the loop share.
#[derive(Default)]
pub(in crate::app) struct Shared {
    /// Set while the event it belongs to is delivered.
    pub(in crate::app) native: Option<Native>,
    /// The host cannot return an error: it leaves it here for the loop.
    pub(in crate::app) failure: Option<MikuiError>,
    /// The window of the loop with this id.
    windows: Option<Windows>,
}

impl Shared {
    fn window(&self, id: WindowId) -> Option<Arc<Window>> {
        self.windows.as_ref().and_then(|windows| windows(id))
    }
}

impl From<&on_loop::Native> for Native {
    fn from(native: &on_loop::Native) -> Self {
        match native {
            on_loop::Native::Window(id, event) => {
                Self::Window(*id, mikui_native::winit_events::window_event(event))
            }
            on_loop::Native::Resumed => Self::Resumed,
            on_loop::Native::Suspended => Self::Suspended,
            on_loop::Native::Typed(text) => Self::Typed(text.clone()),
        }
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

    fn waiting(&mut self) -> Option<Instant> {
        self.app.on_about_to_wait_tick()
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
        host.app.application_renderer().instance(|| {
            let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
            descriptor.backends = backends;
            wgpu::Instance::new(descriptor)
        });
    }
    let shared = platform.shared();
    let windows = Rc::clone(&shared);
    host.shared.borrow_mut().windows = Some(Box::new(move |id| windows.borrow().window(id)));
    let mut shell = Shell::with_host(host);
    let on_loop = Rc::clone(&shared);
    let result = application.run_on(platform, move |mut context| {
        // The host gets what the loop reports, and the loop what the host
        // leaves: an event the host took is taken from the loop too.
        let native = on_loop.borrow().native.as_ref().map(Native::from);
        let reported = native.is_some();
        shell.host.shared.borrow_mut().native = native;
        shell.deliver(&mut context);
        let (left, failure) = {
            let mut host = shell.host.shared.borrow_mut();
            (host.native.take().is_some(), host.failure.take())
        };
        {
            let mut on_loop = on_loop.borrow_mut();
            if reported && !left {
                on_loop.native = None;
            }
            if let Some(failure) = failure {
                on_loop.failure = Some(failure);
            }
        }
        observe(&mut context, &shell.host.app);
    });
    let failure = shared.borrow_mut().failure.take();
    match failure {
        Some(failure) => Err(failure),
        None => result,
    }
}
