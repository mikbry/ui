//! The whole selected text, rows that are not mounted included.
//!
//! [`InteractionState::complete_copy`] lists what to read, and each
//! [`CompleteCopy::step`] reads one text or one row. A row that is not mounted
//! is built for its step and removed again (see
//! `AppTree::read_windowed_row`), so it is read as it is at that time.

use std::collections::VecDeque;
use std::fmt;
use std::ops::{ControlFlow, Range};

use mikui_runtime::windowed::ReadRowError;
use mikui_runtime::{AppTree, ClassParseError, NodeId};

use super::{
    collect, path, shown, texts_under, walk, Bounds, CopiedText, Found, TextPosition, END,
};
use crate::interaction::InteractionState;

/// Where a row is cut, as `(nth_text, offset)`, as in
/// [`TextPosition::Row`].
type Cut = (Option<usize>, usize);

const ROW_START: Cut = (None, 0);
const ROW_END: Cut = (Some(END), END);

/// A copy of the whole selection, in progress.
///
/// The tree must stay as it is between the steps, apart from what the steps do
/// themselves, which leaves its revisions alone. A caller that releases the
/// tree in between compares the revision of the root and gives the copy up
/// when it moved.
pub struct CompleteCopy {
    steps: VecDeque<Step>,
    copied: CopiedText,
}

enum Step {
    /// A text outside every collection.
    Text { node: NodeId, range: Range<usize> },
    /// A table row outside every collection, in `container`.
    TableRow { row: NodeId, container: NodeId },
    /// The selected rows of a collection that are still to be read.
    Rows {
        area: NodeId,
        rows: Range<usize>,
        first: Option<(usize, Cut)>,
        last: Option<(usize, Cut)>,
    },
}

/// Why a copy cannot be complete.
#[derive(Debug)]
pub enum CopyError {
    /// A row factory failed.
    Row(ClassParseError),
    /// A selection ends inside a row that is not mounted and that holds a
    /// collection of its own, so the place of that end is not known.
    Unplaced,
    /// The collection or the row is no longer there.
    Changed,
}

impl fmt::Display for CopyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Row(error) => write!(f, "a row could not be built: {error}"),
            Self::Unplaced => f.write_str(
                "the selection ends inside a row that is out of view and holds a collection",
            ),
            Self::Changed => f.write_str("the rows changed during the copy"),
        }
    }
}

impl std::error::Error for CopyError {}

/// The part of a row with collections that is still to be copied.
struct Span {
    /// The text to start at, until it is reached.
    from: Option<(NodeId, usize)>,
    /// The text to stop after.
    to: Option<(NodeId, usize)>,
    ended: bool,
}

impl InteractionState {
    /// Prepare a copy of everything that is selected. `None` in the cases
    /// where [`InteractionState::copied_text`] finds no selection to read.
    /// Nothing is built here.
    pub fn complete_copy(&self, tree: &AppTree) -> Option<CompleteCopy> {
        let selection = self.text_selection(tree)?;
        if selection.is_empty() {
            return None;
        }
        let sight = self.sight();
        let container = selection.container;
        // The same checks as for the mounted part.
        collect(tree, selection, sight)?;
        let (first, last) = selection.ordered(tree)?;
        let low = path(tree, container, first.anchor_node())?;
        let high = path(tree, container, last.anchor_node())?;
        let bounds = Bounds {
            low: Some(&low),
            high: Some(&high),
        };
        let mut steps = VecDeque::new();
        let _ = walk(tree, container, bounds, false, &mut |item| {
            let (Found::Text(node) | Found::Area(node) | Found::TableRow(node)) = item;
            if !shown(tree, node, container, sight) {
                return ControlFlow::Continue(());
            }
            match item {
                Found::Text(node) => {
                    let offset = |end: TextPosition| match end {
                        TextPosition::Node { node: of, offset } if of == node => Some(offset),
                        _ => None,
                    };
                    steps.push_back(Step::Text {
                        node,
                        range: offset(first).unwrap_or(0)..offset(last).unwrap_or(END),
                    });
                }
                Found::TableRow(row) => steps.push_back(Step::TableRow { row, container }),
                Found::Area(area) => {
                    let cut = |end: TextPosition| match end {
                        TextPosition::Row {
                            area: of,
                            row,
                            nth_text,
                            offset,
                        } if of == area => Some((row, (nth_text, offset))),
                        _ => None,
                    };
                    let (first, last) = (cut(first), cut(last));
                    let count = tree.windowed_rows(area).map_or(0, |rows| rows.count);
                    let from = first.map_or(0, |(row, _)| row);
                    let to = last.map_or(count, |(row, _)| row.saturating_add(1).min(count));
                    steps.push_back(Step::Rows {
                        area,
                        rows: from..to,
                        first,
                        last,
                    });
                }
            }
            ControlFlow::Continue(())
        });
        Some(CompleteCopy {
            steps,
            copied: self.new_copy(),
        })
    }
}

impl CompleteCopy {
    /// Read the next text or row. `Ok(false)` when all of it has been read.
    /// At most one row of an outermost collection is built, with the rows of
    /// the collections inside it.
    pub fn step(&mut self, tree: &mut AppTree) -> Result<bool, CopyError> {
        match self.steps.front_mut() {
            None => {}
            Some(Step::Text { node, range }) => {
                self.copied.add(tree, *node, range.clone());
                self.steps.pop_front();
            }
            Some(Step::TableRow { row, container }) => {
                self.copied.table_row(tree, *row, *container);
                self.steps.pop_front();
            }
            Some(Step::Rows {
                area,
                rows,
                first,
                last,
            }) => {
                let (area, first, last) = (*area, *first, *last);
                match rows.next() {
                    Some(row) => {
                        let of = |end: Option<(usize, Cut)>| {
                            end.filter(|&(at, _)| at == row).map(|(_, cut)| cut)
                        };
                        let cuts = of(first).unwrap_or(ROW_START)..of(last).unwrap_or(ROW_END);
                        self.read_row(tree, area, row, cuts)?;
                    }
                    None => {
                        self.steps.pop_front();
                    }
                }
            }
        }
        Ok(!self.steps.is_empty())
    }

    /// The copied text, or `None` when no text was read.
    pub fn finish(self) -> Option<String> {
        self.copied.finish()
    }

    fn read_row(
        &mut self,
        tree: &mut AppTree,
        area: NodeId,
        row: usize,
        cuts: Range<Cut>,
    ) -> Result<(), CopyError> {
        let mounted = tree
            .mounted_windowed_rows(area)
            .iter()
            .any(|&(at, _)| at == row);
        tree.read_windowed_row(area, row, |tree, id| {
            let items = items(tree, id);
            if !items.iter().any(|item| matches!(item, Found::Area(_))) {
                let plain = |(nth, offset): Cut| (nth.unwrap_or(0), offset);
                self.copied
                    .push(tree, id, plain(cuts.start)..plain(cuts.end));
                return Ok(());
            }
            // The texts before the first collection of the row.
            let fixed = items
                .iter()
                .take_while(|item| !matches!(item, Found::Area(_)))
                .filter(|item| matches!(item, Found::Text(_)))
                .count();
            if cuts.start == ROW_END || cuts.end == ROW_START {
                return Ok(());
            }
            // The texts of a collection inside the row count as far as they
            // are mounted, so from there on only a mounted row can place a
            // cut.
            let place = |(nth, offset): Cut| {
                let nth = nth.unwrap_or(0);
                if !mounted && nth >= fixed {
                    return Err(CopyError::Unplaced);
                }
                let node = texts_under(tree, id).get(nth).copied();
                Ok(node.map(|node| (node, offset)))
            };
            let from = if cuts.start == ROW_START {
                None
            } else {
                match place(cuts.start)? {
                    Some(from) => Some(from),
                    None => return Ok(()),
                }
            };
            let to = if cuts.end == ROW_END {
                None
            } else {
                place(cuts.end)?
            };
            let mut span = Span {
                from,
                to,
                ended: false,
            };
            self.read_nested(tree, id, &mut span)
        })
        .map_err(read_error)?
    }

    /// Read the row `id`, and every row of the collections inside it.
    fn read_nested(
        &mut self,
        tree: &mut AppTree,
        id: NodeId,
        span: &mut Span,
    ) -> Result<(), CopyError> {
        // Reading a row inside this one leaves it as it is. A factory that
        // edits a row that is itself temporary shows here and nowhere else.
        let revision = tree.subtree_revision(id);
        for item in items(tree, id) {
            if span.ended {
                break;
            }
            match item {
                Found::Text(node) => {
                    if span.from.is_some_and(|(from, _)| from != node) {
                        continue;
                    }
                    let start = span.from.take().map_or(0, |(_, offset)| offset);
                    let end = match span.to {
                        Some((to, offset)) if to == node => {
                            span.ended = true;
                            offset
                        }
                        _ => END,
                    };
                    if shown(tree, node, id, self.copied.sight()) {
                        self.copied.add(tree, node, start..end);
                    }
                }
                Found::TableRow(row) => {
                    if span.from.is_none() {
                        self.copied.table_row(tree, row, id);
                    }
                }
                Found::Area(area) => {
                    if !shown(tree, area, id, self.copied.sight()) {
                        let holds = |end: Option<(NodeId, usize)>| {
                            end.is_some_and(|(node, _)| row_holding(tree, area, node).is_some())
                        };
                        // An end in a hidden collection still counts.
                        span.ended = holds(span.to);
                        if holds(span.from) {
                            span.from = None;
                        }
                        continue;
                    }
                    // Before the start, only the mounted row that holds it,
                    // and those after it, are of interest.
                    let first = match span.from {
                        Some((from, _)) => match row_holding(tree, area, from) {
                            Some(row) => row,
                            None => continue,
                        },
                        None => 0,
                    };
                    let count = tree.windowed_rows(area).map_or(0, |rows| rows.count);
                    for row in first..count {
                        if span.ended {
                            break;
                        }
                        tree.read_windowed_row(area, row, |tree, id| {
                            self.read_nested(tree, id, span)
                        })
                        .map_err(read_error)??;
                        if tree.subtree_revision(id) != revision {
                            return Err(CopyError::Changed);
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

/// The texts and collections of a row, in order.
fn items(tree: &AppTree, row: NodeId) -> Vec<Found> {
    let mut items = Vec::new();
    let _ = walk(tree, row, Bounds::ALL, false, &mut |item| {
        items.push(item);
        ControlFlow::Continue(())
    });
    items
}

/// The index of the mounted row of `area` that `node` is in.
fn row_holding(tree: &AppTree, area: NodeId, node: NodeId) -> Option<usize> {
    let mut current = tree.get(node)?;
    while current.parent? != area {
        current = tree.get(current.parent?)?;
    }
    let rows = tree.mounted_windowed_rows(area);
    rows.iter()
        .find_map(|&(row, id)| (id == current.id).then_some(row))
}

fn read_error(error: ReadRowError) -> CopyError {
    match error {
        ReadRowError::Build(error) => CopyError::Row(error),
        ReadRowError::Missing => CopyError::Changed,
    }
}
