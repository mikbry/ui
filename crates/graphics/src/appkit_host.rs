//! Owned macOS AppKit host for a retained [`WgpuApp`] (#605).
//!
//! [`run`] is the ordinary standalone launch used by `Mikui::run()`. It owns
//! the application loop, window, Metal surface, native text input and the
//! accessibility projection, with no winit. Hosts with their own mutations
//! (for example the Catalogue) drive the same [`AppKitHost`] through
//! [`AppKitHooks`].
use crate::app::{AppKitAccessibility, AppKitFrame, AppKitRetainedInput};
use crate::render::{report, AppKitRenderer, ApplicationRenderer};
use crate::{RenderOutcome, WgpuApp};
use mikui_core::error::MikuiError;
use mikui_native::appkit::{
    AppKitApplication, AppKitEvent, AppKitInput, AppKitInputSnapshot, AppKitWindow,
    AppKitWindowChrome,
};
use mikui_native::{
    install_menu_bar, poll_actions, KeyEquivalent, Menu, MenuBar, MenuItem, Modifiers,
};

const QUIT: u64 = 1;

/// The general pasteboard as the app's clipboard when it supplies no host.
pub(crate) struct PasteboardHost;

impl mikui_core::platform::PlatformHost for PasteboardHost {
    fn copy_to_clipboard(&self, text: &str) -> Result<(), MikuiError> {
        if mikui_native::appkit::set_pasteboard_text(text) {
            Ok(())
        } else {
            Err(MikuiError::generic("the pasteboard rejected the text"))
        }
    }

    fn share(&self, _request: mikui_core::platform::ShareRequest) -> Result<(), MikuiError> {
        Err(MikuiError::generic("the AppKit host has no share sheet"))
    }

    fn paste_from_clipboard(&self, callback: Box<dyn FnOnce(Result<String, MikuiError>)>) {
        callback(
            mikui_native::appkit::pasteboard_text()
                .ok_or_else(|| MikuiError::generic("the pasteboard holds no text")),
        );
    }
}

/// Host-side changes applied on the owner thread, outside native dispatch.
pub trait AppKitHooks {
    /// Whether external changes are queued for [`Self::apply`].
    fn has_pending(&self) -> bool {
        false
    }
    /// Apply queued external changes before the next frame.
    fn apply(&mut self, _app: &mut WgpuApp) -> Result<(), MikuiError> {
        Ok(())
    }
    /// Reconcile host state after native input, before the frame is built.
    fn sync(&mut self, _app: &mut WgpuApp) -> Result<(), MikuiError> {
        Ok(())
    }
    /// Called after each turn with whether a frame was published.
    fn after_frame(&mut self, _window: &AppKitWindow, _published: bool) {}
}

/// No external changes: the plain `Mikui::run()` case.
pub struct NoHooks;
impl AppKitHooks for NoHooks {}

/// Window and chrome options for [`run`].
#[derive(Clone, Debug)]
pub struct AppKitHostOptions {
    pub title: String,
    pub origin: [f64; 2],
    pub content_size: [f64; 2],
    pub chrome: AppKitWindowChrome,
}

impl Default for AppKitHostOptions {
    fn default() -> Self {
        Self {
            title: "mikui".into(),
            origin: [120.0; 2],
            content_size: [800.0, 600.0],
            chrome: AppKitWindowChrome::Standard,
        }
    }
}

/// One window's retained app, input, renderer and accessibility owner.
pub struct AppKitHost<'a> {
    window: &'a AppKitWindow,
    owner: AppKitAccessibility<'a>,
    application_renderer: ApplicationRenderer,
    renderer: Option<AppKitRenderer<'a>>,
    keyboard: AppKitRetainedInput<'a>,
    input: Vec<Option<AppKitInputSnapshot>>,
    retry: bool,
    dark: Option<bool>,
}

impl<'a> AppKitHost<'a> {
    /// Take the app and attach native accessibility.
    pub fn new(window: &'a AppKitWindow, app: WgpuApp) -> Result<Self, MikuiError> {
        let application_renderer = app.application_renderer().clone();
        let mut owner = AppKitAccessibility::new(window, app);
        // A scene-only app has no tree to project; it still runs.
        if owner.has_tree() && !owner.set_enabled(true) {
            return Err(MikuiError::initialization(
                "could not attach AppKit accessibility",
            ));
        }
        Ok(Self {
            window,
            owner,
            application_renderer,
            renderer: None,
            keyboard: AppKitRetainedInput::new(window),
            input: Vec::new(),
            retry: false,
            dark: None,
        })
    }

    /// Detach accessibility before the window drops.
    pub fn finish(&mut self) {
        self.owner.set_enabled(false);
    }

    /// Serve one native loop event.
    pub fn handle(
        &mut self,
        event: AppKitEvent<'_>,
        hooks: &mut impl AppKitHooks,
    ) -> Result<(), MikuiError> {
        self.watch_device();
        if matches!(event, AppKitEvent::ResignedKey) || !self.window.is_key() {
            if self.keyboard.session().is_active() {
                self.keyboard.focus_lost();
                self.input.clear();
                self.input.push(None);
                self.window.request_redraw();
            }
        } else {
            if !self.keyboard.session().is_active() {
                self.keyboard.focus_gained();
                self.window.request_redraw();
            }
            if let AppKitEvent::BeforeDispatch(native) = &event {
                // Commit callbacks outside keyDown: against the selection
                // they were sent to before capturing another event. A command
                // that waits goes before that event too.
                if self.keyboard.has_edits() || self.owner.has_pending_commands() {
                    self.window.request_redraw();
                    self.draw(hooks)?;
                }
                if let Some(snapshot) = native.snapshot(self.keyboard.session()) {
                    if matches!(
                        snapshot.input(),
                        AppKitInput::Key {
                            pressed: true,
                            repeat: false,
                            ..
                        }
                    ) {
                        self.keyboard.session().claim_keyboard();
                    }
                    self.input.push(Some(snapshot));
                    self.window.request_redraw();
                }
            }
        }
        if matches!(event, AppKitEvent::BeforeWaiting)
            && self.dark != Some(self.window.prefers_dark())
        {
            self.window.request_redraw();
        }
        // Finish a focus change or edit before AppKit interprets the next
        // key. Motion and scrolling can still coalesce until BeforeWaiting.
        let discrete = matches!(event, AppKitEvent::AfterDispatch)
            && self.input.last().is_some_and(|snapshot| {
                matches!(
                    snapshot.as_ref().map(AppKitInputSnapshot::input),
                    Some(AppKitInput::PointerButton { .. } | AppKitInput::Key { .. })
                )
            });
        if self.keyboard.has_edits() || self.owner.has_pending_commands() {
            self.window.request_redraw();
            self.draw(hooks)?;
        } else if discrete || matches!(event, AppKitEvent::BeforeWaiting) {
            self.draw(hooks)?;
        }
        Ok(())
    }

    fn draw(&mut self, hooks: &mut impl AppKitHooks) -> Result<(), MikuiError> {
        let [w, h] = self.backing_size();
        if self.window.is_occluded() || w == 0 || h == 0 {
            // Nothing can be shown, and the redraw stays requested. A command
            // still runs now, so that later input does not get ahead of it.
            if self.owner.has_pending_commands() {
                let (frame, changed) = self.turn(hooks, |_| false);
                changed?;
                self.owner.sync_text_input(&mut self.keyboard)?;
                hooks.after_frame(self.window, frame.published);
            }
            return Ok(());
        }
        let fresh = self.window.take_redraw_request();
        if !fresh && !self.retry {
            return Ok(());
        }
        self.render_frame(fresh, hooks, |host, hooks, present| {
            host.turn(hooks, present)
        })?;
        Ok(())
    }

    /// The queued input, without a frame; [`Self::draw_frame`] must follow.
    #[allow(dead_code)] // Only the next host of this window calls it.
    pub(crate) fn apply_input(&mut self) -> Result<(), MikuiError> {
        let dark = self.window.prefers_dark();
        self.dark = Some(dark);
        let dispatch = self.owner.resolve_action();
        let mut changed = Ok(());
        self.owner.apply(dispatch, |app| {
            changed = apply_queued(app, dark, &mut self.input, &mut self.keyboard);
        });
        changed
    }

    /// Draw and publish what the app holds. The caller has taken the redraw
    /// request (`fresh`) and checked that the window can be seen and has a size.
    #[allow(dead_code)] // Only the next host of this window calls it.
    pub(crate) fn draw_frame(&mut self, fresh: bool) -> Result<AppKitFrame, MikuiError> {
        self.render_frame(fresh, &mut NoHooks, |host, _, present| {
            let frame = host.owner.frame(present);
            host.owner.offer_commands();
            (frame, Ok(()))
        })
    }

    fn backing_size(&self) -> [u32; 2] {
        self.window
            .content_view()
            .metrics()
            .backing_size
            .map(|size| size.round() as u32)
    }

    /// Render the frame that `build` makes, then settle its outcome.
    fn render_frame<H: AppKitHooks>(
        &mut self,
        fresh: bool,
        hooks: &mut H,
        build: impl FnOnce(
            &mut Self,
            &mut H,
            &mut dyn FnMut(&WgpuApp) -> bool,
        ) -> (AppKitFrame, Result<(), MikuiError>),
    ) -> Result<AppKitFrame, MikuiError> {
        let [w, h] = self.backing_size();
        self.retry = false;
        if self.renderer.is_none() {
            self.renderer = Some(AppKitRenderer::for_appkit_in(
                &self.application_renderer,
                self.window,
            )?);
        }
        let mut renderer = self.renderer.take().unwrap();
        if renderer.size() != (w, h) {
            renderer.resize(w, h);
        }
        let mut outcome = Ok(RenderOutcome::Skipped);
        let (frame, changed) = build(self, hooks, &mut |app| {
            #[cfg(feature = "slug")]
            {
                renderer.set_slug_font(app.slug_font_id());
                renderer.set_slug_font_bold(app.slug_font_id_bold());
                renderer.set_slug_font_medium(app.slug_font_id_medium());
            }
            let _text = app.text_draw_scope();
            outcome = renderer.render(app.scene(), app.text_system().as_ref());
            app.note_renderer(&renderer, true);
            matches!(outcome, Ok(RenderOutcome::Drawn))
        });
        let renderer = self.renderer.insert(renderer);
        changed?;
        self.owner.sync_text_input(&mut self.keyboard)?;
        let outcome = outcome?;
        if outcome == RenderOutcome::NeedsReconfigure {
            renderer.resize(w, h);
        }
        // A scene-only app has no accessibility lease to publish, so its
        // success is the presentation itself.
        let settled = if self.owner.has_tree() {
            frame.published
        } else {
            frame.presented
        };
        // A lost device brings its own next frame.
        if !settled && fresh && outcome != RenderOutcome::DeviceLost {
            self.retry = true;
            self.window.wake_for_retry();
        }
        hooks.after_frame(self.window, frame.published);
        self.tell_graphics_lost();
        Ok(frame)
    }

    /// A turn for a lost device, whatever the window's visibility: an old
    /// device that stays held stops every new one.
    fn watch_device(&mut self) {
        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };
        let released = renderer.release_lost_device();
        let [w, h] = self.window.content_view().metrics().backing_size;
        let visible = !self.window.is_occluded() && w >= 0.5 && h >= 0.5;
        let app = self.owner.app().borrow();
        app.note_renderer(renderer, visible);
        // Another window may have brought the new device. And a loss found
        // here needs a turn, which sets the timer of the next attempt.
        let due = visible
            && (released
                || renderer
                    .redraw_at()
                    .is_some_and(|at| at <= std::time::Instant::now()));
        drop(app);
        if due {
            self.window.request_redraw();
        }
        self.tell_graphics_lost();
    }

    fn tell_graphics_lost(&mut self) {
        let reason = self
            .renderer
            .as_mut()
            .and_then(|renderer| renderer.take_device_failure());
        if let Some(reason) = reason {
            // Not borrowed while the application's own code runs.
            let handler = self.owner.app().borrow().device_loss.handler.clone();
            report(handler.as_ref(), &reason);
        }
    }

    /// One owner turn: the queued input or the host's changes, then any
    /// command of the platform.
    fn turn(
        &mut self,
        hooks: &mut impl AppKitHooks,
        present: impl FnOnce(&WgpuApp) -> bool,
    ) -> (AppKitFrame, Result<(), MikuiError>) {
        let dark = self.window.prefers_dark();
        self.dark = Some(dark);
        let mut changed = Ok(());
        let frame = if !hooks.has_pending() {
            self.owner.redraw_with_input(
                |app| {
                    changed = apply_queued(app, dark, &mut self.input, &mut self.keyboard)
                        .and_then(|()| hooks.sync(app));
                },
                present,
            )
        } else {
            // Queued pointer and key events were captured against the outgoing
            // tree. Do not replay them on a host-replaced one.
            let cancel = !self.input.is_empty() || self.keyboard.has_edits();
            self.input.clear();
            self.owner.update(
                |app| {
                    app.set_host_system_dark(dark);
                    if cancel {
                        self.keyboard.apply(app, None);
                    }
                    changed = hooks.apply(app).and_then(|()| hooks.sync(app));
                },
                present,
            )
        };
        (frame, changed)
    }
}

/// The input that no host change replaces: dark, the queued events, the edits.
fn apply_queued(
    app: &mut WgpuApp,
    dark: bool,
    input: &mut Vec<Option<AppKitInputSnapshot>>,
    keyboard: &mut AppKitRetainedInput<'_>,
) -> Result<(), MikuiError> {
    app.set_host_system_dark(dark);
    for snapshot in input.drain(..) {
        keyboard.apply(app, snapshot.as_ref());
    }
    keyboard.drain_edits(app)
}

/// Launch the owned AppKit application for `app` and run until its window
/// closes. Call on the process main thread. Command-Q quits.
pub fn run(app: WgpuApp, options: AppKitHostOptions) -> Result<(), MikuiError> {
    eprintln!("mikui-graphics: owned AppKit host");
    let application = AppKitApplication::launch().map_err(MikuiError::initialization)?;
    let quit = MenuItem::new(QUIT, "Quit")
        .key_equivalent(KeyEquivalent::with_modifiers('q', Modifiers::command()));
    install_menu_bar(&MenuBar::new().menu(Menu::new(&options.title).item(quit)));
    let window = AppKitWindow::with_chrome(
        &options.title,
        options.origin,
        options.content_size,
        options.chrome,
    );
    let mut host = AppKitHost::new(&window, app)?;
    let mut result = Ok(());
    application.run(&window, |event| {
        if poll_actions().contains(&QUIT) {
            window.close();
        } else if let Err(error) = host.handle(event, &mut NoHooks) {
            result = Err(error);
            window.close();
        }
    });
    host.finish();
    result
}
