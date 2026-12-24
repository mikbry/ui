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
#[derive(Clone)]
pub struct Raw {
    /// A checkbox, four texts and a button, instead of six texts.
    pub mixed: bool,
    pub rows: Vec<RawRow>,
    pub presses: Rc<Counter<u64>>,
}

pub type Input = Rc<Raw>;

pub fn raw_row(mixed: bool, key: u64) -> RawRow {
    let texts = if mixed { 4 } else { 6 };
    RawRow {
        key,
        checked: key & 1 == 0,
        texts: (0..texts)
            .map(|column| format!("row {key:05} col {column} a"))
            .collect(),
    }
}

pub fn raw(mixed: bool, rows: usize) -> Input {
    Rc::new(Raw {
        mixed,
        rows: (0..rows as u64).map(|key| raw_row(mixed, key)).collect(),
        presses: Rc::default(),
    })
}

/// Way A's view.
pub fn view_a(input: &Input) -> Table {
    input.rows.iter().fold(Table::new(), |table, row| {
        let mut out = TableRow::new().key(row.key);
        if input.mixed {
            let (presses, key) = (input.presses.clone(), row.key);
            let checkbox = Checkbox::new()
                .checked(row.checked)
                .on_change(move |_| presses.set(presses.get() + key));
            out = out.cell(TableCell::new().child(checkbox));
        }
        for text in &row.texts {
            out = out.cell(TableCell::text(text.clone()));
        }
        if input.mixed {
            let (presses, key) = (input.presses.clone(), row.key);
            let button = Button::new("Edit").on_press(move || presses.set(presses.get() + key));
            out = out.cell(TableCell::new().child(button));
        }
        table.row(out)
    })
}

/// Way B's view.
pub fn view_b(input: &Input) -> TableData {
    let row = |row: &RawRow| {
        let mut cells = Vec::with_capacity(6);
        if input.mixed {
            let (presses, key) = (input.presses.clone(), row.key);
            cells.push(Cell::Checkbox {
                checked: row.checked,
                disabled: false,
                decided: false,
                on_change: Some(Rc::new(move |_| presses.set(presses.get() + key))),
            });
        }
        cells.extend(row.texts.iter().map(|text| Cell::Text(text.clone())));
        if input.mixed {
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
