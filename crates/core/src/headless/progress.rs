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
        Self {
            value: value.filter(|v| v.is_finite()).map(|v| v.clamp(0.0, max)),
            max,
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_before_computing_a_fraction() {
        for max in [0.0, -1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let state = ProgressState::new(Some(25.0), max);
            assert_eq!(state.max(), 100.0);
            assert_eq!(state.fraction(), Some(0.25));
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
            assert_eq!(ProgressState::new(value, 4.0).fraction(), None);
        }
    }
}
