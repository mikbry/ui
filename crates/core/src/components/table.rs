use mikui_runtime::reconcile::NodeKey;
use mikui_runtime::{
    AppTree, ClassParseError, NodeId, StyleClass, TableCellKind, TableSectionKind,
};

use super::{Component, LowerToTree, LoweringRegistry, Text};
use crate::views::Cx;

/// Cross-platform `Table` component (#274) — shadcn's `Table`/`Data Table`,
/// promoted into the shared contract following ADR 0015's `Card`/
/// `ScrollArea`/`TextField`/`Image` pattern. Rows/columns/header, with cell
/// content as **arbitrary child nodes**, not just strings (use
/// [`TableCell::text`]/[`TableCell::header_text`] when a plain string is
/// all a cell needs).
///
/// `mkui-layout` (#63) lays out [`NodeKind::Table`](mikui_runtime::NodeKind::Table)
/// as a plain block container — a [`TableSection`](mikui_runtime::NodeKind::TableSection)'s rows stack top to
/// bottom, and each [`TableRow`]'s cells lay out side by side *intrinsically*
/// (`flex.rs`'s `direction()` treats `TableRow` as row-direction by default,
/// the same way a real `<tr>` gets `display: table-row` for free — no
/// `flex` class needs seeding into the row).
///
/// A `Table`'s columns *are* negotiated once across every row (#274 review
/// round 3, `mikui-layout::flex::layout_table`) — reusing that crate's own
/// basis/min/max/`distribute_main_axis` primitives, the same ones every
/// other container's growth/shrink already goes through, just run once per
/// column instead of once per row. This is not a second, bespoke
/// table-layout algorithm competing with F1 (the issue's AC #2): resolving
/// each row's cells independently turned out not to satisfy F1's own
/// growth/shrink contract in the first place — two cells in different rows
/// with the *exact* same `w-32`/`flex-1` class still landed at different
/// widths once the table had to shrink or grow, because each row shrank/
/// grew from its own content alone. Two cells sharing a column should still
/// carry the same width utility (`w-32` — `mikui-layout`'s fixed
/// spacing-scale tokens only, no arbitrary-bracket `w-[Npx]` syntax — or
/// `flex-1` to share the remaining space) for the same reason a real
/// `<table>`'s own column-sizing algorithm still reads every `<col>`'s own
/// width hint: it is the per-column *input*, not a per-row one. See the
/// representative table in `examples/shadcn-parity` for the pattern in
/// practice.
///
/// `mkui-console` is the one backend that *does* get real cross-row column
/// negotiation (natural-width measurement across every row, then shrink/
/// truncate to the terminal's width) — necessarily bespoke there, since
/// `mkui-layout`'s px-based box budget never reaches `mkui-console` at all
/// (see `mikui_console::components::push_table_lines`'s own doc comment).
pub struct Table {
    class: String,
    retired: mikui_runtime::tree::Retired,
    caption: Option<TableCaption>,
    header: Option<TableRow>,
    rows: Vec<TableRow>,
    keyed: Option<Box<crate::views::TableRows>>,
    footer: Option<TableRow>,
    origin: crate::origin::Origin,
}

impl Table {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new() -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            class: String::new(),
            retired: Default::default(),
            caption: None,
            header: None,
            rows: Vec::new(),
            keyed: None,
            footer: None,
        }
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    /// Set the caption, shown under the table. A second call replaces the
    /// first.
    ///
    /// ```
    /// use mikui_core::components::{Table, TableCaption, TableCell, TableRow};
    ///
    /// let short = Table::new()
    ///     .row(TableRow::new().cell(TableCell::text("INV001")))
    ///     .caption("A list of your recent invoices.");
    /// let styled = Table::new().caption(TableCaption::text("Invoices").class("mt-2"));
    /// ```
    ///
    /// Its text names the table for assistive technology, unless the table has
    /// a name of its own.
    pub fn caption(mut self, caption: impl Into<TableCaption>) -> Self {
        self.caption = Some(caption.into());
        self
    }

    /// Set the table's single header row (shadcn's `<TableHeader>`). A
    /// second call replaces the first — the common case is exactly one
    /// header row; construct the tree directly via `AppTree::push_table_*`
    /// if a rarer multi-row header is ever needed.
    pub fn header(mut self, row: TableRow) -> Self {
        self.header = Some(row);
        self
    }

    /// Append one body row (shadcn's `<TableBody>`'s `<TableRow>`s).
    pub fn row(mut self, row: TableRow) -> Self {
        self.rows.push(row);
        self
    }

    /// Append one body row for each record, after those of [`row`](Self::row).
    ///
    /// `key` tells the records apart. `row` builds the row of one record with
    /// that row's own [`Cx`], so [`Cx::state`], [`Cx::resource`],
    /// [`Cx::component`] and [`Cx::spawn`] belong to the row: they move with
    /// its key and end when it goes. Both run at once, so the records need not
    /// be cloned or kept. A key given here wins over [`TableRow::key`].
    ///
    /// ```
    /// use mikui_core::application::Cx;
    /// use mikui_core::prelude::*;
    /// use mikui_core::state::State;
    ///
    /// struct Quote {
    ///     id: u64,
    ///     symbol: String,
    /// }
    ///
    /// fn quotes_table(cx: Cx, quotes: State<Vec<Quote>>) -> impl Component {
    ///     quotes.read(|quotes| {
    ///         Table::new().rows(cx, quotes, |quote| quote.id, |_row, quote| {
    ///             TableRow::new().cell(TableCell::text(quote.symbol.clone()))
    ///         })
    ///     })
    /// }
    /// ```
    ///
    /// A call is known by its line and by how many calls from that line came
    /// before it in the run. Mark a helper that calls this `#[track_caller]`,
    /// so that the line of its caller counts.
    ///
    /// A record that goes from one call to another of the same table keeps its
    /// row. Call this for an empty list too, so that the table is known by all
    /// its calls.
    ///
    /// Two records of one table with the same key discard the run. A row that
    /// panics is left out and ends alone. Rows of a table that is not put on
    /// screen end with the run, and a table that moves under another parent
    /// gets new rows. Tables beside each other are matched by their order: when
    /// one goes, the next takes its place on screen, with new rows, but the text
    /// typed into a row with the same key stays there. Put each table in a
    /// [`Cx::component`] to keep them apart.
    ///
    /// # Panics
    ///
    /// Outside a run of `cx`.
    #[track_caller]
    pub fn rows<I, K>(
        mut self,
        cx: Cx,
        records: I,
        key: impl FnMut(&I::Item) -> K,
        row: impl FnMut(Cx, I::Item) -> TableRow,
    ) -> Self
    where
        I: IntoIterator,
        K: Into<NodeKey>,
    {
        let rows = cx.rows(&mut self.keyed, records, key, row);
        self.rows.extend(rows);
        self
    }

    /// Set the table's single footer row (shadcn's `<TableFooter>` — a
    /// totals/summary row). Same "one is the common case" rationale as
    /// [`Table::header`].
    pub fn footer_row(mut self, row: TableRow) -> Self {
        self.footer = Some(row);
        self
    }

    pub fn class_name(&self) -> &str {
        &self.class
    }

    pub fn row_count(&self) -> usize {
        self.rows.len()
    }
}

impl Default for Table {
    #[cfg_attr(debug_assertions, track_caller)]
    fn default() -> Self {
        Self::new()
    }
}

impl Component for Table {}

impl LowerToTree for Table {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let tree = &mut *self.retired.scope(tree);
        let class = std::mem::take(&mut self.class);

        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        let table_id = tree.push_table_unchecked(parent, style);

        if let Some(caption) = &mut self.caption {
            let class = std::mem::take(&mut caption.class);
            let style = StyleClass::from_str(class);
            let _ = style.parse()?;
            let id = tree.push_table_caption_unchecked(table_id, style);
            // Without it, a caption that comes or goes would move the sections.
            tree.set_key(id, NodeKey::Text("Caption".into()));
            registry.lower_children(&mut caption.children, tree, id)?;
        }

        for (kind, rows) in [
            (TableSectionKind::Header, self.header.as_mut_slice()),
            (TableSectionKind::Body, self.rows.as_mut_slice()),
            (TableSectionKind::Footer, self.footer.as_mut_slice()),
        ] {
            if !rows.is_empty() {
                lower_section(tree, table_id, registry, kind, rows)?;
            }
        }
        self.caption = None;
        self.header = None;
        self.rows.clear();
        self.footer = None;

        super::checkbox::sync_table_selection(tree, table_id);
        // The header checkbox is computed from the live rows, so also after a
        // comparison.
        if super::checkbox::has_selection(tree, table_id) {
            tree.set_after_run(table_id, |tree, table, _| {
                super::checkbox::sync_table_selection(tree, table);
            });
        }
        Ok(table_id)
    }
}

/// The caption of a [`Table`]: a text, made with [`TableCaption::text`] or
/// `into()`, or any content.
///
/// ```
/// use mikui_core::components::{Table, TableCaption, Text};
///
/// let table = Table::new()
///     .caption(TableCaption::text("Invoices").child(Text::new("Paid ones only.")));
/// ```
pub struct TableCaption {
    class: String,
    children: Vec<Box<dyn Component>>,
}

impl TableCaption {
    /// A caption with no content yet.
    pub fn new() -> Self {
        Self {
            class: String::new(),
            children: Vec::new(),
        }
    }

    /// Convenience: a caption wrapping a single [`Text`] child.
    pub fn text(content: impl Into<String>) -> Self {
        Self::new().child(Text::new(content))
    }

    pub fn child(mut self, child: impl Component + 'static) -> Self {
        self.children.push(Box::new(child));
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }
}

impl Default for TableCaption {
    fn default() -> Self {
        Self::new()
    }
}

impl From<&str> for TableCaption {
    fn from(text: &str) -> Self {
        Self::text(text)
    }
}

impl From<String> for TableCaption {
    fn from(text: String) -> Self {
        Self::text(text)
    }
}

fn lower_section(
    tree: &mut AppTree,
    parent: NodeId,
    registry: &LoweringRegistry,
    kind: TableSectionKind,
    rows: &mut [TableRow],
) -> Result<(), ClassParseError> {
    let section_id =
        tree.push_table_section_unchecked(parent, kind, StyleClass::from_str(String::new()));
    // Without it, a header that appears would take over the body's rows.
    tree.set_key(section_id, NodeKey::Text(format!("{kind:?}")));
    for row in rows {
        let row_class = std::mem::take(&mut row.class);
        // #63/flex.rs: `NodeKind::TableRow`'s cells lay out side by side
        // *intrinsically* (`crates/layout/src/flex.rs`'s `direction()`) —
        // unlike every other container, a row needs no explicit `flex`
        // class seeded into it. Forcing one in here would also leak into
        // `mikui-web`'s DOM output (`<tr class="... flex">`), turning a
        // real `<tr>`'s native `display: table-row` into a flex container.
        let row_style = StyleClass::from_str(row_class);
        let _ = row_style.parse()?;
        let mark = tree.built_mark(section_id);
        let row_id = tree.push_table_row_unchecked(section_id, row_style);
        if let Some(key) = row.key.take() {
            tree.set_key(row_id, key);
        }
        match row.place {
            None => lower_cells(tree, row_id, registry, &mut row.cells)?,
            Some(cx) => {
                cx.lower_row(tree, row_id, mark, |tree| {
                    lower_cells(tree, row_id, registry, &mut row.cells)
                })?;
                // Those of a row that panicked: their destructors are the
                // application's, so they wait for the run to end.
                tree.retire(std::mem::take(&mut row.cells));
            }
        }
    }
    Ok(())
}

fn lower_cells(
    tree: &mut AppTree,
    row_id: NodeId,
    registry: &LoweringRegistry,
    cells: &mut [TableCell],
) -> Result<(), ClassParseError> {
    for cell in cells {
        let cell_class = std::mem::take(&mut cell.class);
        let cell_style = StyleClass::from_str(cell_class);
        let _ = cell_style.parse()?;
        let cell_id = tree.push_table_cell_unchecked(row_id, cell.kind, cell_style);
        tree.set_table_cell_col_span(cell_id, cell.col_span);
        registry.lower_children(&mut cell.children, tree, cell_id)?;
    }
    Ok(())
}

/// One row of a [`Table`] — holds [`TableCell`]s side by side. Not itself a
/// [`Component`]/[`LowerToTree`] — a `TableRow` only ever lowers as part of
/// its owning `Table` (via [`Table::header`]/[`Table::row`]/
/// [`Table::footer_row`]), the same "internal-only builder" shape
/// `mikui_core::components::MenuList`'s items have, rather than a generic
/// node any `View`/`Card` could `.child()` directly.
pub struct TableRow {
    key: Option<NodeKey>,
    /// The `Cx` of a row of [`Table::rows`].
    place: Option<Cx>,
    class: String,
    cells: Vec<TableCell>,
}

impl TableRow {
    pub fn new() -> Self {
        Self {
            key: None,
            place: None,
            class: String::new(),
            cells: Vec::new(),
        }
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    /// What stays the same when rows move between runs of a view.
    #[doc(hidden)]
    pub fn key(mut self, key: impl Into<NodeKey>) -> Self {
        self.key = Some(key.into());
        self
    }

    /// Make this the row of `cx`, which `key` names.
    pub(crate) fn place(&mut self, cx: Cx, key: NodeKey) {
        self.place = Some(cx);
        self.key = Some(key);
    }

    pub fn cell(mut self, cell: TableCell) -> Self {
        self.cells.push(cell);
        self
    }

    /// A cell is padded by default, so this returns the row as it is. A `p-*`
    /// on a cell replaces its padding.
    pub fn padded(self) -> Self {
        self
    }

    pub fn cell_count(&self) -> usize {
        self.cells.len()
    }
}

impl Default for TableRow {
    fn default() -> Self {
        Self::new()
    }
}

/// One cell of a [`TableRow`]. Content is **arbitrary child nodes**
/// ([`TableCell::child`]) — the issue's own framing, distinguishing this
/// from a `MenuList` item's plain `String` label. [`TableCell::text`]/
/// [`TableCell::header_text`]/[`TableCell::row_header_text`] are
/// convenience constructors for the common plain-string case, wrapping a
/// single [`super::Text`] child — sugar, not a separate representation.
///
/// `kind` (a [`TableCellKind`] — review round 2 replaced the original
/// plain `bool`, which could only ever express a column header) decides
/// `<td>` vs `<th scope="col">` vs `<th scope="row">` on `mkui-web`
/// (shadcn's `TableCell` vs. two `TableHead` scopes) — set on the cell
/// itself, not derived from which [`TableSectionKind`] it sits in, since a
/// body row can still want a leading row-label `<th scope="row">` cell via
/// [`TableCell::row_header`]/[`TableCell::row_header_text`].
pub struct TableCell {
    kind: TableCellKind,
    col_span: u16,
    class: String,
    children: Vec<Box<dyn Component>>,
}

impl TableCell {
    /// A plain body cell (`<td>` on `mkui-web`).
    pub fn new() -> Self {
        Self {
            kind: TableCellKind::Data,
            col_span: 1,
            class: String::new(),
            children: Vec::new(),
        }
    }

    /// A column-header cell (`<th scope="col">` on `mkui-web`) — shadcn's
    /// `TableHead`.
    pub fn header() -> Self {
        Self {
            kind: TableCellKind::ColumnHeader,
            col_span: 1,
            class: String::new(),
            children: Vec::new(),
        }
    }

    /// A row-header cell (`<th scope="row">` on `mkui-web`) — a body row's
    /// own leading identifying-label cell (e.g. a footer's "Total"), as
    /// distinct from a column header sitting in the table's header row.
    pub fn row_header() -> Self {
        Self {
            kind: TableCellKind::RowHeader,
            col_span: 1,
            class: String::new(),
            children: Vec::new(),
        }
    }

    /// Convenience: a plain body cell wrapping a single [`Text`] child.
    pub fn text(content: impl Into<String>) -> Self {
        Self::new().child(Text::new(content))
    }

    /// Convenience: a plain column-header cell wrapping a single [`Text`]
    /// child.
    pub fn header_text(content: impl Into<String>) -> Self {
        Self::header().child(Text::new(content))
    }

    /// Convenience: a plain row-header cell wrapping a single [`Text`]
    /// child.
    pub fn row_header_text(content: impl Into<String>) -> Self {
        Self::row_header().child(Text::new(content))
    }

    /// The columns the cell takes, as `colSpan` in a browser: 1 by default,
    /// and 0 counts as 1. At most 1000.
    ///
    /// ```
    /// use mikui_core::components::{Table, TableCell, TableRow};
    ///
    /// let table = Table::new().footer_row(
    ///     TableRow::new()
    ///         .cell(TableCell::text("Total").col_span(3))
    ///         .cell(TableCell::text("$2,500.00")),
    /// );
    /// ```
    pub fn col_span(mut self, columns: u16) -> Self {
        self.col_span = columns.max(1);
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    pub fn child(mut self, child: impl Component + 'static) -> Self {
        self.children.push(Box::new(child));
        self
    }

    /// `true` for either header kind (column or row) — see
    /// [`TableCellKind::is_header`].
    pub fn is_header(&self) -> bool {
        self.kind.is_header()
    }

    /// `true` only for a row header specifically — distinguishes
    /// [`TableCell::row_header`] from [`TableCell::header`], both of which
    /// `is_header` reports `true` for.
    pub fn is_row_header(&self) -> bool {
        self.kind == TableCellKind::RowHeader
    }

    pub fn class_name(&self) -> &str {
        &self.class
    }

    pub fn children_len(&self) -> usize {
        self.children.len()
    }
}

impl Default for TableCell {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Mikui;
    use mikui_runtime::NodeKind;

    #[test]
    fn plain_cell_text_follows_the_nearest_size_and_adds_no_class() {
        use mikui_runtime::style::TextSize;
        for (table, row, cell, expected) in [
            ("", "", "", TextSize::Sm),
            ("text-xs", "", "", TextSize::Xs),
            ("text-xs", "text-lg", "", TextSize::Lg),
            ("text-xs", "text-lg", "text-xl", TextSize::Xl),
        ] {
            for text in [
                TableCell::text("a"),
                TableCell::header_text("a"),
                TableCell::row_header_text("a"),
                TableCell::new().child(Text::new("a")),
            ] {
                let app = Mikui::new().child(
                    Table::new()
                        .class(table)
                        .row(TableRow::new().class(row).cell(text.class(cell))),
                );
                let node = app
                    .tree()
                    .nodes()
                    .find(|node| matches!(node.kind, NodeKind::Text(_)))
                    .unwrap();
                assert_eq!(node.resolved.text_size, Some(expected));
                assert_eq!(node.class.raw(), "");
            }
        }
    }

    #[test]
    fn plain_cell_text_follows_the_nearest_leading_and_later_class_changes() {
        use mikui_runtime::style::{Leading, TextSize};
        for (table, cell, size, leading) in [
            (
                "text-lg leading-tight",
                "",
                TextSize::Lg,
                Some(Leading::Tight),
            ),
            ("leading-tight", "", TextSize::Sm, Some(Leading::Tight)),
            ("text-lg", "leading-none", TextSize::Lg, Some(Leading::None)),
            // The nearer size brings its own line.
            ("leading-tight", "text-lg", TextSize::Lg, None),
        ] {
            let mut app = Mikui::new().child(
                Table::new()
                    .class(table)
                    .row(TableRow::new().cell(TableCell::text("a").class(cell))),
            );
            let find = |node: &&mikui_runtime::Node| matches!(node.kind, NodeKind::Text(_));
            let id = app.tree().nodes().find(find).unwrap().id;
            for (class, size, leading) in [
                ("", size, leading),
                ("font-bold", size, leading),
                ("leading-relaxed", size, Some(Leading::Relaxed)),
                ("text-xl", TextSize::Xl, None),
                ("", size, leading),
            ] {
                app.tree_mut().set_class(id, class).unwrap();
                let style = &app.tree().get(id).unwrap().resolved;
                assert_eq!(style.text_size, Some(size), "{table} / {cell} / {class}");
                assert_eq!(
                    style.leading_variant(),
                    leading,
                    "{table} / {cell} / {class}"
                );
            }
        }
    }

    #[test]
    fn plain_cell_text_follows_a_later_change_of_its_table_or_variant() {
        use mikui_runtime::{
            style::{Leading, TextSize},
            TextVariant,
        };
        let mut app = Mikui::new().child(
            Table::new().class("text-xs leading-none").row(
                TableRow::new()
                    .cell(TableCell::text("a"))
                    .cell(TableCell::new().child(Text::new("b").class("text-xl"))),
            ),
        );
        let ids = |app: &Mikui, wanted: fn(&NodeKind) -> bool| {
            let nodes = app.tree().nodes().filter(|node| wanted(&node.kind));
            nodes.map(|node| node.id).collect::<Vec<_>>()
        };
        let table = ids(&app, |kind| matches!(kind, NodeKind::Table(_)))[0];
        let row = ids(&app, |kind| matches!(kind, NodeKind::TableRow(_)))[0];
        let texts = ids(&app, |kind| matches!(kind, NodeKind::Text(_)));
        let style = |app: &Mikui, index: usize| {
            let style = &app.tree().get(texts[index]).unwrap().resolved;
            (style.text_size, style.leading_variant())
        };
        assert_eq!(style(&app, 0), (Some(TextSize::Xs), Some(Leading::None)));
        app.tree_mut().set_class(row, "text-lg").unwrap();
        assert_eq!(style(&app, 0), (Some(TextSize::Lg), None));
        app.tree_mut().set_class(row, "").unwrap();
        app.tree_mut().set_class(table, "leading-relaxed").unwrap();
        assert_eq!(style(&app, 0), (Some(TextSize::Sm), Some(Leading::Relaxed)));
        // Its own size wins throughout, and a heading keeps its own.
        assert_eq!(style(&app, 1), (Some(TextSize::Xl), None));
        let tree = app.tree_mut();
        tree.set_text_props(texts[0], "a", TextVariant::Heading2);
        assert_eq!(style(&app, 0), (None, None));
    }

    #[test]
    fn a_captions_text_keeps_its_size_when_the_table_changes() {
        use mikui_runtime::style::TextSize;
        let mut app = Mikui::new().child(
            Table::new()
                .caption("c")
                .caption("Invoices")
                .row(TableRow::new().cell(TableCell::text("a"))),
        );
        let table = app.tree().get(app.tree().root()).unwrap().children[0];
        let [caption, _] = app.tree().get(table).unwrap().children[..] else {
            panic!("a caption and the body");
        };
        assert!(matches!(
            app.tree().get(caption).unwrap().kind,
            NodeKind::TableCaption(_)
        ));
        let text = app.tree().get(caption).unwrap().children[0];
        assert!(matches!(
            &app.tree().get(text).unwrap().kind,
            NodeKind::Text(text) if text.content == "Invoices"
        ));
        let style = |app: &Mikui| {
            let style = &app.tree().get(text).unwrap().resolved;
            (style.text_size, style.leading_variant())
        };
        for class in ["", "text-lg leading-loose", ""] {
            app.tree_mut().set_class(table, class).unwrap();
            assert_eq!(style(&app), (Some(TextSize::Sm), None), "{class}");
        }
        app.tree_mut().set_class(caption, "text-xl").unwrap();
        assert_eq!(style(&app), (Some(TextSize::Xl), None));
    }

    #[test]
    fn a_caption_of_a_child_alone_has_no_empty_text() {
        let caption = TableCaption::new().child(Text::new("Paid ones only."));
        let app = Mikui::new().child(Table::new().caption(caption));
        let table = app.tree().get(app.tree().root()).unwrap().children[0];
        let caption = app.tree().get(table).unwrap().children[0];
        assert_eq!(app.tree().get(caption).unwrap().children.len(), 1);
    }

    fn sample_table() -> Table {
        Table::new()
            .class("w-full")
            .header(
                TableRow::new()
                    .cell(TableCell::header_text("Name"))
                    .cell(TableCell::header_text("Status")),
            )
            .row(
                TableRow::new()
                    .cell(TableCell::text("Ada"))
                    .cell(TableCell::text("Active")),
            )
            .row(
                TableRow::new()
                    .cell(TableCell::text("Grace"))
                    .cell(TableCell::text("Invited")),
            )
            .footer_row(
                TableRow::new()
                    .cell(TableCell::text("Total"))
                    .cell(TableCell::text("2")),
            )
    }

    #[test]
    fn table_lowers_to_a_table_node_with_header_body_and_footer_sections() {
        let app = Mikui::new().child(sample_table());
        let root = app.tree().get(app.tree().root()).unwrap();
        let table = app.tree().get(root.children[0]).unwrap();
        assert!(matches!(table.kind, NodeKind::Table(_)));
        assert_eq!(table.children.len(), 3, "header + body + footer sections");

        let header_section = app.tree().get(table.children[0]).unwrap();
        let NodeKind::TableSection(props) = &header_section.kind else {
            panic!("expected a TableSection node");
        };
        assert_eq!(props.kind, TableSectionKind::Header);
        assert_eq!(header_section.children.len(), 1, "one header row");

        let body_section = app.tree().get(table.children[1]).unwrap();
        let NodeKind::TableSection(props) = &body_section.kind else {
            panic!("expected a TableSection node");
        };
        assert_eq!(props.kind, TableSectionKind::Body);
        assert_eq!(body_section.children.len(), 2, "two body rows");

        let footer_section = app.tree().get(table.children[2]).unwrap();
        let NodeKind::TableSection(props) = &footer_section.kind else {
            panic!("expected a TableSection node");
        };
        assert_eq!(props.kind, TableSectionKind::Footer);
        assert_eq!(footer_section.children.len(), 1, "one footer row");
    }

    #[test]
    fn table_rows_lower_to_table_row_nodes_with_no_class_seeded_by_default() {
        // #274 (review round 2): a `TableRow`'s cells lay out side by side
        // *intrinsically* (`crates/layout/src/flex.rs`'s `direction()`
        // treats `NodeKind::TableRow` as row-direction on its own) — the
        // builder must NOT seed a literal `flex` class into the row, since
        // that would also leak into `mikui-web`'s DOM output and turn a
        // real `<tr>`'s native `display: table-row` into a flex container.
        // See `crates/layout`'s own
        // `a_table_row_lays_its_cells_out_side_by_side_with_no_flex_class`
        // test for the actual layout-direction behavior this enables.
        let app = Mikui::new().child(sample_table());
        let root = app.tree().get(app.tree().root()).unwrap();
        let table = app.tree().get(root.children[0]).unwrap();
        let body_section = app.tree().get(table.children[1]).unwrap();
        let row = app.tree().get(body_section.children[0]).unwrap();
        assert!(matches!(row.kind, NodeKind::TableRow(_)));
        assert!(
            !row.resolved.flex,
            "a TableRow's builder must not seed a `flex` class"
        );
        assert!(!row.resolved.flex_column);
        assert_eq!(row.children.len(), 2, "name + status cells");
    }

    #[test]
    fn table_cells_carry_a_header_flag_and_arbitrary_children() {
        let app = Mikui::new().child(sample_table());
        let root = app.tree().get(app.tree().root()).unwrap();
        let table = app.tree().get(root.children[0]).unwrap();
        let header_section = app.tree().get(table.children[0]).unwrap();
        let header_row = app.tree().get(header_section.children[0]).unwrap();
        let header_cell = app.tree().get(header_row.children[0]).unwrap();
        let NodeKind::TableCell(props) = &header_cell.kind else {
            panic!("expected a TableCell node");
        };
        assert_eq!(props.kind, mikui_runtime::TableCellKind::ColumnHeader);
        assert_eq!(header_cell.children.len(), 1, "wraps one Text child");
        let text_node = app.tree().get(header_cell.children[0]).unwrap();
        let NodeKind::Text(t) = &text_node.kind else {
            panic!("expected TableCell::header_text to wrap a Text child");
        };
        assert_eq!(t.content, "Name");

        let body_section = app.tree().get(table.children[1]).unwrap();
        let body_row = app.tree().get(body_section.children[0]).unwrap();
        let body_cell = app.tree().get(body_row.children[0]).unwrap();
        let NodeKind::TableCell(props) = &body_cell.kind else {
            panic!("expected a TableCell node");
        };
        assert_eq!(props.kind, mikui_runtime::TableCellKind::Data);
    }

    #[test]
    fn row_header_cells_are_distinct_from_column_header_cells() {
        // Review round 2: a row header (`<th scope="row">`) is a real
        // third case the original `header: bool` could never represent —
        // `TableCell::row_header`/`is_row_header` is `true` where
        // `TableCell::header` is `false`, even though both report `true`
        // from the broader `is_header`.
        let app = Mikui::new().child(
            Table::new().footer_row(
                TableRow::new()
                    .cell(TableCell::row_header_text("Total"))
                    .cell(TableCell::text("3 members")),
            ),
        );
        let root = app.tree().get(app.tree().root()).unwrap();
        let table = app.tree().get(root.children[0]).unwrap();
        let footer_section = app.tree().get(table.children[0]).unwrap();
        let footer_row = app.tree().get(footer_section.children[0]).unwrap();
        let row_header_cell = app.tree().get(footer_row.children[0]).unwrap();
        let NodeKind::TableCell(props) = &row_header_cell.kind else {
            panic!("expected a TableCell node");
        };
        assert_eq!(props.kind, mikui_runtime::TableCellKind::RowHeader);
        assert!(props.is_header());

        let data_cell = app.tree().get(footer_row.children[1]).unwrap();
        let NodeKind::TableCell(data_props) = &data_cell.kind else {
            panic!("expected a TableCell node");
        };
        assert_eq!(data_props.kind, mikui_runtime::TableCellKind::Data);
        assert!(!data_props.is_header());
    }

    #[test]
    fn a_table_with_no_rows_still_lowers_to_an_empty_table_node() {
        let app = Mikui::new().child(Table::new());
        let root = app.tree().get(app.tree().root()).unwrap();
        let table = app.tree().get(root.children[0]).unwrap();
        assert!(matches!(table.kind, NodeKind::Table(_)));
        assert!(table.children.is_empty());
    }

    #[test]
    fn a_table_cell_accepts_arbitrary_non_text_children() {
        use crate::components::Button;
        use mikui_runtime::ButtonVariant;

        let app =
            Mikui::new().child(Table::new().row(
                TableRow::new().cell(
                    TableCell::new().child(Button::new("Edit").variant(ButtonVariant::Ghost)),
                ),
            ));
        let root = app.tree().get(app.tree().root()).unwrap();
        let table = app.tree().get(root.children[0]).unwrap();
        let body_section = app.tree().get(table.children[0]).unwrap();
        let row = app.tree().get(body_section.children[0]).unwrap();
        let cell = app.tree().get(row.children[0]).unwrap();
        let child = app.tree().get(cell.children[0]).unwrap();
        assert!(matches!(child.kind, NodeKind::Button(_)));
    }

    #[test]
    fn a_padded_row_is_the_row_itself() {
        let row = TableRow::new()
            .cell(TableCell::new())
            .cell(TableCell::new().class("p-4"))
            .padded();
        let classes: Vec<&str> = row.cells.iter().map(|cell| cell.class.as_str()).collect();
        assert_eq!(classes, ["", "p-4"]);
    }
}
