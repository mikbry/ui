use mikui_runtime::reconcile::Facts;
use mikui_runtime::{AccessRole, AppTree, ClassParseError, NodeId, NodeKind};
use serde_json::{json, Value};

use super::{Component, LowerToTree, LoweringRegistry, Table, TableCell, TableRow};
use crate::headless::{ChartCurve, ChartData, ChartKind, ChartSelection, ChartSeries};

/// The optional plot decorations used by compact chart compositions.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChartDisplay {
    pub grid: bool,
    pub axis: bool,
    pub legend: bool,
    pub tooltip: bool,
    pub rounded_bars: bool,
    /// Formatted tick labels in source order. The category labels still
    /// provide the full tooltip text and accessible description.
    pub ticks: Vec<String>,
    /// A summary header with one selectable series control per data series.
    pub summary: Option<String>,
    /// Optional common tooltip name for summary charts, such as Page Views.
    pub tooltip_name: Option<String>,
}

impl ChartDisplay {
    fn to_props(&self) -> Value {
        json!({"grid": self.grid, "axis": self.axis, "legend": self.legend,
            "tooltip": self.tooltip, "rounded_bars": self.rounded_bars,
            "ticks": self.ticks, "summary": self.summary, "tooltip_name": self.tooltip_name})
    }

    fn from_props(props: &Value) -> Option<Self> {
        props.is_object().then(|| Self {
            grid: props["grid"] == true,
            axis: props["axis"] == true,
            legend: props["legend"] == true,
            tooltip: props["tooltip"] == true,
            rounded_bars: props["rounded_bars"] == true,
            ticks: serde_json::from_value(props["ticks"].clone()).unwrap_or_default(),
            summary: props["summary"].as_str().map(str::to_owned),
            tooltip_name: props["tooltip_name"].as_str().map(str::to_owned),
        })
    }
}

/// The blue ramp used by the chart recipe. Custom chart series still accept
/// an arbitrary sRGB swatch through [`ChartSeries::new`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChartBlue {
    Light,
    Medium,
    Deep,
    Dark,
}

impl ChartBlue {
    pub const fn rgb(self) -> [u8; 3] {
        match self {
            Self::Light => [147, 197, 253],
            Self::Medium => [59, 130, 246],
            Self::Deep => [37, 99, 235],
            Self::Dark => [29, 78, 216],
        }
    }
}

/// Marker treatments for the chart tooltip's value rows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChartIndicator {
    #[default]
    Dot,
    Line,
    Dashed,
}

#[derive(Clone, Debug)]
pub struct ChartTooltipItem {
    pub name: String,
    pub value: f64,
    pub color: [u8; 3],
}

impl ChartTooltipItem {
    pub fn new(name: impl Into<String>, value: f64, color: [u8; 3]) -> Self {
        Self {
            name: name.into(),
            value,
            color,
        }
    }
}

/// The same readout used for a chart's active band, rendered independently
/// when the application owns the payload or wants a static chart key.
#[derive(Clone, Debug)]
pub struct ChartTooltip {
    pub label: Option<String>,
    pub items: Vec<ChartTooltipItem>,
    pub indicator: ChartIndicator,
    origin: crate::origin::Origin,
}

impl ChartTooltip {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(label: Option<&str>, items: Vec<ChartTooltipItem>) -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            label: label.map(str::to_owned),
            items,
            indicator: ChartIndicator::Dot,
        }
    }

    pub fn indicator(mut self, indicator: ChartIndicator) -> Self {
        self.indicator = indicator;
        self
    }
}

impl ChartTooltip {
    fn to_props(&self) -> Value {
        let indicator = match self.indicator {
            ChartIndicator::Dot => "dot",
            ChartIndicator::Line => "line",
            ChartIndicator::Dashed => "dashed",
        };
        let items: Vec<_> = self
            .items
            .iter()
            .map(|item| json!({"name": item.name, "value": item.value, "color": item.color}))
            .collect();
        json!({"label": self.label, "indicator": indicator, "items": items})
    }

    #[cfg_attr(debug_assertions, track_caller)]
    pub fn from_props(props: &Value) -> Option<Self> {
        let items = props["items"]
            .as_array()?
            .iter()
            .map(|item| {
                Some(ChartTooltipItem::new(
                    item["name"].as_str()?,
                    item["value"].as_f64()?,
                    serde_json::from_value(item["color"].clone()).ok()?,
                ))
            })
            .collect::<Option<Vec<_>>>()?;
        let indicator = match props["indicator"].as_str() {
            Some("line") => ChartIndicator::Line,
            Some("dashed") => ChartIndicator::Dashed,
            _ => ChartIndicator::Dot,
        };
        Some(Self {
            origin: crate::origin::Origin::caller(),
            label: props["label"].as_str().map(str::to_owned),
            items,
            indicator,
        })
    }
}

impl Component for ChartTooltip {}
impl LowerToTree for ChartTooltip {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        tree.push_custom(parent, "chart_tooltip", self.to_props(), "chart-tooltip")
    }
}

/// Match ordinary grouped chart counts without adding punctuation to decimals.
pub fn format_number(value: f64) -> String {
    let source = value.to_string();
    let (integer, fraction) = source
        .split_once('.')
        .map_or((source.as_str(), None), |(int, frac)| (int, Some(frac)));
    let digits = integer.trim_start_matches('-');
    let mut formatted = String::new();
    if integer.starts_with('-') {
        formatted.push('-');
    }
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            formatted.push(',');
        }
        formatted.push(ch);
    }
    if let Some(fraction) = fraction {
        formatted.push('.');
        formatted.push_str(fraction);
    }
    formatted
}

/// The row and series a user picked are the chart's own state.
const FACTS: Facts = Facts {
    own_props: &["selected", "active_series", "tooltip_dismissed"],
    ..Facts::NONE
};

/// Show the kept row in the data the view gives.
fn keep_choice(live: &AppTree, id: NodeId, kind: &mut NodeKind) {
    let first = json!(0);
    super::keep_in_range(live, id, kind, ("selected", &first), "categories");
    super::keep_in_range(live, id, kind, ("active_series", &first), "series");
    if let NodeKind::Custom { props, .. } = kind {
        describe(props);
    }
}

/// Say what the selected row shows.
fn describe(props: &mut Value) {
    if let Some(chart) = model(props) {
        props["a11y"]["description"] = json!(chart.announcement(chart.selected));
    }
}

/// A focusable chart with one cursor shared by all series.
pub struct Chart {
    title: String,
    kind: ChartKind,
    data: ChartData,
    class: String,
    curve: ChartCurve,
    nonpositive_bar_color: Option<[u8; 3]>,
    display: Option<ChartDisplay>,
    origin: crate::origin::Origin,
}

impl Chart {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(title: impl Into<String>, kind: ChartKind, data: ChartData) -> Self {
        let title = title.into();
        Self {
            origin: crate::origin::Origin::caller(),
            title: if title.trim().is_empty() {
                "Chart".into()
            } else {
                title
            },
            kind,
            data,
            class: String::new(),
            curve: ChartCurve::Linear,
            nonpositive_bar_color: None,
            display: None,
        }
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    /// Interpolate the line or area between categories. Bars ignore this setting.
    pub fn curve(mut self, curve: ChartCurve) -> Self {
        self.curve = curve;
        self
    }

    /// Use a second swatch for bars at or below zero. The selected
    /// value and legend follow the same mapping as the plotted cell.
    pub fn nonpositive_bar_color(mut self, color: [u8; 3]) -> Self {
        self.nonpositive_bar_color = Some(color);
        self
    }

    pub fn display(mut self, display: ChartDisplay) -> Self {
        self.display = Some(display);
        self
    }

    /// A sibling data alternative, with explicit column and row headers.
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn table(&self, category: &str) -> Table {
        let mut header = TableRow::new().cell(TableCell::header_text(category).class("flex-1"));
        for series in self.data.series() {
            header = header.cell(TableCell::header_text(&series.label).class("flex-1"));
        }
        let mut table = Table::new().header(header);
        for (i, label) in self.data.categories().iter().enumerate() {
            let mut row = TableRow::new().cell(TableCell::row_header_text(label).class("flex-1"));
            for series in self.data.series() {
                row = row.cell(TableCell::text(series.values[i].to_string()).class("flex-1"));
            }
            table = table.row(row);
        }
        table
    }
}

impl Component for Chart {}

impl LowerToTree for Chart {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let kind = match self.kind {
            ChartKind::Bar => "bar",
            ChartKind::Line => "line",
            ChartKind::Area => "area",
        };
        let curve = match self.curve {
            ChartCurve::Linear => "linear",
            ChartCurve::Monotone => "monotone",
            ChartCurve::Natural => "natural",
        };
        let series: Vec<_> = self
            .data
            .series()
            .iter()
            .map(|s| {
                json!({
                    "key": s.key, "label": s.label, "color": s.color, "values": s.values,
                })
            })
            .collect();
        let mut props = json!({
            "kind":kind, "categories":self.data.categories(), "series":series, "selected":0,
            "curve": curve,
            "display": self.display.as_ref().map(ChartDisplay::to_props), "active_series": 0,
            "nonpositiveBarColor": self.nonpositive_bar_color,
            "a11y":{"role":AccessRole::Group, "name":self.title, "focusable":true}
        });
        describe(&mut props);
        let id = tree.push_custom(parent, "chart", props, std::mem::take(&mut self.class))?;
        tree.set_facts(id, &FACTS);
        tree.set_before_compare(id, keep_choice);
        Ok(id)
    }
}

#[derive(Clone, Debug)]
pub struct ChartModel {
    pub title: String,
    pub kind: ChartKind,
    pub curve: ChartCurve,
    pub data: ChartData,
    pub selected: usize,
    pub nonpositive_bar_color: Option<[u8; 3]>,
    pub display: Option<ChartDisplay>,
    pub active_series: usize,
}

impl ChartModel {
    pub fn series_picker(&self) -> bool {
        self.display
            .as_ref()
            .is_some_and(|display| display.summary.is_some())
    }

    pub fn visible_series(&self) -> std::ops::Range<usize> {
        if self.series_picker() {
            self.active_series..self.active_series + 1
        } else {
            0..self.data.series().len()
        }
    }

    pub fn row_at(&self, fraction: f32, rtl: bool) -> Option<usize> {
        self.data.hit(if rtl { 1.0 - fraction } else { fraction })
    }

    pub fn center(&self, row: usize, rtl: bool) -> f32 {
        let center = self.data.center(row);
        if rtl {
            1.0 - center
        } else {
            center
        }
    }

    pub fn bar(&self, row: usize, column: usize, rtl: bool) -> (f32, f32) {
        let (left, width) = if self.series_picker() {
            let width = self.data.band() * 0.72;
            (self.data.center(row) - width * 0.5, width)
        } else {
            self.data.bar(row, column)
        };
        (if rtl { 1.0 - left - width } else { left }, width)
    }

    pub fn tick(&self, row: usize) -> String {
        self.display
            .as_ref()
            .and_then(|d| d.ticks.get(row))
            .cloned()
            .unwrap_or_else(|| self.data.categories()[row].chars().take(3).collect())
    }

    #[cfg_attr(debug_assertions, track_caller)]
    pub fn tooltip(&self, row: usize) -> ChartTooltip {
        let items = self
            .visible_series()
            .map(|column| {
                let series = &self.data.series()[column];
                let label = self
                    .display
                    .as_ref()
                    .and_then(|d| d.tooltip_name.as_deref())
                    .unwrap_or(&series.label);
                ChartTooltipItem::new(label, series.values[row], self.mark_color(row, column))
            })
            .collect();
        ChartTooltip::new(Some(&self.data.categories()[row]), items)
    }

    fn announcement(&self, row: usize) -> String {
        if !self.series_picker() {
            return self.data.tooltip(row);
        }
        let tooltip = self.tooltip(row);
        let value = &tooltip.items[0];
        format!(
            "{}  {} {}",
            self.data.categories()[row],
            value.name,
            format_number(value.value)
        )
    }

    pub fn mark_color(&self, row: usize, column: usize) -> [u8; 3] {
        let series = &self.data.series()[column];
        if self.kind == ChartKind::Bar && series.values[row] <= 0. {
            self.nonpositive_bar_color.unwrap_or(series.color)
        } else {
            series.color
        }
    }
}

/// Validate raw custom nodes just as strictly as authored data.
pub fn model(props: &Value) -> Option<ChartModel> {
    let kind = match props["kind"].as_str()? {
        "bar" => ChartKind::Bar,
        "line" => ChartKind::Line,
        "area" => ChartKind::Area,
        _ => return None,
    };
    let curve = match props.get("curve").map(Value::as_str) {
        None | Some(Some("linear")) => ChartCurve::Linear,
        Some(Some("monotone")) => ChartCurve::Monotone,
        Some(Some("natural")) => ChartCurve::Natural,
        _ => return None,
    };
    let categories: Vec<String> = serde_json::from_value(props["categories"].clone()).ok()?;
    let mut series = Vec::new();
    for s in props["series"].as_array()? {
        let values: Vec<f64> = serde_json::from_value(s["values"].clone()).ok()?;
        series.push(ChartSeries::new(
            s["key"].as_str()?,
            s["label"].as_str()?,
            serde_json::from_value(s["color"].clone()).ok()?,
            values,
        ));
    }
    let data = ChartData::new(categories, series).ok()?;
    let selected = props["selected"]
        .as_u64()
        .unwrap_or_default()
        .min((data.categories().len() - 1) as u64) as usize;
    let active_series = props["active_series"]
        .as_u64()
        .unwrap_or_default()
        .min((data.series().len() - 1) as u64) as usize;
    Some(ChartModel {
        title: props["a11y"]["name"].as_str().unwrap_or("Chart").into(),
        kind,
        curve,
        data,
        selected,
        active_series,
        display: ChartDisplay::from_props(&props["display"]),
        nonpositive_bar_color: serde_json::from_value(props["nonpositiveBarColor"].clone()).ok()?,
    })
}

pub fn select(tree: &mut AppTree, id: NodeId, selection: ChartSelection) -> Option<usize> {
    let NodeKind::Custom { type_name, props } = &tree.get(id)?.kind else {
        return None;
    };
    if type_name != "chart" {
        return None;
    }
    let chart = model(props)?;
    let row = selection.resolve(chart.selected, &chart.data);
    if row != chart.selected {
        let mut next = props.clone();
        next["selected"] = json!(row);
        next["a11y"]["description"] = json!(chart.announcement(row));
        tree.set_custom_props(id, &next);
    }
    Some(row)
}

/// Switch the summary's visible series while retaining the plot and focus.
pub fn select_series(tree: &mut AppTree, id: NodeId, series: usize) -> bool {
    let Some(NodeKind::Custom { type_name, props }) = tree.get(id).map(|node| &node.kind) else {
        return false;
    };
    let Some(mut chart) =
        model(props).filter(|chart| type_name == "chart" && chart.series_picker())
    else {
        return false;
    };
    if series >= chart.data.series().len() || series == chart.active_series {
        return false;
    }
    chart.active_series = series;
    let mut props = props.clone();
    props["active_series"] = json!(series);
    props["a11y"]["description"] = json!(chart.announcement(chart.selected));
    tree.set_custom_props(id, &props)
}

/// Keep the current row while temporarily hiding its floating readout.
pub fn dismiss_tooltip(tree: &mut AppTree, id: NodeId, dismissed: bool) -> bool {
    let Some(NodeKind::Custom { type_name, props }) = tree.get(id).map(|node| &node.kind) else {
        return false;
    };
    if type_name != "chart"
        || props["display"]["tooltip"] != true
        || (props["tooltip_dismissed"] == true) == dismissed
    {
        return false;
    }
    let mut props = props.clone();
    props["tooltip_dismissed"] = json!(dismissed);
    tree.set_custom_props(id, &props)
}

/// Resolve direction-sensitive navigation for a retained chart.
pub fn select_key(tree: &mut AppTree, id: NodeId, key: &str) -> bool {
    let Some(NodeKind::Custom { type_name, props }) = tree.get(id).map(|node| &node.kind) else {
        return false;
    };
    let Some(chart) = model(props).filter(|_| type_name == "chart") else {
        return false;
    };
    if chart.series_picker() && matches!(key, "ArrowUp" | "ArrowDown") {
        let count = chart.data.series().len();
        let step = if key == "ArrowUp" { count - 1 } else { 1 };
        select_series(tree, id, (chart.active_series + step) % count);
        return true;
    }
    let rtl = chart.display.is_some() && tree.direction(id) == mikui_runtime::Direction::Rtl;
    let key = match (rtl, key) {
        (true, "ArrowLeft") => "ArrowRight",
        (true, "ArrowRight") => "ArrowLeft",
        _ => key,
    };
    if let Some(selection) = ChartSelection::key(key) {
        let selected = select(tree, id, selection).is_some();
        dismiss_tooltip(tree, id, false);
        selected
    } else {
        key == "Escape" && dismiss_tooltip(tree, id, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Mikui;
    use mikui_runtime::access_semantics;

    #[test]
    fn signed_cell_colors_are_opt_in_and_bar_only() {
        let data = ChartData::new(
            ["A", "B", "C"],
            vec![ChartSeries::new("x", "Sales", [1; 3], [1., 0., -2.])],
        )
        .unwrap();
        for kind in [ChartKind::Bar, ChartKind::Line, ChartKind::Area] {
            let chart = Chart::new("Sales", kind, data.clone()).nonpositive_bar_color([2; 3]);
            let app = Mikui::new().child(chart);
            let tree = app.tree();
            let id = tree.get(tree.root()).unwrap().children[0];
            let NodeKind::Custom { props, .. } = &tree.get(id).unwrap().kind else {
                panic!()
            };
            let chart = model(props).unwrap();
            assert_eq!(chart.mark_color(0, 0), [1; 3]);
            for row in [1, 2] {
                assert_eq!(
                    chart.mark_color(row, 0),
                    if kind == ChartKind::Bar {
                        [2; 3]
                    } else {
                        [1; 3]
                    }
                );
            }
        }
    }

    #[test]
    fn selection_is_bounded_and_updates_the_accessible_readout() {
        let data = ChartData::new(
            ["A", "B"],
            vec![ChartSeries::new("x", "Sales", [22, 33, 44], [1., -2.5])],
        )
        .unwrap();
        let chart = Chart::new("Sales by month", ChartKind::Line, data.clone());
        assert_eq!(chart.table("Month").row_count(), 2);
        let mut app = Mikui::new().child(chart);
        let tree = app.tree_mut();
        let id = tree.get(tree.root()).unwrap().children[0];
        for (key, row) in [
            ("ArrowLeft", 0),
            ("End", 1),
            ("ArrowRight", 1),
            ("Home", 0),
            ("ArrowDown", 1),
            ("ArrowUp", 0),
        ] {
            assert_eq!(
                select(tree, id, ChartSelection::key(key).unwrap()),
                Some(row)
            );
            let node = tree.get(id).unwrap();
            let semantics = access_semantics(node);
            assert!(semantics.focusable);
            assert_eq!(semantics.description, Some(data.tooltip(row)));
            let NodeKind::Custom { props, .. } = &node.kind else {
                panic!()
            };
            assert_eq!(model(props).unwrap().data, data);
        }
        assert!(model(&json!({"kind":"bar","categories":[],"series":[]})).is_none());
        assert!(ChartSelection::key("Tab").is_none());
    }
}
