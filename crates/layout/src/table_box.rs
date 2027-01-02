//! What a Table's cells and caption have before any class, padding and text
//! that does not wrap, and what their texts inherit. Nothing here applies to a character grid.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use mikui_runtime::style::TextSide;
use mikui_runtime::{
    AppTree, ColorRole, NodeId, NodeKind, ResolvedStyle, TableCellKind, TableSectionKind,
    TextVariant,
};
use mikui_style::element::{Foreground, Paint};
use mikui_style::measured::shadcn_nova::table_cell::{
    cell_padding, head_padding, CAPTION_TEXT_COLOR, HEAD_FONT_WEIGHT, HEAD_HEIGHT, HEAD_TEXT_COLOR,
};
use mikui_style::measured::shadcn_nova::table_row::{
    row_border_width, Section, FOOTER_BORDER_WIDTH, FOOTER_FONT_WEIGHT,
};
use mikui_style::recipe::{Color, Token};

use crate::measure::LeafMeasure;

/// A cell's default padding, in logical order.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct CellPadding {
    pub start: f32,
    pub end: f32,
    pub top: f32,
    pub bottom: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Align {
    Left,
    Center,
    Right,
}

/// The four weight classes, of which the nearest node with any decides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Weight {
    normal: bool,
    medium: bool,
    semibold: bool,
    bold: bool,
}

impl Weight {
    fn of(style: &ResolvedStyle) -> Option<Self> {
        let weight = Self {
            normal: style.font_normal,
            medium: style.font_medium,
            semibold: style.font_semibold,
            bold: style.font_bold,
        };
        (weight.normal || weight.medium || weight.semibold || weight.bold).then_some(weight)
    }

    fn from_value(value: f32) -> Self {
        Self {
            normal: value < 500.0,
            medium: value == 500.0,
            semibold: value == 600.0,
            bold: value > 600.0,
        }
    }
}

pub(crate) fn align_of(style: &ResolvedStyle) -> Option<Align> {
    if style.text_center {
        return Some(Align::Center);
    }
    style.text_side.map(|side| match side {
        TextSide::Left => Align::Left,
        TextSide::Right => Align::Right,
    })
}

/// The classes in effect at a node, the nearest of each.
#[derive(Clone, Copy, Default)]
struct Chain {
    weight: Option<Weight>,
    align: Option<Align>,
    coloured: bool,
}

impl Chain {
    fn under(self, style: &ResolvedStyle) -> Self {
        Self {
            weight: Weight::of(style).or(self.weight),
            align: align_of(style).or(self.align),
            coloured: self.coloured || style.foreground.is_some(),
        }
    }
}

/// What a Table adds to one text's own style.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct TextFill {
    weight: Option<Weight>,
    align: Option<Align>,
    colour: Option<ColorRole>,
}

impl TextFill {
    pub(crate) fn apply(self, style: &ResolvedStyle) -> ResolvedStyle {
        let mut style = style.clone();
        if let Some(weight) = self.weight {
            style.font_normal = weight.normal;
            style.font_medium = weight.medium;
            style.font_semibold = weight.semibold;
            style.font_bold = weight.bold;
        }
        if let Some(align) = self.align {
            style.text_center = align == Align::Center;
            style.text_side = match align {
                Align::Left => Some(TextSide::Left),
                Align::Right => Some(TextSide::Right),
                Align::Center => None,
            };
        }
        if self.colour.is_some() {
            style.foreground = self.colour;
        }
        style
    }
}

/// A measured text colour as a class names it.
fn role(paint: Paint) -> Option<ColorRole> {
    match paint {
        Paint::Themed {
            light: Color::Token(Token::Foreground),
            ..
        } => Some(ColorRole::Foreground),
        Paint::Themed {
            light: Color::Token(Token::MutedForeground),
            ..
        } => Some(ColorRole::MutedForeground),
        _ => None,
    }
}

/// The tree's address keeps the ids of two trees apart.
type Key = (usize, NodeId);

#[derive(Default)]
struct Pass {
    depth: usize,
    cells: HashMap<Key, CellPadding>,
    unwrapped: HashSet<Key>,
    /// Cells of a table whose columns do not widen for their content.
    held: HashSet<Key>,
    texts: HashMap<Key, TextFill>,
    /// The alignment a cell passes to its inline content.
    aligns: HashMap<Key, Align>,
    lines: HashMap<Key, Vec<TableRowLines>>,
}

impl Pass {
    fn keep(&mut self, tree: &AppTree, root: NodeId, found: Found) {
        self.unwrapped.extend(found.unwrapped);
        self.texts.extend(found.texts);
        if let Some(align) = found.align {
            self.aligns.insert(key(tree, root), align);
        }
    }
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
                pass.held.clear();
                pass.texts.clear();
                pass.aligns.clear();
                pass.lines.clear();
            }
        });
    }
}

fn key(tree: &AppTree, id: NodeId) -> Key {
    (std::ptr::from_ref(tree) as usize, id)
}

/// Walk one cell, once in a pass. `nowrap` is what its text inherits where no
/// class inside the cell, or on it, says otherwise. `above` is its row, section
/// and table.
pub(crate) fn note_cell(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    cell: NodeId,
    nowrap: bool,
    above: Option<[NodeId; 3]>,
) {
    let seen = PASS.with(|pass| pass.borrow().cells.contains_key(&key(tree, cell)));
    if measure.is_character_grid() || seen {
        return;
    }
    let kind = match tree.get(cell).map(|node| &node.kind) {
        Some(NodeKind::TableCell(props)) => props.kind,
        _ => TableCellKind::Data,
    };
    let footer = above.is_some_and(|[_, section, _]| {
        matches!(
            tree.get(section).map(|node| &node.kind),
            Some(NodeKind::TableSection(props)) if props.kind == TableSectionKind::Footer
        )
    });
    // Both kinds of head are a `th`.
    let head = kind != TableCellKind::Data;
    let under = |chain: Chain, id: NodeId| match tree.get(id) {
        Some(node) => chain.under(&node.resolved.at_viewport(viewport_width)),
        None => chain,
    };
    // A browser sets a head's type on the cell itself, and the footer's weight
    // on the footer, so a class further out changes neither.
    let chain = if head {
        Chain {
            weight: Some(Weight::from_value(HEAD_FONT_WEIGHT)),
            ..Chain::default()
        }
    } else {
        above.map_or_else(Chain::default, |[row, section, table]| {
            let mut chain = under(Chain::default(), table);
            if footer {
                chain.weight = Some(Weight::from_value(FOOTER_FONT_WEIGHT));
            }
            under(under(chain, section), row)
        })
    };
    let colour = head.then(|| role(HEAD_TEXT_COLOR)).flatten();
    let found = walk(tree, viewport_width, cell, nowrap, chain, colour);
    let edges = if head {
        head_padding(found.checkbox)
    } else {
        cell_padding(found.checkbox)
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
        pass.keep(tree, cell, found);
    });
}

/// Walk a Table's caption, once in a pass. Of the table's classes its texts
/// take the weight and `whitespace-*` only.
pub(crate) fn note_caption(
    tree: &AppTree,
    viewport_width: f32,
    caption: NodeId,
    table: &ResolvedStyle,
) {
    if PASS.with(|pass| pass.borrow().aligns.contains_key(&key(tree, caption))) {
        return;
    }
    let table = table.at_viewport(viewport_width);
    let chain = Chain {
        weight: Weight::of(&table),
        // A browser centres a caption by itself.
        align: Some(Align::Center),
        coloured: false,
    };
    let colour = role(CAPTION_TEXT_COLOR);
    let nowrap = table.whitespace_nowrap == Some(true);
    let found = walk(tree, viewport_width, caption, nowrap, chain, colour);
    PASS.with(|pass| pass.borrow_mut().keep(tree, caption, found));
}

/// What [`walk`] finds in a cell or a caption.
struct Found {
    checkbox: bool,
    unwrapped: Vec<Key>,
    texts: Vec<(Key, TextFill)>,
    align: Option<Align>,
}

/// Go through the cell or caption `root`. `chain` is what is above it, and
/// `colour` its texts' where no class names one.
fn walk(
    tree: &AppTree,
    viewport_width: f32,
    root: NodeId,
    nowrap: bool,
    chain: Chain,
    colour: Option<ColorRole>,
) -> Found {
    let mut checkbox = false;
    let mut unwrapped = Vec::new();
    let mut texts = Vec::new();
    let mut align = None;
    let mut pending = vec![(root, nowrap, Some(chain))];
    while let Some((id, inherited, chain)) = pending.pop() {
        let Some(node) = tree.get(id) else {
            continue;
        };
        let style = node.resolved.at_viewport(viewport_width);
        let nowrap = style.whitespace_nowrap.unwrap_or(inherited);
        let mut chain = chain.map(|chain| chain.under(&style));
        if id == root {
            align = chain.and_then(|chain| chain.align);
        }
        // A Card, a painted colour and an invalid Field colour their own text.
        if matches!(node.kind, NodeKind::Card(_))
            || tree.presentation::<Foreground>(id).is_some()
            || matches!(
                tree.field_slot(id),
                Some(mikui_runtime::FieldSlot::Field { invalid: true, .. })
            )
        {
            if let Some(chain) = &mut chain {
                chain.coloured = true;
            }
        }
        match &node.kind {
            NodeKind::Text(text) => {
                if nowrap {
                    unwrapped.push(key(tree, id));
                }
                if let Some(chain) = chain {
                    // A heading and a label have weights of their own.
                    let weighted = text.variant.heading_level().is_none()
                        && text.variant != TextVariant::Label;
                    let fill = TextFill {
                        weight: chain.weight.filter(|_| weighted),
                        align: chain.align,
                        colour: colour.filter(|_| !chain.coloured),
                    };
                    if fill != TextFill::default() {
                        texts.push((key(tree, id), fill));
                    }
                }
            }
            // An icon has the colour of the text beside it.
            NodeKind::Icon(_) => {
                if let Some(chain) = chain {
                    let fill = TextFill {
                        colour: colour.filter(|_| !chain.coloured),
                        ..TextFill::default()
                    };
                    if fill != TextFill::default() {
                        texts.push((key(tree, id), fill));
                    }
                }
            }
            NodeKind::Custom { type_name, .. } if type_name == "checkbox" => checkbox = true,
            // Its cells are walked for themselves.
            NodeKind::Table(_) => continue,
            _ => {}
        }
        // A control keeps its own type.
        let chain = chain.filter(|_| {
            matches!(
                node.kind,
                NodeKind::View(_)
                    | NodeKind::Card(_)
                    | NodeKind::ScrollArea(_)
                    | NodeKind::TableCell(_)
                    | NodeKind::TableCaption(_)
            )
        });
        pending.extend(node.children.iter().map(|&child| (child, nowrap, chain)));
    }
    Found {
        checkbox,
        unwrapped,
        texts,
        align,
    }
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

pub(crate) fn note_held_width(tree: &AppTree, cell: NodeId) {
    PASS.with(|pass| pass.borrow_mut().held.insert(key(tree, cell)));
}

/// Whether `id` is a cell that [`note_held_width`] has seen.
pub(crate) fn holds_its_width(tree: &AppTree, id: NodeId) -> bool {
    PASS.with(|pass| {
        let pass = pass.borrow();
        !pass.held.is_empty() && pass.held.contains(&key(tree, id))
    })
}

/// What the Table adds to the text `id`.
pub(crate) fn text_fill(tree: &AppTree, id: NodeId) -> Option<TextFill> {
    PASS.with(|pass| {
        let pass = pass.borrow();
        if pass.texts.is_empty() {
            return None;
        }
        pass.texts.get(&key(tree, id)).copied()
    })
}

/// The style a text is measured with.
pub(crate) fn text_style<'a>(
    tree: &AppTree,
    id: NodeId,
    style: &'a ResolvedStyle,
) -> Cow<'a, ResolvedStyle> {
    text_fill(tree, id).map_or(Cow::Borrowed(style), |fill| Cow::Owned(fill.apply(style)))
}

/// The alignment of the cell `id`, its own class included.
pub(crate) fn cell_align(tree: &AppTree, id: NodeId) -> Option<Align> {
    PASS.with(|pass| pass.borrow().aligns.get(&key(tree, id)).copied())
}

/// The least height of a cell, its share of the lines included.
pub(crate) fn least_height(tree: &AppTree, cell: NodeId) -> f32 {
    match tree.get(cell).map(|node| &node.kind) {
        Some(NodeKind::TableCell(props)) if props.kind != TableCellKind::Data => HEAD_HEIGHT,
        _ => 0.0,
    }
}

/// The lines a row is painted with, as wide as layout made room for. A line
/// between two rows is on one of them only.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TableRowLines {
    pub row: NodeId,
    pub above: f32,
    pub below: f32,
}

/// The line on one edge between the visible rows.
#[derive(Clone, Copy)]
pub(crate) struct Line {
    pub width: f32,
    /// It is the upper row's.
    upper: bool,
}

/// The lines over the first row, between the rows and under the last, which is
/// one more than the rows. `rows` are the visible ones of each section.
pub(crate) fn lines(tree: &AppTree, sections: &[(NodeId, usize)]) -> Vec<Line> {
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
    (0..=rows.len())
        .map(|edge| {
            let upper = edge.checked_sub(1).map(|at| rows[at]);
            let lower = rows.get(edge).copied();
            let own = upper.map_or(0.0, |(section, last)| {
                row_border_width(section, last).bottom
            });
            let mut other =
                lower.map_or(0.0, |(section, last)| row_border_width(section, last).top);
            let footer = |row: Option<(Section, bool)>| matches!(row, Some((Section::Footer, _)));
            if footer(lower) && !footer(upper) {
                other = other.max(FOOTER_BORDER_WIDTH.top);
            }
            Line {
                width: own.max(other),
                upper: own > 0.0,
            }
        })
        .collect()
}

/// Keeps what each row of `table` is painted with. `lines` is from [`lines`].
pub(crate) fn note_lines(
    tree: &AppTree,
    table: NodeId,
    rows: impl Iterator<Item = NodeId>,
    lines: &[Line],
) {
    let rows = rows
        .zip(lines.windows(2))
        .map(|(row, edges)| TableRowLines {
            row,
            above: if edges[0].upper { 0.0 } else { edges[0].width },
            below: if edges[1].upper { edges[1].width } else { 0.0 },
        })
        .collect();
    PASS.with(|pass| pass.borrow_mut().lines.insert(key(tree, table), rows));
}

/// What [`note_lines`] kept for `table`.
pub(crate) fn row_lines(tree: &AppTree, table: NodeId) -> Option<Vec<TableRowLines>> {
    PASS.with(|pass| pass.borrow().lines.get(&key(tree, table)).cloned())
}

/// Whether a cell arranges its content by itself over its whole height, and so
/// is not centred as one block.
pub(crate) fn fills_own_height(style: &ResolvedStyle) -> bool {
    style.justify_center || style.justify_between || style.justify_around || style.justify_evenly
}
