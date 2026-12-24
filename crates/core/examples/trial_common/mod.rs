//! The raw input of the measured table and the two views of it.
//!
//! Way A turns the input into a [`Table`], way B into [`TableData`]. Neither
//! view calls the other.

use std::cell::Cell as Counter;
use std::rc::Rc;

use mikui_core::components::trial::table::{Cell, Row, TableData};
use mikui_core::components::{Button, Checkbox, Table, TableCell, TableRow};

#[derive(Clone)]
pub struct RawRow {
    pub key: u64,
    pub checked: bool,
    pub texts: Vec<String>,
}

/// Plain rows, and what the handlers capture.
/// The table that is measured.
#[derive(Clone, Copy, PartialEq)]
pub enum Shape {
    /// Six texts a row.
    Text,
    /// A checkbox, four texts and a button.
    Mixed,
    /// As `Mixed`, with row selection and a header that selects all. Way A
    /// only: way B's data does not cover it.
    Selection,
}

impl Shape {
    pub fn named(name: &str) -> Self {
        match name {
            "T" => Self::Text,
            "M" => Self::Mixed,
            "S" => Self::Selection,
            _ => panic!("the table is T, M or S"),
        }
    }

    pub fn has_controls(self) -> bool {
        self != Self::Text
    }
}

#[derive(Clone)]
pub struct Raw {
    pub shape: Shape,
    pub rows: Vec<RawRow>,
    pub presses: Rc<Counter<u64>>,
}

pub type Input = Rc<Raw>;

pub fn raw_row(shape: Shape, key: u64) -> RawRow {
    let texts = if shape.has_controls() { 4 } else { 6 };
    RawRow {
        key,
        checked: key & 1 == 0,
        texts: (0..texts)
            .map(|column| format!("row {key:05} col {column} a"))
            .collect(),
    }
}

pub fn raw(shape: Shape, rows: usize) -> Input {
    Rc::new(Raw {
        shape,
        rows: (0..rows as u64).map(|key| raw_row(shape, key)).collect(),
        presses: Rc::default(),
    })
}

/// What a checkbox's handler adds: checking and unchecking differ.
fn added(key: u64, checked: bool) -> u64 {
    if checked {
        key
    } else {
        1000 + key
    }
}

/// Way A's view.
pub fn view_a(input: &Input) -> Table {
    let mut table = Table::new();
    if input.shape == Shape::Selection {
        let all = TableCell::header().child(Checkbox::new().select_all_rows());
        let columns = input.rows.first().map_or(0, |row| row.texts.len() + 1);
        let header = (0..columns).fold(TableRow::new().cell(all), |header, column| {
            header.cell(TableCell::header_text(format!("Column {column}")))
        });
        table = table.header(header);
    }
    input.rows.iter().fold(table, |table, row| {
        let mut out = TableRow::new().key(row.key);
        if input.shape.has_controls() {
            let (presses, key) = (input.presses.clone(), row.key);
            let mut checkbox = Checkbox::new()
                .checked(row.checked)
                .on_change(move |on| presses.set(presses.get() + added(key, on)));
            if input.shape == Shape::Selection {
                checkbox = checkbox.select_table_row();
            }
            out = out.cell(TableCell::new().child(checkbox));
        }
        for text in &row.texts {
            out = out.cell(TableCell::text(text.clone()));
        }
        if input.shape.has_controls() {
            let (presses, key) = (input.presses.clone(), row.key);
            let button = Button::new("Edit").on_press(move || presses.set(presses.get() + key));
            out = out.cell(TableCell::new().child(button));
        }
        table.row(out)
    })
}

/// Way B's view.
pub fn view_b(input: &Input) -> TableData {
    assert!(
        input.shape != Shape::Selection,
        "way B's data has no row selection"
    );
    let row = |row: &RawRow| {
        let mut cells = Vec::with_capacity(6);
        if input.shape.has_controls() {
            let (presses, key) = (input.presses.clone(), row.key);
            cells.push(Cell::Checkbox {
                checked: row.checked,
                disabled: false,
                decided: false,
                on_change: Some(Rc::new(move |on| {
                    presses.set(presses.get() + added(key, on))
                })),
            });
        }
        cells.extend(row.texts.iter().map(|text| Cell::Text(text.clone())));
        if input.shape.has_controls() {
            let (presses, key) = (input.presses.clone(), row.key);
            cells.push(Cell::Button {
                label: "Edit".into(),
                disabled: false,
                on_press: Some(Rc::new(move || presses.set(presses.get() + key))),
            });
        }
        Row {
            key: row.key,
            class: String::new(),
            cells,
        }
    };
    TableData {
        rows: input.rows.iter().map(row).collect(),
    }
}
