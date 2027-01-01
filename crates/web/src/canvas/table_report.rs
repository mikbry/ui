//! What each Table was painted with, for tests: the boxes of its parts in the
//! tree's order, and every shape on or around it, as [`super::card_report`]
//! reports them.

use mikui_graphics::{NodeLayout, Primitive};
use mikui_runtime::{AppTree, NodeId, NodeKind, TableCellKind, TableSectionKind};
use serde_json::{json, Value};

use super::card_report::{array, shapes};

#[derive(Default)]
struct Parts {
    sections: Vec<Value>,
    rows: Vec<Value>,
    heads: Vec<Value>,
    cells: Vec<Value>,
    texts: Vec<Value>,
    controls: Vec<Value>,
    caption: Vec<Value>,
}

impl Parts {
    fn add(
        &mut self,
        tree: &AppTree,
        layouts: &[NodeLayout],
        id: NodeId,
        section: &str,
        in_cell: bool,
    ) {
        let Some(node) = tree.get(id) else { return };
        let mut section = section;
        if let NodeKind::TableSection(props) = &node.kind {
            section = match props.kind {
                TableSectionKind::Header => "header",
                TableSectionKind::Footer => "footer",
                _ => "body",
            };
        }
        if let Some(layout) = layouts.iter().find(|layout| layout.node == id) {
            let part = json!({"box": array(layout.rect), "section": section});
            match &node.kind {
                NodeKind::TableSection(_) => self.sections.push(part),
                NodeKind::TableRow(_) => self.rows.push(part),
                NodeKind::TableCell(props) if props.kind == TableCellKind::ColumnHeader => {
                    self.heads.push(part);
                }
                NodeKind::TableCell(_) => self.cells.push(part),
                NodeKind::TableCaption(_) => self.caption.push(part),
                NodeKind::Text(_) if in_cell => self.texts.push(part),
                NodeKind::Button(_) => self.controls.push(part),
                NodeKind::Custom { type_name, .. }
                    if type_name == "checkbox" || type_name == "disclosure_trigger" =>
                {
                    self.controls.push(part);
                }
                _ => {}
            }
        }
        let in_cell = in_cell || matches!(node.kind, NodeKind::TableCell(_));
        for &child in &node.children {
            self.add(tree, layouts, child, section, in_cell);
        }
    }
}

/// For each Table in layout order.
pub(super) fn painted_tables(
    tree: &AppTree,
    layouts: &[NodeLayout],
    primitives: &[Primitive],
) -> Vec<Value> {
    layouts
        .iter()
        .filter(|layout| {
            let node = tree.get(layout.node);
            node.is_some_and(|node| matches!(node.kind, NodeKind::Table(_)))
        })
        .map(|layout| {
            let mut parts = Parts::default();
            parts.add(tree, layouts, layout.node, "", false);
            json!({
                "table": {"box": array(layout.rect)},
                "sections": parts.sections,
                "rows": parts.rows,
                "heads": parts.heads,
                "cells": parts.cells,
                "texts": parts.texts,
                "controls": parts.controls,
                "caption": parts.caption,
                "shapes": shapes(primitives, layout.rect),
            })
        })
        .collect()
}
