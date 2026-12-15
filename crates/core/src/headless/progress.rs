/// A normalized, read-only range. An absent or non-finite value means the
/// amount completed is unknown. A missing or invalid maximum means 100.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProgressState {
    value: Option<f32>,
    max: f32,
}

impl ProgressState {
    pub fn new(value: Option<f32>, max: f32) -> Self {
        let max = if max.is_finite() && max > 0.0 {
            max
        } else {
            100.0
        };
        // clamp preserves -0.0, which would format as "-0%" in status text.
        let value = value
            .filter(|v| v.is_finite())
            .map(|v| if v <= 0.0 { 0.0 } else { v.min(max) });
        Self { value, max }
    }

    /// Decode the same normalized range for paint and accessibility.
    pub fn from_props(props: &serde_json::Value) -> Self {
        let number = |key: &str| props[key].as_f64().map(|n| n as f32);
        Self::new(number("value"), number("max").unwrap_or(100.0))
    }

    pub fn value(self) -> Option<f32> {
        self.value
    }

    pub fn max(self) -> f32 {
        self.max
    }

    pub fn fraction(self) -> Option<f32> {
        self.value.map(|value| value / self.max)
    }

    pub fn status(self) -> String {
        match self.fraction() {
            Some(fraction) => format!("{:.0}%", fraction * 100.0),
            None => "In progress".into(),
        }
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
