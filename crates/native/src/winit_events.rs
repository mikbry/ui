//! What a window of winit reports, in the neutral words of
//! [`mikui_core::platform::window_event`]. Whoever reads a window of mikui
//! reads those; only this module names both.

use std::hash::{Hash, Hasher};

use mikui_core::platform::window_event as neutral;
use winit::{dpi, event, keyboard, window};

/// The neutral form of `event`; [`Unnamed`](neutral::WindowEvent::Unnamed)
/// when it has none.
pub fn window_event(event: &event::WindowEvent) -> neutral::WindowEvent {
    use event::WindowEvent as Winit;
    use neutral::WindowEvent as Neutral;
    match event {
        Winit::CloseRequested => Neutral::CloseRequested,
        Winit::Destroyed => Neutral::Destroyed,
        Winit::Occluded(occluded) => Neutral::Occluded(*occluded),
        Winit::ThemeChanged(theme) => Neutral::ThemeChanged(self::theme(*theme)),
        Winit::Resized(size) => Neutral::Resized(physical_size(*size)),
        Winit::ScaleFactorChanged { scale_factor, .. } => Neutral::ScaleFactorChanged {
            scale_factor: *scale_factor,
        },
        Winit::CursorMoved {
            device_id,
            position,
        } => Neutral::CursorMoved {
            device_id: self::device_id(*device_id),
            position: physical_position(*position),
        },
        Winit::CursorLeft { device_id } => Neutral::CursorLeft {
            device_id: self::device_id(*device_id),
        },
        Winit::Focused(focused) => Neutral::Focused(*focused),
        Winit::MouseWheel {
            device_id,
            delta,
            phase,
        } => Neutral::MouseWheel {
            device_id: self::device_id(*device_id),
            delta: scroll_delta(*delta),
            phase: touch_phase(*phase),
        },
        Winit::Ime(ime) => Neutral::Ime(self::ime(ime)),
        Winit::ModifiersChanged(modifiers) => {
            Neutral::ModifiersChanged(modifiers_state(modifiers.state()).into())
        }
        Winit::KeyboardInput {
            device_id,
            event,
            is_synthetic,
        } => Neutral::KeyboardInput {
            device_id: self::device_id(*device_id),
            event: key_event(event),
            is_synthetic: *is_synthetic,
        },
        Winit::MouseInput {
            device_id,
            state,
            button,
        } => Neutral::MouseInput {
            device_id: self::device_id(*device_id),
            state: element_state(*state),
            button: mouse_button(*button),
        },
        Winit::RedrawRequested => Neutral::RedrawRequested,
        Winit::Touch(touch) => Neutral::Touch(self::touch(touch)),
        _ => Neutral::Unnamed,
    }
}

/// The neutral form of what winit reports of a device: that it came, that
/// it went, or raw input, which is not carried.
pub fn device_event(event: &event::DeviceEvent) -> neutral::DeviceEvent {
    match event {
        event::DeviceEvent::Added => neutral::DeviceEvent::Added,
        event::DeviceEvent::Removed => neutral::DeviceEvent::Removed,
        _ => neutral::DeviceEvent::Input,
    }
}

/// winit's device ids are opaque: equal ones give equal neutral ones.
pub fn device_id(id: event::DeviceId) -> neutral::DeviceId {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    id.hash(&mut hasher);
    neutral::DeviceId::new(hasher.finish())
}

pub fn theme(theme: window::Theme) -> neutral::Theme {
    match theme {
        window::Theme::Light => neutral::Theme::Light,
        window::Theme::Dark => neutral::Theme::Dark,
    }
}

pub fn physical_size<P>(size: dpi::PhysicalSize<P>) -> neutral::PhysicalSize<P> {
    neutral::PhysicalSize::new(size.width, size.height)
}

pub fn physical_position<P>(position: dpi::PhysicalPosition<P>) -> neutral::PhysicalPosition<P> {
    neutral::PhysicalPosition::new(position.x, position.y)
}

pub fn element_state(state: event::ElementState) -> neutral::ElementState {
    match state {
        event::ElementState::Pressed => neutral::ElementState::Pressed,
        event::ElementState::Released => neutral::ElementState::Released,
    }
}

pub fn mouse_button(button: event::MouseButton) -> neutral::MouseButton {
    match button {
        event::MouseButton::Left => neutral::MouseButton::Left,
        event::MouseButton::Right => neutral::MouseButton::Right,
        event::MouseButton::Middle => neutral::MouseButton::Middle,
        event::MouseButton::Back => neutral::MouseButton::Back,
        event::MouseButton::Forward => neutral::MouseButton::Forward,
        event::MouseButton::Other(button) => neutral::MouseButton::Other(button),
    }
}

pub fn scroll_delta(delta: event::MouseScrollDelta) -> neutral::MouseScrollDelta {
    match delta {
        event::MouseScrollDelta::LineDelta(x, y) => neutral::MouseScrollDelta::LineDelta(x, y),
        event::MouseScrollDelta::PixelDelta(by) => {
            neutral::MouseScrollDelta::PixelDelta(physical_position(by))
        }
    }
}

pub fn touch_phase(phase: event::TouchPhase) -> neutral::TouchPhase {
    match phase {
        event::TouchPhase::Started => neutral::TouchPhase::Started,
        event::TouchPhase::Moved => neutral::TouchPhase::Moved,
        event::TouchPhase::Ended => neutral::TouchPhase::Ended,
        event::TouchPhase::Cancelled => neutral::TouchPhase::Cancelled,
    }
}

pub fn force(force: event::Force) -> neutral::Force {
    match force {
        event::Force::Calibrated {
            force,
            max_possible_force,
            altitude_angle,
        } => neutral::Force::Calibrated {
            force,
            max_possible_force,
            altitude_angle,
        },
        event::Force::Normalized(force) => neutral::Force::Normalized(force),
    }
}

pub fn touch(touch: &event::Touch) -> neutral::Touch {
    neutral::Touch {
        device_id: device_id(touch.device_id),
        phase: touch_phase(touch.phase),
        location: physical_position(touch.location),
        force: touch.force.map(force),
        id: touch.id,
    }
}

pub fn ime(ime: &event::Ime) -> neutral::Ime {
    match ime {
        event::Ime::Enabled => neutral::Ime::Enabled,
        event::Ime::Preedit(text, range) => neutral::Ime::Preedit(text.clone(), *range),
        event::Ime::Commit(text) => neutral::Ime::Commit(text.clone()),
        event::Ime::Disabled => neutral::Ime::Disabled,
    }
}

pub fn modifiers_state(state: keyboard::ModifiersState) -> neutral::ModifiersState {
    let mut neutral = neutral::ModifiersState::empty();
    for (held, modifier) in [
        (state.shift_key(), neutral::ModifiersState::SHIFT),
        (state.control_key(), neutral::ModifiersState::CONTROL),
        (state.alt_key(), neutral::ModifiersState::ALT),
        (state.super_key(), neutral::ModifiersState::SUPER),
    ] {
        if held {
            neutral |= modifier;
        }
    }
    neutral
}

macro_rules! key_codes {
    ($($name:ident),* $(,)?) => {
        /// The neutral code of the same name. `None` for one that a later
        /// winit adds.
        pub fn key_code(code: keyboard::KeyCode) -> Option<neutral::KeyCode> {
            Some(match code {
                $(keyboard::KeyCode::$name => neutral::KeyCode::$name,)*
                _ => return None,
            })
        }
    };
}
mikui_core::__key_codes!(key_codes);

macro_rules! named_keys {
    ($($name:ident),* $(,)?) => {
        /// The neutral key of the same name. `None` for one that a later
        /// winit adds.
        pub fn named_key(key: keyboard::NamedKey) -> Option<neutral::NamedKey> {
            Some(match key {
                $(keyboard::NamedKey::$name => neutral::NamedKey::$name,)*
                _ => return None,
            })
        }
    };
}
mikui_core::__named_keys!(named_keys);

pub fn native_key_code(code: keyboard::NativeKeyCode) -> neutral::NativeKeyCode {
    match code {
        keyboard::NativeKeyCode::Unidentified => neutral::NativeKeyCode::Unidentified,
        keyboard::NativeKeyCode::Android(code) => neutral::NativeKeyCode::Android(code),
        keyboard::NativeKeyCode::MacOS(code) => neutral::NativeKeyCode::MacOS(code),
        keyboard::NativeKeyCode::Windows(code) => neutral::NativeKeyCode::Windows(code),
        keyboard::NativeKeyCode::Xkb(code) => neutral::NativeKeyCode::Xkb(code),
    }
}

pub fn physical_key(key: keyboard::PhysicalKey) -> neutral::PhysicalKey {
    match key {
        keyboard::PhysicalKey::Code(code) => key_code(code).map_or(
            neutral::PhysicalKey::Unidentified(neutral::NativeKeyCode::Unidentified),
            neutral::PhysicalKey::Code,
        ),
        keyboard::PhysicalKey::Unidentified(code) => {
            neutral::PhysicalKey::Unidentified(native_key_code(code))
        }
    }
}

pub fn native_key(key: &keyboard::NativeKey) -> neutral::NativeKey {
    match key {
        keyboard::NativeKey::Unidentified => neutral::NativeKey::Unidentified,
        keyboard::NativeKey::Android(key) => neutral::NativeKey::Android(*key),
        keyboard::NativeKey::MacOS(key) => neutral::NativeKey::MacOS(*key),
        keyboard::NativeKey::Windows(key) => neutral::NativeKey::Windows(*key),
        keyboard::NativeKey::Xkb(key) => neutral::NativeKey::Xkb(*key),
        keyboard::NativeKey::Web(key) => neutral::NativeKey::Web(key.to_string()),
    }
}

pub fn key(key: &keyboard::Key) -> neutral::Key {
    match key {
        keyboard::Key::Named(named) => named_key(*named).map_or(
            neutral::Key::Unidentified(neutral::NativeKey::Unidentified),
            neutral::Key::Named,
        ),
        keyboard::Key::Character(text) => neutral::Key::Character(text.to_string()),
        keyboard::Key::Unidentified(native) => neutral::Key::Unidentified(native_key(native)),
        keyboard::Key::Dead(character) => neutral::Key::Dead(*character),
    }
}

pub fn key_location(location: keyboard::KeyLocation) -> neutral::KeyLocation {
    match location {
        keyboard::KeyLocation::Standard => neutral::KeyLocation::Standard,
        keyboard::KeyLocation::Left => neutral::KeyLocation::Left,
        keyboard::KeyLocation::Right => neutral::KeyLocation::Right,
        keyboard::KeyLocation::Numpad => neutral::KeyLocation::Numpad,
    }
}

pub fn key_event(event: &event::KeyEvent) -> neutral::KeyEvent {
    neutral::KeyEvent {
        physical_key: physical_key(event.physical_key),
        logical_key: key(&event.logical_key),
        text: event.text.as_ref().map(ToString::to_string),
        location: key_location(event.location),
        state: element_state(event.state),
        repeat: event.repeat,
    }
}
