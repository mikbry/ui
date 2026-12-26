//! Opt-in host for the same retained catalogue as the default desktop loop.
#[path = "../../appkit-surface-probe/examples/accessibility/ax.rs"]
mod ax;
mod smoke;

use crate::catalogue::{Catalogue, Entry, Event};
use mikui_graphics::app::{AppKitAccessibility, AppKitFrame, AppKitRetainedInput};
use mikui_graphics::render::AppKitRenderer;
use mikui_graphics::{RenderOutcome, WgpuApp};
use mikui_native::appkit::{
    AppKitApplication, AppKitEvent, AppKitInput, AppKitInputSnapshot, AppKitWindow,
};
use mikui_native::{
    install_menu_bar, poll_actions, KeyEquivalent, Menu, MenuBar, MenuItem, Modifiers,
};
use std::cell::RefCell;
use std::error::Error;
use std::rc::Rc;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// Owned AppKit is the ordinary macOS window. `MIKUI_APPKIT=smoke` adds
/// the foreground proof; `0` or `winit` selects the compatibility loop.
pub(super) fn selection(value: Option<&str>) -> Option<bool> {
    match value {
        Some("0" | "winit") => None,
        Some("smoke") => Some(true),
        _ => Some(false),
    }
}

pub(super) fn run(entry: &'static Entry, smoke: bool) -> Result<()> {
    let application = AppKitApplication::launch()?;
    let quit = MenuItem::new(1, "Quit Components")
        .key_equivalent(KeyEquivalent::with_modifiers('q', Modifiers::command()));
    // Copy and Select all are answered by the window itself.
    let edit = Menu::new("Edit")
        .item(MenuItem::copy("Copy"))
        .item(MenuItem::select_all("Select All"));
    install_menu_bar(
        &MenuBar::new()
            .menu(Menu::new("Components").item(quit))
            .menu(edit),
    );
    let window = AppKitWindow::new("Mik/ui Components", [100.0; 2], [900.0, 480.0]);
    let events = Rc::new(RefCell::new(Vec::new()));
    let pending = Rc::clone(&events);
    let wake = application.wake_handle();
    let (core, mut catalogue) = Catalogue::build(move |event| {
        pending.borrow_mut().push(event);
        wake.request_redraw();
    })?;
    let mut app = crate::desktop::renderer(core)?;
    catalogue.select(&mut app, entry)?;
    let proof = smoke.then(|| smoke::Proof::new(entry, &app));
    let mut owner = AppKitAccessibility::new(&window, app);
    if !owner.set_enabled(true) {
        return Err("could not attach Components accessibility".into());
    }
    let mut host = Host {
        window: &window,
        owner,
        catalogue,
        events,
        renderer: None,
        keyboard: AppKitRetainedInput::new(&window),
        input: Vec::new(),
        retry: false,
        proof,
    };
    let mut result = Ok(());
    application.run(&window, |event| {
        if poll_actions().contains(&1) {
            window.close();
        } else if let Err(error) = host.handle(event) {
            result = Err(error);
            window.close();
        }
    });
    result?;
    host.owner.set_enabled(false);
    if let Some(proof) = host.proof {
        proof.finish(&window);
    }
    Ok(())
}

struct Host<'a> {
    window: &'a AppKitWindow,
    owner: AppKitAccessibility<'a>,
    catalogue: Catalogue,
    events: Rc<RefCell<Vec<Event>>>,
    renderer: Option<AppKitRenderer<'a>>,
    keyboard: AppKitRetainedInput<'a>,
    input: Vec<Option<AppKitInputSnapshot>>,
    retry: bool,
    proof: Option<smoke::Proof>,
}

impl Host<'_> {
    fn handle(&mut self, event: AppKitEvent<'_>) -> Result<()> {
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
                    self.draw()?;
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
            self.draw()?;
        } else if discrete || matches!(event, AppKitEvent::BeforeWaiting) {
            self.draw()?;
        }
        Ok(())
    }

    fn draw(&mut self) -> Result<()> {
        let [w, h] = self
            .window
            .content_view()
            .metrics()
            .backing_size
            .map(|size| size.round() as u32);
        if self.window.is_occluded() || w == 0 || h == 0 {
            // Nothing can be shown, and the redraw stays requested. A command
            // still runs now, so that later input does not get ahead of it.
            if self.owner.has_pending_commands() {
                self.turn(|_| false).1?;
                self.owner.sync_text_input(&mut self.keyboard)?;
            }
            return Ok(());
        }
        let fresh = self.window.take_redraw_request();
        if !fresh && !self.retry {
            return Ok(());
        }
        self.retry = false;
        if self.renderer.is_none() {
            self.renderer = Some(AppKitRenderer::for_appkit(self.window)?);
        }
        let mut renderer = self.renderer.take().unwrap();
        if renderer.size() != (w, h) {
            renderer.resize(w, h);
        }
        let mut outcome = Ok(RenderOutcome::Skipped);
        let (frame, changed) = self.turn(|app| {
            #[cfg(feature = "slug")]
            {
                renderer.set_slug_font(app.slug_font_id());
                renderer.set_slug_font_bold(app.slug_font_id_bold());
                renderer.set_slug_font_medium(app.slug_font_id_medium());
            }
            outcome = renderer.render(app.scene(), app.text_system().as_ref());
            matches!(outcome, Ok(RenderOutcome::Drawn))
        });
        let renderer = self.renderer.insert(renderer);
        changed?;
        self.owner.sync_text_input(&mut self.keyboard)?;
        if outcome? == RenderOutcome::NeedsReconfigure {
            renderer.resize(w, h);
        }
        if !frame.published && fresh {
            self.retry = true;
            self.window.wake_for_retry();
        }
        if let Some(proof) = &mut self.proof {
            if frame.published && self.window.is_key() && self.events.borrow().is_empty() {
                proof.observe(self.window);
            }
        }
        Ok(())
    }

    /// One owner turn: the queued input or the catalogue's changes, then any
    /// command of the platform.
    fn turn(&mut self, present: impl FnOnce(&WgpuApp) -> bool) -> (AppKitFrame, Result<()>) {
        // Drain callbacks only after dispatch releases the tree. AX requests
        // enter through redraw, never through an unvalidated action id.
        let events = self.events.take();
        let scroll = self.proof.as_mut().and_then(smoke::Proof::take_scroll);
        let mut changed = Ok(());
        let frame = if events.is_empty() && scroll.is_none() {
            self.owner.redraw_with_input(
                |app| {
                    for snapshot in self.input.drain(..) {
                        self.keyboard.apply(app, snapshot.as_ref());
                    }
                    changed = self
                        .keyboard
                        .drain_edits(app)
                        .map_err(Into::into)
                        .and_then(|_| self.catalogue.sync(app).map_err(Into::into));
                },
                present,
            )
        } else {
            // Queued pointer and key events were captured against the outgoing
            // preview. Do not replay them on the newly selected controls.
            let cancel = !self.input.is_empty() || self.keyboard.has_edits();
            self.input.clear();
            let apply = |app: &mut WgpuApp| -> Result<()> {
                if cancel {
                    self.keyboard.apply(app, None);
                }
                for event in events {
                    match event {
                        Event::Select(next) => {
                            self.catalogue.select(app, next)?;
                        }
                        Event::ShowToast(mount) => crate::toast::show(app, mount),
                    }
                }
                if let Some((pane, delta)) = scroll {
                    assert!(app.scroll_area_by(app.scroll_area_ids()[pane], delta));
                }
                self.catalogue.sync(app)?;
                Ok(())
            };
            self.owner.update(|app| changed = apply(app), present)
        };
        (frame, changed)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn owned_host_is_default_and_compat_is_explicit() {
        for value in [Some("0"), Some("winit")] {
            assert_eq!(super::selection(value), None);
        }
        for value in [None, Some("1"), Some("other")] {
            assert_eq!(super::selection(value), Some(false));
        }
        assert_eq!(super::selection(Some("smoke")), Some(true));
    }
}
