//! The native producer and the HUD share one main-thread FIFO. A failed
//! device callback cannot masquerade as the end of the queue.
use super::*;
use gilrs::Button;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;

mod hid;
use hid::Source;

const BUDGET: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Input {
    Connected,
    Disconnected,
    Press(Button),
    Release(Button),
    Stick(f32),
    Hat(f32),
}

struct Sample {
    id: usize,
    input: Input,
    // IOHIDValue's original Mach absolute ticks, before callback delivery.
    ticks: u64,
}

type Queue = Rc<RefCell<VecDeque<Option<Sample>>>>;

#[derive(Default)]
struct Held {
    buttons: HashSet<Button>,
    stick: controller::VerticalStick,
    hat: controller::VerticalStick,
}

#[derive(Default)]
pub(super) struct Gamepads {
    queue: Queue,
    active_since: Option<u64>,
    remaining: usize,
    devices: HashMap<usize, Held>,
}

impl Gamepads {
    pub(super) fn listen(&self) -> Option<Source> {
        Source::new(self.queue.clone())
    }

    pub(super) fn set_active(&mut self, active: bool) {
        if active != self.active_since.is_some() {
            self.activate(active.then(hid::now));
        }
    }

    fn activate(&mut self, since: Option<u64>) {
        // Snapshot the exact tail, including failures. No polling here.
        self.remaining = self.queue.borrow().len();
        self.active_since = since;
    }

    pub(super) fn turn(
        &mut self,
        app: &mut HostApp,
        mut changed: impl FnMut(&HostApp),
        retry: impl FnOnce(),
    ) -> bool {
        for _ in 0..BUDGET {
            let Some(sample) = self.queue.borrow_mut().pop_front() else {
                break;
            };
            let buffered = self.remaining != 0;
            self.remaining = self.remaining.saturating_sub(1);
            let Some(sample) = sample else { continue };
            let Some(intent) = self.intent(sample.id, sample.input) else {
                continue;
            };
            // A HID value can have been sampled while hidden but arrive
            // after activation. Compare in the source's own monotonic domain.
            if buffered || !self.active_since.is_some_and(|t| sample.ticks > t) {
                continue;
            }
            // Invalidate per edge, even if a later edge undoes this change.
            let before = overlay::menu_state(app);
            let exit = app.handle_intent(intent, Instant::now());
            if exit || before != overlay::menu_state(app) {
                changed(app);
            }
            if exit {
                return true;
            }
        }
        if !self.queue.borrow().is_empty() {
            retry();
        }
        false
    }

    fn intent(&mut self, id: usize, event: Input) -> Option<NavigationIntent> {
        match event {
            Input::Connected => {
                self.devices.entry(id).or_default();
                None
            }
            Input::Disconnected => {
                self.devices.remove(&id);
                None
            }
            Input::Press(button) => {
                let intent = controller::button_intent(button)?;
                self.devices
                    .get_mut(&id)?
                    .buttons
                    .insert(button)
                    .then_some(intent)
            }
            Input::Release(button) => {
                self.devices.get_mut(&id)?.buttons.remove(&button);
                None
            }
            Input::Stick(y) => self.devices.get_mut(&id)?.stick.update(y),
            Input::Hat(y) => self.devices.get_mut(&id)?.hat.update(y),
        }
    }
}

#[cfg(test)]
impl Gamepads {
    pub(super) fn enqueue(&self, id: usize, input: Input) {
        self.sample(id, input, u64::MAX);
    }

    fn sample(&self, id: usize, input: Input, ticks: u64) {
        self.queue
            .borrow_mut()
            .push_back(Some(Sample { id, input, ticks }));
    }

    pub(super) fn flush(&mut self, app: &mut HostApp, changed: impl FnMut(&HostApp)) -> bool {
        self.turn(app, changed, || panic!("unexpected backlog"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Input::*;

    const SOUTH: Input = Press(Button::South);
    const RELEASE: Input = Release(Button::South);

    fn quit() -> HostApp {
        let mut app = HostApp::new();
        app.hud.overlay = OverlayState::QuitConfirm;
        app.hud.quit_menu.select_index(1);
        app
    }

    fn unchanged(_: &HostApp) {
        panic!("unexpected AX invalidation")
    }

    #[test]
    fn buffered_south_cannot_confirm_quit_after_clock_rollback() {
        let mut app = quit();
        let mut pads = Gamepads::default();
        pads.set_active(true);
        app.on_focus_lost();
        pads.set_active(false);
        pads.enqueue(0, Connected);
        pads.enqueue(0, Stick(-0.9));
        assert!(!pads.flush(&mut app, unchanged));

        // No draws while hidden. Even a source stamp ahead of the activation
        // cannot authorize anything already in the queue.
        for event in [SOUTH, RELEASE, Stick(0.9), SOUTH] {
            pads.enqueue(0, event);
        }
        app.window_focused = true;
        pads.set_active(true);
        for event in [SOUTH, Stick(1.0), RELEASE, Stick(0.0)] {
            pads.enqueue(0, event);
        }
        assert!(!pads.flush(&mut app, unchanged));
        assert_eq!(app.hud.overlay, OverlayState::QuitConfirm);
        assert!(app.hud.quit_menu.is_selected(1));
        pads.enqueue(0, SOUTH);
        pads.set_active(true);
        let mut invalidated = false;
        assert!(pads.flush(&mut app, |_| invalidated = true));
        assert!(invalidated);
    }

    #[test]
    fn live_edges_after_rollback_can_precede_the_connection_wall_time() {
        let mut app = quit();
        let mut pads = Gamepads::default();
        pads.sample(0, Connected, u64::MAX);
        pads.activate(Some(10));
        // Value callbacks delayed past the activation are still baseline.
        pads.sample(0, SOUTH, 9);
        pads.sample(0, Stick(-0.9), 10);
        pads.sample(0, SOUTH, 11);
        pads.sample(0, Stick(-1.0), 11);
        assert!(!pads.flush(&mut app, unchanged));
        for event in [RELEASE, Stick(0.0), Stick(-0.9)] {
            pads.sample(0, event, 12);
        }
        let mut changes = 0;
        assert!(!pads.flush(&mut app, |_| changes += 1));
        assert_eq!(changes, 1);
        assert!(app.hud.quit_menu.is_selected(0));
        pads.sample(0, SOUTH, 13);
        assert!(!pads.flush(&mut app, |_| changes += 1));
        assert_eq!(changes, 2);
        assert_eq!(app.hud.overlay, OverlayState::Open);
    }

    #[test]
    fn disconnect_rearms_only_that_device_even_while_inactive() {
        let mut pads = Gamepads::default();
        let mut app = quit();
        for id in [0, 1] {
            for event in [Connected, SOUTH, Stick(-0.8)] {
                pads.enqueue(id, event);
            }
        }
        pads.enqueue(0, Disconnected);
        assert!(!pads.flush(&mut app, unchanged));
        pads.set_active(true);
        for id in [0, 1] {
            pads.enqueue(id, SOUTH);
            pads.enqueue(id, Stick(-0.8));
        }
        assert!(!pads.flush(&mut app, unchanged));
        assert_eq!(pads.intent(0, Connected), None);
        assert_eq!(pads.intent(0, SOUTH), Some(NavigationIntent::Activate));
        assert_eq!(pads.intent(0, Stick(-0.8)), Some(NavigationIntent::Next));
    }

    #[test]
    fn duplicate_connection_keeps_held_controls() {
        let mut pads = Gamepads::default();
        assert_eq!(pads.intent(0, Connected), None);
        assert_eq!(pads.intent(0, SOUTH), Some(NavigationIntent::Activate));
        assert_eq!(pads.intent(0, Stick(0.8)), Some(NavigationIntent::Previous));
        assert_eq!(pads.intent(0, Connected), None);
        assert_eq!(pads.intent(0, SOUTH), None);
        assert_eq!(pads.intent(0, Stick(1.0)), None);
        assert_eq!(pads.intent(0, Stick(-1.0)), Some(NavigationIntent::Next));
        assert_eq!(pads.intent(0, RELEASE), None);
        assert_eq!(pads.intent(0, SOUTH), Some(NavigationIntent::Activate));
    }

    #[test]
    fn interrupted_activation_does_not_confirm_quit() {
        let mut app = quit();
        let mut pads = Gamepads::default();
        pads.enqueue(0, Connected);
        pads.queue
            .borrow_mut()
            .extend((0..BUDGET + 3).map(|_| None));
        for event in [SOUTH, RELEASE, SOUTH, Connected] {
            pads.enqueue(0, event);
        }
        pads.set_active(true);
        let mut retries = 0;
        assert!(!pads.turn(&mut app, unchanged, || retries += 1));
        assert_eq!(retries, 1);
        assert_eq!(pads.remaining, 8);
        pads.set_active(true);
        pads.enqueue(0, SOUTH);
        assert!(!pads.flush(&mut app, unchanged));
        assert_eq!(pads.remaining, 0);
        pads.enqueue(0, RELEASE);
        pads.enqueue(0, SOUTH);
        let mut changes = 0;
        assert!(pads.flush(&mut app, |_| changes += 1));
        assert_eq!(changes, 1);
    }

    #[test]
    fn activation_work_is_bounded() {
        let mut app = quit();
        let mut pads = Gamepads::default();
        pads.enqueue(0, Connected);
        for _ in 0..1_000_001 {
            pads.enqueue(0, SOUTH);
        }
        pads.set_active(true);
        assert_eq!(pads.remaining, 1_000_002);
        let mut retries = 0;
        while pads.remaining != 0 {
            let before = pads.remaining;
            assert!(!pads.turn(&mut app, unchanged, || retries += 1));
            assert_eq!(pads.remaining, before.saturating_sub(BUDGET));
            assert_eq!(pads.queue.borrow().len(), pads.remaining);
        }
        assert_eq!(retries, 1_000_001 / BUDGET);
        // Live and inactive turns use the same budget. Losing focus during
        // catch-up fences the entire outstanding prefix again.
        for _ in 0..BUDGET * 3 {
            pads.enqueue(0, RELEASE);
        }
        pads.enqueue(0, SOUTH);
        assert!(!pads.turn(&mut app, unchanged, || retries += 1));
        assert_eq!(pads.queue.borrow().len(), 2 * BUDGET + 1);
        pads.set_active(false);
        assert!(!pads.turn(&mut app, unchanged, || retries += 1));
        pads.set_active(true);
        assert_eq!(pads.remaining, BUDGET + 1);
        assert!(!pads.turn(&mut app, unchanged, || retries += 1));
        pads.set_active(false);
        pads.enqueue(0, RELEASE);
        pads.enqueue(0, SOUTH);
        pads.set_active(true);
        assert!(!pads.flush(&mut app, unchanged));
        assert_eq!(retries, 1_000_001 / BUDGET + 3);
        pads.enqueue(0, RELEASE);
        pads.enqueue(0, SOUTH);
        pads.enqueue(0, RELEASE);
        assert!(pads.turn(&mut app, |_| {}, || panic!("retry after exit")));
        assert_eq!(pads.queue.borrow().len(), 1);
    }
}
