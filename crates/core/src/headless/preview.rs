//! Delayed preview visibility from monotonic host time and active-area input.

use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Timing {
    open_delay: Duration,
    pub(crate) pointer_only: bool,
    pub(crate) immediate_focus: bool,
    pub(crate) dismiss_on_press: bool,
    pub(crate) open_on_press: bool,
    pinned: bool,
    close_delay: Duration,
    since: Duration,
    active: bool,
    suppressed: bool,
}

impl Timing {
    pub(crate) fn new(open_delay: Duration, close_delay: Duration) -> Self {
        Self {
            open_delay,
            close_delay,
            ..Self::default()
        }
    }

    /// Take the delays and rules of `given`, and keep what has happened.
    pub(crate) fn configure(&mut self, given: Self) {
        *self = Self {
            pinned: self.pinned,
            since: self.since,
            active: self.active,
            suppressed: self.suppressed,
            ..given
        };
    }

    /// Keyboard users get a description at once. Pointer users dwell first.
    pub(crate) fn description() -> Self {
        Self {
            immediate_focus: true,
            dismiss_on_press: true,
            ..Self::new(Duration::from_millis(600), Duration::ZERO)
        }
    }

    pub(crate) fn update(
        &mut self,
        currently_open: bool,
        active: bool,
        focused: bool,
        now: Duration,
    ) -> (bool, Option<Duration>) {
        if self.active != active {
            self.since = now;
            self.active = active;
            self.suppressed = false;
        }
        // Continue recording pointer and focus transitions while pinned.
        // Escape must suppress a still-active pointer until it leaves.
        if self.pinned && currently_open {
            return (true, None);
        }
        self.pinned = false;
        if self.suppressed {
            return (false, None);
        }
        if active && focused && self.immediate_focus {
            return (true, None);
        }
        let elapsed = now.saturating_sub(self.since);
        let next = should_be_open(
            currently_open,
            active,
            elapsed,
            self.open_delay,
            self.close_delay,
        );
        (
            next,
            pending_deadline(next, active, elapsed, self.open_delay, self.close_delay),
        )
    }

    pub(crate) fn pinned(&self) -> bool {
        self.pinned
    }

    pub(crate) fn pin(&mut self) {
        self.pinned = true;
        self.suppressed = false;
    }

    pub(crate) fn suppress(&mut self) {
        self.pinned = false;
        self.suppressed = self.active;
    }
}

/// A keyboard description wins over a parked pointer until a new hover
/// target appears. Keeping the last choice makes timer ticks idempotent.
pub fn preview_target<T: Eq + Copy>(
    focus: Option<T>,
    pointer: Option<T>,
    last_focus: Option<T>,
    last_pointer: Option<T>,
    last_target: Option<T>,
) -> Option<T> {
    if focus.is_some() && (focus != last_focus || (pointer == last_pointer && last_target == focus))
    {
        focus
    } else {
        pointer.or(focus)
    }
}

/// Determine whether the preview should be visible after continuously active or idle time.
pub fn should_be_open(
    currently_open: bool,
    active: bool,
    elapsed: Duration,
    open_delay: Duration,
    close_delay: Duration,
) -> bool {
    if active {
        currently_open || elapsed >= open_delay
    } else {
        currently_open && elapsed < close_delay
    }
}

/// Time until the next visibility transition, or `None` while stable.
pub fn pending_deadline(
    currently_open: bool,
    active: bool,
    elapsed: Duration,
    open_delay: Duration,
    close_delay: Duration,
) -> Option<Duration> {
    if active && !currently_open {
        open_delay.checked_sub(elapsed)
    } else if !active && currently_open {
        close_delay.checked_sub(elapsed)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_overrides_a_parked_pointer_until_hover_moves() {
        let save = Some(1);
        let print = Some(2);
        let other = Some(3);
        assert_eq!(preview_target(print, save, None, save, save), print);
        assert_eq!(preview_target(print, save, print, save, print), print);
        assert_eq!(preview_target(print, other, print, save, print), other);
        assert_eq!(preview_target(print, other, print, other, other), other);
        assert_eq!(preview_target(print, None, print, other, other), print);
    }

    #[test]
    fn focus_bypasses_dwell_but_respects_escape_until_leave() {
        let mut timing = Timing::description();
        let now = Duration::ZERO;
        assert_eq!(
            timing.update(false, true, false, now),
            (false, Some(Duration::from_millis(600)))
        );
        assert_eq!(timing.update(false, true, true, now), (true, None));
        timing.suppress();
        assert_eq!(timing.update(false, true, true, now), (false, None));
        assert_eq!(timing.update(false, false, false, now), (false, None));
        assert_eq!(timing.update(false, true, true, now), (true, None));
    }
}
