//! Synthetic gilrs events at the production polling boundary, without a device.
use super::*;
use gilrs::{Axis, Button, EventType};

fn code() -> gilrs::ev::Code {
    // Public, platform-native opaque code; the adapter binds logical buttons and
    // axes, never the code. No fabricated GamepadId, unsafe or serde is needed.
    Button::South.to_nec().expect("native South code")
}

fn press(button: Button) -> EventType {
    EventType::ButtonPressed(button, code())
}

fn axis(value: f32) -> EventType {
    EventType::AxisChanged(Axis::LeftStickY, value, code())
}

fn send(app: &mut HostApp, id: usize, event: EventType) {
    assert!(!app.handle_gamepad_event(id, event, app.tooltip_updated_at));
}

#[test]
fn gilrs_event_policy_and_device_lifecycle() {
    let mut app = HostApp::new();
    send(&mut app, 0, press(Button::Start));
    for event in [
        EventType::ButtonRepeated(Button::South, code()),
        EventType::ButtonReleased(Button::South, code()),
        EventType::ButtonChanged(Button::South, 1.0, code()),
        press(Button::North),
        press(Button::DPadLeft),
        press(Button::DPadRight),
        EventType::AxisChanged(Axis::LeftStickX, -1.0, code()),
        EventType::AxisChanged(Axis::RightStickY, -1.0, code()),
        EventType::AxisChanged(Axis::DPadY, -1.0, code()),
        EventType::Connected,
        EventType::Dropped,
        EventType::ForceFeedbackEffectCompleted,
    ] {
        send(&mut app, 0, event);
        assert_eq!(app.hud.overlay, OverlayState::Open);
        assert!(app.hud.menu.is_selected(0));
        assert!(app.sticks.is_empty());
    }
    send(&mut app, 0, axis(-0.59));
    assert!(app.hud.menu.is_selected(0));
    send(&mut app, 0, axis(-0.6));
    assert!(app.hud.menu.is_selected(SETTINGS_ROW));
    for value in [-1.0, -0.4, -0.59] {
        send(&mut app, 0, axis(value));
        assert!(app.hud.menu.is_selected(SETTINGS_ROW));
    }
    send(&mut app, 1, axis(-0.6));
    assert!(app.hud.menu.is_selected(COLLECTION_ROW));
    send(&mut app, 0, EventType::Disconnected);
    assert!(!app.sticks.contains_key(&0));
    assert!(app.sticks.contains_key(&1));
    send(&mut app, 1, axis(-1.0));
    assert!(app.hud.menu.is_selected(COLLECTION_ROW));
    send(&mut app, 0, EventType::Connected);
    send(&mut app, 0, axis(-0.6));
    assert!(app.hud.menu.is_selected(CALL_SIGN_ROW));
    send(&mut app, 0, axis(0.6)); // Direction reversal without neutral.
    assert!(app.hud.menu.is_selected(COLLECTION_ROW));
    send(&mut app, 0, axis(0.3));
    send(&mut app, 0, axis(0.6));
    assert!(app.hud.menu.is_selected(SETTINGS_ROW));
    for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        send(&mut app, 0, axis(invalid));
        assert!(app.hud.menu.is_selected(SETTINGS_ROW));
    }
    send(&mut app, 0, axis(0.6));
    assert!(app.hud.menu.is_selected(0));
    app.on_focus_lost();
    assert!(app.sticks.is_empty());
    for event in [axis(-1.0), press(Button::South), press(Button::East)] {
        send(&mut app, 0, event);
        assert!(app.hud.menu.is_selected(0));
        assert_eq!(app.hud.overlay, OverlayState::Open);
        assert!(app.sticks.is_empty());
    }
    app.window_focused = true;
    send(&mut app, 0, axis(-1.0));
    assert!(app.hud.menu.is_selected(SETTINGS_ROW));
    send(&mut app, 0, press(Button::DPadUp));
    assert!(app.hud.menu.is_selected(0));
    send(&mut app, 0, press(Button::DPadDown));
    assert!(app.hud.menu.is_selected(SETTINGS_ROW));
}

/// Representative existing scene bound to actual button/axis event dispatch.
/// The same observations are used by the CPU and opt-in Metal readback tests.
pub(super) fn journey(mut observe: impl FnMut(&HostApp, &str)) {
    let mut app = HostApp::new();
    app.viewport = Size::new(1280.0, 800.0);
    for button in [
        Button::Start,
        Button::DPadDown,
        Button::DPadDown,
        Button::South,
    ] {
        send(&mut app, 0, press(button));
    }
    assert_focus(&app, 0, false);
    observe(&app, "01-top");
    for index in 1..=14 {
        send(&mut app, 0, axis(0.0));
        send(&mut app, 0, axis(-0.7));
        send(&mut app, 0, axis(-1.0)); // Held tilt must not step twice.
        assert_focus(&app, index, false);
    }
    let rect = field_guide_rect(app.viewport, &app.theme);
    let offset = app.hud.field_guide.scroll_for(rect).offset();
    assert!(offset > FieldGuide::list_rect(rect).size.height);
    observe(&app, "02-scrolled");
    send(&mut app, 0, press(Button::South));
    send(
        &mut app,
        0,
        EventType::ButtonRepeated(Button::South, code()),
    );
    send(
        &mut app,
        0,
        EventType::ButtonReleased(Button::South, code()),
    );
    assert_focus(&app, 14, true);
    observe(&app, "03-detail");
    send(&mut app, 0, press(Button::East));
    assert_focus(&app, 14, false);
    assert_eq!(app.hud.field_guide.scroll_for(rect).offset(), offset);
    observe(&app, "04-canceled");
    send(&mut app, 0, press(Button::South));
    send(&mut app, 0, press(Button::South)); // Confirm the detail's Back.
    assert_focus(&app, 14, false);
    observe(&app, "05-confirmed-back");
    app.hud.composed.open(); // Existing keyboard-opened fixture, not a new route.
    send(&mut app, 0, press(Button::South));
    assert!(!app.hud.composed.is_open());
    assert_focus(&app, 14, false);
    app.on_focus_lost();
    for event in [axis(-1.0), press(Button::South), press(Button::Start)] {
        send(&mut app, 0, event);
        assert_focus(&app, 14, false);
    }
    app.window_focused = true;
    observe(&app, "06-refocused");
    send(&mut app, 0, axis(-1.0)); // Blur cleared held direction.
    assert_focus(&app, 15, false);
    send(&mut app, 0, axis(1.0));
    assert_focus(&app, 14, false);
    send(&mut app, 0, press(Button::Start));
    assert_eq!(app.hud.overlay, OverlayState::Open);
    assert!(app.hud.menu.is_selected(COLLECTION_ROW));
    for button in [
        Button::DPadDown,
        Button::DPadDown,
        Button::South,
        Button::South,
    ] {
        send(&mut app, 0, press(button));
    }
    assert_eq!(app.hud.overlay, OverlayState::Open); // Default Cancel confirmed.
    assert!(app.hud.menu.is_selected(QUIT_ROW));
    send(&mut app, 0, press(Button::South));
    send(&mut app, 0, press(Button::DPadDown));
    assert!(app.handle_gamepad_event(0, press(Button::South), app.tooltip_updated_at));
}

#[test]
fn gilrs_events_drive_existing_focus_confirm_cancel_journey() {
    journey(|_, _| {});
}

#[test]
#[ignore = "controller discovery only; does not exercise physical input"]
fn gilrs_controller_inventory() {
    match gilrs::Gilrs::new() {
        Ok(input) => println!(
            "controller_inventory connected={} physical_input_exercised=false",
            input.gamepads().count()
        ),
        Err(error) => {
            println!("controller_inventory unavailable={error} physical_input_exercised=false")
        }
    }
}
