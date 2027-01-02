//! What a renderer does when its graphics device is lost, the same for native
//! windows and the browser canvas.
//!
//! A new device is asked for after waits of 0, 500, 1000, 2000 and 4000 ms.
//! Getting one does not reset the count: only a device that lived 30 s before
//! it was lost does.
//!
//! Every time is a [`Duration`] since a start the caller chooses, because
//! `std::time::Instant::now` panics on wasm.

use std::time::Duration;

/// The wait before each attempt.
pub const WAITS: [Duration; 5] = [
    Duration::ZERO,
    Duration::from_millis(500),
    Duration::from_millis(1000),
    Duration::from_millis(2000),
    Duration::from_millis(4000),
];

const SETTLED: Duration = Duration::from_secs(30);

/// How a message to the user about a lost device begins.
pub const LOST_MESSAGE: &str = "The graphics device was lost and could not be started again.";

/// The reason for a loss, from what the graphics system said about it.
pub fn lost_reason(message: &str) -> String {
    format!("the graphics device was lost: {message}")
}

/// How many attempts the losses of one owner have used. A device that does
/// not last shares the count of the one before it, so that attempts end.
#[derive(Debug, Default)]
pub struct Attempts {
    used: usize,
    /// When the present device was installed. `None` once it is lost.
    since: Option<Duration>,
    reported: bool,
}

impl Attempts {
    pub fn started(&mut self, now: Duration) {
        self.since = Some(now);
    }

    pub fn lost(&mut self, now: Duration) {
        if self
            .since
            .take()
            .is_some_and(|at| now.saturating_sub(at) >= SETTLED)
        {
            self.used = 0;
            self.reported = false;
        }
    }

    /// The wait before the next attempt, or `None` when all are used.
    pub fn wait(&self) -> Option<Duration> {
        WAITS.get(self.used).copied()
    }

    /// The attempt that was waited for is made.
    pub fn begin(&mut self) {
        self.used += 1;
    }

    /// Whether there is anything left to do: an attempt or the report.
    pub fn pending(&self) -> bool {
        self.wait().is_some() || !self.reported
    }

    /// True once after the attempts have run out.
    pub fn give_up(&mut self) -> bool {
        self.wait().is_none() && !std::mem::replace(&mut self.reported, true)
    }
}

/// What the application gave to be told with.
#[cfg_attr(not(any(native_shell, target_os = "macos")), allow(dead_code))]
pub(crate) type LostHandler = std::rc::Rc<std::cell::RefCell<dyn FnMut(&str)>>;

/// Tell the application, or a developer, why nothing is drawn any more.
#[cfg_attr(not(any(native_shell, target_os = "macos")), allow(dead_code))]
pub(crate) fn report(handler: Option<&LostHandler>, reason: &str) {
    match handler {
        Some(handler) => (handler.borrow_mut())(reason),
        None => eprintln!("mikui-graphics: {LOST_MESSAGE} {reason}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    fn use_all(attempts: &mut Attempts) -> Vec<u128> {
        std::iter::from_fn(|| {
            let wait = attempts.wait()?;
            attempts.begin();
            Some(wait.as_millis())
        })
        .collect()
    }

    #[test]
    fn five_spaced_attempts_then_one_report() {
        let mut attempts = Attempts::default();
        attempts.started(ms(0));
        attempts.lost(ms(100));
        assert!(!attempts.give_up(), "attempts are left");
        assert_eq!(use_all(&mut attempts), [0, 500, 1000, 2000, 4000]);
        assert!(attempts.pending());
        assert!(attempts.give_up());
        assert!(!attempts.give_up());
        assert!(!attempts.pending());
    }

    #[test]
    fn a_device_that_does_not_last_keeps_the_count() {
        let mut attempts = Attempts::default();
        attempts.started(ms(0));
        attempts.lost(ms(0));
        attempts.begin();
        attempts.begin();
        attempts.started(ms(1_000));
        attempts.lost(ms(30_999));
        assert_eq!(use_all(&mut attempts), [1000, 2000, 4000]);
    }

    #[test]
    fn a_device_that_lived_thirty_seconds_resets_the_count() {
        let mut attempts = Attempts::default();
        use_all(&mut attempts);
        assert!(attempts.give_up());
        attempts.started(ms(1_000));
        attempts.lost(ms(31_000));
        assert_eq!(use_all(&mut attempts), [0, 500, 1000, 2000, 4000]);
        assert!(attempts.give_up());
    }

    #[test]
    fn a_second_loss_report_does_not_reset_the_count() {
        let mut attempts = Attempts::default();
        attempts.started(ms(0));
        attempts.lost(ms(10));
        attempts.begin();
        attempts.lost(ms(90_000));
        assert_eq!(attempts.wait(), Some(ms(500)));
    }
}
