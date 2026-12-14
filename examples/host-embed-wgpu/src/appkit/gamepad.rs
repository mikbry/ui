//! Gilrs can keep queuing input while the hidden window has no draw turns.
use super::*;
use gilrs::{Axis, Button, EventType};
use std::collections::{HashMap, HashSet};
use std::time::SystemTime;

#[derive(Default)]
struct Held {
    connected_at: Option<SystemTime>,
    buttons: HashSet<Button>,
    stick: controller::VerticalStick,
}

#[derive(Default)]
pub(super) struct Gamepads {
    active_since: Option<SystemTime>,
    // An unseen ID may already be connected at startup. After a disconnect,
    // wait for Connected before accepting input on that ID again.
    devices: HashMap<usize, Option<Held>>,
}

impl Gamepads {
    pub(super) fn set_active(&mut self, active: bool, now: SystemTime) {
        if active {
            self.active_since.get_or_insert(now);
        } else {
            self.active_since = None;
        }
    }

    // Invalidate per edge, even if a later edge undoes the change before draw.
    pub(super) fn dispatch(
        &mut self,
        app: &mut HostApp,
        id: usize,
        event: EventType,
        emitted: SystemTime,
        changed: impl FnOnce(&HostApp),
    ) -> bool {
        let Some(intent) = self.intent(id, event, emitted) else {
            return false;
        };
        let before = overlay::menu_state(app);
        let exit = app.handle_intent(intent, Instant::now());
        if exit || before != overlay::menu_state(app) {
            changed(app);
        }
        exit
    }

    fn intent(
        &mut self,
        id: usize,
        event: EventType,
        emitted: SystemTime,
    ) -> Option<NavigationIntent> {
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
                *device = Some(Held {
                    connected_at: Some(emitted),
                    ..Held::default()
                });
                return None;
            }
            _ => {}
        }
        let held = device.as_mut()?;
        if held.connected_at.is_some_and(|start| emitted < start) {
            return None;
        }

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
        intent.filter(|_| self.active_since.is_some_and(|start| emitted > start))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::UNIX_EPOCH;

    #[test]
    fn buffered_south_cannot_confirm_quit_after_refocus() {
        let mut app = HostApp::new();
        app.hud.overlay = OverlayState::QuitConfirm;
        app.hud.quit_menu.select_index(1);
        let mut pads = Gamepads::default();
        let code = Button::South.to_nec().unwrap();
        let press = EventType::ButtonPressed(Button::South, code);
        let release = EventType::ButtonReleased(Button::South, code);
        let tilt = |y| EventType::AxisChanged(Axis::LeftStickY, y, code);
        let time = |s| UNIX_EPOCH + Duration::from_secs(s);

        pads.set_active(true, time(1));
        app.on_focus_lost();
        pads.set_active(false, time(2));
        assert_eq!(pads.intent(0, tilt(-0.9), time(3)), None);

        // No more polls until the key window is visible again. Gilrs still
        // reports the time of the hidden press, not the time we read it.
        app.window_focused = true;
        pads.set_active(true, time(6));
        for (event, at) in [
            (press, 4),
            (tilt(0.9), 5),
            (press, 7),
            (tilt(1.0), 8),
            (release, 9),
        ] {
            assert!(!pads.dispatch(&mut app, 0, event, time(at), |_| panic!(
                "unexpected change"
            )));
        }
        assert!(app.hud.quit_menu.is_selected(1));
        pads.set_active(true, time(11));
        assert!(pads.dispatch(&mut app, 0, press, time(10), |_| {}));
    }

    #[test]
    fn disconnect_rearms_only_that_device_even_while_inactive() {
        let mut pads = Gamepads::default();
        let code = Button::South.to_nec().unwrap();
        let press = EventType::ButtonPressed(Button::South, code);
        let tilt = EventType::AxisChanged(Axis::LeftStickY, -0.8, code);
        for id in [0, 1] {
            for event in [press, tilt] {
                assert_eq!(pads.intent(id, event, UNIX_EPOCH), None);
            }
        }
        assert_eq!(pads.intent(0, EventType::Disconnected, UNIX_EPOCH), None);
        pads.set_active(true, UNIX_EPOCH);
        let stale = UNIX_EPOCH + Duration::from_secs(1);
        assert_eq!(pads.intent(0, press, stale), None);
        let connected = UNIX_EPOCH + Duration::from_secs(2);
        assert_eq!(pads.intent(0, EventType::Connected, connected), None);
        assert_eq!(pads.intent(0, press, stale), None);
        let now = UNIX_EPOCH + Duration::from_secs(3);
        assert_eq!(pads.intent(1, press, now), None);
        assert_eq!(pads.intent(1, tilt, now), None);
        assert_eq!(pads.intent(0, press, now), Some(NavigationIntent::Activate));
        assert_eq!(pads.intent(0, tilt, now), Some(NavigationIntent::Next));
    }
}
