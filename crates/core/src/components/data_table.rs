//! A table with a filter, a column picker, a selection summary and paging.
//! Retain the same row nodes when the sort order or filter changes.
use super::{
    Button, ButtonSize, Component, LowerToTree, LoweringRegistry, Table, TableRow, Text, TextField,
    View,
};
use crate::headless::{ButtonVariant, DataTable, DataTableRow};
pub use mikui_runtime::data_table::{TableAction, TableController};
use mikui_runtime::{
    data_table::{Row, TableBinding},
    AppTree, ClassParseError, NodeId, NodeKind,
};
use std::collections::HashSet;

impl DataTableRow for Row {
    fn id(&self) -> &str {
        &self.identity
    }
    fn key(&self) -> &str {
        &self.key
    }
}

pub struct DataTableView {
    controls: View,
    table: Table,
    source: Vec<(String, String)>,
    controller: TableController,
    summary: String,
    previous: String,
    next: String,
    empty: String,
    page_size: usize,
}

impl DataTableView {
    pub fn new(
        controller: TableController,
        query: TextField,
        columns: impl Component + 'static,
        header: TableRow,
    ) -> Self {
        Self {
            controls: View::new()
                .class("w-full flex items-center gap-2 py-4")
                .child(query)
                .child(columns),
            table: Table::new()
                .class("border rounded-lg")
                .header(header.padded()),
            source: Vec::new(),
            controller,
            summary: "{selected} of {total} row(s) selected.".into(),
            previous: "Previous".into(),
            next: "Next".into(),
            empty: "No results.".into(),
            page_size: 10,
        }
    }
    pub fn labels(mut self, summary: &str, previous: &str, next: &str, empty: &str) -> Self {
        self.summary = summary.into();
        self.previous = previous.into();
        self.next = next.into();
        self.empty = empty.into();
        self
    }
    pub fn page_size(mut self, count: usize) -> Self {
        self.page_size = count.max(1);
        self
    }
    pub fn row(mut self, identity: &str, key: &str, row: TableRow) -> Self {
        self.source.push((identity.into(), key.into()));
        self.table = self.table.row(row.padded());
        self
    }
}

impl Component for DataTableView {}
impl LowerToTree for DataTableView {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let root = tree.push_view(parent, "w-full flex flex-col")?;
        let controls = self.controls.lower_to_tree(tree, root, registry)?;
        let filter = tree.get(controls).unwrap().children[0];
        let frame = tree.push_view(root, "w-full overflow-x-auto")?;
        let table = self.table.lower_to_tree(tree, frame, registry)?;
        let body = tree
            .get(table)
            .unwrap()
            .children
            .get(1)
            .copied()
            .unwrap_or(table);
        let rows = self
            .source
            .drain(..)
            .zip(&tree.get(body).unwrap().children)
            .map(|((identity, key), &node)| Row {
                node,
                identity,
                key,
            })
            .collect();
        let empty = Text::new(&self.empty)
            .class("w-full text-center py-4 text-sm")
            .lower_to_tree(tree, root, registry)?;
        let footer = tree.push_view(root, "w-full flex items-center gap-2 py-4")?;
        let summary = Text::new("")
            .class("flex-1 text-sm text-muted-foreground")
            .lower_to_tree(tree, footer, registry)?;
        let page = |text: &str, action| {
            let controller = self.controller.clone();
            Button::new(text)
                .size(ButtonSize::Sm)
                .variant(ButtonVariant::Outline)
                .on_press(move || controller.request(action))
        };
        let previous =
            page(&self.previous, TableAction::Previous).lower_to_tree(tree, footer, registry)?;
        let next = page(&self.next, TableAction::Next).lower_to_tree(tree, footer, registry)?;
        tree.set_data_table(
            root,
            TableBinding {
                controller: self.controller.clone(),
                table,
                body,
                rows,
                filter,
                summary,
                summary_format: self.summary.clone(),
                empty,
                previous,
                next,
                page: 1,
                page_size: self.page_size,
                ascending: None,
                query: String::new(),
                hidden: Vec::new(),
            },
        );
        sync(tree, root);
        Ok(root)
    }
}

fn hide(tree: &mut AppTree, id: NodeId, hidden: bool) {
    let Some(node) = tree.get(id) else { return };
    if node.resolved.hidden == hidden {
        return;
    }
    let mut classes = node
        .class
        .raw()
        .split_whitespace()
        .filter(|c| *c != "hidden")
        .collect::<Vec<_>>();
    if hidden {
        classes.push("hidden");
    }
    let _ = tree.set_class(id, &classes.join(" "));
}
fn disable(tree: &mut AppTree, id: NodeId, disabled: bool) {
    if let Some(NodeKind::Button(props)) = tree.get(id).map(|n| &n.kind) {
        let label = props.label.clone();
        tree.set_button_state(id, &label, disabled);
    }
}

/// Apply pending changes before layout, preserving selection across filters.
pub fn sync(tree: &mut AppTree, root: NodeId) -> Option<()> {
    let mut binding = tree.data_table(root)?.clone();
    let NodeKind::TextField(query) = &tree.get(binding.filter)?.kind else {
        return None;
    };
    if binding.query != query.value {
        binding.page = 1;
        binding.query.clone_from(&query.value);
    }
    match binding.controller.take() {
        Some(TableAction::Sort) => {
            binding.ascending = Some(binding.ascending != Some(true));
            binding.page = 1;
        }
        Some(TableAction::Previous) => binding.page = binding.page.saturating_sub(1).max(1),
        Some(TableAction::Next) => binding.page = binding.page.saturating_add(1),
        Some(TableAction::Column(index, shown)) => {
            binding.hidden.retain(|&i| i != index);
            if !shown {
                binding.hidden.push(index);
            }
        }
        None => {}
    }
    let mut model = DataTable::new(binding.rows.clone(), binding.page_size)?;
    model.set_filter(&binding.query);
    if let Some(ascending) = binding.ascending {
        model.toggle_sort();
        if !ascending {
            model.toggle_sort();
        }
    }
    model.set_page(binding.page.min(model.pages()).max(1));
    binding.page = model.page();
    for row in &binding.rows {
        if super::checkbox::table_row_selected(tree, row.node) {
            model.set_selected(&row.identity, true);
        }
    }
    let visible = model.visible().map(|row| row.node).collect::<HashSet<_>>();
    if !binding.rows.is_empty() {
        let order = model
            .visible()
            .map(|r| r.node)
            .chain(
                binding
                    .rows
                    .iter()
                    .map(|r| r.node)
                    .filter(|n| !visible.contains(n)),
            )
            .collect::<Vec<_>>();
        tree.reorder_children(binding.body, &order);
    }
    let header = tree.get(binding.table)?.children.first().copied()?;
    let heading = tree.get(header)?.children.first().copied()?;
    for row in binding.rows.iter().map(|r| r.node).chain([heading]) {
        hide(tree, row, row != heading && !visible.contains(&row));
        for (index, cell) in tree.get(row)?.children.clone().into_iter().enumerate() {
            hide(tree, cell, binding.hidden.contains(&index));
        }
    }
    let (selected, total) = model.filtered_counts();
    let summary = binding
        .summary_format
        .replace("{selected}", &selected.to_string())
        .replace("{total}", &total.to_string());
    tree.set_text(binding.summary, &summary);
    hide(tree, binding.empty, total != 0);
    disable(tree, binding.previous, binding.page <= 1);
    disable(tree, binding.next, binding.page >= model.pages());
    super::checkbox::sync_table_selection(tree, binding.table);
    tree.set_data_table(root, binding);
    Some(())
}
