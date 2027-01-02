//! The shell's host on the UIKit window: what runs a core [`Application`] on
//! iPhone and iPad. The renderer is behind [`Painter`], so that the tests of
//! when a frame is drawn run without one.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use mikui_core::application::Application;
use mikui_core::error::MikuiError;
use mikui_core::platform::{Platform, PlatformEvent, PlatformHost, WindowId};

use super::super::*;
use super::{run_headless, Shell, ShellHost};
use crate::render::RenderOutcome;
use crate::uikit_platform::{Shared, UIKitPlatform, UiWindow};

/// Draws the app's scene in a window.
trait Painter<W>: Default + 'static {
    /// Draw at `size`, in pixels.
    fn paint(
        &mut self,
        app: &WgpuApp,
        window: &'static W,
        size: [u32; 2],
    ) -> Result<RenderOutcome, MikuiError>;
    /// A turn for a lost device, also in the background. True when a frame is
    /// due for it.
    fn watch_device(&mut self, app: &WgpuApp, visible: bool) -> bool;
    /// Why no device can be had, once.
    fn take_failure(&mut self) -> Option<String>;
}

struct UIKitHost<W: 'static, P> {
    /// [`WgpuApp::present_owner_frame`] takes a shared one.
    app: Rc<RefCell<WgpuApp>>,
    painter: P,
    shared: Rc<RefCell<Shared<W>>>,
    /// The platform is to be asked for a redraw at the next `settle`.
    ask: bool,
}

impl<W: UiWindow, P: Painter<W>> UIKitHost<W, P> {
    fn new(shared: Rc<RefCell<Shared<W>>>) -> Result<Self, MikuiError> {
        let core = mikui_core::components::Mikui::new();
        let mut app = crate::high_level::Mikui::from_core(core)?.into_app();
        app.ime_platform = std::env::consts::OS;
        // The loop here drives the caret, Toast and animation timers.
        app.owner_loop = true;
        Ok(Self {
            app: Rc::new(RefCell::new(app)),
            painter: P::default(),
            shared,
            ask: false,
        })
    }

    fn window(&self) -> Option<&'static W> {
        self.shared.borrow().window
    }

    fn redraw(&mut self) -> Result<(), MikuiError> {
        let Some(window) = self.window() else {
            return Ok(());
        };
        let (size, scale) = window.surface();
        {
            let mut app = self.app.borrow_mut();
            if std::mem::take(&mut app.surface_occluded) {
                // The screen can still have the frame from before the window
                // left, so this one is tried until it is drawn.
                app.skipped_frames.changed();
            }
            app.set_host_system_dark(window.prefers_dark());
            if app.last_surface_size != Some((size[0], size[1], scale)) {
                app.set_surface_size(size[0], size[1], scale as f32);
            }
            app.update_frame();
        }
        let mut outcome = Ok(RenderOutcome::Skipped);
        // It asks for the frame again, in its own time, when it was not drawn.
        WgpuApp::present_owner_frame(&self.app, |app| {
            outcome = self.painter.paint(app, window, size);
            matches!(outcome, Ok(RenderOutcome::Drawn))
        });
        self.tell_graphics_lost();
        outcome.map(|_| ())
    }

    fn tell_graphics_lost(&mut self) {
        if let Some(reason) = self.painter.take_failure() {
            // Not borrowed while the application's own code runs.
            let handler = self.app.borrow().device_loss.handler.clone();
            crate::device_rules::report(handler.as_ref(), &reason);
        }
    }
}

impl<W: UiWindow, P: Painter<W>> ShellHost for UIKitHost<W, P> {
    fn with_app<R>(&mut self, run: impl FnOnce(&mut WgpuApp) -> R) -> R {
        run(&mut self.app.borrow_mut())
    }

    fn settle(&mut self, window: WindowId, platform: &mut dyn Platform) {
        if std::mem::take(&mut self.ask) {
            platform.request_redraw(window);
        }
    }

    fn start(&mut self, _: WindowId) -> Result<(), MikuiError> {
        // Before the first view is walked, which else has the light colours.
        if let Some(window) = self.window() {
            self.app
                .borrow_mut()
                .set_host_system_dark(window.prefers_dark());
        }
        Ok(())
    }

    fn event(
        &mut self,
        _: WindowId,
        event: &PlatformEvent,
        outdated: &mut bool,
    ) -> Result<(), MikuiError> {
        match event {
            PlatformEvent::Redraw(_) => {
                *outdated = false;
                self.redraw()?;
            }
            PlatformEvent::Native(_) => {
                let touches = std::mem::take(&mut self.shared.borrow_mut().touches);
                let mut app = self.app.borrow_mut();
                // A finger meets what the application shows now.
                if std::mem::take(outdated) {
                    app.rebuild_scene_from_tree();
                    app.request_redraw();
                }
                for touch in &touches {
                    app.handle_touch(touch);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn waiting(&mut self) -> Option<Instant> {
        let visible = self.window()?.shows();
        {
            let mut app = self.app.borrow_mut();
            let was_occluded = std::mem::replace(&mut app.surface_occluded, !visible);
            if !visible && !was_occluded {
                app.forget_fingers();
            }
        }
        self.ask |= self.painter.watch_device(&self.app.borrow(), visible);
        self.tell_graphics_lost();
        let (due, deadline) = self.app.borrow_mut().owner_tick();
        self.ask |= due;
        deadline
    }

    fn close(&mut self) {
        self.painter = P::default();
    }

    fn fail(&mut self, error: MikuiError) {
        self.shared.borrow_mut().failure = Some(error);
    }
}

fn run_with<W: UiWindow, P: Painter<W>>(
    mut application: Application,
    host: Option<Rc<dyn PlatformHost>>,
    mut platform: UIKitPlatform<W>,
) -> Result<(), MikuiError> {
    let ui = UIKitHost::<W, P>::new(platform.shared())?;
    if let Some(host) = host {
        ui.app.borrow_mut().set_platform_host(Rc::clone(&host));
        platform.set_platform_host(host);
    }
    if let Some(handler) = application.take_graphics_lost() {
        ui.app.borrow_mut().device_loss.handler = Some(Rc::new(RefCell::new(handler)));
    }
    if std::env::var_os("HEADLESS").is_some() {
        return run_headless(ui, application);
    }
    let mut shell = Shell::with_host(ui);
    application.run_on(&mut platform, move |mut context| {
        shell.deliver(&mut context);
    })
}

#[cfg(uikit_shell)]
pub(super) use system::run_application_on_uikit;

#[cfg(uikit_shell)]
mod system {
    use mikui_native::uikit::{UIKitApplication, UIKitWindow};

    use super::*;
    use crate::render::UIKitRenderer;

    #[derive(Default)]
    struct Surface(Option<UIKitRenderer>);

    impl Painter<UIKitWindow> for Surface {
        fn paint(
            &mut self,
            app: &WgpuApp,
            window: &'static UIKitWindow,
            [width, height]: [u32; 2],
        ) -> Result<RenderOutcome, MikuiError> {
            let renderer = match &mut self.0 {
                Some(renderer) => renderer,
                none => none.insert(UIKitRenderer::for_uikit_in(
                    app.application_renderer(),
                    window,
                    [width, height],
                    crate::render_defaults::default_page_colour(),
                )?),
            };
            if renderer.size() != (width, height) {
                renderer.resize(width, height);
            }
            let outcome = app.render_with(renderer);
            if matches!(outcome, Ok(RenderOutcome::NeedsReconfigure)) {
                renderer.resize(width, height);
            }
            outcome
        }

        fn watch_device(&mut self, app: &WgpuApp, visible: bool) -> bool {
            let Some(renderer) = &mut self.0 else {
                return false;
            };
            let released = renderer.release_lost_device();
            app.note_renderer(renderer, visible);
            visible && released
        }

        fn take_failure(&mut self) -> Option<String> {
            self.0.as_mut()?.take_device_failure()
        }
    }

    /// `run` has no caller to give an error to once the system has the
    /// process, so it ends as a crash, which the system reports.
    fn end(error: MikuiError) {
        eprintln!("mikui: {error}");
        std::process::abort();
    }

    /// Run `application`, which has one window, on the UIKit loop. Returns only
    /// for an error found before the loop starts, or with `HEADLESS` set.
    pub(in super::super) fn run_application_on_uikit(
        application: Application,
        host: Option<Rc<dyn PlatformHost>>,
    ) -> Result<(), MikuiError> {
        // The launch is once in a process and on the main thread only, which
        // a run without a window does not need.
        let platform = if std::env::var_os("HEADLESS").is_some() {
            UIKitPlatform::new(|| {}, Box::new(|_| {}), end)
        } else {
            let system = UIKitApplication::launch();
            let wake = system.wake_handle();
            UIKitPlatform::new(
                move || wake.wake(),
                Box::new(move |turn| system.run(turn)),
                end,
            )
        };
        run_with::<UIKitWindow, Surface>(application, host, platform)
    }
}

#[cfg(test)]
#[path = "uikit_tests.rs"]
mod tests;
