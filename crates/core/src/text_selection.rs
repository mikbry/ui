//! Selection of ordinary text: what can be selected, the selection of a window
//! and the text that a copy gives.
//!
//! A Text takes part when its nearest
//! [`selectable`](crate::components::View::selectable) setting is `true` and
//! neither it nor a node around it is a control. The text of a field is never
//! a `Text` node, and the parts that show a field's value are inside a
//! control, so no field value takes part. Preformatted text, as in a code
//! block, does not take part.
//!
//! A selection belongs to one container (see [`selection_container`]) and is
//! kept in [`InteractionState`]. Offsets are byte offsets in the source of a
//! text (for rich text, `RichText::as_str()`), on a character boundary.
//! A selection with no range stays when its text changes, for Select all, but
//! it is not extended from there.
//!
//! A host calls [`InteractionState::refresh_text_selection`] after each view
//! run, after it changes the mounted rows of a collection, and when the
//! viewport width changes or a popover opens or closes. It calls
//! [`InteractionState::yield_to_field_selection`] after input that can select
//! text in a field. The other direction needs no call: the methods that set a
//! text selection take the tree and clear the range of the focused field.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::ops::{ControlFlow, Range};

use mikui_runtime::view_geometry::ElementAttributes;
use mikui_runtime::{AccessRole, AccessSemantics, AppTree, Node, NodeId, NodeKind};
use mikui_style::element::PreformattedText;

use crate::components::view_input::{EditorProjection, ViewInput};
use crate::components::{alert_dialog, overlay, popover};
use crate::headless::text_edit::{line_range, word_range};
use crate::interaction::InteractionState;

mod complete;
pub use complete::{CompleteCopy, CopyError};

/// The end of a row, as `nth_text` and as `offset`.
const END: usize = usize::MAX;

/// One end of a text selection.
///
/// In a collection that mounts only the rows in view, the position of a text in
/// a row is the `Row` form. With collections inside one another, the outermost
/// one inside the container is named. A container that is itself inside a row
/// uses the `Node` form, and its selection ends when the row leaves the tree.
///
/// In the `Row` form, `nth_text` is `None` for the start of the whole row,
/// which comes before `Some(0)`, the first text that is mounted in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextPosition {
    /// In a text that is in the tree.
    Node { node: NodeId, offset: usize },
    /// In a row of a collection that mounts only the rows in view. The row may
    /// leave the tree and come back as another node. `nth_text` counts the
    /// selectable texts of the row, those hidden at the current width too.
    Row {
        area: NodeId,
        row: usize,
        nth_text: Option<usize>,
        offset: usize,
    },
}

impl TextPosition {
    /// The position before the first text of a row.
    pub fn row_start(area: NodeId, row: usize) -> Self {
        Self::Row {
            area,
            row,
            nth_text: None,
            offset: 0,
        }
    }

    /// The position after the last text of a row, which need not be known.
    pub fn row_end(area: NodeId, row: usize) -> Self {
        Self::Row {
            area,
            row,
            nth_text: Some(END),
            offset: END,
        }
    }

    /// The position of `offset` in the text `node` of `container`. The offset
    /// is moved back to a character boundary. `None` when `node` is not one of
    /// the selectable texts of the container.
    pub fn at(tree: &AppTree, container: NodeId, node: NodeId, offset: usize) -> Option<Self> {
        let text = source(tree, node)?;
        let offset = boundary(text, offset);
        if !is_container(tree, container) {
            return None;
        }
        let mut current = tree.get(node)?;
        let mut child = node;
        let mut row = None;
        loop {
            if tree.local_selectable(current.id) == Some(false) || is_control(tree, current) {
                return None;
            }
            if current.id == container {
                break;
            }
            if tree.windowed_rows(current.id).is_some() {
                // The last one found is the outermost.
                row = Some((current.id, child));
            }
            child = current.id;
            current = tree.get(current.parent?)?;
        }
        let Some((area, row)) = row else {
            return Some(Self::Node { node, offset });
        };
        let &(index, _) = tree
            .mounted_windowed_rows(area)
            .iter()
            .find(|(_, id)| *id == row)?;
        let nth_text = texts_under(tree, row).iter().position(|&id| id == node)?;
        Some(Self::Row {
            area,
            row: index,
            nth_text: Some(nth_text),
            offset,
        })
    }

    /// The text and offset of this position, if it is mounted now.
    pub fn mounted(&self, tree: &AppTree) -> Option<(NodeId, usize)> {
        match *self {
            Self::Node { node, offset } => Some((node, boundary(source(tree, node)?, offset))),
            Self::Row {
                area,
                row,
                nth_text,
                offset,
            } => {
                let &(_, id) = tree
                    .mounted_windowed_rows(area)
                    .iter()
                    .find(|&&(index, _)| index == row)?;
                let texts = texts_under(tree, id);
                let (node, offset) = match nth_text {
                    None => (*texts.first()?, 0),
                    Some(nth) => match texts.get(nth) {
                        Some(&node) => (node, offset),
                        None => (*texts.last()?, END),
                    },
                };
                Some((node, boundary(source(tree, node)?, offset)))
            }
        }
    }

    /// Which of two positions comes first in the tree. A row compares with
    /// another collection or a text by the place of its area. `None` when a
    /// node of either position is gone.
    pub fn compare(&self, tree: &AppTree, other: &Self) -> Option<Ordering> {
        match (*self, *other) {
            (
                Self::Node { node, offset },
                Self::Node {
                    node: other,
                    offset: other_offset,
                },
            ) if node == other => Some(offset.cmp(&other_offset)),
            (
                Self::Row {
                    area,
                    row,
                    nth_text,
                    offset,
                },
                Self::Row {
                    area: other_area,
                    row: other_row,
                    nth_text: other_nth,
                    offset: other_offset,
                },
            ) if area == other_area => {
                Some((row, nth_text, offset).cmp(&(other_row, other_nth, other_offset)))
            }
            _ => {
                let root = tree.root();
                let first = path(tree, root, self.anchor_node())?;
                Some(first.cmp(&path(tree, root, other.anchor_node())?))
            }
        }
    }

    /// The node that places this position in the tree.
    fn anchor_node(&self) -> NodeId {
        match *self {
            Self::Node { node, .. } => node,
            Self::Row { area, .. } => area,
        }
    }

    /// Whether the nodes and the row that this position names still exist.
    fn exists(&self, tree: &AppTree) -> bool {
        match *self {
            Self::Node { node, .. } => tree.get(node).is_some(),
            Self::Row { area, row, .. } => tree
                .windowed_rows(area)
                .is_some_and(|rows| row < rows.count),
        }
    }
}

/// The text selection of a window.
///
/// `anchor` is where the selection began and `focus` is the end that moves;
/// either may come first. Equal ends select nothing and still name the
/// container, for Select all.
#[derive(Clone, Debug)]
pub struct TextSelection {
    pub container: NodeId,
    pub anchor: TextPosition,
    pub focus: TextPosition,
    kept: Kept,
}

impl TextSelection {
    /// The two ends, the first in tree order first. `None` when a node of an
    /// end is gone.
    pub fn ordered(&self, tree: &AppTree) -> Option<(TextPosition, TextPosition)> {
        Some(match self.anchor.compare(tree, &self.focus)? {
            Ordering::Greater => (self.focus, self.anchor),
            _ => (self.anchor, self.focus),
        })
    }

    fn is_empty(&self) -> bool {
        self.anchor == self.focus
    }
}

/// What was selected at the last refresh.
///
/// The sources are kept as they are, not as hashes: the comparison is exact and
/// the memory is bounded by the text that is mounted and selected.
#[derive(Clone, Debug, Default)]
struct Kept {
    /// The selected texts outside collections, in order.
    texts: Vec<(NodeId, String)>,
    /// The selected texts of each mounted row in the selection.
    rows: HashMap<(NodeId, usize), Vec<String>>,
    /// The text at the anchor and at the focus, kept while its row is away.
    ends: [Option<String>; 2],
    /// The selected bytes of each mounted text.
    ranges: HashMap<NodeId, Range<usize>>,
    /// The texts, outside collections, in a modal panel that is open between
    /// the two ends. They are not of the selection until it closes. A row is
    /// compared whole, because its positions count all of its texts.
    modal: HashSet<NodeId>,
}

/// The container of a selection that starts on `node`: the outermost View
/// around it, or itself, that sets `selectable(true)`, without crossing a
/// `selectable(false)`. A selectable Text with no such View is its own
/// container. `None` when the node is in neither.
///
/// A selection does not reach past a modal panel, that of an open Dialog,
/// AlertDialog or Drawer: when the node is in one and the panel is where text
/// can be selected, the panel is the container.
pub fn selection_container(tree: &AppTree, node: NodeId) -> Option<NodeId> {
    let mut current = tree.get(node)?;
    let mut view = None;
    let mut text = None;
    loop {
        match tree.local_selectable(current.id) {
            Some(false) => break,
            Some(true) if matches!(current.kind, NodeKind::View(_)) => view = Some(current.id),
            Some(true) => text = Some(current.id),
            None => {}
        }
        if is_open_modal_panel(tree, current) && tree.selectable_scope(current.id) == Some(true) {
            return Some(current.id);
        }
        let Some(parent) = current.parent else { break };
        current = tree.get(parent)?;
    }
    view.or_else(|| text.filter(|&id| takes_part(tree, id)))
}

/// Whether `node` is the panel of an open Dialog, AlertDialog or modal Drawer.
fn is_open_modal_panel(tree: &AppTree, node: &Node) -> bool {
    if overlay::is_open_modal(tree, node.id) {
        return true;
    }
    let root = node.parent.and_then(|root| tree.get(root));
    matches!(
        root.map(|root| root.children.as_slice()),
        Some(&[trigger, panel, ..])
            if panel == node.id && alert_dialog::is_alert_dialog_open(tree, trigger)
    )
}

/// The container of a selection that starts on an empty part of `node`, one
/// that has no selectable text under the pointer. `None` for a control or a
/// part of one, and outside every container.
pub fn container_at(tree: &AppTree, node: NodeId) -> Option<NodeId> {
    if inside_control(tree, node) {
        return None;
    }
    selection_container(tree, node).filter(|&id| is_container(tree, id))
}

/// Whether the text of `node` can be selected.
pub fn takes_part(tree: &AppTree, node: NodeId) -> bool {
    source(tree, node).is_some()
        && tree.selectable_scope(node) == Some(true)
        && !inside_control(tree, node)
}

/// What, besides the tree, decides whether a node is on screen.
#[derive(Clone, Copy)]
struct Sight<'a> {
    width: Option<f32>,
    open_popovers: &'a [NodeId],
}

/// Assembles the copied text, one subtree at a time.
///
/// Texts in two cells of one table row are separated by a tab for each step
/// between the cells, so an empty cell keeps its place. Any other two texts,
/// two of one cell included, are separated by a line break. When the copy
/// covers more than one row, the cells without selectable text at the start of
/// the first row and at the end of the last keep their places too. The empty
/// table rows inside a cell keep theirs only next to text of the tables there.
#[derive(Clone, Debug, Default)]
pub struct CopiedText {
    viewport_width: Option<f32>,
    open_popovers: Vec<NodeId>,
    text: String,
    last: Option<Option<Cell>>,
    /// Tabs for the empty cells before the first text.
    leading: usize,
    /// Whether the texts are from more than one row.
    rows: bool,
    /// The empty table rows since the last text.
    empty_rows: Vec<EmptyRow>,
    /// Keep one mark for the part of each text instead of the part, to learn
    /// whether anything would be written.
    measure: bool,
    /// The cells around the table row of the last text.
    cells: Vec<NodeId>,
}

#[derive(Clone, Copy, Debug)]
struct EmptyRow {
    tabs: usize,
    /// For a row inside a cell: that cell, and whether a row of a table in it
    /// has the text before this one.
    nested: Option<(NodeId, bool)>,
}

/// A visible cell and its place among the visible cells of its row.
#[derive(Clone, Copy, Debug)]
struct Cell {
    row: NodeId,
    at: usize,
    count: usize,
    /// The cell's place if no cell before it has selectable text, else zero.
    empty_before: usize,
    /// The cells after it if none of them has selectable text, else zero.
    empty_after: usize,
}

impl CopiedText {
    /// Text hidden at `viewport_width` is left out. With `None`, what a node's
    /// classes hide without a width breakpoint is. The text of a popover panel
    /// is left out too: every popover counts as closed.
    pub fn new(viewport_width: Option<f32>) -> Self {
        Self {
            viewport_width,
            ..Self::default()
        }
    }

    /// Add the selectable texts below `subtree_root`, such as a row of a
    /// collection. The root must be where text can be selected. `range` runs
    /// from `(nth_text, offset)` to `(nth_text, offset)`, counting the
    /// selectable texts of the subtree; `usize::MAX` stands for the end. A
    /// table row in the range that has no text keeps its place, as a line of
    /// its tabs, when a text was added before it and one is added after it.
    pub fn push(&mut self, tree: &AppTree, subtree_root: NodeId, range: Range<(usize, usize)>) {
        let mut next = 0;
        for item in texts_and_rows(tree, subtree_root) {
            let node = match item {
                Under::Text(node) => node,
                Under::TableRow(row) => {
                    if (range.start.0..=range.end.0).contains(&next) {
                        self.table_row(tree, row, subtree_root);
                    }
                    continue;
                }
            };
            let nth = next;
            next += 1;
            if nth < range.start.0
                || nth > range.end.0
                || !shown(tree, node, subtree_root, self.sight())
            {
                continue;
            }
            let start = if nth == range.start.0 {
                range.start.1
            } else {
                0
            };
            let end = if nth == range.end.0 { range.end.1 } else { END };
            self.add(tree, node, start..end);
        }
    }

    /// The assembled text, or `None` when no text was added.
    pub fn finish(self) -> Option<String> {
        let last = self.last?;
        if !self.rows {
            return Some(self.text);
        }
        let trailing = last.map_or(0, |cell| cell.empty_after);
        let mut text = "\t".repeat(self.leading);
        text.push_str(&self.text);
        text.extend(std::iter::repeat_n('\t', trailing));
        Some(text)
    }

    fn sight(&self) -> Sight<'_> {
        Sight {
            width: self.viewport_width,
            open_popovers: &self.open_popovers,
        }
    }

    /// Note a table row on the way, `root` being what it must show under. One
    /// with no text to copy gets its line when a later text is added.
    fn table_row(&mut self, tree: &AppTree, row: NodeId, root: NodeId) {
        let sight = self.sight();
        if self.last.is_none() || !shown(tree, row, root, sight) {
            return;
        }
        let filled = texts_and_rows(tree, row)
            .into_iter()
            .any(|item| match item {
                Under::Text(text) => {
                    shown(tree, text, row, sight)
                        && source(tree, text).is_some_and(|source| !source.is_empty())
                }
                Under::TableRow(_) => false,
            });
        // The texts of a collection in the row may all be out of view.
        if filled || holds_collection(tree, row, sight) {
            return;
        }
        let cells = visible_cells(tree, row, sight).len();
        if cells > 0 {
            let nested = cells_around(tree, row)
                .next()
                .map(|cell| (cell, self.cells.contains(&cell)));
            self.empty_rows.push(EmptyRow {
                tabs: cells - 1,
                nested,
            });
        }
    }

    fn add(&mut self, tree: &AppTree, node: NodeId, range: Range<usize>) {
        let Some(source) = source(tree, node).filter(|source| !source.is_empty()) else {
            return;
        };
        let cell = cell_of(tree, node, self.sight());
        if self.last.is_none() {
            self.leading = cell.map_or(0, |cell| cell.empty_before);
        }
        let cells: Vec<_> = ancestors(tree, node)
            .find(|node| matches!(node.kind, NodeKind::TableRow(_)))
            .into_iter()
            .flat_map(|row| cells_around(tree, row.id))
            .collect();
        // Empty rows in a cell with no table text to copy next to them do not
        // come between the texts around that cell.
        self.empty_rows.retain(|row| {
            row.nested
                .is_none_or(|(cell, before)| before || cells.contains(&cell))
        });
        self.cells = cells;
        if let Some(last) = self.last.filter(|_| !self.empty_rows.is_empty()) {
            self.rows = true;
            self.tabs(last.map_or(0, |last| last.count - 1 - last.at));
            for row in std::mem::take(&mut self.empty_rows) {
                self.text.push('\n');
                self.tabs(row.tabs);
            }
            self.text.push('\n');
            self.tabs(cell.map_or(0, |cell| cell.at));
        } else if let Some(last) = self.last {
            match (last, cell) {
                (Some(last), Some(cell)) if last.row == cell.row && last.at < cell.at => {
                    self.tabs(cell.at - last.at);
                }
                (Some(last), Some(cell)) if last.row == cell.row => self.text.push('\n'),
                _ => {
                    self.rows = true;
                    self.tabs(last.map_or(0, |last| last.count - 1 - last.at));
                    self.text.push('\n');
                    self.tabs(cell.map_or(0, |cell| cell.at));
                }
            }
        }
        let start = boundary(source, range.start);
        let end = boundary(source, range.end).max(start);
        if !self.measure {
            self.text.push_str(&source[start..end]);
        } else if end > start {
            self.text.push('.');
        }
        self.last = Some(cell);
    }

    fn tabs(&mut self, count: usize) {
        self.text.extend(std::iter::repeat_n('\t', count));
    }
}

impl InteractionState {
    fn sight(&self) -> Sight<'_> {
        Sight {
            width: self.viewport_width,
            open_popovers: &self.open_popovers,
        }
    }

    /// The mounted selectable texts of a container that are on screen at
    /// [`viewport_width`](Self::viewport_width), with the popovers of
    /// [`open_popovers`](Self::open_popovers) open, in tree order.
    pub fn selectable_texts(&self, tree: &AppTree, container: NodeId) -> Vec<NodeId> {
        if !is_container(tree, container) {
            return Vec::new();
        }
        let mut texts = texts_under(tree, container);
        texts.retain(|&id| shown(tree, id, container, self.sight()));
        texts
    }

    /// The text selection of the window.
    pub fn text_selection(&self, tree: &AppTree) -> Option<&TextSelection> {
        self.text_selection
            .as_ref()
            .filter(|selection| self.answers(tree, selection.container))
    }

    pub fn clear_text_selection(&mut self) {
        self.text_selection = None;
    }

    /// Select from `anchor` to `focus` inside `container`, and clear the
    /// selected range of the focused text field. Returns `false`, and changes
    /// nothing, when an end is not in a selectable text of the container.
    pub fn set_text_selection(
        &mut self,
        tree: &mut AppTree,
        container: NodeId,
        anchor: TextPosition,
        focus: TextPosition,
    ) -> bool {
        if !self.reads(tree) || !is_container(tree, container) {
            return false;
        }
        let normal = |position: TextPosition| match position {
            TextPosition::Node { node, offset } => TextPosition::at(tree, container, node, offset),
            TextPosition::Row { area, .. } => {
                (position.exists(tree) && reaches(tree, container, area)).then_some(position)
            }
        };
        let (Some(anchor), Some(focus)) = (normal(anchor), normal(focus)) else {
            return false;
        };
        let mut selection = TextSelection {
            container,
            anchor,
            focus,
            kept: Kept::default(),
        };
        if selection.is_empty() {
            // Remembered for an extension after the row has left.
            let text = anchor
                .mounted(tree)
                .and_then(|(node, _)| source(tree, node));
            selection.kept.ends = [text.map(str::to_owned), text.map(str::to_owned)];
        } else {
            let Some(kept) = keep(tree, &selection, self.sight()) else {
                return false;
            };
            selection.kept = kept;
        }
        clear_field_range(tree, self.focused_node);
        self.text_selection = Some(selection);
        true
    }

    /// Move the focus end of the selection, keeping its anchor. Returns
    /// `false`, and changes nothing, also when the text at a mounted anchor is
    /// no longer the one that was selected there.
    pub fn extend(&mut self, tree: &mut AppTree, position: TextPosition) -> bool {
        let Some(selection) = self.text_selection(tree) else {
            return false;
        };
        let (container, anchor) = (selection.container, selection.anchor);
        let text = selection.kept.ends[0].clone();
        // A selection without a range is not cleared by a refresh.
        let now = anchor
            .mounted(tree)
            .and_then(|(node, _)| source(tree, node));
        if now
            .zip(text.as_deref())
            .is_some_and(|(now, was)| now != was)
        {
            return false;
        }
        if !self.set_text_selection(tree, container, anchor, position) {
            return false;
        }
        if let Some(selection) = &mut self.text_selection {
            // The anchor's row may be away.
            let kept = &mut selection.kept.ends[0];
            *kept = kept.take().or(text);
        }
        true
    }

    /// Select from the first to the last selectable text of `container`. In a
    /// collection with rows out of view, no row is built for it.
    pub fn select_all(&mut self, tree: &mut AppTree, container: NodeId) -> bool {
        let Some((anchor, focus)) = self.edges(tree, container) else {
            return false;
        };
        self.set_text_selection(tree, container, anchor, focus)
    }

    /// Whether [`InteractionState::select_all`] would select something in
    /// `container`. It changes nothing and builds no row.
    pub fn can_select_all(&self, tree: &AppTree, container: NodeId) -> bool {
        let normal = |position: TextPosition| match position {
            TextPosition::Node { node, offset } => TextPosition::at(tree, container, node, offset),
            row => Some(row),
        };
        self.reads(tree)
            && self
                .edges(tree, container)
                .is_some_and(|(anchor, focus)| normal(anchor) != normal(focus))
    }

    /// The positions before the first and after the last selectable text of
    /// `container`.
    fn edges(&self, tree: &AppTree, container: NodeId) -> Option<(TextPosition, TextPosition)> {
        let edge = |reverse| {
            if !is_container(tree, container) {
                return None;
            }
            let mut found = None;
            let sight = self.sight();
            let _ = walk(tree, container, Bounds::ALL, reverse, &mut |item| {
                let (Found::Text(node) | Found::Area(node) | Found::TableRow(node)) = item;
                if !shown(tree, node, container, sight) {
                    return ControlFlow::Continue(());
                }
                found = match item {
                    Found::Text(node) => Some(TextPosition::Node {
                        node,
                        offset: if reverse { END } else { 0 },
                    }),
                    Found::Area(area) => tree
                        .windowed_rows(area)
                        .filter(|rows| rows.count > 0)
                        .map(|rows| {
                            if reverse {
                                TextPosition::row_end(area, rows.count - 1)
                            } else {
                                TextPosition::row_start(area, 0)
                            }
                        }),
                    Found::TableRow(_) => None,
                };
                match found {
                    Some(_) => ControlFlow::Break(()),
                    None => ControlFlow::Continue(()),
                }
            });
            found
        };
        Some((edge(false)?, edge(true)?))
    }

    /// Select the word at `offset` of the text `node`.
    pub fn select_word(&mut self, tree: &mut AppTree, node: NodeId, offset: usize) -> bool {
        self.select_part(tree, node, offset, word_range)
    }

    /// Select the line of the source at `offset` of the text `node`.
    pub fn select_line(&mut self, tree: &mut AppTree, node: NodeId, offset: usize) -> bool {
        self.select_part(tree, node, offset, line_range)
    }

    fn select_part(
        &mut self,
        tree: &mut AppTree,
        node: NodeId,
        offset: usize,
        part: fn(&str, usize) -> Range<usize>,
    ) -> bool {
        let Some(container) = selection_container(tree, node) else {
            return false;
        };
        let Some(text) = source(tree, node) else {
            return false;
        };
        let mut at = boundary(text, offset);
        // After the last character, take what ends there.
        if at == text.len() && !text.ends_with('\n') {
            at = boundary(text, at.saturating_sub(1));
        }
        let range = part(text, at);
        let (Some(anchor), Some(focus)) = (
            TextPosition::at(tree, container, node, range.start),
            TextPosition::at(tree, container, node, range.end),
        ) else {
            return false;
        };
        self.set_text_selection(tree, container, anchor, focus)
    }

    /// Bring the selection up to date with the tree. It is cleared when the
    /// source of a mounted selected text changed, a selected text stopped
    /// being selectable, or a text was added to or removed from the selection.
    /// Rows that came into view are added to it and rows that left are
    /// dropped. Only the mounted part of the tree between the two ends is
    /// visited. With nothing selected the selection only ends when its
    /// container is hidden.
    pub fn refresh_text_selection(&mut self, tree: &AppTree) {
        let reads = self.reads(tree);
        let sight = Sight {
            width: self.viewport_width,
            open_popovers: &self.open_popovers,
        };
        let Some(selection) = &mut self.text_selection else {
            return;
        };
        if !reads {
            return;
        }
        if selection.is_empty() {
            // It still names its container, for Select all.
            if hidden_around(tree, selection.container, sight) {
                self.text_selection = None;
            }
            return;
        }
        match keep(tree, selection, sight).and_then(|new| carry(tree, &selection.kept, new)) {
            Some(kept) => selection.kept = kept,
            None => self.text_selection = None,
        }
    }

    /// Clear the text selection when the focused text field has a selected
    /// range.
    pub fn yield_to_field_selection(&mut self, tree: &AppTree) {
        if self.reads(tree) && field_has_range(tree, self.focused_node) {
            self.text_selection = None;
        }
    }

    /// The selected bytes of the mounted text `node`, as of the last change or
    /// refresh. Constant work, for each text that is painted.
    pub fn selected_range(&self, tree: &AppTree, node: NodeId) -> Option<Range<usize>> {
        if !self.answers(tree, node) {
            return None;
        }
        self.text_selection
            .as_ref()?
            .kept
            .ranges
            .get(&node)
            .cloned()
    }

    /// The mounted texts with a selected range, as of the last change or
    /// refresh, in no particular order.
    pub fn selected_ranges<'a>(
        &'a self,
        tree: &'a AppTree,
    ) -> impl Iterator<Item = (NodeId, Range<usize>)> + 'a {
        self.text_selection
            .iter()
            .filter(|selection| self.answers(tree, selection.container))
            .flat_map(|selection| &selection.kept.ranges)
            .filter(|(&node, range)| !range.is_empty() && tree.get(node).is_some())
            .map(|(&node, range)| (node, range.clone()))
    }

    /// The selected text of the mounted texts, or `None` when nothing is
    /// selected. **Rows that are not mounted are left out**, so in a
    /// collection that mounts only the rows in view this may be a part of the
    /// selection; [`InteractionState::complete_copy`] gives all of it. Hidden
    /// texts are left out too. A text that is hidden stays part of the
    /// selection, so that it is back when it shows again, as after a resize.
    pub fn copied_text(&self, tree: &AppTree) -> Option<String> {
        let selection = self.text_selection(tree)?;
        if selection.is_empty() {
            return None;
        }
        let mut copied = self.new_copy();
        let selected = collect(tree, selection, self.sight())?;
        let mut rows: HashMap<NodeId, Vec<NodeId>> = HashMap::new();
        for (after, row) in selected.table_rows {
            rows.entry(after).or_default().push(row);
        }
        for piece in selected.pieces {
            if piece.visible {
                copied.add(tree, piece.node, piece.range);
            }
            for &row in rows.get(&piece.node).into_iter().flatten() {
                copied.table_row(tree, row, selection.container);
            }
        }
        copied.finish()
    }

    fn new_copy(&self) -> CopiedText {
        CopiedText {
            open_popovers: self.open_popovers.clone(),
            ..CopiedText::new(self.viewport_width)
        }
    }

    /// Drop a selection whose container, end or row is gone.
    pub(crate) fn prune_text_selection(&mut self, tree: &AppTree) {
        self.text_selection = self.text_selection.take().filter(|selection| {
            tree.get(selection.container).is_some()
                && selection.anchor.exists(tree)
                && selection.focus.exists(tree)
        });
    }
}

/// The selected texts that are mounted now.
struct Selected {
    pieces: Vec<Piece>,
    /// Every mounted row in the selection, with or without text.
    rows: Vec<(NodeId, usize)>,
    ends: [Option<NodeId>; 2],
    /// Each table row on the way, after the text that comes before it.
    table_rows: Vec<(NodeId, NodeId)>,
}

struct Piece {
    node: NodeId,
    row: Option<(NodeId, usize)>,
    nth_text: usize,
    /// Whether it shows at the current width.
    visible: bool,
    range: Range<usize>,
}

/// Walk from the first end of the selection to the last. `None` when an end
/// is no longer in a selectable text of the container.
fn collect(tree: &AppTree, selection: &TextSelection, sight: Sight<'_>) -> Option<Selected> {
    let container = selection.container;
    if !is_container(tree, container) || hidden_around(tree, container, sight) {
        return None;
    }
    if !selection.anchor.exists(tree) || !selection.focus.exists(tree) {
        return None;
    }
    let (first, last) = selection.ordered(tree)?;
    let low = path(tree, container, first.anchor_node())?;
    let high = path(tree, container, last.anchor_node())?;

    let mut pieces = Vec::new();
    // Each mounted row in the selection and how many texts it has.
    let mut rows = HashMap::new();
    let mut areas = HashSet::new();
    let mut table_rows = Vec::new();
    let bounds = Bounds {
        low: Some(&low),
        high: Some(&high),
    };
    let _ = walk(tree, container, bounds, false, &mut |item| {
        match item {
            Found::Text(node) => pieces.push(Piece {
                node,
                row: None,
                nth_text: 0,
                visible: shown(tree, node, container, sight),
                range: 0..END,
            }),
            Found::TableRow(row) => {
                if let Some(piece) = pieces.last() {
                    table_rows.push((piece.node, row));
                }
            }
            Found::Area(area) => {
                areas.insert(area);
                let row_of = |end: TextPosition| match end {
                    TextPosition::Row { area: of, row, .. } if of == area => Some(row),
                    _ => None,
                };
                let from = row_of(first).unwrap_or(0);
                let to = row_of(last).unwrap_or(END);
                for &(row, id) in tree.mounted_windowed_rows(area) {
                    if row < from || row > to {
                        continue;
                    }
                    let mut nth_text = 0;
                    for item in texts_and_rows(tree, id) {
                        match item {
                            Under::Text(node) => {
                                pieces.push(Piece {
                                    node,
                                    row: Some((area, row)),
                                    nth_text,
                                    visible: shown(tree, node, container, sight),
                                    range: 0..END,
                                });
                                nth_text += 1;
                            }
                            Under::TableRow(table_row) => {
                                if let Some(piece) = pieces.last() {
                                    table_rows.push((piece.node, table_row));
                                }
                            }
                        }
                    }
                    rows.insert((area, row), nth_text);
                }
            }
        }
        ControlFlow::Continue(())
    });

    // Cut the two end texts, and the texts of an end row outside the ends.
    let mut ends = [None, None];
    for (end, is_first) in [(first, true), (last, false)] {
        let found = match end {
            TextPosition::Node { node, offset } => {
                let at = pieces.iter().position(|piece| piece.node == node)?;
                Some((at, offset))
            }
            TextPosition::Row {
                area,
                row,
                nth_text,
                offset,
            } => {
                if !areas.contains(&area) {
                    return None;
                }
                if let Some(&count) = rows.get(&(area, row)) {
                    let in_row = |piece: &Piece| piece.row == Some((area, row));
                    // The start and the end of a row need no text there.
                    if nth_text.is_some_and(|nth| nth >= count && nth != END) {
                        return None;
                    }
                    let nth_text = nth_text.unwrap_or(0);
                    pieces.retain(|piece| {
                        !in_row(piece)
                            || if is_first {
                                piece.nth_text >= nth_text
                            } else {
                                piece.nth_text <= nth_text
                            }
                    });
                    pieces
                        .iter()
                        .position(|piece| in_row(piece) && piece.nth_text == nth_text)
                        .map(|at| (at, offset))
                } else {
                    None
                }
            }
        };
        let Some((at, offset)) = found else { continue };
        let piece = &mut pieces[at];
        let offset = boundary(source(tree, piece.node)?, offset);
        if is_first {
            piece.range.start = offset;
        } else {
            piece.range.end = offset;
        }
        let which = usize::from(end != selection.anchor);
        ends[which] = Some(piece.node);
    }
    for piece in &mut pieces {
        let text = source(tree, piece.node)?;
        let start = boundary(text, piece.range.start);
        piece.range = start..boundary(text, piece.range.end).max(start);
    }
    let rows = rows.into_keys().collect();
    Some(Selected {
        pieces,
        rows,
        ends,
        table_rows,
    })
}

/// What to keep of the selection as it is now.
fn keep(tree: &AppTree, selection: &TextSelection, sight: Sight<'_>) -> Option<Kept> {
    let selected = collect(tree, selection, sight)?;
    let mut kept = Kept::default();
    for row in selected.rows {
        kept.rows.insert(row, Vec::new());
    }
    for piece in &selected.pieces {
        let text = source(tree, piece.node)?;
        if piece.row.is_none() && in_inner_modal(tree, piece.node, selection.container) {
            kept.modal.insert(piece.node);
        }
        match piece.row {
            Some(row) => kept.rows.get_mut(&row)?.push(text.to_owned()),
            None => kept.texts.push((piece.node, text.to_owned())),
        }
        if piece.visible && !piece.range.is_empty() {
            kept.ranges.insert(piece.node, piece.range.clone());
        }
    }
    kept.ends = selected
        .ends
        .map(|node| node.and_then(|node| source(tree, node)).map(str::to_owned));
    Some(kept)
}

/// `new`, if what was selected before and is still mounted did not change.
fn carry(tree: &AppTree, old: &Kept, mut new: Kept) -> Option<Kept> {
    // An edit in a dialog, or its opening, leaves the selection around it.
    let modal = |node: &NodeId| old.modal.contains(node) || new.modal.contains(node);
    let own = |(node, _): &&(NodeId, String)| !modal(node);
    if !old
        .texts
        .iter()
        .filter(own)
        .eq(new.texts.iter().filter(own))
    {
        return None;
    }
    for (&(area, row), texts) in &old.rows {
        match new.rows.get(&(area, row)) {
            Some(now) if now != texts => return None,
            Some(_) => {}
            // A row that left is dropped. One that is mounted and no longer
            // reached stopped being selectable.
            None => {
                let mounted = tree.mounted_windowed_rows(area);
                if mounted.iter().any(|&(index, _)| index == row) {
                    return None;
                }
            }
        }
    }
    for (old, new) in old.ends.iter().zip(&mut new.ends) {
        match (old, &new) {
            (Some(old), Some(now)) if old != now => return None,
            (Some(old), None) => *new = Some(old.clone()),
            _ => {}
        }
    }
    Some(new)
}

fn source(tree: &AppTree, node: NodeId) -> Option<&str> {
    match &tree.get(node)?.kind {
        // Preformatted text, as in a code block, is not selectable.
        NodeKind::Text(text) if tree.presentation::<PreformattedText>(node).is_none() => {
            Some(&text.content)
        }
        _ => None,
    }
}

/// `offset` moved back to a character boundary of `text`.
fn boundary(text: &str, offset: usize) -> usize {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

/// Whether texts can be selected in `container`.
fn is_container(tree: &AppTree, container: NodeId) -> bool {
    tree.selectable_scope(container) == Some(true) && !inside_control(tree, container)
}

/// Whether the walk from `container` reaches `node`.
fn reaches(tree: &AppTree, container: NodeId, node: NodeId) -> bool {
    let mut current = tree.get(node);
    while let Some(node) = current {
        if node.id == container {
            return true;
        }
        if tree.local_selectable(node.id) == Some(false) || is_control(tree, node) {
            return false;
        }
        current = node.parent.and_then(|parent| tree.get(parent));
    }
    false
}

fn inside_control(tree: &AppTree, node: NodeId) -> bool {
    let mut current = tree.get(node);
    while let Some(node) = current {
        if is_control(tree, node) {
            return true;
        }
        current = node.parent.and_then(|parent| tree.get(parent));
    }
    false
}

/// Custom components that are controls, whatever they contain.
const CONTROLS: &[&str] = &[
    "alert_dialog_trigger",
    "breadcrumb",
    "checkbox",
    "combobox",
    "command_query",
    "context_menu_trigger",
    "disclosure_trigger",
    "hover_card_trigger",
    "input_otp",
    "menu_list",
    "menubar",
    "radio_group",
    "rich_context_menu_trigger",
    "segmented_select",
    "select",
    "slider",
    "tabs",
    "textarea",
    "toggle",
    "toggle_button",
    "toggle_group",
];

/// Whether `node` is a control, so that neither its text nor any text below it
/// can be selected. A table row, or an item of a list, stays selectable when it
/// has an action or a link of its own.
fn is_control(tree: &AppTree, node: &Node) -> bool {
    match &node.kind {
        NodeKind::Button(_) | NodeKind::TextField(_) => return true,
        NodeKind::TableRow(_) => return false,
        NodeKind::Custom { type_name, props }
            if CONTROLS.contains(&type_name.as_str())
                || type_name == "badge" && props["href"].is_string() =>
        {
            return true;
        }
        _ => {}
    }
    let id = node.id;
    // A field whose value is shown by the elements around it.
    if tree.binding::<EditorProjection>(id).is_some() {
        return true;
    }
    let attributes = tree.presentation::<ElementAttributes>(id);
    let attribute = |name: &str| {
        attributes.and_then(|attributes| {
            attributes
                .0
                .iter()
                .find_map(|(key, value)| (*key == name).then_some(value.as_str()))
        })
    };
    if attribute("data-slot") == Some("item") {
        return false;
    }
    if matches!(
        attribute("role"),
        Some(
            "button"
                | "checkbox"
                | "combobox"
                | "link"
                | "menuitem"
                | "menuitemcheckbox"
                | "menuitemradio"
                | "option"
                | "radio"
                | "searchbox"
                | "slider"
                | "spinbutton"
                | "switch"
                | "tab"
                | "textbox"
        )
    ) {
        return true;
    }
    // What the element declares, or else what a custom component says of itself.
    let role = tree
        .presentation::<AccessSemantics>(id)
        .map(|semantics| semantics.role)
        .or_else(|| match &node.kind {
            NodeKind::Custom { props, .. } => {
                serde_json::from_value(props.get("a11y")?.get("role")?.clone()).ok()
            }
            _ => None,
        });
    let interactive = matches!(
        role,
        Some(
            AccessRole::Button
                | AccessRole::Link
                | AccessRole::TextField
                | AccessRole::Textarea
                | AccessRole::Checkbox(_)
                | AccessRole::Slider
                | AccessRole::ToggleButton(_)
                | AccessRole::Radio(_)
                | AccessRole::ComboBox
                | AccessRole::MenuItem
                | AccessRole::MenuItemCheckbox(_)
                | AccessRole::MenuItemRadio(_)
                | AccessRole::ListBoxOption(_)
                | AccessRole::Tab(_)
        )
    );
    interactive
        || ViewInput::interactive(tree, id)
        || crate::components::overlay::is_control(tree, id)
}

/// Whether `node` itself is off screen: by its classes, or as the panel of a
/// closed popover, which stays in the tree.
fn hidden(tree: &AppTree, node: &Node, sight: Sight<'_>) -> bool {
    let closed = matches!(
        &node.kind,
        NodeKind::Custom { type_name, .. } if type_name == popover::TYPE_NAME
    ) && !sight.open_popovers.contains(&node.id);
    closed
        || sight.width.map_or(node.resolved.hidden, |width| {
            tree.is_node_hidden_at(node, width)
        })
}

/// Whether neither `node` nor a node between it and `root` is hidden, and no
/// open modal panel around `node` is inside `root`: its text is not of the page
/// behind it.
fn shown(tree: &AppTree, node: NodeId, root: NodeId, sight: Sight<'_>) -> bool {
    let mut current = tree.get(node);
    while let Some(node) = current {
        if hidden(tree, node, sight) {
            return false;
        }
        if node.id == root {
            break;
        }
        if is_open_modal_panel(tree, node) {
            return false;
        }
        current = node.parent.and_then(|parent| tree.get(parent));
    }
    true
}

/// Whether an open modal panel is around `node` and inside `root`.
fn in_inner_modal(tree: &AppTree, node: NodeId, root: NodeId) -> bool {
    ancestors(tree, node)
        .take_while(|node| node.id != root)
        .any(|node| is_open_modal_panel(tree, node))
}

fn hidden_around(tree: &AppTree, node: NodeId, sight: Sight<'_>) -> bool {
    let mut current = tree.get(node);
    while let Some(node) = current {
        if hidden(tree, node, sight) {
            return true;
        }
        current = node.parent.and_then(|parent| tree.get(parent));
    }
    false
}

/// The child indices that lead from `ancestor` down to `node`.
fn path(tree: &AppTree, ancestor: NodeId, node: NodeId) -> Option<Vec<usize>> {
    let mut path = Vec::new();
    let mut current = node;
    while current != ancestor {
        let parent = tree.get(current)?.parent?;
        let children = &tree.get(parent)?.children;
        path.push(children.iter().position(|&child| child == current)?);
        current = parent;
    }
    path.reverse();
    Some(path)
}

enum Found {
    Text(NodeId),
    /// A collection that mounts only the rows in view. The walk does not
    /// enter it.
    Area(NodeId),
    /// A table row, before what is in it.
    TableRow(NodeId),
}

/// The paths of the first and last node to visit; `None` leaves a side open.
#[derive(Clone, Copy)]
struct Bounds<'a> {
    low: Option<&'a [usize]>,
    high: Option<&'a [usize]>,
}

impl Bounds<'_> {
    const ALL: Self = Self {
        low: None,
        high: None,
    };
}

/// Visit the selectable texts and the collections below `id` in order, hidden
/// ones included. `id` itself is never taken for a collection.
fn walk(
    tree: &AppTree,
    id: NodeId,
    bounds: Bounds<'_>,
    reverse: bool,
    visit: &mut dyn FnMut(Found) -> ControlFlow<()>,
) -> ControlFlow<()> {
    let Some(node) = tree.get(id) else {
        return ControlFlow::Continue(());
    };
    if tree.local_selectable(id) == Some(false) || is_control(tree, node) {
        return ControlFlow::Continue(());
    }
    if matches!(node.kind, NodeKind::Text(_)) {
        if source(tree, id).is_none() {
            return ControlFlow::Continue(());
        }
        return visit(Found::Text(id));
    }
    if matches!(node.kind, NodeKind::TableRow(_)) {
        visit(Found::TableRow(id))?;
    }
    let low = bounds.low.and_then(<[usize]>::split_first);
    let high = bounds.high.and_then(<[usize]>::split_first);
    let from = low.map_or(0, |(&at, _)| at);
    let to = high
        .map_or(node.children.len(), |(&at, _)| at + 1)
        .min(node.children.len());
    for step in from..to {
        let at = if reverse { from + to - 1 - step } else { step };
        let child = node.children[at];
        let bounds = Bounds {
            low: low.filter(|&(&first, _)| first == at).map(|(_, rest)| rest),
            high: high.filter(|&(&last, _)| last == at).map(|(_, rest)| rest),
        };
        match tree.get(child) {
            Some(area) if tree.windowed_rows(child).is_some() => {
                if tree.local_selectable(child) != Some(false) && !is_control(tree, area) {
                    visit(Found::Area(child))?;
                }
            }
            _ => walk(tree, child, bounds, reverse, visit)?,
        }
    }
    ControlFlow::Continue(())
}

enum Under {
    Text(NodeId),
    TableRow(NodeId),
}

/// The selectable texts and the table rows below `root`, in order, those of
/// mounted rows and hidden ones included.
fn texts_and_rows(tree: &AppTree, root: NodeId) -> Vec<Under> {
    let mut items = Vec::new();
    let mut pending = vec![root];
    while let Some(id) = pending.pop() {
        let Some(node) = tree.get(id) else { continue };
        if tree.local_selectable(id) == Some(false) || is_control(tree, node) {
            continue;
        }
        if source(tree, id).is_some() {
            items.push(Under::Text(id));
        }
        if matches!(node.kind, NodeKind::TableRow(_)) {
            items.push(Under::TableRow(id));
        }
        pending.extend(node.children.iter().rev());
    }
    items
}

/// The selectable texts below `root`, those of mounted rows and hidden ones
/// included.
fn texts_under(tree: &AppTree, root: NodeId) -> Vec<NodeId> {
    texts_and_rows(tree, root)
        .into_iter()
        .filter_map(|item| match item {
            Under::Text(id) => Some(id),
            Under::TableRow(_) => None,
        })
        .collect()
}

/// Whether below `root` there is a collection of its own that can add text to
/// a copy: one with rows, on screen and where text can be selected.
fn holds_collection(tree: &AppTree, root: NodeId, sight: Sight<'_>) -> bool {
    let children = tree.get(root).into_iter().flat_map(|node| &node.children);
    children.copied().any(|child| {
        let Some(node) = tree.get(child) else {
            return false;
        };
        if hidden(tree, node, sight)
            || is_open_modal_panel(tree, node)
            || tree.local_selectable(child) == Some(false)
            || is_control(tree, node)
        {
            return false;
        }
        match tree.windowed_rows(child) {
            Some(rows) => rows.count > 0,
            None => holds_collection(tree, child, sight),
        }
    })
}

/// `node` and the nodes around it, from the inside out.
fn ancestors(tree: &AppTree, node: NodeId) -> impl Iterator<Item = &Node> {
    std::iter::successors(tree.get(node), |node| tree.get(node.parent?))
}

/// The table cells that `node` is in, from the inside out.
fn cells_around(tree: &AppTree, node: NodeId) -> impl Iterator<Item = NodeId> + '_ {
    ancestors(tree, node)
        .filter(|node| matches!(node.kind, NodeKind::TableCell(_)))
        .map(|node| node.id)
}

fn visible_cells(tree: &AppTree, row: NodeId, sight: Sight<'_>) -> Vec<NodeId> {
    let cells = tree.get(row).into_iter().flat_map(|row| &row.children);
    cells
        .copied()
        .filter(|&id| tree.get(id).is_some_and(|cell| !hidden(tree, cell, sight)))
        .collect()
}

/// The nearest table cell around `node` and its place in its row.
fn cell_of(tree: &AppTree, node: NodeId, sight: Sight<'_>) -> Option<Cell> {
    let mut current = tree.get(node)?;
    loop {
        let parent = tree.get(current.parent?)?;
        if matches!(current.kind, NodeKind::TableCell(_))
            && matches!(parent.kind, NodeKind::TableRow(_))
        {
            let cells = visible_cells(tree, parent.id, sight);
            let at = cells.iter().position(|&id| id == current.id)?;
            let empty = |cells: &[NodeId]| {
                cells.iter().all(|&cell| {
                    texts_under(tree, cell).into_iter().all(|text| {
                        !shown(tree, text, cell, sight)
                            || source(tree, text).is_none_or(str::is_empty)
                    })
                })
            };
            return Some(Cell {
                row: parent.id,
                at,
                count: cells.len(),
                empty_before: if empty(&cells[..at]) { at } else { 0 },
                empty_after: if empty(&cells[at + 1..]) {
                    cells.len() - 1 - at
                } else {
                    0
                },
            });
        }
        current = parent;
    }
}

/// The custom editor that has the focus, with its props.
fn custom_editor(tree: &AppTree, focused: Option<NodeId>) -> Option<(NodeId, &serde_json::Value)> {
    let id = focused?;
    match &tree.get(id)?.kind {
        NodeKind::Custom { type_name, props }
            if matches!(
                type_name.as_str(),
                "input_otp" | "textarea" | "command_query"
            ) =>
        {
            Some((id, props))
        }
        _ => None,
    }
}

fn field_has_range(tree: &AppTree, focused: Option<NodeId>) -> bool {
    let field = tree
        .focused_text_field()
        .and_then(|id| match &tree.get(id)?.kind {
            NodeKind::TextField(field) => Some(field),
            _ => None,
        });
    field.is_some_and(|field| field.anchor.is_some_and(|anchor| anchor != field.caret))
        || custom_editor(tree, focused).is_some_and(|(_, props)| {
            props["anchor"].as_u64().is_some() && props["anchor"] != props["caret"]
        })
}

/// Clear the selected range of the focused text field or editor.
fn clear_field_range(tree: &mut AppTree, focused: Option<NodeId>) {
    if let Some(id) = tree.focused_text_field() {
        if let Some(NodeKind::TextField(field)) = tree.get(id).map(|node| &node.kind) {
            // A composing editor keeps what it shows.
            if field.anchor.is_some() && !tree.is_composing(id) {
                let (value, caret) = (field.value.clone(), field.caret);
                // The user's change: no program write that wins over a held one.
                tree.edit_text_field(id, &value, caret, None);
            }
        }
    }
    if let Some((id, props)) = custom_editor(tree, focused) {
        if !props["anchor"].is_null() && !tree.is_composing(id) {
            let mut props = props.clone();
            props["anchor"] = serde_json::Value::Null;
            tree.set_custom_props(id, &props);
        }
    }
}

#[cfg(test)]
mod tests;
