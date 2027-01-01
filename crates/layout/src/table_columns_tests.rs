//! Our columns against the ones a browser's automatic table layout gave, read
//! from `table-positions.json`.

use std::cell::RefCell;
use std::collections::HashMap;

use mikui_runtime::view_geometry::InlinePadding;
use mikui_runtime::{
    AppTree, ButtonVariant, NodeId, ResolvedStyle, StyleClass, TableCellKind, TableSectionKind,
    TextVariant,
};
use serde_json::Value;

use super::*;

/// The data is rounded to 0.01 px, its widths and its results alike.
const TOLERANCE: f32 = 0.05;

/// Answers a text with the width given for it.
#[derive(Default)]
struct Exact {
    widths: HashMap<String, f32>,
    measured: RefCell<usize>,
}

impl LeafMeasure for Exact {
    fn measure_text(
        &self,
        content: &str,
        _variant: TextVariant,
        _style: &ResolvedStyle,
        _max_width_px: Option<f32>,
    ) -> Measured {
        *self.measured.borrow_mut() += 1;
        Measured::new(self.widths[content], 17.0)
    }

    fn measure_button(
        &self,
        _label: &str,
        _variant: ButtonVariant,
        _style: &ResolvedStyle,
        _max_width_px: Option<f32>,
    ) -> Measured {
        Measured::default()
    }

    fn measure_text_field(
        &self,
        _value: &str,
        _placeholder: &str,
        _style: &ResolvedStyle,
        _max_width_px: Option<f32>,
    ) -> Measured {
        Measured::default()
    }
}

#[derive(Clone, Copy)]
struct Area {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

impl Area {
    fn holds(self, inner: Area) -> bool {
        let (x, y) = (inner.x + inner.width / 2.0, inner.y + inner.height / 2.0);
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }
}

fn number(value: &Value, key: &str) -> f32 {
    value[key].as_f64().expect("a number") as f32
}

fn area(value: &Value) -> Area {
    Area {
        x: number(value, "x"),
        y: number(value, "y"),
        width: number(value, "width"),
        height: number(value, "height"),
    }
}

fn areas(value: &Value) -> Vec<Area> {
    value.as_array().expect("a list").iter().map(area).collect()
}

fn cases() -> Vec<Value> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/shadcn-parity/measured/shadcn-nova/table-positions.json"
    );
    let data: Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("the data")).expect("JSON");
    data["cases"].as_array().expect("cases").clone()
}

/// The width classes the reference's specimens give their head cells.
fn width_class(kind: &str, column: usize) -> &'static str {
    match (kind, column) {
        ("demo", 0) => "w-25",
        ("fixed", 0) => "w-20",
        ("fixed", 1) => "w-30",
        ("fixed", 2) => "w-50",
        ("two", 0) => "w-15",
        ("two", 2) => "w-35",
        _ => "",
    }
}

struct Built {
    tree: AppTree,
    measure: Exact,
    table: NodeId,
    sections: Vec<NodeId>,
    /// Every row's cells, the head's first.
    rows: Vec<Vec<NodeId>>,
}

fn build(case: &Value) -> Built {
    let kind = case["kind"].as_str().expect("a kind");
    let heads = areas(&case["heads"]);
    let cells = areas(&case["cells"]);
    let texts = areas(&case["texts"]);
    let controls = areas(&case["controls"]);
    let mut bands: Vec<Area> = vec![heads[0]];
    for cell in &cells {
        if bands.last().is_none_or(|band| band.y != cell.y) {
            bands.push(*cell);
        }
    }

    let mut tree = AppTree::new();
    let mut measure = Exact::default();
    let class = |names: &str| StyleClass::from_str(names.to_string());
    let table = tree.push_table_unchecked(tree.root(), class(""));
    let mut sections = Vec::new();
    let mut rows = Vec::new();
    for (index, band) in bands.iter().enumerate() {
        // The foot is the last row of the one kind here that has it.
        let section = match index {
            0 => Some(TableSectionKind::Header),
            1 => Some(TableSectionKind::Body),
            _ if kind == "demo" && index == bands.len() - 1 => Some(TableSectionKind::Footer),
            _ => None,
        };
        if let Some(section) = section {
            sections.push(tree.push_table_section_unchecked(table, section, class("")));
        }
        let row = tree.push_table_row_unchecked(*sections.last().unwrap(), class(""));
        let mut row_cells = Vec::new();
        for (column, head) in heads.iter().enumerate() {
            let place = Area {
                x: head.x,
                width: head.width,
                ..*band
            };
            let control = controls.iter().find(|c| place.holds(**c));
            let mut names = String::from(if control.is_some() { "px-0" } else { "px-2" });
            // `shrink-0` would hold a written width; a written head cell gets
            // one unbreakable word instead.
            let written = if index == 0 {
                width_class(kind, column)
            } else {
                ""
            };
            if !written.is_empty() {
                names = format!("{names} {written}");
            } else if kind != "wrap" {
                names.push_str(" shrink-0");
            }
            let cell_kind = if index == 0 {
                TableCellKind::ColumnHeader
            } else {
                TableCellKind::Data
            };
            let cell = tree.push_table_cell_unchecked(row, cell_kind, class(&names));
            if let Some(control) = control {
                tree.set_presentation(cell, InlinePadding { start: 8, end: 0 });
                assert_eq!(control.width, 16.0);
                tree.push_view(cell, "w-4 h-4").unwrap();
            } else if let Some(i) = texts.iter().position(|t| place.holds(*t)) {
                let widest = number(&case["widest"][i], "width");
                let narrowest = number(&case["narrowest"][i], "width");
                // Two words where `shrink-0` must keep them on one line, and in
                // `wrap` where the data shows the cell breaks between them.
                let (first, second) = (format!("a{i}"), format!("b{i}"));
                let one_word = !written.is_empty() || (kind == "wrap" && narrowest == widest);
                let whole = if one_word {
                    first
                } else {
                    let word = if kind == "wrap" {
                        narrowest
                    } else {
                        widest / 3.0
                    };
                    let whole = format!("{first} {second}");
                    measure.widths.insert(first, word);
                    measure.widths.insert(second, 0.0);
                    whole
                };
                measure.widths.insert(whole.clone(), widest);
                tree.push_text(cell, whole, TextVariant::Body, "").unwrap();
            }
            row_cells.push(cell);
        }
        rows.push(row_cells);
    }
    Built {
        tree,
        measure,
        table,
        sections,
        rows,
    }
}

/// What differs from the measured case, and the largest difference.
fn compare(case: &Value) -> (Vec<String>, f32) {
    let built = build(case);
    let container = area(&case["container"]);
    let heads = areas(&case["heads"]);
    let table = area(&case["table"]);
    let viewport = Size::new(container.width, 10_000.0);
    let layout = compute_layout(&built.tree, viewport, &built.measure);
    let size = |id: NodeId| layout.get(id).expect("a rect").size.width;

    let mut got: Vec<(String, f32, f32)> = vec![("table".into(), size(built.table), table.width)];
    for (i, &section) in built.sections.iter().enumerate() {
        got.push((format!("section {i}"), size(section), table.width));
    }
    for (r, row) in built.rows.iter().enumerate() {
        for (c, &cell) in row.iter().enumerate() {
            got.push((format!("row {r} column {c}"), size(cell), heads[c].width));
        }
    }
    // The second pass is the Web's, which asks again with the table's own width.
    for (name, offered) in [
        ("columns", container.width),
        ("columns again", size(built.table)),
    ] {
        let columns = table_column_widths(
            &built.tree,
            &built.measure,
            viewport.width,
            built.table,
            offered,
        );
        assert_eq!(columns.len(), heads.len());
        for (c, width) in columns.into_iter().enumerate() {
            got.push((format!("{name} {c}"), width, heads[c].width));
        }
    }

    let mut wrong = Vec::new();
    let mut largest = 0.0_f32;
    for (name, ours, theirs) in got {
        let off = (ours - theirs).abs();
        largest = largest.max(off);
        if off > TOLERANCE {
            wrong.push(format!("{name}: {ours}, measured {theirs}"));
        }
    }
    (wrong, largest)
}

fn columns_of(kind: &str) {
    let mut wrong = Vec::new();
    let mut largest = 0.0_f32;
    let mut seen = 0;
    for case in cases() {
        if case["kind"] != kind || case["dir"] != "ltr" {
            continue;
        }
        seen += 1;
        let (found, off) = compare(&case);
        largest = largest.max(off);
        if let Some(first) = found.first() {
            wrong.push(format!(
                "{kind} at {}: {} wrong, first {first}",
                case["width"].as_str().unwrap_or_default(),
                found.len()
            ));
        }
    }
    assert_eq!(seen, 4, "one case per width");
    println!("{kind}: largest difference {largest} px");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn the_columns_of_plain_are_the_measured_ones() {
    columns_of("plain");
}

#[test]
fn the_columns_of_two_are_the_measured_ones() {
    columns_of("two");
}

#[test]
fn the_columns_of_fixed_are_the_measured_ones() {
    columns_of("fixed");
}

#[test]
fn the_columns_of_demo_are_the_measured_ones() {
    columns_of("demo");
}

#[test]
fn the_columns_of_check_are_the_measured_ones() {
    columns_of("check");
}

#[test]
fn the_columns_of_wrap_are_the_measured_ones() {
    columns_of("wrap");
}

/// How often one pass over the columns measures a text: every cell holds one
/// text of two words, 40 px wide, each word 15 px.
fn measured(head_class: &str, cell_class: &str, offered: f32) -> usize {
    let mut tree = AppTree::new();
    let mut measure = Exact::default();
    measure.widths.insert("one two".into(), 40.0);
    measure.widths.insert("one".into(), 15.0);
    measure.widths.insert("two".into(), 15.0);
    let class = |names: &str| StyleClass::from_str(names.to_string());
    let table = tree.push_table_unchecked(tree.root(), class(""));
    let body = tree.push_table_section_unchecked(table, TableSectionKind::Body, class(""));
    for row in 0..3 {
        let row_id = tree.push_table_row_unchecked(body, class(""));
        for _ in 0..3 {
            let names = if row == 0 { head_class } else { cell_class };
            let cell = tree.push_table_cell_unchecked(row_id, TableCellKind::Data, class(names));
            tree.push_text(cell, "one two", TextVariant::Body, "")
                .unwrap();
        }
    }
    table_column_widths(&tree, &measure, offered, table, offered);
    measure.measured.into_inner()
}

#[test]
fn the_columns_measure_each_text_once_where_they_fit() {
    // Nine cells: once each, and their two words once more where they do not
    // fit. A cell that does not wrap is not measured for its words at all.
    // Columns at their content gave, for these six: 9, 27, 9, 18, 6 and 24.
    assert_eq!(measured("", "", 600.0), 9);
    assert_eq!(measured("", "", 100.0), 27);
    assert_eq!(measured("shrink-0", "shrink-0", 600.0), 9);
    assert_eq!(measured("shrink-0", "shrink-0", 100.0), 9);
    // A cell with a written width is measured once too, where it was not
    // before: its column is never narrower than its text.
    assert_eq!(measured("w-25", "", 600.0), 9);
    assert_eq!(measured("w-25", "", 100.0), 27);
}
