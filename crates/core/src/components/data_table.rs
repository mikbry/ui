//! A table with a filter, a column picker, a selection summary and paging.
//! Retain the same row nodes when the sort order or filter changes.
use super::{
    Button, ButtonSize, Component, LowerToTree, LoweringRegistry, Table, TableRow, Text, TextField,
    View,
};
pub use crate::headless::TableAction;
use crate::headless::{ButtonVariant, DataTable, DataTableRow};
use mikui_runtime::{AppTree, ClassParseError, NodeId, NodeKind};
use mikui_style::data_table::data_table;
use std::{cell::RefCell, collections::HashSet, rc::Rc};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableController(Rc<RefCell<Vec<TableAction>>>);

impl TableController {
    pub fn request(&self, action: TableAction) {
        self.0.borrow_mut().push(action);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub node: NodeId,
    pub key: String,
    pub identity: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableBinding {
    pub controller: TableController,
    pub table: NodeId,
    pub body: NodeId,
    pub model: DataTable<Row>,
    pub filter: NodeId,
    pub summary: NodeId,
    pub summary_format: String,
    pub empty: NodeId,
    pub previous: NodeId,
    pub next: NodeId,
}

pub fn binding(tree: &AppTree, root: NodeId) -> Option<&TableBinding> {
    tree.binding(root)
}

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
                .class(data_table().controls)
                .child(query)
                .child(columns),
            table: Table::new()
                .class(data_table().table)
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
    /// Add a row with a stable identity. Empty or duplicate IDs are ignored.
    pub fn row(mut self, identity: &str, key: &str, row: TableRow) -> Self {
        let identity = identity.to_owned();
        if identity.is_empty() || self.source.iter().any(|(id, _)| id == &identity) {
            return self;
        }
        self.source.push((identity, key.into()));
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
        let root = tree.push_view(parent, data_table().root)?;
        let controls = self.controls.lower_to_tree(tree, root, registry)?;
        let filter = tree.get(controls).unwrap().children[0];
        let frame = tree.push_view(root, data_table().viewport)?;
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
            .class(data_table().empty)
            .lower_to_tree(tree, root, registry)?;
        let footer = tree.push_view(root, data_table().controls)?;
        let summary = Text::new("")
            .class(data_table().summary)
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
        tree.set_binding(
            root,
            TableBinding {
                controller: self.controller.clone(),
                table,
                body,
                model: DataTable::new(rows, self.page_size)
                    .expect("row identities and page size checked by builder"),
                filter,
                summary,
                summary_format: self.summary.clone(),
                empty,
                previous,
                next,
            },
        );
        tree.set_binding(
            root,
            super::ViewUpdate::new(sync, vec![table, empty, summary, previous, next]),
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
    let mut binding = binding(tree, root)?.clone();
    let NodeKind::TextField(query) = &tree.get(binding.filter)?.kind else {
        return None;
    };
    let model = &mut binding.model;
    // Capture changes on the page the user actually edited before switching
    // pages. The model retains the selection when a row is filtered out.
    let checks = model
        .visible()
        .map(|row| {
            (
                row.identity.clone(),
                super::checkbox::table_row_selected(tree, row.node),
            )
        })
        .collect::<Vec<_>>();
    for (identity, selected) in checks {
        model.set_selected(&identity, selected);
    }
    model.set_filter(&query.value);
    for action in binding.controller.0.take() {
        model.apply(action);
    }
    let visible = model.visible().map(|row| row.node).collect::<HashSet<_>>();
    if !model.rows().is_empty() {
        let order = model
            .visible()
            .map(|r| r.node)
            .chain(
                model
                    .rows()
                    .iter()
                    .map(|r| r.node)
                    .filter(|n| !visible.contains(n)),
            )
            .collect::<Vec<_>>();
        tree.reorder_children(binding.body, &order);
    }
    let header = tree.get(binding.table)?.children.first().copied()?;
    let heading = tree.get(header)?.children.first().copied()?;
    for row in model.rows().iter().map(|r| r.node).chain([heading]) {
        hide(tree, row, row != heading && !visible.contains(&row));
        for (index, cell) in tree.get(row)?.children.clone().into_iter().enumerate() {
            hide(tree, cell, model.hidden_columns().contains(&index));
        }
    }
    let (selected, total) = model.filtered_counts();
    let summary = binding
        .summary_format
        .replace("{selected}", &selected.to_string())
        .replace("{total}", &total.to_string());
    tree.set_text(binding.summary, &summary);
    hide(tree, binding.empty, total != 0);
    disable(tree, binding.previous, model.page() <= 1);
    disable(tree, binding.next, model.page() >= model.pages());
    super::checkbox::sync_table_selection(tree, binding.table);
    tree.set_binding(root, binding);
    Some(())
}
