//! A deliberately flat layout slice for the opt-in retained session.
//! Keys compare complete node data, not dirty bits or traversal positions.

use super::{walk_children, Line, RowStyle, ScrollStats, ScrollWindow, Selectable};
use mikui_runtime::{AppTree, Node, NodeId, NodeKind};
use std::collections::HashMap;

struct Leaf {
    node: Node,
    lines: Vec<Line>,
    selectables: Vec<Selectable>,
}

#[derive(Default)]
pub(crate) struct RetainedLayout {
    context: Option<(Node, (u16, u16))>,
    leaves: HashMap<NodeId, Leaf>,
    #[cfg(test)]
    pub work: Work,
}

#[cfg(test)]
#[derive(Default, Debug, PartialEq, Eq)]
pub(crate) struct Work {
    pub projected: usize,
    pub reused: usize,
    pub fallbacks: usize,
}

impl RetainedLayout {
    pub fn build(
        &mut self,
        tree: &AppTree,
        size: (u16, u16),
    ) -> Option<(Vec<Line>, Vec<Selectable>, ScrollStats)> {
        #[cfg(test)]
        {
            self.work = Work::default();
        }
        let root = tree.get(tree.root())?;
        // All-or-nothing eligibility keeps ancestor layout, lazy rows, paging
        // and overlays on the established two-pass path, even when hidden.
        if !matches!(root.kind, NodeKind::Root)
            || !root.children.iter().all(|id| {
                tree.get(*id).is_some_and(|node| {
                    node.children.is_empty()
                        && (matches!(
                            &node.kind,
                            NodeKind::Text(_) | NodeKind::Button(_) | NodeKind::TextField(_)
                        ) || matches!(&node.kind,
                            NodeKind::Custom { type_name, .. }
                                if matches!(type_name.as_str(),
                                    "toggle" | "checkbox" | "select" | "radio_group" | "segmented_select")))
                })
            })
        {
            self.context = None;
            self.leaves.clear();
            #[cfg(test)]
            {
                self.work.fallbacks = 1;
            }
            return None;
        }
        let mut context = root.clone();
        // Root membership/order is assembly state, not an input to a leaf's
        // projection. Insertions project new generational IDs while keeping
        // unaffected leaves, including their selectable/action identities.
        context.children.clear();
        let context = (context, size);
        if self.context.as_ref() != Some(&context) {
            self.leaves.clear();
            self.context = Some(context);
        }
        let mut old = std::mem::take(&mut self.leaves);
        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        let mut stats = ScrollStats {
            max_total_pages: 1,
            term_width: usize::from(size.0).saturating_sub(4),
            ..ScrollStats::default()
        };
        for id in &root.children {
            let node = tree.get(*id).expect("eligible leaf");
            let leaf = match old.remove(id).filter(|leaf| leaf.node == *node) {
                Some(leaf) => {
                    #[cfg(test)]
                    {
                        self.work.reused += 1;
                    }
                    leaf
                }
                None => {
                    #[cfg(test)]
                    {
                        self.work.projected += 1;
                    }
                    let mut lines = Vec::new();
                    let mut selectables = Vec::new();
                    // Reuse the normal walker, including hidden/style handling.
                    walk_children(
                        tree,
                        &[*id],
                        &mut lines,
                        &mut selectables,
                        Some(ScrollWindow::default()),
                        None,
                        &mut stats,
                        RowStyle::default().for_node(root),
                    );
                    Leaf {
                        node: node.clone(),
                        lines,
                        selectables,
                    }
                }
            };
            let base = selectables.len();
            layout.extend(leaf.lines.iter().map(|line| match line {
                Line::Button(i) => Line::Button(base + i),
                Line::TextField(i) => Line::TextField(base + i),
                Line::Toggle(i) => Line::Toggle(base + i),
                Line::Checkbox(i) => Line::Checkbox(base + i),
                Line::Select(i) => Line::Select(base + i),
                Line::RadioGroup(i) => Line::RadioGroup(base + i),
                Line::SegmentedSelect(i) => Line::SegmentedSelect(base + i),
                other => other.clone(),
            }));
            selectables.extend_from_slice(&leaf.selectables);
            self.leaves.insert(*id, leaf);
        }
        // Removed leaves drop with `old`; arena slot reuse carries a new id.
        Some((layout, selectables, stats))
    }
}
