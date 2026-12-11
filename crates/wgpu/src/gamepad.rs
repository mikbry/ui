//! Gamepad input source for scroll targets (#347).
//!
//! [`GamepadSource`] is the small polling abstraction `WgpuApp` reads once
//! per tick: a snapshot of the sampled stick axis plus the number of d-pad
//! up/down presses since the last poll. The pure math that turns that
//! snapshot into a scroll offset lives in [`apply_to_scroll_state`], which
//! reuses [`ScrollState::apply_stick`] (continuous stick) and
//! [`ScrollState::scroll_lines`] (d-pad press-to-step) — the same primitives
//! the wheel/keyboard paths already use.
//!
//! The default real source, `GilrsSource`, is behind the `gamepad` cargo
//! feature (native targets only) and wraps the `gilrs` crate.

use crate::scroll::ScrollState;

/// Stick deflection at or below this magnitude is ignored.
pub const STICK_DEADZONE: f32 = 0.15;
/// Scroll speed at full stick deflection, in logical pixels per second.
pub const STICK_MAX_SPEED_PX_PER_SEC: f32 = 900.0;

/// One poll's worth of gamepad scroll input.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct GamepadScrollInput {
    /// Vertical stick value in `[-1.0, 1.0]`, positive = scroll down
    /// (toward the end of the content).
    pub stick_axis: f32,
    /// d-pad presses since the previous poll: `+1` per Down press, `-1`
    /// per Up press (net).
    pub dpad_steps: i32,
}

impl GamepadScrollInput {
    /// Whether the stick is held outside the deadzone (the caller must keep
    /// ticking while this is true, since no further event will arrive for a
    /// held stick).
    pub fn stick_active(&self) -> bool {
        self.stick_axis.abs() > STICK_DEADZONE
    }

    /// Whether this snapshot would change any scroll position at all.
    pub fn is_idle(&self) -> bool {
        !self.stick_active() && self.dpad_steps == 0
    }
}

/// A pollable gamepad. Implementations drain pending device events on each
/// call and report the current stick value plus d-pad presses since the
/// previous call.
pub trait GamepadSource {
    fn poll(&mut self) -> GamepadScrollInput;
}

/// Apply one poll to `state`: d-pad presses step by `line_len` pixels each,
/// the stick scrolls continuously scaled by `dt_secs`.
pub fn apply_to_scroll_state(
    state: &mut ScrollState,
    input: GamepadScrollInput,
    dt_secs: f32,
    line_len: f32,
) {
    if input.dpad_steps != 0 {
        state.scroll_lines(input.dpad_steps, line_len);
    }
    state.apply_stick(
        input.stick_axis,
        dt_secs,
        STICK_DEADZONE,
        STICK_MAX_SPEED_PX_PER_SEC,
    );
}

/// `gilrs`-backed source: the larger-magnitude of the left/right stick Y
/// axes, plus d-pad Up/Down presses.
#[cfg(all(feature = "gamepad", not(target_arch = "wasm32")))]
pub struct GilrsSource {
    gilrs: gilrs::Gilrs,
    left_y: f32,
    right_y: f32,
}

#[cfg(all(feature = "gamepad", not(target_arch = "wasm32")))]
impl GilrsSource {
    /// `None` if the platform's gamepad backend failed to initialise.
    pub fn new() -> Option<Self> {
        let gilrs = gilrs::Gilrs::new().ok()?;
        Some(Self {
            gilrs,
            left_y: 0.0,
            right_y: 0.0,
        })
    }
}

#[cfg(all(feature = "gamepad", not(target_arch = "wasm32")))]
impl GamepadSource for GilrsSource {
    fn poll(&mut self) -> GamepadScrollInput {
        use gilrs::{Axis, Button, EventType};
        let mut dpad_steps = 0;
        while let Some(event) = self.gilrs.next_event() {
            match event.event {
                EventType::AxisChanged(Axis::LeftStickY, v, _) => self.left_y = v,
                EventType::AxisChanged(Axis::RightStickY, v, _) => self.right_y = v,
                EventType::ButtonPressed(Button::DPadDown, _)
                | EventType::ButtonRepeated(Button::DPadDown, _) => dpad_steps += 1,
                EventType::ButtonPressed(Button::DPadUp, _)
                | EventType::ButtonRepeated(Button::DPadUp, _) => dpad_steps -= 1,
                EventType::Disconnected => {
                    self.left_y = 0.0;
                    self.right_y = 0.0;
                }
                _ => {}
            }
        }
        // gilrs reports stick-up as positive; scrolling down is positive.
        let y = if self.left_y.abs() >= self.right_y.abs() {
            self.left_y
        } else {
            self.right_y
        };
        GamepadScrollInput {
            stick_axis: -y,
            dpad_steps,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> ScrollState {
        ScrollState::new(1000.0, 200.0)
    }

    #[test]
    fn idle_input_changes_nothing() {
        let mut s = state();
        apply_to_scroll_state(&mut s, GamepadScrollInput::default(), 0.016, 40.0);
        assert_eq!(s.offset(), 0.0);
        assert!(GamepadScrollInput::default().is_idle());
    }

    #[test]
    fn inside_deadzone_is_ignored() {
        let mut s = state();
        let input = GamepadScrollInput {
            stick_axis: STICK_DEADZONE * 0.5,
            dpad_steps: 0,
        };
        apply_to_scroll_state(&mut s, input, 1.0, 40.0);
        assert_eq!(s.offset(), 0.0);
        assert!(!input.stick_active());
    }

    #[test]
    fn full_deflection_scrolls_max_speed_scaled_by_dt() {
        let mut s = state();
        let input = GamepadScrollInput {
            stick_axis: 1.0,
            dpad_steps: 0,
        };
        apply_to_scroll_state(&mut s, input, 0.1, 40.0);
        assert!((s.offset() - STICK_MAX_SPEED_PX_PER_SEC * 0.1).abs() < 1e-3);
        assert!(input.stick_active());
    }

    #[test]
    fn negative_stick_scrolls_back_up_and_clamps_at_start() {
        let mut s = state();
        s.scroll_to(10.0);
        let input = GamepadScrollInput {
            stick_axis: -1.0,
            dpad_steps: 0,
        };
        apply_to_scroll_state(&mut s, input, 1.0, 40.0);
        assert_eq!(s.offset(), 0.0);
    }

    #[test]
    fn dpad_steps_scroll_whole_lines() {
        let mut s = state();
        let down = GamepadScrollInput {
            stick_axis: 0.0,
            dpad_steps: 3,
        };
        apply_to_scroll_state(&mut s, down, 0.016, 40.0);
        assert_eq!(s.offset(), 120.0);
        let up = GamepadScrollInput {
            stick_axis: 0.0,
            dpad_steps: -1,
        };
        apply_to_scroll_state(&mut s, up, 0.016, 40.0);
        assert_eq!(s.offset(), 80.0);
        assert!(!down.is_idle());
    }
}
