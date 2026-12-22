use mikui_runtime::{AccessRole, AccessSemantics};

/// A normalized, read-only range. An absent or non-finite value means the
/// amount completed is unknown. A missing or invalid maximum means 100.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProgressState {
    value: Option<f32>,
    min: f32,
    max: f32,
}

impl ProgressState {
    pub fn new(value: Option<f32>, max: f32) -> Self {
        Self::range(value, 0., max)
    }

    pub fn range(value: Option<f32>, min: f32, max: f32) -> Self {
        let min = if min.is_finite() && min != 0. {
            min
        } else {
            0.
        };
        let (min, max) = if max.is_finite() && max > min {
            (min, max)
        } else {
            (0., 100.)
        };
        let value = value.filter(|value| value.is_finite()).map(|value| {
            let value = value.clamp(min, max);
            if value == 0. {
                0.
            } else {
                value
            }
        });
        Self { value, min, max }
    }

    /// Decode the same normalized range for paint and accessibility.
    pub fn from_props(props: &serde_json::Value) -> Self {
        let number = |key: &str| props[key].as_f64().map(|n| n as f32);
        Self::new(number("value"), number("max").unwrap_or(100.0))
    }

    pub fn value(self) -> Option<f32> {
        self.value
    }

    pub fn min(self) -> f32 {
        self.min
    }

    pub fn max(self) -> f32 {
        self.max
    }

    pub fn fraction(self) -> Option<f32> {
        let min = f64::from(self.min);
        let range = f64::from(self.max) - min;
        self.value
            .map(|value| ((f64::from(value) - min) / range) as f32)
    }

    pub fn status(self) -> String {
        match self.fraction() {
            Some(fraction) => format!("{:.0}%", fraction * 100.0),
            None => "In progress".into(),
        }
    }
}

/// The current range and a one-shot replacement, if the caller scheduled one.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct ProgressModel {
    pub(crate) current: ProgressState,
    next: Option<ProgressState>,
}

impl ProgressModel {
    pub(crate) fn new(current: ProgressState, next: Option<Option<f32>>) -> Self {
        Self {
            current,
            next: next.map(|value| ProgressState::range(value, current.min(), current.max())),
        }
    }

    pub(crate) fn set_value(&mut self, value: Option<f32>) {
        self.next = None;
        self.current = ProgressState::range(value, self.current.min(), self.current.max());
    }

    pub(crate) fn advance(&mut self) {
        if let Some(next) = self.next.take() {
            self.current = next;
        }
    }
}

pub(crate) fn status_text(range: ProgressState, arabic_digits: bool) -> String {
    let status = range.status();
    if !arabic_digits {
        return status;
    }
    const DIGITS: [char; 10] = ['٠', '١', '٢', '٣', '٤', '٥', '٦', '٧', '٨', '٩'];
    status
        .chars()
        .map(|ch| ch.to_digit(10).map_or(ch, |digit| DIGITS[digit as usize]))
        .collect()
}

pub(crate) fn semantics(name: &str, status: &str, disabled: bool) -> AccessSemantics {
    AccessSemantics {
        role: AccessRole::ProgressBar,
        name: Some(name.into()),
        description: Some(status.into()),
        disabled,
        ..Default::default()
    }
}

/// Preserve the supplied label verbatim unless it has no visible text.
pub fn progress_name(name: Option<&str>) -> &str {
    name.filter(|name| !name.trim().is_empty())
        .unwrap_or("Progress")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_signed_zeros_produce_positive_zero() {
        for value in [-0.0, 0.0] {
            let state = ProgressState::new(Some(value), 4.0);
            assert_eq!(state.value().unwrap().to_bits(), 0.0_f32.to_bits());
            assert_eq!(state.fraction().unwrap().to_bits(), 0.0_f32.to_bits());
            assert_eq!(state.status(), "0%");
        }
    }

    #[test]
    fn ranges_that_cross_zero_measure_the_full_span() {
        let state = ProgressState::range(Some(0.), -f32::MAX, f32::MAX);
        assert_eq!(state.fraction(), Some(0.5));
        assert_eq!(status_text(state, true), "٥٠%");
    }

    #[test]
    fn normalizes_before_computing_a_fraction() {
        for max in [0.0, -1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let state = ProgressState::new(Some(25.0), max);
            assert_eq!(state.max(), 100.0);
            assert_eq!(state.fraction(), Some(0.25));
            assert_eq!(state.status(), "25%");
        }
        for (value, fraction) in [(-1.0, 0.0), (0.0, 0.0), (1.0, 0.25), (4.0, 1.0), (9.0, 1.0)] {
            assert_eq!(
                ProgressState::new(Some(value), 4.0).fraction(),
                Some(fraction)
            );
        }
        for value in [
            None,
            Some(f32::NAN),
            Some(f32::INFINITY),
            Some(f32::NEG_INFINITY),
        ] {
            let state = ProgressState::new(value, 4.0);
            assert_eq!(state.fraction(), None);
            assert_eq!(state.status(), "In progress");
        }
    }
}
