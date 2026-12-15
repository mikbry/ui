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
const CAPACITY: usize = 4 * BUDGET;
const MAX_DEVICES: usize = 256;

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

type Queue = Rc<RefCell<Buffer>>;

#[derive(Default)]
struct Held {
    buttons: HashSet<Button>,
    stick: controller::VerticalStick,
    hat: controller::VerticalStick,
}

// The device state describes exactly the prefix already removed from the
// FIFO. Both callback overflow and normal turns advance that same prefix.
struct Buffer {
    pending: VecDeque<Option<Sample>>,
    remaining: usize,
    devices: HashMap<usize, Held>,
}

impl Default for Buffer {
    fn default() -> Self {
        Self {
            pending: VecDeque::with_capacity(CAPACITY),
            remaining: 0,
            devices: HashMap::with_capacity(MAX_DEVICES),
        }
    }
}

impl Buffer {
    fn fence(&mut self) {
        self.remaining = self.pending.len();
    }

    fn push(&mut self, sample: Option<Sample>) {
        if self.pending.len() == CAPACITY {
            // Fold exactly one oldest sample into the baseline. Suppress the
            // entire overloaded burst, including the callback making room.
            let _ = self.advance();
            self.remaining = CAPACITY;
        }
        self.pending.push_back(sample);
    }

    fn advance(&mut self) -> Option<(u64, NavigationIntent)> {
        let sample = self.pending.pop_front()?;
        let buffered = self.remaining != 0;
        self.remaining = self.remaining.saturating_sub(1);
        let sample = sample?;
        let intent = self.intent(sample.id, sample.input)?;
        (!buffered).then_some((sample.ticks, intent))
    }

    fn intent(&mut self, id: usize, event: Input) -> Option<NavigationIntent> {
        match event {
            Input::Connected => {
                // Never evict another device's held controls to admit a match.
                if self.devices.len() < MAX_DEVICES {
                    self.devices.entry(id).or_default();
                }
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

#[derive(Default)]
pub(super) struct Gamepads {
    queue: Queue,
    active_since: Option<u64>,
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
        self.queue.borrow_mut().fence();
        self.active_since = since;
    }

    pub(super) fn turn(
        &mut self,
        app: &mut HostApp,
        mut changed: impl FnMut(&HostApp),
        retry: impl FnOnce(),
    ) -> bool {
        let count = self.queue.borrow().pending.len().min(BUDGET);
        for _ in 0..count {
            let Some((ticks, intent)) = self.queue.borrow_mut().advance() else {
                continue;
            };
            // A HID value can have been sampled while hidden but arrive
            // after activation. Compare in the source's own monotonic domain.
            if self.active_since.is_none_or(|t| ticks <= t) {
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
        if !self.queue.borrow().pending.is_empty() {
            retry();
        }
        false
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
            .push(Some(Sample { id, input, ticks }));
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
        pads.enqueue(0, Connected);
        pads.enqueue(0, Stick(-0.8));
        pads.enqueue(0, SOUTH);
        let mut changes = 0;
        assert!(!pads.flush(&mut app, |_| changes += 1));
        assert_eq!(changes, 2);
        assert_eq!(app.hud.overlay, OverlayState::Open);
    }

    #[test]
    fn duplicate_connection_keeps_held_controls() {
        let mut pads = Buffer::default();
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
        for _ in 0..BUDGET + 3 {
            pads.queue.borrow_mut().push(None);
        }
        for event in [SOUTH, RELEASE, SOUTH, Connected] {
            pads.enqueue(0, event);
        }
        pads.set_active(true);
        let mut retries = 0;
        assert!(!pads.turn(&mut app, unchanged, || retries += 1));
        assert_eq!(retries, 1);
        assert_eq!(pads.queue.borrow().remaining, 8);
        pads.set_active(true);
        pads.enqueue(0, SOUTH);
        assert!(!pads.flush(&mut app, unchanged));
        assert_eq!(pads.queue.borrow().remaining, 0);
        pads.enqueue(0, RELEASE);
        pads.enqueue(0, SOUTH);
        let mut changes = 0;
        assert!(pads.flush(&mut app, |_| changes += 1));
        assert_eq!(changes, 1);
    }

    #[test]
    fn exact_capacity_preserves_live_edges_until_the_first_overflow() {
        let mut app = quit();
        let mut pads = Gamepads::default();
        pads.set_active(true);
        pads.enqueue(0, Connected);
        for _ in 1..CAPACITY - 1 {
            pads.queue.borrow_mut().push(None);
        }
        pads.enqueue(0, SOUTH);
        for _ in 1..CAPACITY / BUDGET {
            assert!(!pads.turn(&mut app, unchanged, || {}));
        }
        let mut changes = 0;
        assert!(pads.flush(&mut app, |_| changes += 1));
        assert_eq!(changes, 1);
    }

    #[test]
    fn sustained_overload_suppresses_actions_and_recovers_after_release() {
        let mut app = quit();
        let mut pads = Gamepads::default();
        pads.set_active(true);
        pads.enqueue(0, Connected);
        let mut retries = 0;
        // Even the first live South in a burst must not escape on eviction.
        // Keep refilling faster than BeforeWaiting can consume, including
        // repeated matches, reversals, neutral and release.
        for _ in 0..4096 {
            for _ in 0..=CAPACITY / 8 {
                for input in [
                    SOUTH,
                    Connected,
                    Stick(0.9),
                    Hat(-1.0),
                    RELEASE,
                    Stick(-0.9),
                    Hat(0.0),
                    SOUTH,
                ] {
                    pads.enqueue(0, input);
                }
            }
            pads.set_active(true);
            assert!(!pads.turn(&mut app, unchanged, || retries += 1));
            let queue = pads.queue.borrow();
            assert_eq!(queue.pending.len(), CAPACITY - BUDGET);
            assert_eq!(queue.remaining, CAPACITY - BUDGET);
        }
        assert_eq!(retries, 4096);
        retries = 0;
        for _ in 1..CAPACITY / BUDGET {
            assert!(!pads.turn(&mut app, unchanged, || retries += 1));
        }
        assert_eq!(retries, CAPACITY / BUDGET - 2);
        assert!(pads.queue.borrow().pending.is_empty());
        for input in [SOUTH, Stick(-1.0), RELEASE, Stick(0.0)] {
            pads.enqueue(0, input);
        }
        assert!(!pads.flush(&mut app, unchanged));
        assert!(app.hud.quit_menu.is_selected(1));
        pads.enqueue(0, SOUTH);
        let mut changes = 0;
        assert!(pads.flush(&mut app, |_| changes += 1));
        assert_eq!(changes, 1);
    }

    #[test]
    fn overflow_preserves_lifecycle_and_releases_in_both_parts_of_the_fifo() {
        let mut app = quit();
        let mut pads = Gamepads::default();
        let down = Press(Button::DPadDown);
        for id in 0..5 {
            pads.enqueue(id, Connected);
            pads.enqueue(id, down);
        }
        pads.set_active(true);
        assert!(!pads.flush(&mut app, unchanged));

        // Evict these in order, one per incoming sample. A missed removal
        // would either leak a held button or allow input from a stale ID.
        let evicted = [
            (0, Release(Button::DPadDown)),
            (1, Disconnected),
            (2, Connected),
            (3, Disconnected),
            (3, Connected),
            (5, Connected),
            (5, Hat(1.0)),
        ];
        for (id, input) in evicted {
            pads.enqueue(id, input);
        }
        for _ in evicted.len()..CAPACITY {
            pads.queue.borrow_mut().push(None);
        }
        assert_eq!(pads.queue.borrow().remaining, 0);
        let retained = [
            (1, SOUTH),
            (2, down),
            (4, Release(Button::DPadDown)),
            (5, Connected),
            (6, Connected),
            (6, SOUTH),
            (6, Disconnected),
        ];
        for (id, input) in retained {
            pads.enqueue(id, input);
        }
        assert_eq!(pads.queue.borrow().remaining, CAPACITY);
        for _ in 0..CAPACITY / BUDGET {
            assert!(!pads.turn(&mut app, unchanged, || {}));
        }
        for (id, input) in [(1, Stick(0.9)), (2, down), (5, Hat(1.0)), (6, down)] {
            pads.enqueue(id, input);
        }
        assert!(!pads.flush(&mut app, unchanged));
        // Release, reconnect, release and new match each allow one step.
        for id in [0, 3, 4, 5] {
            pads.enqueue(id, down);
            pads.enqueue(id, down);
            let mut changes = 0;
            assert!(!pads.flush(&mut app, |_| changes += 1));
            assert_eq!(changes, 1, "device {id}");
        }
    }

    #[test]
    fn refocus_during_overflow_replaces_the_boundary_and_keeps_native_ticks() {
        let mut app = quit();
        let mut pads = Gamepads::default();
        pads.activate(Some(10));
        pads.enqueue(0, Connected);
        for _ in 0..CAPACITY {
            pads.queue.borrow_mut().push(None);
        }
        assert!(!pads.turn(&mut app, unchanged, || {}));
        pads.set_active(false);
        pads.enqueue(0, SOUTH);
        pads.activate(Some(20));
        // A fresh release appended behind the new prefix must still rearm.
        // A delayed press at the boundary only updates the baseline.
        pads.sample(0, RELEASE, 21);
        pads.sample(0, SOUTH, 20);
        for _ in 1..CAPACITY / BUDGET {
            assert!(!pads.turn(&mut app, unchanged, || {}));
        }
        assert_eq!(pads.queue.borrow().remaining, 1);
        pads.sample(0, SOUTH, 22);
        assert!(!pads.flush(&mut app, unchanged));
        pads.sample(0, RELEASE, 23);
        pads.sample(0, SOUTH, 24);
        assert!(pads.flush(&mut app, |_| {}));
    }

    #[test]
    fn device_limit_never_evicts_held_state_or_admits_unmatched_samples() {
        let mut buffer = Buffer::default();
        for id in 0..MAX_DEVICES {
            assert_eq!(buffer.intent(id, Connected), None);
        }
        assert_eq!(buffer.intent(0, SOUTH), Some(NavigationIntent::Activate));
        for id in MAX_DEVICES..MAX_DEVICES * 4 {
            assert_eq!(buffer.intent(id, Connected), None);
            assert_eq!(buffer.intent(id, SOUTH), None);
        }
        assert_eq!(buffer.devices.len(), MAX_DEVICES);
        assert_eq!(buffer.intent(0, Connected), None);
        assert_eq!(buffer.intent(0, SOUTH), None);
        assert_eq!(buffer.intent(1, Disconnected), None);
        assert_eq!(buffer.intent(MAX_DEVICES, SOUTH), None);
        assert_eq!(buffer.intent(MAX_DEVICES, Connected), None);
        assert_eq!(
            buffer.intent(MAX_DEVICES, SOUTH),
            Some(NavigationIntent::Activate)
        );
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
        assert_eq!(pads.queue.borrow().remaining, CAPACITY);
        let mut retries = 0;
        for turns_left in (0..CAPACITY / BUDGET).rev() {
            assert!(!pads.turn(&mut app, unchanged, || retries += 1));
            let queue = pads.queue.borrow();
            assert_eq!(queue.remaining, turns_left * BUDGET);
            assert_eq!(queue.pending.len(), queue.remaining);
        }
        assert_eq!(retries, CAPACITY / BUDGET - 1);
        retries = 0;
        // Live and inactive turns use the same budget. Losing focus during
        // catch-up fences the entire outstanding prefix again.
        for _ in 0..BUDGET * 3 {
            pads.enqueue(0, RELEASE);
        }
        pads.enqueue(0, SOUTH);
        assert!(!pads.turn(&mut app, unchanged, || retries += 1));
        assert_eq!(pads.queue.borrow().pending.len(), 2 * BUDGET + 1);
        pads.set_active(false);
        assert!(!pads.turn(&mut app, unchanged, || retries += 1));
        pads.set_active(true);
        assert_eq!(pads.queue.borrow().remaining, BUDGET + 1);
        assert!(!pads.turn(&mut app, unchanged, || retries += 1));
        pads.set_active(false);
        pads.enqueue(0, RELEASE);
        pads.enqueue(0, SOUTH);
        pads.set_active(true);
        assert!(!pads.flush(&mut app, unchanged));
        assert_eq!(retries, 3);
        pads.enqueue(0, RELEASE);
        pads.enqueue(0, SOUTH);
        pads.enqueue(0, RELEASE);
        assert!(pads.turn(&mut app, |_| {}, || panic!("retry after exit")));
        assert_eq!(pads.queue.borrow().pending.len(), 1);
    }
}
