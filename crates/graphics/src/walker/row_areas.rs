//! Where a Table's rows are, for their hover ground. A row takes no input, so
//! its area is no hit entry of the walk: it travels among them, to be clipped
//! and transformed as they are, and is taken out at the end.

use mikui_runtime::view_geometry::is_overlay;
use mikui_runtime::{AppTree, NodeId};

use super::HitTestEntry;
use crate::types::{CornerRadii, Point, Rect, Size};

/// One row as a walk painted it.
#[derive(Debug, Clone, PartialEq)]
pub struct RowArea {
    entry: HitTestEntry,
    /// The hit entries from here on are painted over the row's ground.
    after: usize,
}

/// An endless box, which no control has: it tells a row from a hit. A negative
/// width is the mark of a passive hover, a negative height that of a text.
const MARK: Rect = Rect::new(
    Point::new(0.0, 0.0),
    Size::new(f32::INFINITY, f32::INFINITY),
);

pub(super) fn entry(node: NodeId, rect: Rect) -> HitTestEntry {
    HitTestEntry {
        node,
        rect,
        action: None,
        disabled: true,
        corner_radii: CornerRadii::all(0.0),
        clip_rect: None,
        rounded_clip: None,
        value_rect: Some(MARK),
        transform: None,
    }
}

pub(super) fn is_entry(hit: &HitTestEntry) -> bool {
    hit.value_rect == Some(MARK)
}

/// Take the rows out of `hits`.
pub(super) fn take(hits: &mut Vec<HitTestEntry>) -> Vec<RowArea> {
    let mut rows = Vec::new();
    let mut kept = 0;
    hits.retain(|hit| {
        let row = is_entry(hit);
        if row {
            rows.push(RowArea {
                entry: hit.clone(),
                after: kept,
            });
        } else {
            kept += 1;
        }
        !row
    });
    rows
}

impl RowArea {
    pub fn node(&self) -> NodeId {
        self.entry.node
    }

    /// How many of the walk's hit entries are painted before the row.
    pub fn after(&self) -> usize {
        self.after
    }

    /// For a host that puts entries among those hits.
    pub fn set_after(&mut self, after: usize) {
        self.after = after;
    }
}

/// Whether `node` is inside `row`, and not in a panel that only hangs off
/// something in it.
fn inside(tree: &AppTree, row: NodeId, node: NodeId) -> bool {
    let mut at = Some(node);
    while let Some(id) = at {
        if id == row {
            return true;
        }
        if is_overlay(tree, id) {
            return false;
        }
        at = tree.get(id).and_then(|node| node.parent);
    }
    false
}

/// The rows under `point`, as CSS `:hover` has them: the pointer is in the
/// row's box and nothing outside the row is painted there over it. `hits` are
/// those of the same walk, with what the host painted since.
pub fn rows_under(
    tree: &AppTree,
    rows: &[RowArea],
    hits: &[HitTestEntry],
    point: Point,
) -> Vec<NodeId> {
    rows.iter()
        .filter(|row| crate::pointer::entry_local_cursor(&row.entry, point).is_some())
        .filter(|row| {
            let id = row.entry.node;
            !hits.iter().skip(row.after).any(|hit| {
                !inside(tree, id, hit.node)
                    && crate::pointer::entry_local_cursor(hit, point).is_some()
            })
        })
        .map(|row| row.entry.node)
        .collect()
}
