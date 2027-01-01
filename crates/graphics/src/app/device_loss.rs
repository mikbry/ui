//! Paces a window whose graphics device is lost, and tells the application
//! when there is no other.
//!
//! The renderer makes the new device as it is drawn, and says when it wants to
//! be: [`SurfaceRenderer::redraw_at`]. That time is a deadline of the loop.
//! Nothing else asks for frames again and again while the device is lost, so a
//! window without a further attempt sleeps.

use std::cell::{Cell, RefCell};
use std::fmt;
use std::rc::Rc;
use std::time::Instant;

use super::WgpuApp;
#[cfg(all(target_os = "macos", feature = "appkit-host"))]
use crate::render::RenderOutcome;
use crate::render::{report, LostHandler, SurfaceRenderer};
#[cfg(all(target_os = "macos", feature = "appkit-host"))]
use mikui_core::error::MikuiError;

/// Cells, because a host notes the state of its renderer while it presents.
#[derive(Default)]
pub(crate) struct DeviceLoss {
    lost: Cell<bool>,
    /// When the renderer wants to be drawn.
    wake: Cell<Option<Instant>>,
    /// The `wake` a frame has been asked for: asking again at each turn would
    /// spin the loop when the frame does not come.
    asked: Option<Instant>,
    pub(crate) handler: Option<LostHandler>,
}

impl fmt::Debug for DeviceLoss {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeviceLoss")
            .field("lost", &self.lost.get())
            .finish_non_exhaustive()
    }
}

impl DeviceLoss {
    pub(crate) fn lost(&self) -> bool {
        self.lost.get()
    }

    /// The window has no device. The time it wants to be drawn at stays as
    /// its renderer noted it: a host may note it before it records the frame.
    pub(super) fn set_lost(&self) {
        self.lost.set(true);
    }

    /// `wake` is `None` for a window that cannot be drawn now.
    pub(crate) fn note(&self, lost: bool, wake: Option<Instant>) {
        self.lost.set(lost);
        self.wake.set(wake);
    }

    /// Whether a frame is due, once for each time the renderer asks for.
    pub(super) fn take_due(&mut self, now: Instant) -> bool {
        let due = self.deadline().filter(|&at| at <= now);
        if due.is_some() {
            self.asked = due;
        }
        due.is_some()
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        self.wake.get().filter(|&at| self.asked != Some(at))
    }
}

impl WgpuApp {
    /// Be told when the graphics device was lost and no other can be had, or a
    /// new one cannot serve the window. `handler` gets the reason, once, and may
    /// change states.
    ///
    /// The winit window and the owned AppKit window call it. The window stays
    /// open with its last picture, and opening a new window tries again.
    /// Without a handler one line goes to stderr.
    #[must_use]
    pub fn on_graphics_lost(mut self, handler: impl FnMut(&str) + 'static) -> Self {
        self.device_loss.handler = Some(Rc::new(RefCell::new(handler)));
        self
    }

    /// Take over the state of a host's renderer. `visible` says whether the
    /// window can be drawn.
    #[cfg(all(target_os = "macos", feature = "appkit-host"))]
    pub(crate) fn note_renderer<W>(&self, renderer: &SurfaceRenderer<'_, W>, visible: bool) {
        let wake = renderer.redraw_at().filter(|_| visible);
        self.device_loss.note(renderer.device().is_none(), wake);
    }

    /// Draw the scene with a host's renderer, in the app's fonts and colours.
    #[cfg(all(target_os = "macos", feature = "appkit-host"))]
    pub(crate) fn render_with<W>(
        &self,
        renderer: &mut SurfaceRenderer<'_, W>,
    ) -> Result<RenderOutcome, MikuiError> {
        #[cfg(feature = "slug")]
        {
            renderer.set_slug_font(self.slug_font_id());
            renderer.set_slug_font_bold(self.slug_font_id_bold());
            renderer.set_slug_font_medium(self.slug_font_id_medium());
            renderer.set_text_smoothing(self.text_smoothing());
        }
        let _text = self.text_draw_scope();
        renderer.set_clear_color(self.clear_color_for_theme(renderer.is_transparent()));
        let outcome = renderer.render(self.scene(), self.text_system().as_ref());
        self.note_renderer(renderer, true);
        outcome
    }

    /// The turn of the winit window for a lost device. It runs whatever the
    /// window's visibility: an old device that stays held stops every new one.
    pub(super) fn watch_device(&mut self) {
        let visible = !(self.surface_occluded || self.surface_suspended || self.surface_zero_sized);
        let Some(state) = self.state.as_mut() else {
            return;
        };
        let renderer: &mut SurfaceRenderer<'_, _> = &mut state.renderer;
        renderer.release_lost_device();
        let wake = renderer.redraw_at().filter(|_| visible);
        self.device_loss.note(renderer.device().is_none(), wake);
        if let Some(reason) = renderer.take_device_failure() {
            report(self.device_loss.handler.as_ref(), &reason);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    #[cfg(winit_shell)]
    use super::super::{effects::Effect, Clock};
    use super::*;
    #[cfg(winit_shell)]
    use crate::render::ApplicationRenderer;
    use crate::render::RenderOutcome;
    use crate::{Scene, Size};

    fn app() -> WgpuApp {
        WgpuApp::new(Scene::new(Size::new(800.0, 600.0)))
    }

    /// The owned loop arms what `owner_tick` returns after the frame's
    /// outcome was recorded.
    #[cfg(all(target_os = "macos", feature = "appkit-host"))]
    #[test]
    fn an_owned_window_keeps_the_time_of_its_next_attempt() {
        let app = Rc::new(RefCell::new(app()));
        let at = Instant::now() + Duration::from_secs(60);
        WgpuApp::present_owner_frame(&app, |app| {
            app.device_loss.note(true, Some(at));
            false
        });
        let (due, next) = app.borrow_mut().owner_tick();
        assert!(!due);
        assert_eq!(next, Some(at));
    }

    /// The turns of the two loops: whether a frame is due, and the deadline.
    #[cfg(winit_shell)]
    type Turn = fn(&mut WgpuApp) -> (bool, Option<Instant>);

    #[cfg(winit_shell)]
    fn winit_turn(app: &mut WgpuApp) -> (bool, Option<Instant>) {
        let next = app.on_about_to_wait_tick();
        let mut due = false;
        while let Some(effect) = app.outbox.as_ref().and_then(|outbox| outbox.pop()) {
            due |= matches!(effect, Effect::Redraw);
        }
        (due, next)
    }

    /// Turns of a loop, each millisecond for twenty seconds, on an application
    /// that lost its device and gets no other. Every frame asked for draws the
    /// window, which makes the attempt that is due. Gives the times of the
    /// frames, when the last deadline was returned and how often the
    /// application was told.
    #[cfg(winit_shell)]
    fn lose_for_good(app: &mut WgpuApp, turn: Turn) -> (Vec<u64>, u64, usize) {
        let start = Instant::now();
        let time = Rc::new(Cell::new(Duration::ZERO));
        let read = Rc::clone(&time);
        app.clock = Clock(Some(Rc::new(move || start + read.get())));
        app.outbox = Some(Rc::default());
        let application = ApplicationRenderer::default();
        application.__test_lost(start);
        let (mut asked, mut last_deadline, mut told) = (Vec::new(), 0, 0);
        for ms in 0..20_000 {
            let at = Duration::from_millis(ms);
            time.set(at);
            app.device_loss.note(true, application.__test_redraw_at(at));
            let (due, next) = turn(app);
            if next.is_some() {
                last_deadline = ms;
            }
            if due {
                asked.push(ms);
                assert!(asked.len() < 100, "it spins");
                assert!(!application.__test_draw(at));
                assert!(!app.record_render_outcome(RenderOutcome::DeviceLost, start + at));
            }
            told += usize::from(application.take_device_failure().is_some());
        }
        (asked, last_deadline, told)
    }

    #[cfg(winit_shell)]
    fn assert_attempts_and_then_nothing(turn: Turn) {
        let core =
            mikui_core::components::Mikui::new().child(mikui_core::components::Spinner::new());
        let mut app = WgpuApp::with_app_tree(core, crate::WgpuRendererRegistry::with_defaults());
        app.rebuild_scene_from_tree();
        // All that would ask for frames: first paint, the resize pump, an
        // animation and a focus ring that fades.
        app.arm_resize_redraw_pump();
        app.focus_ring_fade_anchor = Some(Instant::now());
        assert!(app.animations.deadline().is_some() && app.first_paint_pending);
        app.device_loss.note(true, None);
        let (asked, last_deadline, told) = lose_for_good(&mut app, turn);
        assert_eq!(asked, [0, 500, 1500, 3500, 7500]);
        assert!(last_deadline < 7500, "a deadline at {last_deadline} ms");
        assert_eq!(told, 1);
        assert!(app.first_paint_pending);
        assert_eq!(app.retry_deadline(), None);
    }

    #[cfg(winit_shell)]
    #[test]
    fn the_frames_are_those_of_the_attempts_and_then_none() {
        assert_attempts_and_then_nothing(winit_turn);
    }

    #[cfg(all(winit_shell, target_os = "macos", feature = "appkit-host"))]
    #[test]
    fn an_owned_window_asks_for_the_same_frames() {
        assert_attempts_and_then_nothing(WgpuApp::owner_tick);
    }

    #[test]
    fn an_occluded_window_makes_no_attempt_and_sets_no_deadline() {
        let mut app = app();
        app.surface_occluded = true;
        app.arm_resize_redraw_pump();
        app.device_loss.note(true, None);
        assert!(!app.take_scheduled_redraw(Instant::now()));
        assert_eq!(app.on_about_to_wait_tick(), None);
        // A caret or input may still ask for a frame.
        app.request_redraw();
        assert!(app.take_scheduled_redraw(Instant::now()));
    }

    #[test]
    fn a_frame_that_does_not_come_leaves_no_deadline_in_the_past() {
        let mut loss = DeviceLoss::default();
        let now = Instant::now();
        loss.note(true, Some(now + Duration::from_secs(1)));
        assert!(!loss.take_due(now));
        assert_eq!(loss.deadline(), Some(now + Duration::from_secs(1)));
        loss.note(true, Some(now));
        assert!(loss.take_due(now));
        assert!(!loss.take_due(now));
        assert_eq!(loss.deadline(), None);
    }

    #[test]
    fn a_loss_keeps_first_paint_and_a_toast_waits_for_no_retry() {
        let mut app = app();
        let now = Instant::now();
        app.toasts.retry_at = Some(now);
        for _ in 0..3 {
            assert!(!app.record_render_outcome(RenderOutcome::DeviceLost, now));
        }
        assert_eq!(app.retry_deadline(), None);
        // The first frame after it can be skipped: it is then tried again.
        app.first_paint_pending = false;
        app.device_loss.note(false, None);
        app.record_render_outcome(RenderOutcome::Skipped, now);
        assert!(app.retry_deadline().is_some());
    }

    #[test]
    fn the_handler_is_given_the_reason() {
        let told = Rc::new(RefCell::new(Vec::new()));
        let seen = Rc::clone(&told);
        let app = app().on_graphics_lost(move |reason| seen.borrow_mut().push(reason.to_owned()));
        report(app.device_loss.handler.as_ref(), "gone");
        assert_eq!(*told.borrow(), ["gone"]);
    }
}
