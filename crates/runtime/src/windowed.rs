//! Fixed-height collection geometry and keyed row reconciliation (#275).

use std::{collections::HashMap, num::NonZeroU32, ops::Range, rc::Rc};

use crate::{diff_keyed, AppTree, ClassParseError, DiffOp, NodeId, NodeKind, StyleClass};

/// A vertical collection with a fixed row height in logical pixels.
/// The terminal gives each item one line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowedRows {
    pub count: usize,
    pub row_height: NonZeroU32,
}

impl WindowedRows {
    /// Extra rows retained before and after the pixel viewport.
    pub const OVERSCAN: usize = 2;

    pub fn content_height(self) -> f64 {
        self.row_top(self.count)
    }

    pub fn row_top(self, index: usize) -> f64 {
        index as f64 * f64::from(self.row_height.get())
    }

    /// The materialized range and clamped pixel offset. Padding is inside
    /// the scrollable viewport, in pixels.
    pub fn window(
        self,
        offset: f64,
        viewport: f64,
        padding_top: f64,
        padding_bottom: f64,
    ) -> (Range<usize>, f64) {
        let viewport = viewport.max(0.0);
        let extent = padding_top + self.content_height() + padding_bottom;
        let offset = offset.max(0.0).min((extent - viewport).max(0.0));
        if viewport == 0.0 || self.count == 0 {
            return (0..0, offset);
        }
        let height = f64::from(self.row_height.get());
        let start = ((offset - padding_top) / height).floor() as usize;
        let end = ((offset + viewport - padding_top) / height).ceil() as usize;
        (
            start.min(self.count).saturating_sub(Self::OVERSCAN)
                ..end.saturating_add(Self::OVERSCAN).min(self.count),
            offset,
        )
    }

    /// The terminal's clamped page and its exact visible range.
    pub fn page(self, page: usize, page_lines: usize) -> (Range<usize>, usize, usize) {
        let page_lines = page_lines.max(1);
        let total_pages = self.count.div_ceil(page_lines).max(1);
        let page = page.min(total_pages - 1);
        let start = page * page_lines;
        (
            start..start.saturating_add(page_lines).min(self.count),
            page,
            total_pages,
        )
    }
}

type BuildRow = Rc<dyn Fn(&mut AppTree, NodeId, usize) -> Result<(), ClassParseError>>;

pub(crate) struct Collection {
    spec: WindowedRows,
    build: BuildRow,
    mounted: Vec<(usize, NodeId)>,
}

impl AppTree {
    /// Install a lazy row factory on an empty ScrollArea. The factory adds
    /// content under its supplied row wrapper and owns any actions it creates.
    /// Indices are stable row keys.
    /// Returns false if the area cannot host a collection.
    pub fn install_windowed_rows(
        &mut self,
        area: NodeId,
        spec: WindowedRows,
        build: impl Fn(&mut AppTree, NodeId, usize) -> Result<(), ClassParseError> + 'static,
    ) -> bool {
        if self.collections.contains_key(&area)
            || !self.get(area).is_some_and(|node| {
                matches!(node.kind, NodeKind::ScrollArea(_)) && node.children.is_empty()
            })
        {
            return false;
        }
        self.collections.insert(
            area,
            Collection {
                spec,
                build: Rc::new(build),
                mounted: Vec::new(),
            },
        );
        self.touch(area);
        true
    }

    pub fn windowed_rows(&self, area: NodeId) -> Option<WindowedRows> {
        self.collections.get(&area).map(|state| state.spec)
    }

    pub fn has_windowed_rows(&self) -> bool {
        !self.collections.is_empty()
    }

    /// Change the logical length, preserving mounted rows with surviving indices.
    pub fn set_windowed_count(&mut self, area: NodeId, count: usize) -> bool {
        let Some(state) = self.collections.get_mut(&area) else {
            return false;
        };
        if state.spec.count == count {
            return false;
        }
        state.spec.count = count;
        self.touch(area);
        true
    }

    /// The currently mounted row wrappers, in logical order.
    pub fn mounted_windowed_rows(&self, area: NodeId) -> &[(usize, NodeId)] {
        self.collections
            .get(&area)
            .map_or(&[], |state| &state.mounted)
    }

    /// Apply a host's viewport range. Overlapping rows keep their nodes
    /// and revisions. Failed row builds roll back newly attached wrappers.
    pub fn sync_windowed_rows(
        &mut self,
        area: NodeId,
        range: Range<usize>,
    ) -> Result<(), ClassParseError> {
        let Some(state) = self.collections.get(&area) else {
            return Ok(());
        };
        let range = range.start.min(state.spec.count)..range.end.min(state.spec.count);
        let old = &state.mounted;
        if old.iter().map(|(index, _)| *index).eq(range.clone()) {
            return Ok(());
        }

        let keys: Vec<_> = range.collect();
        let ops = diff_keyed(old, &keys, |_, _| false);
        let mut nodes: HashMap<_, _> = old.iter().copied().collect();
        let build = Rc::clone(&state.build);
        let mut inserted = Vec::new();
        for op in &ops {
            if let DiffOp::Insert { key, .. } = *op {
                let row = self.push_view_unchecked(area, StyleClass::default());
                inserted.push(row);
                let previous = self.actions_mut().row_allocations.replace(Vec::new());
                let result = build(self, row, key);
                let actions = std::mem::replace(&mut self.actions_mut().row_allocations, previous)
                    .unwrap_or_default();
                if !actions.is_empty() {
                    self.row_actions.insert(row, actions);
                }
                if let Err(error) = result {
                    for row in inserted {
                        self.remove_node(row);
                    }
                    return Err(error);
                }
                nodes.insert(key, row);
            }
        }
        for op in ops {
            if let DiffOp::Remove { node, .. } = op {
                self.remove_node(node);
            }
        }

        let mounted: Vec<_> = keys.into_iter().map(|key| (key, nodes[&key])).collect();
        let order: Vec<_> = mounted.iter().map(|(_, node)| *node).collect();
        self.reorder_children(area, &order);
        self.collections
            .get_mut(&area)
            .expect("live collection")
            .mounted = mounted;
        Ok(())
    }

    pub(crate) fn remove_windowed_row(&mut self, area: NodeId, row: NodeId) {
        if let Some(state) = self.collections.get_mut(&area) {
            state.mounted.retain(|(_, id)| *id != row);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    #[test]
    fn issue_275_failed_row_build_rolls_back_nodes_and_row_owned_actions() {
        let mut tree = AppTree::new();
        let area = tree.push_scroll_area(tree.root(), "").unwrap();
        let fail = Rc::new(Cell::new(true));
        let fail_once = Rc::clone(&fail);
        let actions = Rc::new(RefCell::new(Vec::new()));
        let registered = Rc::clone(&actions);
        tree.install_windowed_rows(
            area,
            WindowedRows {
                count: 10_000,
                row_height: NonZeroU32::new(24).unwrap(),
            },
            move |tree, row, index| {
                registered
                    .borrow_mut()
                    .push(tree.actions_mut().register_local(|_| {}));
                tree.push_view(row, "")?;
                if index == 4 && fail_once.replace(false) {
                    return Err(ClassParseError::UnknownToken("test row".into()));
                }
                Ok(())
            },
        );

        tree.sync_windowed_rows(area, 0..3).unwrap();
        let old = tree.mounted_windowed_rows(area).to_vec();
        assert_eq!(tree.actions().len(), 3);
        assert!(tree.sync_windowed_rows(area, 2..5).is_err());
        assert_eq!(tree.mounted_windowed_rows(area), old);
        assert_eq!(tree.nodes().count(), 8);
        assert!(actions.borrow()[..3]
            .iter()
            .all(|id| tree.actions().get(*id).is_some()));
        assert!(actions.borrow()[3..]
            .iter()
            .all(|id| tree.actions().get(*id).is_none()));

        tree.sync_windowed_rows(area, 2..5).unwrap();
        assert_eq!(tree.mounted_windowed_rows(area)[0], old[2]);
        assert_eq!(tree.actions().len(), 5);
        assert!(tree.actions().get(actions.borrow()[2]).is_some());
        tree.remove_node(area);
        assert_eq!(tree.nodes().count(), 1);
        assert!(actions
            .borrow()
            .iter()
            .all(|id| tree.actions().get(*id).is_none()));
        assert!(!tree.has_windowed_rows());
    }
}
