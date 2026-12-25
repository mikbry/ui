//! Paces the retries of a window that cannot present, such as one on a display
//! that sleeps. Nothing says when it can again, so it goes on trying.

use std::time::{Duration, Instant};

use super::WgpuApp;

const FIRST_DELAY: Duration = Duration::from_millis(16);
const LONGEST_DELAY: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(super) struct SkippedFrames {
    /// When the next retry is due, and the delay that led to it.
    next: Option<(Instant, Duration)>,
    /// Something changed since the last drawn frame.
    changed: bool,
}

impl SkippedFrames {
    pub(super) fn changed(&mut self) {
        self.changed = true;
    }

    /// A frame was drawn, or the window starts over.
    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }

    /// Whether retries are going on, which then stand for every other reason
    /// to draw again and again.
    pub(super) fn waiting(&self) -> bool {
        self.next.is_some()
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        self.next.map(|(at, _)| at)
    }

    /// Whether a retry is due. The one after it is set at once, so a redraw
    /// that never comes does not end them.
    pub(super) fn take_due(&mut self, now: Instant) -> bool {
        let Some((_, delay)) = self.next.filter(|&(at, _)| at <= now) else {
            return false;
        };
        let delay = (delay * 2).min(LONGEST_DELAY);
        self.next = Some((now + delay, delay));
        true
    }
}

impl WgpuApp {
    /// A frame was skipped. Retry while the window still has something to show.
    /// Another skip does not put a pending retry off.
    pub(super) fn retry_skipped_frame(&mut self, now: Instant) {
        let unseen = self.first_paint_pending
            || self.resize_redraw_pump_armed()
            || self.skipped_frames.changed;
        if unseen {
            let first = (now + FIRST_DELAY, FIRST_DELAY);
            self.skipped_frames.next.get_or_insert(first);
        }
    }

    /// When a skipped frame is tried again. The Toast retry is for a host whose
    /// frames are not paced here.
    pub(super) fn retry_deadline(&self) -> Option<Instant> {
        self.skipped_frames.deadline().or(self.toasts.retry_at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::RenderOutcome;
    use crate::{Scene, Size};

    fn app() -> WgpuApp {
        WgpuApp::new(Scene::new(Size::new(800.0, 600.0)))
    }

    /// Every turn of a loop that wakes each millisecond for ten seconds, with
    /// each frame asked for skipped. Gives the times of the frames asked for.
    fn skip_for_ten_seconds(app: &mut WgpuApp, start: Instant) -> Vec<Duration> {
        let mut asked = Vec::new();
        for ms in 0..10_000 {
            let now = start + Duration::from_millis(ms);
            let mut draw = app.take_scheduled_redraw(now);
            while draw {
                asked.push(now - start);
                assert!(asked.len() < 100, "it spins");
                draw = app.record_render_outcome(RenderOutcome::Skipped, now);
            }
        }
        asked
    }

    fn assert_paced(asked: &[Duration]) {
        assert!((10..40).contains(&asked.len()), "{} frames", asked.len());
        let gaps: Vec<_> = asked.windows(2).map(|pair| pair[1] - pair[0]).collect();
        assert!(gaps.iter().all(|&gap| gap <= LONGEST_DELAY), "{gaps:?}");
        // It never gives up.
        assert!(Duration::from_secs(10) - asked[asked.len() - 1] <= LONGEST_DELAY);
    }

    #[test]
    fn a_window_that_never_painted_retries_at_a_slowing_pace() {
        let mut app = app();
        app.arm_resize_redraw_pump();
        app.request_redraw();
        let start = Instant::now();
        assert_paced(&skip_for_ten_seconds(&mut app, start));
    }

    #[test]
    fn a_painted_window_retries_at_a_slowing_pace_until_a_frame_is_drawn() {
        let mut app = app();
        app.record_render_outcome(RenderOutcome::Drawn, Instant::now());
        app.arm_resize_redraw_pump();
        let budget = app.resize_redraw_pending;
        let start = Instant::now();
        assert_paced(&skip_for_ten_seconds(&mut app, start));
        assert_eq!(app.resize_redraw_pending, budget);
        assert!(
            app.on_about_to_wait_tick().is_some(),
            "the loop sleeps to it"
        );

        app.record_render_outcome(RenderOutcome::Drawn, start + Duration::from_secs(10));
        assert_eq!(app.retry_deadline(), None);
        assert_eq!(app.resize_redraw_pending, budget - 1);
        assert!(app.take_scheduled_redraw(start), "the pump goes on");
    }

    #[test]
    fn a_change_that_was_skipped_is_shown_later_and_an_unchanged_frame_is_not() {
        let mut app = app();
        let start = Instant::now();
        app.record_render_outcome(RenderOutcome::Drawn, start);
        app.record_render_outcome(RenderOutcome::Skipped, start);
        assert_eq!(app.retry_deadline(), None);
        app.request_redraw();
        assert!(app.take_scheduled_redraw(start));
        app.record_render_outcome(RenderOutcome::Skipped, start);
        assert_eq!(app.retry_deadline(), Some(start + FIRST_DELAY));
    }

    #[test]
    fn an_occluded_window_waits_to_be_told() {
        let mut app = app();
        app.surface_occluded = true;
        let start = Instant::now();
        app.record_render_outcome(RenderOutcome::Drawn, start);
        app.arm_resize_redraw_pump();
        assert!(skip_for_ten_seconds(&mut app, start).is_empty());
        app.request_redraw();
        assert_eq!(skip_for_ten_seconds(&mut app, start).len(), 1);
        assert_eq!(app.on_about_to_wait_tick(), None);
    }

    // The host that owns its window has no retry at once of its own.
    #[cfg(all(target_os = "macos", feature = "appkit-host"))]
    #[test]
    fn an_owned_window_goes_on_retrying_before_and_after_its_first_paint() {
        let app = std::rc::Rc::new(std::cell::RefCell::new(app()));
        for painted in [false, true] {
            if painted {
                app.borrow_mut().request_redraw();
            }
            // As that host does: the frame asked for, and one more.
            WgpuApp::present_owner_frame(&app, |_| false);
            WgpuApp::present_owner_frame(&app, |_| false);
            let at = app.borrow().retry_deadline().expect("a retry");
            let (_, next) = app.borrow_mut().owner_tick();
            assert!(next.is_some_and(|next| next <= at), "painted: {painted}");

            WgpuApp::present_owner_frame(&app, |_| true);
            assert_eq!(app.borrow().retry_deadline(), None, "painted: {painted}");
        }
    }
}
