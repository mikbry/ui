//! Bindings between retained table rows and their search, sort and paging controls.
use crate::NodeId;
use std::{cell::Cell, rc::Rc};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableAction {
    Sort,
    Previous,
    Next,
    Column(usize, bool),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableController(Rc<Cell<Option<TableAction>>>);
impl TableController {
    pub fn request(&self, action: TableAction) {
        self.0.set(Some(action));
    }
    pub fn take(&self) -> Option<TableAction> {
        self.0.take()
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
    pub rows: Vec<Row>,
    pub filter: NodeId,
    pub summary: NodeId,
    pub summary_format: String,
    pub empty: NodeId,
    pub previous: NodeId,
    pub next: NodeId,
    pub page: usize,
    pub page_size: usize,
    pub ascending: Option<bool>,
    pub query: String,
    pub hidden: Vec<usize>,
}
