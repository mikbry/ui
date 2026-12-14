//! Ordered categorical charts. Each series owns its column, so changing the
//! legend order cannot detach a label or color from its values.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChartKind {
    Bar,
    Line,
    Area,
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
