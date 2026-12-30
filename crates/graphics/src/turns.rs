//! What the loop does next before it sleeps: a pending wake, the due timers,
//! the notice that it is about to wait, then sleep. No window system here.

use std::time::{Duration, Instant};

use mikui_core::platform::TimerToken;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Step {
    Wake,
    Timer(TimerToken),
    Waiting,
    /// Sleep until the given time, or until something happens.
    Sleep(Option<Instant>),
}

struct Timer {
    due: Instant,
    order: u64,
    token: TimerToken,
}

#[derive(Clone, Copy, Default)]
enum Phase {
    #[default]
    Idle,
    /// Serving the timers that were set, and due, when the turn began.
    Timers {
        now: Instant,
        last: u64,
    },
    Sleep,
}

#[derive(Default)]
pub(super) struct Turns {
    timers: Vec<Timer>,
    order: u64,
    phase: Phase,
}

impl Turns {
    /// Setting a pending token replaces it. A delay that the clock cannot
    /// hold never ends.
    pub(super) fn set_timer(&mut self, now: Instant, delay: Duration, token: TimerToken) {
        self.timers.retain(|timer| timer.token != token);
        let Some(due) = now.checked_add(delay) else {
            return;
        };
        self.order += 1;
        self.timers.push(Timer {
            due,
            order: self.order,
            token,
        });
    }

    /// The next step of the turn; `Sleep` ends it. `take_wake` is asked once
    /// a turn, so a wake that asks for another waits for the next one, and so
    /// does a timer set during the turn.
    pub(super) fn next(&mut self, now: Instant, take_wake: impl FnOnce() -> bool) -> Step {
        if let Phase::Idle = self.phase {
            self.phase = Phase::Timers {
                now,
                last: self.order,
            };
            if take_wake() {
                return Step::Wake;
            }
        }
        if let Phase::Timers { now, last } = self.phase {
            let due = self
                .timers
                .iter()
                .enumerate()
                .filter(|(_, timer)| timer.order <= last && timer.due <= now)
                .min_by_key(|(_, timer)| (timer.due, timer.order))
                .map(|(index, _)| index);
            if let Some(index) = due {
                return Step::Timer(self.timers.remove(index).token);
            }
            self.phase = Phase::Sleep;
            return Step::Waiting;
        }
        self.phase = Phase::Idle;
        Step::Sleep(self.timers.iter().map(|timer| timer.due).min())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn token(value: u64) -> TimerToken {
        TimerToken::new(value)
    }

    fn ms(value: u64) -> Duration {
        Duration::from_millis(value)
    }

    /// One whole turn; `during` runs after each step, as a handler would.
    fn turn(
        turns: &mut Turns,
        now: Instant,
        woken: bool,
        mut during: impl FnMut(&mut Turns, &Step),
    ) -> Vec<Step> {
        let mut steps = Vec::new();
        loop {
            let step = turns.next(now, || woken);
            during(turns, &step);
            let ends = matches!(step, Step::Sleep(_));
            steps.push(step);
            if ends {
                return steps;
            }
            assert!(steps.len() < 100, "the turn does not end: {steps:?}");
        }
    }

    #[test]
    fn a_turn_is_wake_then_due_timers_then_waiting_then_sleep() {
        let start = Instant::now();
        let mut turns = Turns::default();
        turns.set_timer(start, ms(20), token(2));
        turns.set_timer(start, ms(10), token(1));
        turns.set_timer(start, ms(90), token(3));
        assert_eq!(
            turn(&mut turns, start + ms(30), true, |_, _| {}),
            [
                Step::Wake,
                Step::Timer(token(1)),
                Step::Timer(token(2)),
                Step::Waiting,
                Step::Sleep(Some(start + ms(90))),
            ]
        );
        assert_eq!(
            turn(&mut turns, start + ms(31), false, |_, _| {}),
            [Step::Waiting, Step::Sleep(Some(start + ms(90)))]
        );
    }

    #[test]
    fn with_no_timer_the_sleep_has_no_end() {
        let mut turns = Turns::default();
        assert_eq!(
            turn(&mut turns, Instant::now(), false, |_, _| {}),
            [Step::Waiting, Step::Sleep(None)]
        );
    }

    #[test]
    fn a_wake_is_asked_for_once_a_turn() {
        let mut turns = Turns::default();
        let now = Instant::now();
        let mut asked = 0;
        for _ in 0..10 {
            let step = turns.next(now, || {
                asked += 1;
                true
            });
            if matches!(step, Step::Sleep(_)) {
                break;
            }
        }
        assert_eq!(asked, 1);
    }

    #[test]
    fn setting_a_pending_token_replaces_its_timer() {
        let start = Instant::now();
        let mut turns = Turns::default();
        turns.set_timer(start, ms(10), token(1));
        turns.set_timer(start, ms(50), token(1));
        assert_eq!(
            turn(&mut turns, start + ms(20), false, |_, _| {}),
            [Step::Waiting, Step::Sleep(Some(start + ms(50)))]
        );
    }

    #[test]
    fn a_timer_set_during_a_turn_waits_for_the_next() {
        let start = Instant::now();
        let mut turns = Turns::default();
        turns.set_timer(start, Duration::ZERO, token(1));
        let steps = turn(&mut turns, start, true, |turns, step| match step {
            // By the wake's handler, then by the timer's own.
            Step::Wake => turns.set_timer(start, Duration::ZERO, token(2)),
            Step::Timer(fired) => turns.set_timer(start, Duration::ZERO, *fired),
            _ => {}
        });
        assert_eq!(
            steps,
            [
                Step::Wake,
                Step::Timer(token(1)),
                Step::Waiting,
                Step::Sleep(Some(start)),
            ]
        );
        assert_eq!(
            turn(&mut turns, start, false, |_, _| {})[..2],
            [Step::Timer(token(2)), Step::Timer(token(1))]
        );
    }

    #[test]
    fn a_handler_may_replace_a_due_timer_before_it_is_served() {
        let start = Instant::now();
        let mut turns = Turns::default();
        turns.set_timer(start, ms(1), token(1));
        turns.set_timer(start, ms(2), token(2));
        let steps = turn(&mut turns, start + ms(5), false, |turns, step| {
            if *step == Step::Timer(token(1)) {
                turns.set_timer(start + ms(5), ms(10), token(2));
            }
        });
        assert_eq!(
            steps,
            [
                Step::Timer(token(1)),
                Step::Waiting,
                Step::Sleep(Some(start + ms(15))),
            ]
        );
    }

    #[test]
    fn a_delay_past_the_clock_never_ends() {
        let start = Instant::now();
        let mut turns = Turns::default();
        turns.set_timer(start, ms(1), token(1));
        turns.set_timer(start, Duration::MAX, token(1));
        assert_eq!(
            turn(&mut turns, start + ms(5), false, |_, _| {}),
            [Step::Waiting, Step::Sleep(None)]
        );
    }
}
