//! Delayed preview visibility from monotonic host time and active-area input.

use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Timing {
    open_delay: Duration,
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

    pub(crate) fn update(
        &mut self,
        currently_open: bool,
        active: bool,
        now: Duration,
    ) -> (bool, Option<Duration>) {
        if self.active != active {
            self.since = now;
            self.active = active;
            self.suppressed = false;
        }
        if self.suppressed {
            return (false, None);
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

    pub(crate) fn suppress(&mut self) {
        self.suppressed = self.active;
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
