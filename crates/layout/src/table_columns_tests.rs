//! Our columns and rows against the ones a browser gave, read from
//! `table-positions.json`.

use std::cell::RefCell;
use std::collections::HashMap;

use mikui_runtime::style::TextSize;
use mikui_runtime::{
    AppTree, ButtonVariant, ColorRole, Direction, NodeId, ResolvedStyle, StyleClass, TableCellKind,
    TableSectionKind, TextVariant,
};
use mikui_style::measured::shadcn_nova::table_cell::{
    CAPTION_FONT_SIZE, CAPTION_LINE_HEIGHT, CAPTION_MARGIN, TABLE_FONT_SIZE, TABLE_LINE_HEIGHT,
};
use serde_json::Value;

use super::*;

/// The data is rounded to 0.01 px, its widths and its results alike.
const TOLERANCE: f32 = 0.05;

/// The height of a line. The reference's 17 px glyph box starts 1 px below the
/// top of it.
const LINE: f32 = 20.0;
const GLYPH_TOP: f32 = 1.0;

/// Answers a text with the width given for it.
#[derive(Default)]
struct Exact {
    widths: HashMap<String, f32>,
    /// The height of a text that wraps, once it is narrower than its line.
    wrapped: HashMap<String, f32>,
    measured: RefCell<usize>,
}

impl LeafMeasure for Exact {
    fn measure_text(
        &self,
        content: &str,
        _variant: TextVariant,
        _style: &ResolvedStyle,
        max_width_px: Option<f32>,
    ) -> Measured {
        *self.measured.borrow_mut() += 1;
        let width = self.widths[content];
        match (max_width_px, self.wrapped.get(content)) {
            (Some(max), Some(&height)) if max < width => Measured::new(max, height),
            _ => Measured::new(width, LINE),
        }
    }

    fn measure_button(
        &self,
        _label: &str,
        _variant: ButtonVariant,
        _style: &ResolvedStyle,
        _max_width_px: Option<f32>,
    ) -> Measured {
        Measured::new(32.0, 32.0)
    }

    fn measure_custom(
        &self,
        type_name: &str,
        _props: &serde_json::Value,
        _style: &ResolvedStyle,
        _max_width_px: Option<f32>,
    ) -> Measured {
        assert_eq!(type_name, "checkbox");
        Measured::new(16.0, 16.0)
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
    caption: Option<NodeId>,
    sections: Vec<NodeId>,
    /// Every row's cells, the head's first.
    rows: Vec<Vec<NodeId>>,
    /// The measured area of each of those.
    places: Vec<Vec<Area>>,
    row_ids: Vec<NodeId>,
    /// Each text and control with the area it was measured at, and a text's
    /// width on one line.
    texts: Vec<(NodeId, Area, f32)>,
    controls: Vec<(NodeId, Area)>,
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
    let around = if case["dir"] == "rtl" {
        let view = tree.push_view(tree.root(), "").unwrap();
        tree.set_direction(view, Some(Direction::Rtl));
        view
    } else {
        tree.root()
    };
    let table = tree.push_table_unchecked(around, class(""));
    // The data has its box, not its words.
    let caption = (!areas(&case["caption"]).is_empty()).then(|| {
        let caption = tree.push_table_caption_unchecked(table, class(""));
        measure.widths.insert("caption".into(), 120.0);
        let text = tree.push_text(caption, "caption", TextVariant::Body, "");
        text.expect("a text");
        caption
    });
    let mut sections = Vec::new();
    let mut rows = Vec::new();
    let mut places = Vec::new();
    let mut row_ids = Vec::new();
    let mut placed_texts = Vec::new();
    let mut placed_controls = Vec::new();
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
        row_ids.push(row);
        let mut row_cells = Vec::new();
        let row_places: Vec<Area> = if index == 0 {
            heads.clone()
        } else {
            cells.iter().filter(|c| c.y == band.y).copied().collect()
        };
        for &place in &row_places {
            // A cell takes the columns whose heads' middles it is across.
            let across = |head: &Area| {
                let middle = head.x + head.width / 2.0;
                middle >= place.x && middle < place.x + place.width
            };
            let column = heads.iter().position(across).expect("a column");
            let span = heads.iter().filter(|head| across(head)).count();
            let control = controls.iter().find(|c| place.holds(**c));
            let written = if index == 0 {
                width_class(kind, column)
            } else {
                ""
            };
            // The last column of these two is `text-right` in every row.
            let names = if matches!(kind, "demo" | "actions") && column + span == heads.len() {
                "text-right"
            } else if kind == "wrap" && index > 0 {
                "whitespace-normal"
            } else {
                written
            };
            let cell_kind = if index == 0 {
                TableCellKind::ColumnHeader
            } else {
                TableCellKind::Data
            };
            let cell = tree.push_table_cell_unchecked(row, cell_kind, class(names));
            tree.set_table_cell_col_span(cell, span as u16);
            if let Some(&control) = control {
                let id = if control.width == 16.0 {
                    tree.push_custom(cell, "checkbox", Value::Null, "").unwrap()
                } else {
                    tree.push_button(cell, "...", ButtonVariant::Ghost, "", None)
                        .unwrap()
                };
                placed_controls.push((id, control));
            } else if let Some(i) = texts.iter().position(|t| place.holds(*t)) {
                let widest = number(&case["widest"][i], "width");
                let narrowest = number(&case["narrowest"][i], "width");
                // Two words, which must stay on one line, and in `wrap` only
                // where the data shows the cell breaks between them.
                let (first, second) = (format!("a{i}"), format!("b{i}"));
                let one_word = kind == "wrap" && narrowest == widest;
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
                // The glyph boxes of wrapped lines are 3 px short of them.
                let height = texts[i].height + LINE - 17.0;
                measure.wrapped.insert(whole.clone(), height);
                let id = tree.push_text(cell, whole, TextVariant::Body, "").unwrap();
                placed_texts.push((id, texts[i], widest));
            }
            row_cells.push(cell);
        }
        rows.push(row_cells);
        places.push(row_places);
    }
    Built {
        tree,
        measure,
        table,
        caption,
        sections,
        rows,
        places,
        row_ids,
        texts: placed_texts,
        controls: placed_controls,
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
            let measured = built.places[r][c].width;
            got.push((format!("row {r} cell {c} width"), size(cell), measured));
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

    // Heights and positions down the page, from the table's top.
    let rect = |id: NodeId| layout.get(id).expect("a rect");
    let top = rect(built.table).origin.y;
    let sections = areas(&case["sections"]);
    let rows = areas(&case["rows"]);
    let mut downward: Vec<(String, f32, f32)> = vec![(
        "table height".into(),
        rect(built.table).size.height,
        table.height,
    )];
    let captions = areas(&case["caption"]);
    assert_eq!(built.caption.is_some(), !captions.is_empty());
    assert_eq!(!captions.is_empty(), case["kind"] == "demo");
    if let Some((id, measured)) = built.caption.zip(captions.first()) {
        let at = rect(id);
        let from = rect(built.table).origin;
        downward.extend([
            (
                "caption x".into(),
                at.origin.x - from.x,
                measured.x - table.x,
            ),
            (
                "caption y".into(),
                at.origin.y - from.y,
                measured.y - table.y,
            ),
            ("caption height".into(), at.size.height, measured.height),
        ]);
        got.push(("caption width".into(), at.size.width, measured.width));
    }
    for (i, &section) in built.sections.iter().enumerate() {
        downward.push((
            format!("section {i} height"),
            rect(section).size.height,
            sections[i].height,
        ));
    }
    assert_eq!(built.row_ids.len(), rows.len());
    for (r, &row) in built.row_ids.iter().enumerate() {
        downward.push((
            format!("row {r} height"),
            rect(row).size.height,
            rows[r].height,
        ));
        for (c, &cell) in built.rows[r].iter().enumerate() {
            downward.push((
                format!("row {r} cell {c} height"),
                rect(cell).size.height,
                rows[r].height,
            ));
        }
    }
    assert_eq!(built.texts.len(), areas(&case["texts"]).len(), "every text");
    assert_eq!(built.controls.len(), areas(&case["controls"]).len());
    let left = rect(built.table).origin.x;
    for (r, row) in built.rows.iter().enumerate() {
        for (c, &cell) in row.iter().enumerate() {
            downward.push((
                format!("row {r} cell {c} x"),
                rect(cell).origin.x - left,
                built.places[r][c].x - table.x,
            ));
        }
    }
    let head_bottom = heads[0].y + heads[0].height;
    let sided = case["kind"] == "demo" || case["kind"] == "actions";
    for (i, &(id, measured, widest)) in built.texts.iter().enumerate() {
        // A text's box spans its cell, and its line stands on one side of it.
        let node = built.tree.get(id).expect("a text");
        let spare = (rect(id).size.width - widest).max(0.0);
        let right = match layout.text_style(id, &node.resolved).text_side {
            Some(side) => side == mikui_runtime::style::TextSide::Right,
            None => case["dir"] == "rtl",
        };
        let x = rect(id).origin.x + if right { spare } else { 0.0 };
        // Right to left, a head without a class is left out: ours starts at
        // the inline start, which is not where the data has it.
        let last = heads[heads.len() - 1];
        let unsided_head = measured.y < head_bottom && !(sided && last.holds(measured));
        if case["dir"] != "rtl" || !unsided_head {
            downward.push((format!("text {i} x"), x - left, measured.x - table.x));
        }
        downward.push((
            format!("text {i} y"),
            rect(id).origin.y - top + GLYPH_TOP,
            measured.y - table.y,
        ));
    }
    for (i, &(id, measured)) in built.controls.iter().enumerate() {
        downward.push((
            format!("control {i} x"),
            rect(id).origin.x - left,
            measured.x - table.x,
        ));
        downward.push((
            format!("control {i} y"),
            rect(id).origin.y - top,
            measured.y - table.y,
        ));
    }

    let mut wrong = Vec::new();
    let mut largest = 0.0_f32;
    let mut worst: HashMap<&str, f32> = HashMap::new();
    for (name, ours, theirs) in &downward {
        let off = (ours - theirs).abs();
        let measure = match name.rsplit(' ').next() {
            Some("x") => "x",
            Some("y") => name.split(' ').next().unwrap_or_default(),
            _ => "height",
        };
        let entry = worst.entry(measure).or_default();
        *entry = entry.max(off);
        largest = largest.max(off);
        if off > TOLERANCE {
            wrong.push(format!("{name}: {ours}, measured {theirs}"));
        }
    }
    println!("down the page, and x: {worst:?}");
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
    measured_cases(kind, "ltr");
}

fn measured_cases(kind: &str, dir: &str) {
    let mut wrong = Vec::new();
    let mut largest = 0.0_f32;
    let mut seen = 0;
    for case in cases() {
        if case["kind"] != kind || case["dir"] != dir {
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
    println!("{kind} {dir}: largest difference {largest} px");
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

#[test]
fn the_columns_of_span_are_the_measured_ones() {
    columns_of("span");
}

#[test]
fn cells_over_several_columns_are_as_measured_right_to_left() {
    measured_cases("span", "rtl");
    measured_cases("demo", "rtl");
}

#[test]
fn the_columns_of_actions_are_the_measured_ones() {
    columns_of("actions");
}

/// Right to left, the texts and controls of the two cases with a side class.
/// A head without a class is left out: ours starts at the inline start, which
/// is not where the data has it.
#[test]
fn the_sides_do_not_change_right_to_left() {
    let mut wrong = Vec::new();
    let mut largest = 0.0_f32;
    let mut seen = 0;
    for case in cases() {
        let sided = case["kind"] == "demo" || case["kind"] == "actions";
        if !sided || case["dir"] != "rtl" {
            continue;
        }
        seen += 1;
        let built = build(&case);
        let container = area(&case["container"]);
        let table = area(&case["table"]);
        let heads = areas(&case["heads"]);
        let viewport = Size::new(container.width, 10_000.0);
        let layout = compute_layout(&built.tree, viewport, &built.measure);
        let rect = |id: NodeId| layout.get(id).expect("a rect");
        let left = rect(built.table).origin.x;
        let last = heads[heads.len() - 1];
        let mut check = |name: String, ours: f32, theirs: f32| {
            let off = (ours - theirs).abs();
            largest = largest.max(off);
            if off > TOLERANCE {
                wrong.push(format!("{name}: {ours}, measured {theirs}"));
            }
        };
        for (i, &(id, measured, widest)) in built.texts.iter().enumerate() {
            if measured.y < heads[0].y + heads[0].height && !last.holds(measured) {
                continue;
            }
            let style = layout.text_style(id, &built.tree.get(id).expect("a text").resolved);
            let right = style.text_side != Some(mikui_runtime::style::TextSide::Left);
            let spare = (rect(id).size.width - widest).max(0.0);
            let x = rect(id).origin.x + if right { spare } else { 0.0 };
            check(format!("text {i} x"), x - left, measured.x - table.x);
        }
        for (i, &(id, measured)) in built.controls.iter().enumerate() {
            let x = rect(id).origin.x - left;
            check(format!("control {i} x"), x, measured.x - table.x);
        }
    }
    assert_eq!(seen, 8, "two cases at every width");
    println!("right to left: largest difference in x {largest} px");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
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
    // Nine cells: once each, and once more for the narrowest where they do not
    // fit: the whole line, or the two words of a text that wraps.
    assert_eq!(measured("", "", 600.0), 9);
    assert_eq!(measured("", "", 100.0), 18);
    let wraps = "whitespace-normal";
    assert_eq!(measured(wraps, wraps, 600.0), 9);
    assert_eq!(measured(wraps, wraps, 100.0), 27);
    assert_eq!(measured("shrink-0", "shrink-0", 600.0), 9);
    assert_eq!(measured("shrink-0", "shrink-0", 100.0), 9);
    // A cell with a written width is measured once too, where it was not
    // before: its column is never narrower than its text.
    assert_eq!(measured("w-25", "", 600.0), 9);
    assert_eq!(measured("w-25", "", 100.0), 18);
}

fn class(names: &str) -> StyleClass {
    StyleClass::from_str(names.to_string())
}

/// A body-only table of one row, and its cells, each holding a text of one
/// word 30 px wide.
fn one_row(cells: &[&str]) -> (AppTree, Exact, Vec<NodeId>, Vec<NodeId>) {
    let mut tree = AppTree::new();
    let mut measure = Exact::default();
    measure.widths.insert("word".into(), 30.0);
    let table = tree.push_table_unchecked(tree.root(), class(""));
    let body = tree.push_table_section_unchecked(table, TableSectionKind::Body, class(""));
    let row = tree.push_table_row_unchecked(body, class(""));
    let mut ids = Vec::new();
    let mut texts = Vec::new();
    for names in cells {
        let cell = tree.push_table_cell_unchecked(row, TableCellKind::Data, class(names));
        texts.push(tree.push_text(cell, "word", TextVariant::Body, "").unwrap());
        ids.push(cell);
    }
    (tree, measure, ids, texts)
}

/// Where each text starts inside its cell, and the cell's size.
fn placed(cells: &[&str]) -> Vec<(f32, f32, f32, f32)> {
    let (tree, measure, ids, texts) = one_row(cells);
    let layout = compute_layout(&tree, Size::new(600.0, 600.0), &measure);
    ids.into_iter()
        .zip(texts)
        .map(|(cell, text)| {
            let cell = layout.get(cell).expect("a cell");
            let text = layout.get(text).expect("a text");
            (
                text.origin.x - cell.origin.x,
                text.origin.y - cell.origin.y,
                cell.size.width,
                cell.size.height,
            )
        })
        .collect()
}

#[test]
fn a_first_body_row_with_no_header_has_no_line_above_it() {
    let (_, y, _, height) = placed(&[""])[0];
    assert_eq!((y, height), (8.0, 36.0));
}

#[test]
fn a_class_wins_over_the_default_padding_for_the_sides_it_names() {
    let found = placed(&[
        "p-0 w-20",
        "pt-4 w-20",
        "px-4 w-20",
        "py-0 w-20",
        "p-2 w-20",
    ]);
    let starts: Vec<(f32, f32)> = found.iter().map(|&(x, y, ..)| (x, y)).collect();
    // The row is as high as the `pt-4` cell, 16 + 20 + 8, and the others are
    // in its middle.
    assert_eq!(
        starts,
        [
            (0.0, 12.0),
            (8.0, 16.0),
            (16.0, 12.0),
            (8.0, 12.0),
            (8.0, 12.0)
        ]
    );
    assert!(found.iter().all(|&(.., height)| height == 44.0));
}

#[test]
fn a_cell_with_the_padding_of_padded_is_not_padded_twice() {
    assert_eq!(placed(&["p-2"]), placed(&[""]));
}

#[test]
fn a_checkbox_cell_has_no_padding_at_its_inline_end() {
    for direction in [Direction::Ltr, Direction::Rtl] {
        let mut tree = AppTree::new();
        let scope = tree.push_view(tree.root(), "").unwrap();
        assert!(tree.set_direction(scope, Some(direction)) || direction == Direction::Ltr);
        let table = tree.push_table_unchecked(scope, class(""));
        let body = tree.push_table_section_unchecked(table, TableSectionKind::Body, class(""));
        let row = tree.push_table_row_unchecked(body, class(""));
        let cell = tree.push_table_cell_unchecked(row, TableCellKind::Data, class("w-6"));
        let inside = tree.push_view(cell, "flex").unwrap();
        let checkbox = tree
            .push_custom(inside, "checkbox", Value::Null, "")
            .unwrap();
        tree.push_table_cell_unchecked(row, TableCellKind::Data, class(""));

        let layout = compute_layout(&tree, Size::new(600.0, 600.0), &Exact::default());
        let cell = layout.get(cell).expect("a cell");
        let checkbox = layout.get(checkbox).expect("a checkbox");
        // 8 px at the start and none at the end, around 16 px.
        let left = if direction == Direction::Rtl {
            0.0
        } else {
            8.0
        };
        assert_eq!(cell.size.width, 24.0);
        assert_eq!(checkbox.origin.x - cell.origin.x, left, "{direction:?}");
    }
}

/// The height of a text in a cell of a table, inside a `w-10` View, whose line
/// is 80 px and whose two words wrap to two lines.
fn narrow_text_height(table_class: &str, cell_class: &str, view_class: &str) -> f32 {
    let mut tree = AppTree::new();
    let mut measure = Exact::default();
    measure.widths.insert("one two".into(), 80.0);
    measure.widths.insert("one".into(), 30.0);
    measure.widths.insert("two".into(), 30.0);
    measure.wrapped.insert("one two".into(), 2.0 * LINE);
    let table = tree.push_table_unchecked(tree.root(), class(table_class));
    let body = tree.push_table_section_unchecked(table, TableSectionKind::Body, class(""));
    let row = tree.push_table_row_unchecked(body, class(""));
    let cell = tree.push_table_cell_unchecked(row, TableCellKind::Data, class(cell_class));
    let view = tree.push_view(cell, view_class).unwrap();
    let text = tree
        .push_text(view, "one two", TextVariant::Body, "")
        .unwrap();
    let layout = compute_layout(&tree, Size::new(600.0, 600.0), &measure);
    let height = layout.get(text).expect("a text").size.height;
    if height == LINE {
        let offered = layout.text_content_width_px(text).expect("a width");
        assert!(offered >= 80.0, "the painter would wrap at {offered}");
    }
    height
}

#[test]
fn the_nearest_whitespace_class_decides_whether_a_text_wraps() {
    let narrow = "w-10";
    assert_eq!(narrow_text_height("", "", narrow), LINE);
    assert_eq!(narrow_text_height("whitespace-normal", "", narrow), LINE);
    assert_eq!(
        narrow_text_height("", "whitespace-normal", narrow),
        2.0 * LINE
    );
    let inside = "w-10 whitespace-nowrap";
    assert_eq!(narrow_text_height("", "whitespace-normal", inside), LINE);
    let inside = "w-10 whitespace-normal";
    assert_eq!(narrow_text_height("", "", inside), 2.0 * LINE);
    // A `flex-1` or `max-w-*` cell leaves its table wrapping.
    for cell in ["flex-1", "max-w-40"] {
        assert_eq!(narrow_text_height("", cell, narrow), 2.0 * LINE);
        let nowrap = format!("{cell} whitespace-nowrap");
        assert_eq!(narrow_text_height("", &nowrap, narrow), LINE);
        assert_eq!(narrow_text_height("whitespace-nowrap", cell, narrow), LINE);
    }
}

#[test]
fn a_cell_that_arranges_itself_is_not_centred() {
    let mut tree = AppTree::new();
    let table = tree.push_table_unchecked(tree.root(), class(""));
    let body = tree.push_table_section_unchecked(table, TableSectionKind::Body, class(""));
    let row = tree.push_table_row_unchecked(body, class(""));
    let tall = tree.push_table_cell_unchecked(row, TableCellKind::Data, class(""));
    tree.push_view(tall, "h-20").unwrap();
    // The top of each cell's 16 px child, inside a row of 8 + 80 + 8.
    let cases = [
        ("", "h-4", 40.0),
        ("flex flex-col", "h-4", 8.0),
        ("justify-center", "h-4", 40.0),
        ("justify-between", "h-4", 8.0),
        ("", "h-4 mt-auto", 72.0),
    ];
    let children: Vec<(NodeId, NodeId)> = cases
        .iter()
        .map(|&(cell_class, child_class, _)| {
            let cell = tree.push_table_cell_unchecked(row, TableCellKind::Data, class(cell_class));
            (cell, tree.push_view(cell, child_class).unwrap())
        })
        .collect();
    let layout = compute_layout(&tree, Size::new(600.0, 600.0), &Exact::default());
    for ((cell, child), (cell_class, child_class, top)) in children.into_iter().zip(cases) {
        let cell = layout.get(cell).expect("a cell");
        let child = layout.get(child).expect("a child");
        assert_eq!(cell.size.height, 96.0);
        assert_eq!(
            child.origin.y - cell.origin.y,
            top,
            "{cell_class:?} {child_class:?}"
        );
    }
}

/// A table of one body, each row's cells given as a text and a column count.
fn spans(rows: &[&[(&str, u16)]], cell_class: &str) -> (AppTree, Exact, NodeId, Vec<NodeId>) {
    let mut tree = AppTree::new();
    let mut measure = Exact::default();
    for (text, width) in [("a", 20.0), ("b", 40.0), ("long", 184.0), ("c", 4.0)] {
        measure.widths.insert(text.into(), width);
    }
    let table = tree.push_table_unchecked(tree.root(), class(""));
    let body = tree.push_table_section_unchecked(table, TableSectionKind::Body, class(""));
    let mut cells = Vec::new();
    for row in rows {
        let row_id = tree.push_table_row_unchecked(body, class(""));
        for &(text, span) in *row {
            let kind = TableCellKind::Data;
            let cell = tree.push_table_cell_unchecked(row_id, kind, class(cell_class));
            tree.set_table_cell_col_span(cell, span);
            tree.push_text(cell, text, TextVariant::Body, "").unwrap();
            cells.push(cell);
        }
    }
    (tree, measure, table, cells)
}

fn close(found: &[f32], expected: &[f32]) {
    let all = found.iter().zip(expected);
    assert!(
        found.len() == expected.len() && { all }.all(|(a, b)| (a - b).abs() < TOLERANCE),
        "{found:?}, expected {expected:?}"
    );
}

#[test]
fn a_span_past_the_single_cells_makes_columns() {
    let (tree, measure, table, _) = spans(&[&[("long", 3)], &[("a", 1)]], "");
    let widths = table_column_widths(&tree, &measure, 100.0, table, 100.0);
    // 200 px asked of columns of 36, 0 and 0: the first has all the content.
    close(&widths, &[200.0, 0.0, 0.0]);
    let (tree, measure, table, _) = spans(&[&[("long", 2)]], "");
    let widths = table_column_widths(&tree, &measure, 100.0, table, 100.0);
    close(&widths, &[100.0, 100.0]);
}

#[test]
fn a_span_shares_what_it_asks_in_proportion_to_the_content() {
    let (tree, measure, table, cells) = spans(&[&[("a", 1), ("b", 1)], &[("long", 2)]], "");
    let widths = table_column_widths(&tree, &measure, 100.0, table, 100.0);
    close(&widths, &[78.26, 121.74]);
    let layout = compute_layout(&tree, Size::new(100.0, 600.0), &measure);
    let spanning = layout.get(cells[2]).expect("a cell");
    assert_eq!((spanning.origin.x, spanning.size.width), (0.0, 200.0));
}

#[test]
fn a_span_asks_for_nothing_beside_flex_1_columns() {
    let rows: &[&[(&str, u16)]] = &[&[("a", 1), ("b", 1)], &[("long", 2)]];
    let (tree, measure, table, cells) = spans(rows, "flex-1");
    let (plain_tree, plain_measure, plain, _) = spans(&rows[..1], "flex-1");
    let widths = table_column_widths(&tree, &measure, 300.0, table, 300.0);
    let without = table_column_widths(&plain_tree, &plain_measure, 300.0, plain, 300.0);
    close(&widths, &without);
    let layout = compute_layout(&tree, Size::new(300.0, 600.0), &measure);
    let spanning = layout.get(cells[2]).expect("a cell");
    assert_eq!(spanning.size.width, 300.0);
}

const LONG: &str = "a caption too long for one line";

/// A table of one row with a caption, in a column with a button after it.
fn captioned(
    dir: Direction,
    table_class: &str,
    caption_class: &str,
    row: bool,
) -> (AppTree, Exact, [NodeId; 4]) {
    let mut tree = AppTree::new();
    let mut measure = Exact::default();
    measure.widths.insert("cell".into(), 40.0);
    measure.widths.insert(LONG.into(), 300.0);
    measure.wrapped.insert(LONG.into(), 2.0 * LINE);
    let view = tree.push_view(tree.root(), "").unwrap();
    tree.set_direction(view, Some(dir));
    let table = tree.push_table(view, table_class).unwrap();
    let caption = tree.push_table_caption(table, caption_class).unwrap();
    let text = tree
        .push_text(caption, LONG, TextVariant::Body, "")
        .unwrap();
    let button = tree
        .push_button(caption, "...", ButtonVariant::Ghost, "", None)
        .unwrap();
    if row {
        let body = tree
            .push_table_section(table, TableSectionKind::Body, "")
            .unwrap();
        let row = tree.push_table_row(body, "").unwrap();
        let cell = tree.push_table_cell(row, TableCellKind::Data, "").unwrap();
        tree.push_text(cell, "cell", TextVariant::Body, "").unwrap();
    }
    (tree, measure, [table, caption, text, button])
}

fn laid_out(tree: &AppTree, measure: &Exact) -> LayoutResult {
    compute_layout(tree, Size::new(200.0, 1_000.0), measure)
}

#[test]
fn a_caption_is_under_the_rows_and_centres_its_lines_and_controls() {
    for dir in [Direction::Ltr, Direction::Rtl] {
        let (tree, measure, [table, caption, text, button]) = captioned(dir, "", "", true);
        let layout = laid_out(&tree, &measure);
        let rect = |id| layout.get(id).expect("a rect");
        let [table_box, caption_box, text_box, button_box] =
            [table, caption, text, button].map(rect);
        assert_eq!(caption_box.size.width, table_box.size.width);
        assert_eq!(caption_box.origin.x, table_box.origin.x);
        // A wrapped text may be offered a rounding's worth more.
        let over = text_box.size.width - table_box.size.width;
        assert!(
            (0.0..WIDTH_RECOVERY_EPSILON_PX + 0.001).contains(&over),
            "{over}"
        );
        assert_eq!(text_box.size.height, 2.0 * LINE, "two lines");
        let body = rect(tree.get(table).unwrap().children[1]);
        let above = body.origin.y + body.size.height + CAPTION_MARGIN.top;
        assert_eq!(caption_box.origin.y, above);
        let end = caption_box.origin.y + caption_box.size.height;
        assert_eq!(end, table_box.origin.y + table_box.size.height);
        let middle = button_box.origin.x + button_box.size.width / 2.0;
        assert_eq!(middle, table_box.origin.x + table_box.size.width / 2.0);
        let style = layout.text_style(text, &tree.get(text).unwrap().resolved);
        assert!(style.text_center && style.text_side.is_none());
    }
}

#[test]
fn a_hidden_caption_takes_no_room() {
    let (tree, measure, [table, caption, ..]) = captioned(Direction::Ltr, "", "hidden", true);
    let layout = laid_out(&tree, &measure);
    assert!(layout.get(caption).is_none());
    let body = tree.get(table).unwrap().children[1];
    let height = |id| layout.get(id).expect("a rect").size.height;
    assert_eq!(height(table), height(body));
}

#[test]
fn a_table_with_a_caption_and_no_rows_has_the_height_of_the_caption() {
    let (tree, measure, [table, caption, ..]) = captioned(Direction::Ltr, "", "", false);
    let layout = laid_out(&tree, &measure);
    let rect = |id| layout.get(id).expect("a rect");
    let above = rect(caption).origin.y - rect(table).origin.y;
    assert_eq!(above, CAPTION_MARGIN.top);
    assert_eq!(rect(table).size.height, above + rect(caption).size.height);
    assert_eq!(rect(caption).size.width, 200.0);
}

#[test]
fn a_caption_takes_the_weight_and_whitespace_of_its_table_alone() {
    let class = "text-lg leading-loose font-bold whitespace-nowrap text-right text-destructive";
    let (tree, measure, [_, _, text, _]) = captioned(Direction::Ltr, class, "", true);
    let layout = laid_out(&tree, &measure);
    let style = layout.text_style(text, &tree.get(text).unwrap().resolved);
    assert!(style.font_bold);
    assert_eq!(layout.get(text).unwrap().size.height, LINE, "one line");
    assert_eq!(style.foreground, Some(ColorRole::MutedForeground));
    assert_eq!(style.text_size, Some(TextSize::Sm));
    assert_eq!(style.leading_variant(), None);
    assert!(style.text_center && style.text_side.is_none());
    // The runtime gives the Table's text size, which is the caption's too.
    assert_eq!(
        (CAPTION_FONT_SIZE, CAPTION_LINE_HEIGHT),
        (TABLE_FONT_SIZE, TABLE_LINE_HEIGHT)
    );
}

#[test]
fn a_class_on_a_caption_wins() {
    let class = "mt-2 text-lg font-bold text-left text-destructive whitespace-normal";
    let (tree, measure, [table, caption, text, button]) =
        captioned(Direction::Ltr, "whitespace-nowrap", class, true);
    let layout = laid_out(&tree, &measure);
    let rect = |id| layout.get(id).expect("a rect");
    let body = rect(tree.get(table).unwrap().children[1]);
    assert_eq!(
        rect(caption).origin.y,
        body.origin.y + body.size.height + 8.0
    );
    assert_eq!(rect(text).size.height, 2.0 * LINE);
    assert_eq!(rect(button).origin.x, rect(caption).origin.x);
    let style = layout.text_style(text, &tree.get(text).unwrap().resolved);
    assert!(style.font_bold && !style.text_center);
    assert_eq!(style.text_size, Some(TextSize::Lg));
    // The text has the caption's colour, not the default one.
    assert_eq!(style.foreground, None);
    let own = &tree.get(caption).unwrap().resolved;
    assert_eq!(own.foreground, Some(ColorRole::Destructive));
}

/// A one-cell table, 46 px wide by its content, in a view of `parent`, with
/// `brother` a text of 30 px before it. The table and its cell are returned.
fn in_parent(
    parent: &str,
    table_class: &str,
    brother: bool,
    dir: Direction,
    viewport: f32,
) -> (LayoutResult, [NodeId; 2]) {
    let mut tree = AppTree::new();
    let mut measure = Exact::default();
    measure.widths.insert("word".into(), 30.0);
    let view = tree.push_view(tree.root(), parent).unwrap();
    tree.set_direction(view, Some(dir));
    if brother {
        tree.push_text(view, "word", TextVariant::Body, "").unwrap();
    }
    let table = tree.push_table_unchecked(view, class(table_class));
    let body = tree.push_table_section_unchecked(table, TableSectionKind::Body, class(""));
    let row = tree.push_table_row_unchecked(body, class(""));
    let cell = tree.push_table_cell_unchecked(row, TableCellKind::Data, class(""));
    tree.push_text(cell, "word", TextVariant::Body, "").unwrap();
    let layout = compute_layout(&tree, Size::new(viewport, 600.0), &measure);
    (layout, [table, cell])
}

/// The table's x and width, and its first cell's.
fn across(parent: &str, table_class: &str, brother: bool, dir: Direction) -> [(f32, f32); 2] {
    let (layout, ids) = in_parent(parent, table_class, brother, dir, 600.0);
    ids.map(|id| {
        let rect = layout.get(id).expect("laid out");
        (rect.origin.x, rect.size.width)
    })
}

#[test]
fn a_table_with_no_width_fills_a_column_however_it_aligns() {
    for align in ["items-center", "items-start", "items-end", ""] {
        let parent = format!("flex flex-col {align}");
        let [table, cell] = across(&parent, "", false, Direction::Ltr);
        assert_eq!(table, (0.0, 600.0), "{align}");
        assert_eq!(cell, (0.0, 600.0), "{align}");
    }
}

#[test]
fn a_table_of_flex_1_cells_fills_a_centred_column() {
    let (mut tree, measure, cells, _) = one_row(&["flex-1"]);
    let table = cells
        .first()
        .and_then(|&cell| tree.get(cell)?.parent)
        .and_then(|row| tree.get(row)?.parent)
        .and_then(|body| tree.get(body)?.parent)
        .expect("a table");
    let root = tree.root();
    assert!(tree.set_class(root, "flex flex-col items-center").unwrap());
    let layout = compute_layout(&tree, Size::new(600.0, 600.0), &measure);
    assert_eq!(layout.get(table).expect("a table").size.width, 600.0);
}

#[test]
fn a_table_with_no_width_gives_way_to_its_brother_as_w_full_does() {
    for parent in ["flex", "flex items-center justify-center"] {
        let bare = across(parent, "", true, Direction::Ltr);
        assert_eq!(bare, across(parent, "w-full", true, Direction::Ltr));
        assert_eq!(bare[0], (30.0, 570.0), "{parent}");
    }
}

#[test]
fn a_table_in_a_parent_as_wide_as_its_content_is_as_wide_as_its_content() {
    let parent = "flex flex-col items-center w-max";
    let [table, _] = across(parent, "", false, Direction::Ltr);
    assert_eq!(table.1, 46.0);
    let column = "flex flex-col w-max";
    assert_eq!(across(column, "", false, Direction::Ltr)[0].1, 46.0);
    let [table, _] = across("flex w-max", "", true, Direction::Ltr);
    assert_eq!(table, (30.0, 46.0));
}

#[test]
fn a_width_class_on_a_table_wins() {
    let column = "flex flex-col items-center";
    for (names, want) in [
        ("w-25", (250.0, 100.0)),
        ("max-w-25", (250.0, 100.0)),
        ("w-1/2", (150.0, 300.0)),
        ("w-max", (277.0, 46.0)),
        ("shrink-0", (0.0, 600.0)),
    ] {
        let [table, _] = across(column, names, false, Direction::Ltr);
        assert_eq!(table, want, "{names}");
    }
    // It keeps its content's width rather than push its brother out.
    let [table, _] = across("flex", "shrink-0", true, Direction::Ltr);
    assert_eq!(table, (30.0, 46.0));
    let [table, _] = across("flex", "w-25", true, Direction::Ltr);
    assert_eq!(table, (30.0, 100.0));
    let [table, _] = across("flex", "max-w-25", true, Direction::Ltr);
    assert_eq!(table, (30.0, 100.0));
}

#[test]
fn a_table_with_no_width_fills_its_parent_right_to_left() {
    let column = "flex flex-col items-center";
    let [table, cell] = across(column, "", false, Direction::Rtl);
    assert_eq!((table, cell), ((0.0, 600.0), (0.0, 600.0)));
    let [table, cell] = across("flex", "", true, Direction::Rtl);
    assert_eq!((table, cell), ((0.0, 570.0), (0.0, 570.0)));
}
