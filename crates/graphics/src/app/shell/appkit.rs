//! The shell's host on the owned AppKit window: what runs a core
//! [`Application`] on [`AppKitPlatform`]: the default window on macOS.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use mikui_core::application::{Application, EventContext};
use mikui_core::error::MikuiError;
use mikui_core::platform::{Platform, PlatformEvent, PlatformHost, WakeHandle, WindowId};
use mikui_native::appkit::AppKitWindow;
use mikui_runtime::NodeId;

use super::super::*;
use super::{debug, rect_of, run_headless, Shell, ShellHost};
use crate::appkit_host::AppKitHost;
use mikui_native::appkit_platform::{AppKitPlatform, Native, Shared};

/// The app, and the host of its window once it has one.
struct RetainedHost {
    /// Until the window exists.
    app: Option<Box<WgpuApp>>,
    host: Option<Box<AppKitHost<'static>>>,
    shared: Rc<RefCell<Shared>>,
    /// Wakes the loop for a clipboard result that comes late. `None` without a
    /// window.
    wake: Option<WakeHandle>,
    /// The platform is to be asked for a redraw at the next `settle`.
    ask: bool,
    /// The redraw asked for is the retry of a frame that did not settle.
    retry: bool,
}

impl RetainedHost {
    fn new() -> Result<Self, MikuiError> {
        let core = mikui_core::components::Mikui::new();
        let mut app = crate::high_level::Mikui::from_core(core)?.into_app();
        // No outbox: the host has its own pasteboard, text session and cursor.
        app.ime_platform = std::env::consts::OS;
        Ok(Self {
            app: Some(Box::new(app)),
            host: None,
            shared: Rc::default(),
            wake: None,
            ask: false,
            retry: false,
        })
    }

    /// Whether a frame of `window` could be seen.
    fn shows(window: &AppKitWindow) -> bool {
        !window.is_occluded()
            && window
                .content_view()
                .metrics()
                .backing_size
                .iter()
                .all(|&side| side >= 0.5)
    }

    fn native(&mut self, id: WindowId) -> Result<(), MikuiError> {
        let (native, window, again) = {
            let mut shared = self.shared.borrow_mut();
            (shared.native.take(), shared.window(id), shared.again)
        };
        let (Some(host), Some(window)) = (self.host.as_mut(), window) else {
            return Ok(());
        };
        host.watch_device();
        let takes_input = host.follow_key(matches!(native, Some(Native::ResignedKey)));
        let shows = Self::shows(window);
        // What must be applied now. A window that cannot be seen keeps its
        // input, but not the commands, which later input must not pass.
        let waiting = if shows {
            host.has_waiting()
        } else {
            host.has_commands()
        };
        let discrete = shows && host.has_discrete_input();
        let queued = host.has_queued();
        match native {
            Some(Native::BeforeDispatch(event)) if takes_input => {
                // A clipboard result that is ready goes before this event, and
                // behind the input that is queued already.
                let late = !again && host.app().borrow().has_late_clipboard();
                let mut applied = false;
                if !again && (waiting || (late && shows && queued)) {
                    self.apply(shows)?;
                    applied = true;
                }
                if late {
                    applied |= self.apply_late(shows)?;
                }
                if applied {
                    // The event is captured against the text session, so the
                    // views run first, and the session follows them.
                    let mut shared = self.shared.borrow_mut();
                    shared.urgent = true;
                    shared.native = Some(Native::BeforeDispatch(event));
                    shared.replay = true;
                } else if let Some(host) = self.host.as_mut() {
                    host.capture(&event);
                }
            }
            // Motion and scrolling coalesce until the loop is to sleep.
            Some(Native::AfterDispatch) if waiting || discrete => {
                self.apply(shows)?;
                self.shared.borrow_mut().urgent = true;
            }
            Some(Native::AfterDispatch) => self.shared.borrow_mut().queued |= queued,
            Some(Native::Turn) if shows && (queued || self.shared.borrow().redraw_asked()) => {
                self.apply(shows)?;
            }
            _ if !shows && waiting => self.apply(shows)?,
            _ => {}
        }
        Ok(())
    }

    /// The input half of a turn; in a window that cannot be seen, which gets
    /// no redraw, with the frame that nothing shows.
    fn apply(&mut self, shows: bool) -> Result<(), MikuiError> {
        let Some(host) = self.host.as_mut() else {
            return Ok(());
        };
        let applied = if shows {
            host.apply_input()?
        } else {
            host.run_unshown_commands()?;
            true
        };
        if applied {
            self.retry = false;
        }
        self.shared.borrow_mut().queued = false;
        // It emptied the native tree, which only a frame fills again.
        self.ask = true;
        Ok(())
    }

    /// Apply the clipboard results that are ready. What waits was made against
    /// the tree last presented, which an edit changes, so it goes first. A
    /// changed field is a new frame, with a retry of its own. Says whether
    /// anything was applied.
    fn apply_late(&mut self, shows: bool) -> Result<bool, MikuiError> {
        let Some(host) = self.host.as_mut() else {
            return Ok(false);
        };
        if !host.app().borrow().has_late_clipboard() {
            return Ok(false);
        }
        let acted = if !shows && host.has_waiting() {
            self.apply(false)?;
            true
        } else {
            Self::apply_waiting(host)?
        };
        let Some(host) = self.host.as_mut() else {
            return Ok(acted);
        };
        let changed = host.apply_late_clipboard()?;
        if acted || changed {
            self.retry = false;
            self.ask = true;
        }
        Ok(acted || changed)
    }

    /// What waits for the next frame: commits and commands, else a client's
    /// action alone. A commit can come with no event of the window, and the
    /// text session cannot follow the frame before it is applied.
    fn apply_waiting(host: &mut AppKitHost<'_>) -> Result<bool, MikuiError> {
        if host.has_waiting() {
            host.apply_input()
        } else {
            Ok(host.apply_action())
        }
    }

    fn redraw(&mut self) -> Result<(), MikuiError> {
        let Some(host) = self.host.as_mut() else {
            return Ok(());
        };
        // The system's setting can change with the redraw it brings. What waits
        // was made against the tree last presented, so it goes first. A changed
        // theme is a new frame, with a retry of its own.
        let applied = Self::apply_waiting(host)?;
        if host.follow_dark() | applied {
            self.retry = false;
        }
        let fresh = !std::mem::take(&mut self.retry);
        host.draw_frame(fresh)?;
        // The platform draws only what is asked of it.
        if host.wants_retry() {
            self.retry = true;
            self.ask = true;
        }
        Ok(())
    }
}

impl ShellHost for RetainedHost {
    fn with_app<R>(&mut self, run: impl FnOnce(&mut WgpuApp) -> R) -> R {
        match (&self.host, &mut self.app) {
            (Some(host), _) => run(&mut host.app().borrow_mut()),
            (None, Some(app)) => run(app),
            (None, None) => unreachable!("the app is in one of the two"),
        }
    }

    fn tree_replaced(&mut self) {
        self.with_app(WgpuApp::tree_replaced);
        if let Some(host) = self.host.as_mut() {
            host.tree_replaced();
        }
    }

    fn views_ran(&mut self) {
        if let Some(host) = self.host.as_mut() {
            host.views_ran();
        }
    }

    fn settle(&mut self, window: WindowId, platform: &mut dyn Platform) {
        let native = self.shared.borrow().window(window);
        let (Some(host), Some(native)) = (self.host.as_mut(), native) else {
            return;
        };
        if !Self::shows(native) {
            // A view may have just changed the tree under the text session.
            if let Err(error) = host.sync_unshown_text() {
                self.shared.borrow_mut().failure = Some(error);
            }
        }
        // The window's own request wakes no loop of this platform.
        let asked = native.take_redraw_request();
        if std::mem::take(&mut self.ask) || asked {
            platform.request_redraw(window);
        }
    }

    fn start(&mut self, window: WindowId) -> Result<(), MikuiError> {
        let native = self
            .shared
            .borrow()
            .window(window)
            .ok_or_else(|| MikuiError::initialization("no window"))?;
        let Some(mut app) = self.app.take() else {
            return Ok(());
        };
        if let Some(wake) = self.wake.clone() {
            app.keep_late_clipboard(window, wake);
        }
        // Made with the tree lent, so that accessibility knows it.
        let host = self
            .host
            .insert(Box::new(AppKitHost::detached(native, *app)));
        // Before the first frame, which would else be light on a dark system.
        host.follow_dark();
        host.attach()
    }

    fn event(
        &mut self,
        window: WindowId,
        event: &PlatformEvent,
        outdated: &mut bool,
    ) -> Result<(), MikuiError> {
        match event {
            PlatformEvent::Native(_) => self.native(window),
            PlatformEvent::Redraw(_) => {
                // A wake's redraw is served before AppKit dispatches again, so
                // no press meets a layout that is behind its view.
                *outdated = false;
                self.redraw()
            }
            _ => Ok(()),
        }
    }

    fn waiting(&mut self) -> Option<Instant> {
        self.host.as_mut()?.watch_device();
        // Before anything else changes the tree: the setting marks it as
        // changed, and an action against a changed tree is dropped.
        let host = self.host.as_mut()?;
        let mut acted = false;
        if host.dark_changed() {
            // A window that cannot be seen gets no redraw, so what waits there
            // is applied with the frame that nothing shows.
            let applied = if !Self::shows(host.window()) && host.has_waiting() {
                self.apply(false).map(|()| true)
            } else {
                Self::apply_waiting(host)
            };
            match applied {
                Ok(applied) => acted = applied,
                Err(error) => self.shared.borrow_mut().failure = Some(error),
            }
        }
        let host = self.host.as_mut()?;
        let themed = host.follow_dark();
        if acted || themed {
            self.retry = false;
        }
        // Here, at the end of a turn: the frame it asks for is drawn in the
        // next one, after the wake and the view that the change brings.
        let shows = Self::shows(host.window());
        if let Err(error) = self.apply_late(shows) {
            self.shared.borrow_mut().failure = Some(error);
        }
        let host = self.host.as_mut()?;
        let app = Rc::clone(host.app());
        let (due, deadline) = app.borrow_mut().owner_tick();
        self.ask |= due | acted | themed;
        deadline
    }

    fn close(&mut self) {
        if let Some(host) = self.host.as_mut() {
            host.finish();
            // The renderer goes before the platform closes its window.
            host.drop_renderer();
        }
    }

    fn fail(&mut self, error: MikuiError) {
        self.shared.borrow_mut().failure = Some(error);
    }
}

/// The app of an observed run, for tests.
#[doc(hidden)]
pub struct DebugApp<'a>(&'a AppKitHost<'static>);

impl DebugApp<'_> {
    /// Where `node` was last laid out: left, top, width and height.
    pub fn rect(&self, node: NodeId) -> Option<[f32; 4]> {
        rect_of(&self.0.app().borrow(), node)
    }

    /// The frames presented so far.
    pub fn frames(&self) -> u64 {
        self.0.app().borrow().presented_frame_count()
    }

    /// Whether the app has the dark theme.
    pub fn is_dark(&self) -> bool {
        *self.0.app().borrow().theme() == crate::theme::WgpuTheme::dark()
    }

    /// Whether frames are cleared to a dark background.
    pub fn background_is_dark(&self) -> bool {
        self.0
            .clear_color()
            .is_some_and(|color| color.to_linear_rgba()[0] < 0.2)
    }

    /// Set the app's theme to the dark or light one, as a program does.
    pub fn set_dark_theme(&self, dark: bool) {
        let theme = if dark {
            crate::theme::WgpuTheme::dark()
        } else {
            crate::theme::WgpuTheme::default()
        };
        self.0.app().borrow_mut().set_theme(theme);
    }

    /// Lose the graphics device as a driver loss does.
    pub fn lose_device(&self) {
        debug::lose_device(&self.0.app().borrow());
    }

    /// Give no new graphics device until called with `false`.
    pub fn refuse_devices(&self, refuse: bool) {
        debug::refuse_devices(&self.0.app().borrow(), refuse);
    }

    /// Whether the window has no graphics device.
    pub fn device_lost(&self) -> bool {
        debug::device_lost(&self.0.app().borrow())
    }
}

type Observer = Box<dyn FnMut(&mut EventContext<'_>, &DebugApp<'_>, &AppKitWindow)>;

thread_local! {
    static OBSERVER: RefCell<Option<Observer>> = const { RefCell::new(None) };
}

/// Let `observe` see each event of the next
/// [`run_application`](crate::run_application) on this thread that opens the
/// AppKit window, for tests. It does not choose the window.
#[doc(hidden)]
pub fn __debug_observe_next_appkit_run(
    observe: impl FnMut(&mut EventContext<'_>, &DebugApp<'_>, &AppKitWindow) + 'static,
) {
    OBSERVER.with(|next| *next.borrow_mut() = Some(Box::new(observe)));
}

/// Run `application`, which has one window, on the AppKit loop, with `host`'s
/// clipboard in place of the pasteboard. With `HEADLESS` set, its content is
/// laid out once and no window opens.
pub(super) fn run_application_on_appkit(
    application: Application,
    host: Option<Rc<dyn PlatformHost>>,
) -> Result<(), MikuiError> {
    // Before the observer is taken: it is for a run that opens a window.
    if std::env::var_os("HEADLESS").is_some() {
        return run_headless(RetainedHost::new()?, application);
    }
    match OBSERVER.with(RefCell::take) {
        Some(observe) => __debug_run_application_on_appkit(application, host, observe),
        None => __debug_run_application_on_appkit(application, host, |_, _, _| {}),
    }
}

/// [`run_application_on_appkit`], with `observe` seeing each event after the
/// host has handled it, once the window has its host, for tests.
#[doc(hidden)]
pub fn __debug_run_application_on_appkit(
    application: Application,
    host: Option<Rc<dyn PlatformHost>>,
    observe: impl FnMut(&mut EventContext<'_>, &DebugApp<'_>, &AppKitWindow) + 'static,
) -> Result<(), MikuiError> {
    if std::env::var_os("HEADLESS").is_some() {
        return run_headless(RetainedHost::new()?, application);
    }
    run_shell(application, host, observe)
}

fn run_shell(
    mut application: Application,
    host: Option<Rc<dyn PlatformHost>>,
    mut observe: impl FnMut(&mut EventContext<'_>, &DebugApp<'_>, &AppKitWindow) + 'static,
) -> Result<(), MikuiError> {
    let mut retained = RetainedHost::new()?;
    let mut platform = AppKitPlatform::new();
    if let Some(app) = retained.app.as_mut() {
        if let Some(host) = host {
            app.set_platform_host(Rc::clone(&host));
            platform.set_platform_host(host);
        }
    }
    if let Some(handler) = application.take_graphics_lost() {
        let app = retained.app.take();
        retained.app = app.map(|app| Box::new(app.on_graphics_lost(handler)));
    }
    if let Some(measure) = mikui_native::loop_parts::measure::take() {
        platform.measure(measure);
    }
    let shared = platform.shared();
    retained.shared = Rc::clone(&shared);
    retained.wake = Some(platform.wake_handle());
    let mut shell = Shell::with_host(retained);
    let result = application.run_on(&mut platform, move |mut context| {
        shell.deliver(&mut context);
        let window = context.shared.window_ids().first().copied();
        let window = window.and_then(|id| shell.host.shared.borrow().window(id));
        if let (Some(host), Some(window)) = (&shell.host.host, window) {
            observe(&mut context, &DebugApp(host), window);
        }
    });
    let failure = shared.borrow_mut().failure.take();
    match failure {
        Some(failure) => Err(failure),
        None => result,
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use mikui_core::application::Window;
    use mikui_core::components::Text;

    use super::super::lay_out_once;
    use super::*;

    /// What a run with `HEADLESS` set does with this host.
    #[test]
    fn a_headless_run_lays_the_content_out_once() {
        let laid_out = Rc::new(Cell::new(0));
        let seen = Rc::clone(&laid_out);
        let application = Application::new().window(Window::new().child(Text::new("hello")));
        let host = RetainedHost::new().expect("a host");
        lay_out_once(host, application, move |app| {
            assert!(!app.layouts.is_empty());
            seen.set(seen.get() + 1);
        })
        .expect("run");
        assert_eq!(laid_out.get(), 1);
    }
}
