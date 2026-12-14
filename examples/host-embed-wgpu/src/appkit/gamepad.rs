//! Gilrs can keep queuing input while the hidden window has no draw turns.
use super::*;
use gilrs::{Axis, Button, EventType};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
struct Held {
    buttons: HashSet<Button>,
    stick: controller::VerticalStick,
}

#[derive(Default)]
pub(super) struct Gamepads {
    active: bool,
    // An unseen ID may already be connected at startup. After a disconnect,
    // wait for Connected before accepting input on that ID again.
    devices: HashMap<usize, Option<Held>>,
}

pub(super) fn next_event(app: &mut HostApp) -> Option<(usize, EventType)> {
    let event = app.gamepad.as_mut()?.next_event()?;
    Some((event.id.into(), event.event))
}

impl Gamepads {
    pub(super) fn set_active(
        &mut self,
        active: bool,
        mut next: impl FnMut() -> Option<(usize, EventType)>,
    ) {
        // Drain on the transition itself, even if there were no hidden draw
        // turns. Only events after the first empty poll can navigate. Repeated
        // active callbacks must leave live input for BeforeWaiting.
        if active && !self.active {
            while let Some((id, event)) = next() {
                self.intent(id, event);
            }
        }
        self.active = active;
    }

    // Invalidate per edge, even if a later edge undoes the change before draw.
    pub(super) fn dispatch(
        &mut self,
        app: &mut HostApp,
        id: usize,
        event: EventType,
        changed: impl FnOnce(&HostApp),
    ) -> bool {
        let Some(intent) = self.intent(id, event) else {
            return false;
        };
        let before = overlay::menu_state(app);
        let exit = app.handle_intent(intent, Instant::now());
        if exit || before != overlay::menu_state(app) {
            changed(app);
        }
        exit
    }

    fn intent(&mut self, id: usize, event: EventType) -> Option<NavigationIntent> {
        let device = self
            .devices
            .entry(id)
            .or_insert_with(|| Some(Held::default()));
        match event {
            EventType::Disconnected => {
                *device = None;
                return None;
            }
            EventType::Connected => {
                // On macOS, gilrs-core queues lifecycle and input callbacks
                // on one FIFO. The next sample belongs to this connection
                // even if its wall timestamp precedes the Connected event.
                *device = Some(Held::default());
                return None;
            }
            _ => {}
        }
        let held = device.as_mut()?;

        // Even old samples from this device establish the physical baseline.
        // A held control must not produce a second edge when we become key.
        let intent = match event {
            EventType::ButtonPressed(button, _) => {
                let intent = controller::button_intent(button)?;
                held.buttons.insert(button).then_some(intent)
            }
            EventType::ButtonReleased(button, _) => {
                held.buttons.remove(&button);
                None
            }
            EventType::AxisChanged(Axis::LeftStickY, value, _) => held.stick.update(value),
            _ => None,
        };
        intent.filter(|_| self.active)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buffered_south_cannot_confirm_quit_after_clock_rollback() {
        let mut app = HostApp::new();
        app.hud.overlay = OverlayState::QuitConfirm;
        app.hud.quit_menu.select_index(1);
        let mut pads = Gamepads::default();
        let code = Button::South.to_nec().unwrap();
        let press = EventType::ButtonPressed(Button::South, code);
        let release = EventType::ButtonReleased(Button::South, code);
        let tilt = |y| EventType::AxisChanged(Axis::LeftStickY, y, code);

        pads.set_active(true, || None);
        app.on_focus_lost();
        pads.set_active(false, || None);
        assert_eq!(pads.intent(0, tilt(-0.9)), None);

        // No more polls until refocus. South at wall time 12 used to pass
        // the cutoff when the clock rolled back to 11 before we became key.
        let mut queued = [press, release, tilt(0.9), press].into_iter();
        app.window_focused = true;
        pads.set_active(true, || queued.next().map(|event| (0, event)));
        assert_eq!(queued.next(), None);

        // A repeated active callback must not consume new samples. The
        // hidden press and reversal are still held until release/neutral.
        pads.set_active(true, || panic!("already active"));
        for event in [press, tilt(1.0), release, tilt(0.0)] {
            assert!(!pads.dispatch(&mut app, 0, event, |_| panic!("unexpected change")));
        }
        assert_eq!(app.hud.overlay, OverlayState::QuitConfirm);
        assert!(app.hud.quit_menu.is_selected(1));
        let mut invalidated = false;
        assert!(pads.dispatch(&mut app, 0, press, |_| invalidated = true));
        assert!(invalidated);
    }

    #[test]
    fn live_edges_after_rollback_can_precede_the_connection_wall_time() {
        let mut pads = Gamepads::default();
        let code = Button::South.to_nec().unwrap();
        let press = EventType::ButtonPressed(Button::South, code);
        let release = EventType::ButtonReleased(Button::South, code);
        let tilt = |y| EventType::AxisChanged(Axis::LeftStickY, y, code);

        // Connected at 20, then the clock rolls back. The hidden press and
        // tilt at 10 and live releases and presses at 11 all follow Connected
        // in the FIFO. None can be discarded as belonging to an older device.
        let mut queued = [EventType::Connected, press, tilt(-0.9)].into_iter();
        pads.set_active(true, || queued.next().map(|event| (0, event)));
        assert_eq!(pads.intent(0, press), None);
        assert_eq!(pads.intent(0, tilt(-1.0)), None);
        assert_eq!(pads.intent(0, release), None);
        assert_eq!(pads.intent(0, tilt(0.0)), None);
        assert_eq!(pads.intent(0, press), Some(NavigationIntent::Activate));
        assert_eq!(pads.intent(0, tilt(-0.9)), Some(NavigationIntent::Next));
    }

    #[test]
    fn disconnect_rearms_only_that_device_even_while_inactive() {
        let mut pads = Gamepads::default();
        let code = Button::South.to_nec().unwrap();
        let press = EventType::ButtonPressed(Button::South, code);
        let tilt = EventType::AxisChanged(Axis::LeftStickY, -0.8, code);
        for id in [0, 1] {
            for event in [press, tilt] {
                assert_eq!(pads.intent(id, event), None);
            }
        }
        let mut queued = [EventType::Disconnected, press].into_iter();
        pads.set_active(true, || queued.next().map(|event| (0, event)));
        assert_eq!(pads.intent(0, press), None);
        assert_eq!(pads.intent(0, tilt), None);
        assert_eq!(pads.intent(0, EventType::Connected), None);
        assert_eq!(pads.intent(1, press), None);
        assert_eq!(pads.intent(1, tilt), None);
        assert_eq!(pads.intent(0, press), Some(NavigationIntent::Activate));
        assert_eq!(pads.intent(0, tilt), Some(NavigationIntent::Next));
    }
}
