//! Ordered categorical charts. Each series owns its column, so changing the
//! legend order cannot detach a label or color from its values.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChartKind {
    Bar,
    Line,
    Area,
}

/// Interpolation between equally spaced categories. Only the plotted
/// path is interpolated. Hit testing and readouts use the authored rows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChartCurve {
    #[default]
    Linear,
    Monotone,
    Natural,
}

impl ChartCurve {
    /// Normalized plot coordinates, shared by SVG and both native painters.
    pub fn points(self, data: &ChartData, column: usize) -> Vec<(f32, f32)> {
        let y: Vec<_> = data.series[column]
            .values
            .iter()
            .map(|&v| data.y(v))
            .collect();
        let n = y.len();
        if self == Self::Linear || n < 3 {
            return y
                .into_iter()
                .enumerate()
                .map(|(i, v)| (data.center(i), v))
                .collect();
        }
        let mut slopes = vec![0.; n];
        match self {
            Self::Linear => unreachable!(),
            Self::Monotone => {
                // Steffen's slope limiter gives zero slope at local extrema.
                for i in 1..n - 1 {
                    let a = y[i] - y[i - 1];
                    let b = y[i + 1] - y[i];
                    slopes[i] =
                        (a.signum() + b.signum()) * a.abs().min(b.abs()).min((a + b).abs() * 0.25);
                }
                slopes[0] = (3. * (y[1] - y[0]) - slopes[1]) * 0.5;
                slopes[n - 1] = (3. * (y[n - 1] - y[n - 2]) - slopes[n - 2]) * 0.5;
            }
            Self::Natural => {
                // Solve the tridiagonal system for first derivatives with
                // zero second derivatives at the two ends.
                let mut diagonal = vec![4.; n];
                diagonal[0] = 2.;
                diagonal[n - 1] = 2.;
                slopes[0] = 3. * (y[1] - y[0]);
                for i in 1..n {
                    let rhs = 3. * (y[(i + 1).min(n - 1)] - y[i - 1]);
                    diagonal[i] -= 1. / diagonal[i - 1];
                    slopes[i] = rhs - slopes[i - 1] / diagonal[i - 1];
                }
                slopes[n - 1] /= diagonal[n - 1];
                for i in (0..n - 1).rev() {
                    slopes[i] = (slopes[i] - slopes[i + 1]) / diagonal[i];
                }
            }
        }
        // Sample cubic Hermite segments. Clamp natural overshoot to the
        // plot so the fill and stroke cannot enter the labels.
        const STEPS: usize = 16;
        let mut points = Vec::with_capacity((n - 1) * STEPS + 1);
        for i in 0..n - 1 {
            for j in 0..STEPS {
                let t = j as f32 / STEPS as f32;
                let u = 1. - t;
                let value = u * u * ((1. + 2. * t) * y[i] + t * slopes[i])
                    + t * t * ((1. + 2. * u) * y[i + 1] - u * slopes[i + 1]);
                points.push((data.center(i) + t * data.band(), value.clamp(0., 1.)));
            }
        }
        points.push((data.center(n - 1), y[n - 1]));
        points
    }
}

/// A stable key, display label, sRGB swatch and one value per category.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartSeries {
    pub key: String,
    pub label: String,
    pub color: [u8; 3],
    pub values: Vec<f64>,
}

impl ChartSeries {
    pub fn new(
        key: impl Into<String>,
        label: impl Into<String>,
        color: [u8; 3],
        values: impl Into<Vec<f64>>,
    ) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            color,
            values: values.into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChartData {
    categories: Vec<String>,
    series: Vec<ChartSeries>,
    min: f64,
    max: f64,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ChartError {
    #[error("charts require named categories and at least one series")]
    Empty,
    #[error("series must have unique nonempty keys and nonempty labels")]
    InvalidSeries,
    #[error("each series needs one finite value per category")]
    InvalidValues,
}

impl ChartData {
    pub fn new(
        categories: impl IntoIterator<Item = impl Into<String>>,
        series: Vec<ChartSeries>,
    ) -> Result<Self, ChartError> {
        let categories: Vec<String> = categories.into_iter().map(Into::into).collect();
        if categories.is_empty()
            || categories.iter().any(|c| c.trim().is_empty())
            || series.is_empty()
        {
            return Err(ChartError::Empty);
        }
        let mut keys = std::collections::HashSet::new();
        let (mut min, mut max) = (0.0_f64, 0.0_f64);
        for column in &series {
            if column.key.trim().is_empty()
                || column.label.trim().is_empty()
                || !keys.insert(&column.key)
            {
                return Err(ChartError::InvalidSeries);
            }
            if column.values.len() != categories.len()
                || !column.values.iter().all(|v| v.is_finite())
            {
                return Err(ChartError::InvalidValues);
            }
            for &value in &column.values {
                min = min.min(value);
                max = max.max(value);
            }
        }
        if min == max {
            max = 1.0;
        }
        Ok(Self {
            categories,
            series,
            min,
            max,
        })
    }

    pub fn categories(&self) -> &[String] {
        &self.categories
    }
    pub fn series(&self) -> &[ChartSeries] {
        &self.series
    }

    /// Fraction from the top of the plot. Normalize first to avoid overflow
    /// when the endpoints are near opposite limits of f64.
    pub fn y(&self, value: f64) -> f32 {
        let scale = self.max.max(-self.min);
        let top = self.max / scale;
        ((top - value / scale) / (top - self.min / scale)).clamp(0.0, 1.0) as f32
    }

    pub fn band(&self) -> f32 {
        1.0 / self.categories.len() as f32
    }

    pub fn center(&self, row: usize) -> f32 {
        (row as f32 + 0.5) * self.band()
    }

    /// Left edge and width as fractions of the original, unclipped plot.
    pub fn bar(&self, row: usize, column: usize) -> (f32, f32) {
        let slot = 0.8 * self.band() / self.series.len() as f32;
        (
            self.center(row) - 0.4 * self.band() + (column as f32 + 0.05) * slot,
            slot * 0.9,
        )
    }

    pub fn hit(&self, fraction: f32) -> Option<usize> {
        (0.0..=1.0).contains(&fraction).then(|| {
            ((fraction * self.categories.len() as f32) as usize).min(self.categories.len() - 1)
        })
    }

    pub fn tooltip(&self, row: usize) -> String {
        let Some(category) = self.categories.get(row) else {
            return String::new();
        };
        let mut text = category.clone();
        for series in &self.series {
            text.push_str(&format!("  {} {}", series.label, series.values[row]));
        }
        text
    }
}

#[derive(Clone, Copy, Debug)]
pub enum ChartSelection {
    First,
    Previous,
    Next,
    Last,
    Row(usize),
}

impl ChartSelection {
    pub fn key(key: &str) -> Option<Self> {
        match key {
            "Home" => Some(Self::First),
            "End" => Some(Self::Last),
            "ArrowLeft" | "ArrowUp" => Some(Self::Previous),
            "ArrowRight" | "ArrowDown" => Some(Self::Next),
            _ => None,
        }
    }

    pub fn resolve(self, current: usize, data: &ChartData) -> usize {
        let last = data.categories.len() - 1;
        match self {
            Self::First => 0,
            Self::Previous => current.saturating_sub(1),
            Self::Next => current.saturating_add(1),
            Self::Last => last,
            Self::Row(row) => row,
        }
        .min(last)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn column(values: &[f64]) -> ChartSeries {
        ChartSeries::new("x", "X", [1, 2, 3], values)
    }

    #[test]
    fn rejects_ambiguous_or_incomplete_data() {
        assert_eq!(ChartData::new(["A"], vec![]), Err(ChartError::Empty));
        for values in [&[][..], &[f64::INFINITY], &[f64::NAN], &[1., 2.]] {
            assert_eq!(
                ChartData::new(["A"], vec![column(values)]),
                Err(ChartError::InvalidValues)
            );
        }
        assert_eq!(
            ChartData::new(["A"], vec![column(&[1.]), column(&[2.])]),
            Err(ChartError::InvalidSeries)
        );
    }

    #[test]
    fn signed_domains_are_zero_based_and_finite() {
        for (values, zero) in [
            ([-3., 1.], 0.25),
            ([-1., -2.], 0.),
            ([0., 0.], 1.),
            ([2., 2.], 1.),
            ([-f64::MAX, f64::MAX], 0.5),
        ] {
            let data = ChartData::new(["A", "B"], vec![column(&values)]).unwrap();
            assert_eq!(data.y(0.), zero);
            assert!(values.iter().all(|&v| (0.0..=1.0).contains(&data.y(v))));
        }
    }

    #[test]
    fn curves_pass_through_samples_and_keep_the_original_hit_bands() {
        let data = ChartData::new(["A", "B", "C"], vec![column(&[-1., 1., -1.])]).unwrap();
        for curve in [ChartCurve::Natural, ChartCurve::Monotone] {
            let path = curve.points(&data, 0);
            let steps = (path.len() - 1) / 2;
            assert_eq!(path[steps / 2].1, 0.3125);
            for (i, y) in [1., 0., 1.].into_iter().enumerate() {
                assert_eq!(path[i * steps], (data.center(i), y));
                assert_eq!(data.hit(path[i * steps].0), Some(i));
            }
            assert!(path.windows(2).all(|p| p[0].0 < p[1].0));
            let single = ChartData::new(["A"], vec![column(&[0.])]).unwrap();
            assert_eq!(curve.points(&single, 0), [(0.5, 1.)]);
        }
        let data = ChartData::new(["A", "B", "C", "D"], vec![column(&[0., 2., 2., 10.])]).unwrap();
        let path = ChartCurve::Monotone.points(&data, 0);
        assert!(path.windows(2).all(|p| p[0].1 + 1e-6 >= p[1].1));
        assert_ne!(path, ChartCurve::Natural.points(&data, 0));
    }

    #[test]
    fn groups_hit_their_own_band() {
        let data = ChartData::new(
            ["A", "B"],
            vec![
                column(&[3., 5.]),
                ChartSeries::new("a", "Other", [9; 3], [1., 2.]),
            ],
        )
        .unwrap();
        for i in 0..2 {
            let (x, w) = data.bar(i, 0);
            let (x2, w2) = data.bar(i, 1);
            assert!(x + w < x2);
            assert_eq!(data.hit(x), Some(i));
            assert_eq!(data.hit(x2 + w2), Some(i));
        }
        assert_eq!(data.hit(1.), Some(1));
        assert_eq!(data.hit(-0.1), None);
        assert_eq!(data.hit(f32::NAN), None);
        assert_eq!(data.tooltip(1), "B  X 5  Other 2");
    }
}
