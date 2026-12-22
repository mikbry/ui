use crate::terminal_text::{column_width, fit_to_columns};
use mikui_core::components::chart::ChartModel;

/// Keep the exact selected value even when there is no room for a plot.
/// The scale is shared across series. A negative block hangs below zero.
pub(super) fn series_row(chart: &ChartModel, column: usize, width: usize) -> String {
    let series = &chart.data.series()[column];
    let row = chart.selected;
    let value = series.values[row].to_string();
    let category = &chart.data.categories()[row];
    let short: String = category.chars().take(3).collect();
    let mut label = format!("{} {category} {value}", series.label);
    let room = width.saturating_sub(column_width(&label) + 3);
    if room < series.values.len() {
        label = format!("{} {short} {value}", series.label);
    }
    if column_width(&label) > width {
        label = format!("{short} {value}");
    }
    if column_width(&label) > width {
        label = value;
    }
    let count = width
        .saturating_sub(column_width(&label) + 3)
        .min(series.values.len());
    if count > 0 {
        let start = row
            .saturating_sub(count / 2)
            .min(series.values.len() - count);
        label.push(' ');
        for (i, &v) in series.values.iter().enumerate().skip(start).take(count) {
            let h = ((chart.data.y(v) - chart.data.y(0.)).abs() * 8.).round() as usize;
            let block = if v < 0. {
                [' ', '▔', '▔', '▀', '▀', '▀', '▀', '█', '█'][h]
            } else {
                [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'][h]
            };
            if i == row {
                label.push('[');
            }
            label.push(block);
            if i == row {
                label.push(']');
            }
        }
    }
    fit_to_columns(&label, width.min(column_width(&label)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::headless::{ChartData, ChartKind, ChartSeries};

    #[test]
    fn narrow_readout_keeps_the_sign_and_moves_the_sparkline_window() {
        let data = ChartData::new(
            ["January", "February", "March"],
            vec![ChartSeries::new("v", "Visitors", [123; 3], [2., 1., -3.])],
        )
        .unwrap();
        let chart = ChartModel {
            title: "Signed".into(),
            kind: ChartKind::Bar,
            curve: Default::default(),
            data,
            selected: 2,
            nonpositive_bar_color: None,
            active_series: 0,
            display: None,
        };
        for width in [0, 1, 2, 6, 9, 16, 24, 40, usize::MAX] {
            let text = series_row(&chart, 0, width);
            assert!(column_width(&text) <= width);
            if width >= 2 {
                assert!(text.contains("-3"), "{text}");
            }
        }
        assert_eq!(series_row(&chart, 0, 10), "Mar -3 [▀]");
        let text = series_row(&chart, 0, 40);
        assert!(text.starts_with("Visitors March -3 ") && text.ends_with(']'));
    }
}
