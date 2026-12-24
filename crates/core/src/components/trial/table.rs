//! Way B for a table: compare what the view declared, then patch the live
//! nodes. A run builds no tree.
//!
//! The first build is the ordinary lowering. A row that is new, or whose cells
//! changed their sort, is built alone and applied with the comparison of way A.
//! Row selection, headers, footers and cell classes are not covered.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use mikui_runtime::reconcile::{reconcile_within, NodeKey, ReconcileError};
use mikui_runtime::tree::Retired;
use mikui_runtime::{ActionId, AppTree, NodeId, NodeKind, StyleClass, TableSectionKind};
use serde_json::json;

use super::{Trial, Update};
use crate::components::{Button, Checkbox, Table, TableCell, TableRow};

/// What a table view declares: a plain value and its handlers.
#[derive(Clone, Default)]
pub struct TableData {
    pub rows: Vec<Row>,
}

#[derive(Clone)]
pub struct Row {
    pub key: u64,
    pub class: String,
    pub cells: Vec<Cell>,
}

#[derive(Clone)]
pub enum Cell {
    Text(String),
    Checkbox {
        checked: bool,
        disabled: bool,
        decided: bool,
        on_change: Option<Rc<dyn Fn(bool)>>,
    },
    Button {
        label: String,
        disabled: bool,
        on_press: Option<Rc<dyn Fn()>>,
    },
}

impl Cell {
    /// Cells of one shape can be patched; others are built again.
    fn shape(&self) -> (std::mem::Discriminant<Self>, bool, bool) {
        let (handler, decided) = match self {
            Self::Text(_) => (false, false),
            Self::Checkbox {
                decided, on_change, ..
            } => (on_change.is_some(), *decided),
            Self::Button { on_press, .. } => (on_press.is_some(), false),
        };
        (std::mem::discriminant(self), handler, decided)
    }

    fn component(&self) -> TableCell {
        match self {
            Self::Text(text) => TableCell::text(text.clone()),
            Self::Checkbox {
                checked,
                disabled,
                decided,
                on_change,
            } => {
                let mut checkbox = Checkbox::new().checked(*checked).disabled(*disabled);
                if let Some(handler) = on_change.clone() {
                    checkbox = checkbox.on_change(move |on| handler(on));
                }
                if *decided {
                    checkbox = checkbox.trial_decided();
                }
                TableCell::new().child(checkbox)
            }
            Self::Button {
                label,
                disabled,
                on_press,
            } => {
                let mut button = Button::new(label.clone()).disabled(*disabled);
                if let Some(handler) = on_press.clone() {
                    button = button.on_press(move || handler());
                }
                TableCell::new().child(button)
            }
        }
    }
}

impl Row {
    fn component(&self) -> TableRow {
        let row = TableRow::new().key(self.key).class(self.class.clone());
        self.cells
            .iter()
            .fold(row, |row, cell| row.cell(cell.component()))
    }
}

impl TableData {
    /// The table this data declares.
    pub fn component(&self) -> Table {
        self.rows
            .iter()
            .fold(Table::new(), |table, row| table.row(row.component()))
    }
}

/// A table that compares [`TableData`] with the data it shows. `describe`
/// turns the input into that data, as the view of way A turns it into a
/// [`Table`], so that both ways start from the same input.
pub struct DescribedTable<Input> {
    trial: Trial,
    describe: fn(&Input) -> TableData,
    shown: Option<TableData>,
}

impl<Input> DescribedTable<Input> {
    pub fn new(describe: fn(&Input) -> TableData) -> Self {
        Self {
            trial: Trial::default(),
            describe,
            shown: None,
        }
    }
}

impl<Input> Update<Input> for DescribedTable<Input> {
    fn update(&mut self, input: Input) -> Result<(), ReconcileError> {
        let data = (self.describe)(&input);
        let mut keys = HashSet::new();
        for row in &data.rows {
            if !keys.insert(row.key) {
                return Err(ReconcileError::DuplicateKey(NodeKey::from(row.key)));
            }
        }
        match &self.shown {
            None => self.trial.run(data.component())?,
            // What a run replaces is dropped as in way A: after the borrow.
            Some(shown) => Retired::with_borrow(&self.trial.live, |live, retired| {
                patch(&self.trial, shown, &data, &mut retired.scope(live))
            })?,
        }
        // The old data, with its handlers, is dropped after the borrow.
        self.shown = Some(data);
        Ok(())
    }

    fn trial(&self) -> &Trial {
        &self.trial
    }
}

fn children(tree: &AppTree, id: NodeId) -> Vec<NodeId> {
    tree.get(id)
        .map_or_else(Vec::new, |node| node.children.clone())
}

fn patch(
    trial: &Trial,
    shown: &TableData,
    data: &TableData,
    live: &mut AppTree,
) -> Result<(), ReconcileError> {
    let table = children(live, live.root())[0];
    let section = match children(live, table).first() {
        Some(&section) => section,
        None if data.rows.is_empty() => return Ok(()),
        None => {
            let kind = TableSectionKind::Body;
            let id = live.push_table_section_unchecked(table, kind, StyleClass::default());
            live.set_key(id, NodeKey::Text(format!("{kind:?}")));
            id
        }
    };
    let before: HashMap<u64, (NodeId, &Row)> = shown
        .rows
        .iter()
        .zip(children(live, section))
        .map(|(row, id)| (row.key, (id, row)))
        .collect();
    let kept: HashSet<u64> = data.rows.iter().map(|row| row.key).collect();
    for (key, &(id, _)) in &before {
        if !kept.contains(key) {
            live.remove_node(id);
        }
    }

    let mut order = Vec::with_capacity(data.rows.len());
    for row in &data.rows {
        let (id, old) = match before.get(&row.key) {
            Some(&(id, old)) => (id, Some(old)),
            None => {
                let class = StyleClass::from_str(row.class.clone());
                let id = live.push_table_row_unchecked(section, class);
                live.set_key(id, NodeKey::from(row.key));
                (id, None)
            }
        };
        order.push(id);
        if old.is_some_and(|old| old.class != row.class) {
            let _ = live.set_class(id, &row.class);
        }
        let same_shape = old.is_some_and(|old| {
            let shapes = |row: &Row| row.cells.iter().map(Cell::shape).collect::<Vec<_>>();
            shapes(old) == shapes(row)
        });
        if let (Some(old), true) = (old, same_shape) {
            for ((cell, old), new) in children(live, id).iter().zip(&old.cells).zip(&row.cells) {
                patch_cell(live, children(live, *cell)[0], old, new);
            }
        } else {
            let spare = trial.build(Table::new().row(row.component()));
            let spare_row = (0..3).fold(spare.0.root(), |id, _| children(&spare.0, id)[0]);
            reconcile_within(live, id, spare.0, spare_row)?;
        }
    }
    live.reorder_children(section, &order);
    if order.is_empty() {
        live.remove_node(section);
    }
    Ok(())
}

/// Patch one cell's node. The shapes are equal.
fn patch_cell(live: &mut AppTree, node: NodeId, old: &Cell, new: &Cell) {
    match new {
        Cell::Text(text) => {
            if !matches!(old, Cell::Text(before) if before == text) {
                live.set_text(node, text);
            }
        }
        Cell::Checkbox {
            checked,
            disabled,
            decided,
            on_change,
        } => {
            let Some(NodeKind::Custom { props, .. }) = live.get(node).map(|node| &node.kind) else {
                return;
            };
            let mut props = props.clone();
            props["disabled"] = json!(disabled);
            if *decided {
                props["checked"] = json!(checked);
            }
            if let Some(handler) = on_change {
                for (name, value) in [("on_check_action", true), ("on_uncheck_action", false)] {
                    let id = serde_json::from_value::<ActionId>(props[name].clone());
                    if let Ok(id) = id {
                        let handler = handler.clone();
                        live.replace_handler(id, move |ctx| {
                            handler(value);
                            ctx.mark_dirty();
                        });
                    }
                }
            }
            live.set_custom_props(node, &props);
        }
        Cell::Button {
            label,
            disabled,
            on_press,
        } => {
            live.set_button_state(node, label, *disabled);
            let Some(NodeKind::Button(button)) = live.get(node).map(|node| &node.kind) else {
                return;
            };
            if let (Some(id), Some(handler)) = (button.on_press, on_press.clone()) {
                live.replace_handler(id, move |ctx| {
                    handler();
                    ctx.mark_dirty();
                });
            }
        }
    }
}
