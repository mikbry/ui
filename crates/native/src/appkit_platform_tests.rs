//! The order of a turn, on a loop without a window.

use super::*;

/// A loop without a window.
#[derive(Default)]
struct Loop {
    shared: Shared,
    turns: Turns,
    woken: bool,
    visible: bool,
    delivered: Vec<Delivery>,
    /// The application asks for a redraw in every `Waiting`.
    draws_when_waiting: bool,
    /// How often the loop was told to take another turn.
    signals: usize,
    ends_at: Option<Delivery>,
    /// An event of a dispatch waits in the loop.
    holds: bool,
    /// The host takes it at this delivery and asks no more; without one it
    /// keeps asking.
    takes_at: Option<Delivery>,
    /// A handler that cannot reach the event: it stays, and nobody asks for it
    /// again.
    never_asks: bool,
}

impl Loop {
    fn turn(&mut self) -> Vec<Delivery> {
        before_waiting(self);
        std::mem::take(&mut self.delivered)
    }
}

impl Turning for Loop {
    fn has_work(&mut self) -> bool {
        self.shared.queued || self.shared.redraw
    }

    fn step(&mut self) -> Step {
        let woken = &mut self.woken;
        self.turns.next(Instant::now(), || std::mem::take(woken))
    }

    fn take_redraw(&mut self) -> bool {
        self.shared.take_redraw(self.visible)
    }

    fn take_urgent(&mut self) -> bool {
        let urgent = std::mem::take(&mut self.shared.urgent);
        self.shared.redraw |= urgent;
        urgent
    }

    fn replay_asked(&mut self) -> bool {
        self.holds && !self.never_asks
    }

    fn release_event(&mut self) {
        self.holds = false;
    }

    fn deliver(&mut self, delivery: Delivery) -> bool {
        self.holds &= self.takes_at.as_ref() != Some(&delivery);
        // A host that asks for the event again has something that cannot wait.
        self.shared.urgent |= delivery == Delivery::Event && self.holds && !self.never_asks;
        if delivery == Delivery::Waiting && self.draws_when_waiting && self.shared.ask_redraw() {
            self.signals += 1;
        }
        let goes_on = self.ends_at.as_ref() != Some(&delivery);
        self.delivered.push(delivery);
        goes_on
    }
}

fn busy() -> Loop {
    let mut busy = Loop {
        woken: true,
        visible: true,
        ..Loop::default()
    };
    busy.shared.queued = true;
    busy.shared.ask_redraw();
    busy.turns
        .set_timer(Instant::now(), Duration::ZERO, TimerToken::new(1));
    busy
}

#[test]
fn a_turn_is_input_wake_timer_redraw_then_waiting() {
    assert_eq!(
        busy().turn(),
        [
            Delivery::Native,
            Delivery::Wake,
            Delivery::Timer(TimerToken::new(1)),
            Delivery::Redraw,
            Delivery::Waiting,
        ]
    );
}

#[test]
fn a_hidden_window_gets_no_redraw_until_it_shows() {
    let mut hidden = Loop::default();
    hidden.shared.ask_redraw();
    assert_eq!(hidden.turn(), [Delivery::Native, Delivery::Waiting]);
    hidden.visible = true;
    assert_eq!(
        hidden.turn(),
        [Delivery::Native, Delivery::Redraw, Delivery::Waiting]
    );
    assert_eq!(hidden.turn(), [Delivery::Waiting]);
}

#[test]
fn a_redraw_asked_for_in_waiting_gives_another_turn() {
    let mut asking = Loop {
        visible: true,
        draws_when_waiting: true,
        ..Loop::default()
    };
    assert_eq!(asking.turn(), [Delivery::Waiting]);
    assert_eq!(asking.signals, 1);
    assert_eq!(
        asking.turn(),
        [Delivery::Native, Delivery::Redraw, Delivery::Waiting]
    );
    assert_eq!(asking.signals, 2);
}

#[test]
fn a_hidden_window_that_keeps_asking_tells_the_loop_once() {
    let mut asking = Loop {
        draws_when_waiting: true,
        ..Loop::default()
    };
    for _ in 0..3 {
        asking.turn();
    }
    assert_eq!(asking.signals, 1);
}

#[test]
fn an_urgent_input_brings_wake_and_redraw_at_once() {
    let mut typed = Loop {
        visible: true,
        ..Loop::default()
    };
    after_dispatch(&mut typed);
    assert!(typed.delivered.is_empty());
    typed.shared.urgent = true;
    after_dispatch(&mut typed);
    assert_eq!(typed.delivered, [Delivery::Wake, Delivery::Redraw]);
}

/// The deliveries of one dispatch.
fn dispatch(takes_at: Option<Delivery>, visible: bool) -> Loop {
    let mut dispatched = Loop {
        visible,
        holds: true,
        takes_at,
        ..Loop::default()
    };
    before_dispatch(&mut dispatched);
    assert!(!dispatched.holds, "the event is let go of");
    dispatched
}

#[test]
fn what_waits_is_drawn_before_the_event_is_delivered_again() {
    assert_eq!(
        dispatch(Some(Delivery::Event), true).delivered,
        [Delivery::Event]
    );
    assert_eq!(
        dispatch(Some(Delivery::Again), true).delivered,
        [
            Delivery::Event,
            Delivery::Wake,
            Delivery::Redraw,
            Delivery::Again
        ]
    );
}

#[test]
fn an_event_is_delivered_no_third_time() {
    assert_eq!(
        dispatch(None, true).delivered,
        [
            Delivery::Event,
            Delivery::Wake,
            Delivery::Redraw,
            Delivery::Again
        ]
    );
    assert_eq!(
        dispatch(None, false).delivered,
        [Delivery::Event, Delivery::Wake, Delivery::Again]
    );
}

#[test]
fn an_event_nobody_asks_for_again_is_delivered_once() {
    for (urgent, delivered) in [
        (false, vec![Delivery::Event]),
        (
            true,
            vec![Delivery::Event, Delivery::Wake, Delivery::Redraw],
        ),
    ] {
        let mut direct = Loop {
            visible: true,
            holds: true,
            never_asks: true,
            ..Loop::default()
        };
        direct.shared.urgent = urgent;
        before_dispatch(&mut direct);
        assert_eq!(direct.delivered, delivered);
        assert!(!direct.holds, "the event is let go of");
    }
}

#[test]
fn an_event_of_an_ended_application_is_not_delivered_again() {
    for (last, count) in [(Delivery::Event, 1), (Delivery::Wake, 2)] {
        let mut ending = Loop {
            visible: true,
            holds: true,
            ends_at: Some(last),
            ..Loop::default()
        };
        before_dispatch(&mut ending);
        assert_eq!(ending.delivered.len(), count);
        assert!(!ending.holds);
    }
}

#[test]
fn nothing_follows_the_delivery_that_ends_the_application() {
    for (last, count) in [
        (Delivery::Native, 1),
        (Delivery::Wake, 2),
        (Delivery::Redraw, 4),
    ] {
        let mut ending = busy();
        ending.ends_at = Some(last);
        assert_eq!(ending.turn().len(), count);
    }
}
