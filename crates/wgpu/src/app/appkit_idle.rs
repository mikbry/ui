//! Idle wake bookkeeping for the owned AppKit loop, which sleeps between events.
use std::time::{Duration, Instant};

/// What the loop must do after a frame turn.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct IdlePlan {
    /// A retained timer is already due: run another frame turn.
    pub(super) redraw: bool,
    /// Wake the sleeping loop after this delay.
    pub(super) wake_in: Option<Duration>,
}

/// The earliest wake still pending, so each deadline arms one wake.
#[derive(Debug, Default)]
pub(super) struct IdleSchedule {
    armed: Option<Instant>,
}

impl IdleSchedule {
    /// `due` and `deadline` come from the tick that follows a presented frame.
    pub(super) fn plan(&mut self, now: Instant, due: bool, deadline: Option<Instant>) -> IdlePlan {
        // A wake that already fired must not hide the next deadline.
        if self.armed.is_some_and(|armed| armed <= now) {
            self.armed = None;
        }
        let mut plan = IdlePlan {
            redraw: due,
            wake_in: None,
        };
        if let Some(at) = deadline.filter(|&at| self.armed.is_none_or(|armed| at < armed)) {
            self.armed = Some(at);
            plan.wake_in = Some(at.saturating_duration_since(now));
        }
        plan
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_deadline_that_appears_after_the_draw_is_armed_once_then_rearmed() {
        let mut idle = IdleSchedule::default();
        let t0 = Instant::now();
        let at = t0 + Duration::from_millis(100);
        let plan = idle.plan(t0, false, Some(at));
        assert_eq!(plan.wake_in, Some(Duration::from_millis(100)));
        assert!(!plan.redraw);
        // The same pending deadline does not spawn a second wake.
        assert_eq!(idle.plan(t0, false, Some(at)), IdlePlan::default());
        // After the wake fires, the next deadline arms again.
        let later = at + Duration::from_millis(5);
        let next = later + Duration::from_millis(100);
        let plan = idle.plan(later, true, Some(next));
        assert!(plan.redraw);
        assert_eq!(plan.wake_in, Some(Duration::from_millis(100)));
    }

    #[test]
    fn an_earlier_deadline_replaces_a_later_pending_one() {
        let mut idle = IdleSchedule::default();
        let t0 = Instant::now();
        idle.plan(t0, false, Some(t0 + Duration::from_secs(4)));
        let plan = idle.plan(t0, false, Some(t0 + Duration::from_millis(500)));
        assert_eq!(plan.wake_in, Some(Duration::from_millis(500)));
    }
}
