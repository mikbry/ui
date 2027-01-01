//! What a Table's cells have before any class: padding, and text that does not
//! wrap. Nothing here applies to a character grid.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use mikui_runtime::{AppTree, NodeId, NodeKind, ResolvedStyle, TableCellKind, TableSectionKind};
use mikui_style::measured::shadcn_nova::table_cell::{cell_padding, head_padding, HEAD_HEIGHT};
use mikui_style::measured::shadcn_nova::table_row::{
    row_border_width, Section, FOOTER_BORDER_WIDTH,
};

use crate::measure::LeafMeasure;

/// A cell's default padding, in logical order.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct CellPadding {
    pub start: f32,
    pub end: f32,
    pub top: f32,
    pub bottom: f32,
}

/// The tree's address keeps the ids of two trees apart.
type Key = (usize, NodeId);

#[derive(Default)]
struct Pass {
    depth: usize,
    cells: HashMap<Key, CellPadding>,
    unwrapped: HashSet<Key>,
}

thread_local! {
    static PASS: RefCell<Pass> = RefCell::default();
}

/// Keeps what is found about cells until the outermost layout call returns.
pub(crate) struct PassGuard;

impl PassGuard {
    pub(crate) fn new() -> Self {
        PASS.with(|pass| pass.borrow_mut().depth += 1);
        Self
    }
}

impl Drop for PassGuard {
    fn drop(&mut self) {
        PASS.with(|pass| {
            let mut pass = pass.borrow_mut();
            pass.depth -= 1;
            if pass.depth == 0 {
                pass.cells.clear();
                pass.unwrapped.clear();
            }
        });
    }
}

fn key(tree: &AppTree, id: NodeId) -> Key {
    (std::ptr::from_ref(tree) as usize, id)
}

/// Walk one cell, once in a pass. `nowrap` is what its text inherits where no
/// class inside the cell, or on it, says otherwise.
pub(crate) fn note_cell(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    cell: NodeId,
    nowrap: bool,
) {
    let seen = PASS.with(|pass| pass.borrow().cells.contains_key(&key(tree, cell)));
    if measure.is_character_grid() || seen {
        return;
    }
    let mut checkbox = false;
    let mut unwrapped = Vec::new();
    let mut pending = vec![(cell, nowrap)];
    while let Some((id, inherited)) = pending.pop() {
        let Some(node) = tree.get(id) else {
            continue;
        };
        let nowrap = node
            .resolved
            .at_viewport(viewport_width)
            .whitespace_nowrap
            .unwrap_or(inherited);
        match &node.kind {
            NodeKind::Text(_) if nowrap => unwrapped.push(key(tree, id)),
            NodeKind::Custom { type_name, .. } if type_name == "checkbox" => checkbox = true,
            // Its cells are walked for themselves.
            NodeKind::Table(_) => continue,
            _ => {}
        }
        pending.extend(node.children.iter().map(|&child| (child, nowrap)));
    }
    let head = matches!(
        tree.get(cell).map(|node| &node.kind),
        Some(NodeKind::TableCell(props)) if props.kind != TableCellKind::Data
    );
    let edges = if head {
        head_padding(checkbox)
    } else {
        cell_padding(checkbox)
    };
    let mut padding = CellPadding {
        start: edges.left,
        end: edges.right,
        top: edges.top,
        bottom: edges.bottom,
    };
    // A measurer whose own sheet pads cells names the inline side.
    let sheet = measure.table_cell_padding();
    if sheet > 0.0 {
        (padding.start, padding.end) = (sheet, sheet);
    }
    PASS.with(|pass| {
        let mut pass = pass.borrow_mut();
        pass.cells.insert(key(tree, cell), padding);
        pass.unwrapped.extend(unwrapped);
    });
}

/// The default padding of a cell that [`note_cell`] has seen.
pub(crate) fn default_padding(tree: &AppTree, id: NodeId) -> Option<CellPadding> {
    PASS.with(|pass| pass.borrow().cells.get(&key(tree, id)).copied())
}

/// Whether the text `id` stays on one line.
pub(crate) fn unwrapped(tree: &AppTree, id: NodeId) -> bool {
    PASS.with(|pass| {
        let pass = pass.borrow();
        !pass.unwrapped.is_empty() && pass.unwrapped.contains(&key(tree, id))
    })
}

/// The least height of a cell, its share of the lines included.
pub(crate) fn least_height(tree: &AppTree, cell: NodeId) -> f32 {
    match tree.get(cell).map(|node| &node.kind) {
        Some(NodeKind::TableCell(props)) if props.kind != TableCellKind::Data => HEAD_HEIGHT,
        _ => 0.0,
    }
}

/// Each row's share of the lines above and below it. `rows` are the visible
/// rows of each section, in order.
pub(crate) fn line_shares(tree: &AppTree, sections: &[(NodeId, usize)]) -> Vec<(f32, f32)> {
    let mut rows = Vec::new();
    for &(id, count) in sections {
        let section = match tree.get(id).map(|node| &node.kind) {
            Some(NodeKind::TableSection(props)) => match props.kind {
                TableSectionKind::Header => Section::Header,
                TableSectionKind::Footer => Section::Footer,
                _ => Section::Body,
            },
            _ => Section::Body,
        };
        rows.extend((0..count).map(|row| (section, row + 1 == count)));
    }
    let mut shares = vec![(0.0, 0.0); rows.len()];
    for below in 1..rows.len() {
        let (upper, upper_last) = rows[below - 1];
        let (lower, lower_last) = rows[below];
        let mut line = row_border_width(upper, upper_last)
            .bottom
            .max(row_border_width(lower, lower_last).top);
        if lower == Section::Footer && upper != Section::Footer {
            line = line.max(FOOTER_BORDER_WIDTH.top);
        }
        shares[below - 1].1 = line / 2.0;
        shares[below].0 = line / 2.0;
    }
    shares
}

/// Whether a cell arranges its content by itself over its whole height, and so
/// is not centred as one block.
pub(crate) fn fills_own_height(style: &ResolvedStyle) -> bool {
    style.justify_center || style.justify_between || style.justify_around || style.justify_evenly
}
