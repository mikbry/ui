//! January–June 2024 from new-york-v4's chart-bar-multiple,
//! chart-bar-negative, chart-line-multiple and chart-area-default.
use mikui_core::components::{Card, Chart, Text, View};
use mikui_core::headless::{ChartCurve, ChartData, ChartKind, ChartSeries, TextVariant};

fn recipes() -> [Chart; 4] {
    let primary = [37, 99, 235];
    let secondary = [13, 148, 136];
    let months = ["January", "February", "March", "April", "May", "June"];
    let desktop = ChartSeries::new(
        "desktop",
        "Desktop",
        primary,
        [186., 305., 237., 73., 209., 214.],
    );
    let mobile = ChartSeries::new(
        "mobile",
        "Mobile",
        secondary,
        [80., 200., 120., 190., 130., 140.],
    );
    let visitors = ChartSeries::new(
        "visitors",
        "Visitors",
        primary,
        [186., 205., -207., 173., -209., 214.],
    );
    let devices = ChartData::new(months, vec![desktop.clone(), mobile]).unwrap();
    [
        Chart::new("Bar Chart - Multiple", ChartKind::Bar, devices.clone()),
        Chart::new(
            "Bar Chart - Negative",
            ChartKind::Bar,
            ChartData::new(months, vec![visitors]).unwrap(),
        )
        .nonpositive_bar_color(secondary),
        Chart::new("Line Chart - Multiple", ChartKind::Line, devices).curve(ChartCurve::Monotone),
        Chart::new(
            "Area Chart",
            ChartKind::Area,
            ChartData::new(months, vec![desktop]).unwrap(),
        )
        .curve(ChartCurve::Natural),
    ]
}

pub fn preview() -> View {
    let mut view = View::new()
        .class("flex flex-col gap-6")
        .child(Text::new("January - June 2024").variant(TextVariant::Caption));
    for chart in recipes() {
        let table = chart.table("Month");
        view = view.child(
            Card::new()
                .class("flex flex-col gap-3 p-3")
                .child(chart)
                .child(table),
        );
    }
    view
}

#[cfg(feature = "console")]
pub fn console() -> View {
    // Each sparkline has an exact, movable readout. Keep all four on one page.
    let mut view = View::new()
        .class("flex flex-col")
        .child(Text::new("Chart / Jan-Jun 2024").variant(TextVariant::Heading2));
    for chart in recipes() {
        view = view.child(chart);
    }
    view
}
