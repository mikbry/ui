use mikui_runtime::{AccessRole, AppTree, ClassParseError, NodeId, NodeKind};
use serde_json::{json, Value};

use super::{Component, LowerToTree, LoweringRegistry, Table, TableCell, TableRow};
use crate::headless::{ChartCurve, ChartData, ChartKind, ChartSelection, ChartSeries};

/// A focusable chart with one cursor shared by all series.
pub struct Chart {
    title: String,
    kind: ChartKind,
    data: ChartData,
    class: String,
    curve: ChartCurve,
    nonpositive_bar_color: Option<[u8; 3]>,
}

impl Chart {
    pub fn new(title: impl Into<String>, kind: ChartKind, data: ChartData) -> Self {
        let title = title.into();
        Self {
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

    /// A sibling data alternative, with explicit column and row headers.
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
        let props = json!({
            "kind":kind, "categories":self.data.categories(), "series":series, "selected":0,
            "curve": curve,
            "nonpositiveBarColor": self.nonpositive_bar_color,
            "a11y":{"role":AccessRole::Group, "name":self.title, "focusable":true,
                "description":self.data.tooltip(0)}
        });
        tree.push_custom(parent, "chart", props, std::mem::take(&mut self.class))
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
}

impl ChartModel {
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
    Some(ChartModel {
        title: props["a11y"]["name"].as_str().unwrap_or("Chart").into(),
        kind,
        curve,
        data,
        selected,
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
        next["a11y"]["description"] = json!(chart.data.tooltip(row));
        tree.set_custom_props(id, &next);
    }
    Some(row)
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
