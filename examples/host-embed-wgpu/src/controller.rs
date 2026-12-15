//! Host policy for a vertical controller menu. No device API is needed to test it.
use mikui_core::input::NavigationIntent;

#[cfg(feature = "game")]
pub fn button_intent(button: gilrs::Button) -> Option<NavigationIntent> {
    use gilrs::Button;
    match button {
        Button::Start | Button::East => Some(NavigationIntent::Back),
        Button::South => Some(NavigationIntent::Activate),
        Button::DPadUp => Some(NavigationIntent::Previous),
        Button::DPadDown => Some(NavigationIntent::Next),
        _ => None,
    }
}

/// One step per tilt or direction reversal, with hysteresis. Release to neutral
/// before another step in the same direction; holding the stick does not repeat.
#[derive(Default)]
pub struct VerticalStick {
    direction: i8,
}

impl VerticalStick {
    /// Positive Y means up (gilrs' normalized left-stick convention).
    pub fn update(&mut self, value: f32) -> Option<NavigationIntent> {
        if !value.is_finite() {
            self.direction = 0;
            return None;
        }
        let next = if value >= 0.6 {
            1
        } else if value <= -0.6 {
            -1
        } else if value.abs() <= 0.3 {
            0
        } else {
            self.direction
        };
        let changed = next != self.direction;
        self.direction = next;
        match (changed, next) {
            (true, 1) => Some(NavigationIntent::Previous),
            (true, -1) => Some(NavigationIntent::Next),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stick_steps_once_per_tilt_and_rearms_after_neutral() {
        let mut stick = VerticalStick::default();
        assert_eq!(stick.update(0.59), None);
        assert_eq!(stick.update(-0.6), Some(NavigationIntent::Next));
        for value in [-1.0, -0.61, -0.4, -0.59] {
            assert_eq!(stick.update(value), None);
        }
        assert_eq!(stick.update(-0.3), None);
        assert_eq!(stick.update(-0.6), Some(NavigationIntent::Next));
        assert_eq!(stick.update(0.6), Some(NavigationIntent::Previous));
        assert_eq!(stick.update(f32::NAN), None);
        assert_eq!(stick.update(f32::INFINITY), None);
        assert_eq!(stick.update(0.6), Some(NavigationIntent::Previous));
    }
}
