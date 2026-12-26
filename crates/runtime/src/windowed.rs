//! Fixed-height collection geometry and keyed row reconciliation (#275).

use std::{
    collections::HashMap,
    num::NonZeroU32,
    ops::{ControlFlow, Range},
    panic::{catch_unwind, resume_unwind, AssertUnwindSafe},
    rc::Rc,
};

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

/// Why [`AppTree::read_windowed_row`] gave nothing.
#[derive(Debug)]
pub enum ReadRowError {
    /// The area has no collection, or no row at that index.
    Missing,
    /// The row factory failed.
    Build(ClassParseError),
}

type BuildRow = Rc<dyn Fn(&mut AppTree, NodeId, usize) -> Result<(), ClassParseError>>;

#[derive(Clone)]
pub(crate) struct Collection {
    spec: WindowedRows,
    build: BuildRow,
    mounted: Vec<(usize, NodeId)>,
    retained: Vec<(usize, NodeId)>,
    focusable_rows: Option<Rc<[usize]>>,
}

impl crate::tree::TreeScope<'_> {
    /// Apply a host's viewport range. Overlapping rows keep their nodes
    /// and revisions. Failed row builds roll back newly attached wrappers.
    pub fn sync_windowed_rows(
        &mut self,
        area: NodeId,
        range: Range<usize>,
    ) -> Result<(), ClassParseError> {
        self.reconcile_windowed_rows(area, range)
    }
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
                retained: Vec::new(),
                focusable_rows: None,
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

    /// Reconcile an owned tree with a viewport, keeping overlapping rows.
    /// A failed build leaves the previous window mounted. Discarded callbacks
    /// are released before return unless an outer retirement scope is active.
    ///
    /// For a retained tree, use [`crate::tree::Retired::with_borrow`] and
    /// [`crate::tree::TreeScope::sync_windowed_rows`] so destructors can
    /// borrow the tree again.
    pub fn sync_windowed_rows(
        &mut self,
        area: NodeId,
        range: Range<usize>,
    ) -> Result<(), ClassParseError> {
        crate::tree::Retired::default()
            .scope(self)
            .sync_windowed_rows(area, range)
    }

    fn reconcile_windowed_rows(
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
        let retained: HashMap<_, _> = state.retained.iter().copied().collect();
        let build = Rc::clone(&state.build);
        let mut inserted = Vec::new();
        for op in &ops {
            if let DiffOp::Insert { key, .. } = *op {
                if let Some(&row) = retained.get(&key) {
                    nodes.insert(key, row);
                    continue;
                }
                let (row, result) = self.build_windowed_row(area, key, &build);
                inserted.push(row);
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
            let DiffOp::Remove { key, node } = op else {
                continue;
            };
            if !retained.contains_key(&key) {
                self.remove_node(node);
            }
        }

        let mounted: Vec<_> = keys.into_iter().map(|key| (key, nodes[&key])).collect();
        self.get_mut(area).expect("live collection").children =
            mounted.iter().map(|(_, node)| *node).collect();
        self.touch(area);
        self.collections
            .get_mut(&area)
            .expect("live collection")
            .mounted = mounted;
        Ok(())
    }

    /// Preserve the original window while a renderer verifies Tab candidates.
    /// Only the active window participates in layout and painting.
    #[doc(hidden)]
    pub fn retain_windowed_rows(&mut self, area: NodeId) {
        let state = self.collections.get_mut(&area).expect("live collection");
        debug_assert!(state.retained.is_empty());
        state.retained.clone_from(&state.mounted);
    }

    /// Release the original rows that are outside the final window.
    #[doc(hidden)]
    pub fn release_windowed_rows(&mut self, area: NodeId) {
        let Some(state) = self.collections.get_mut(&area) else {
            return;
        };
        let retained = std::mem::take(&mut state.retained);
        let unused: Vec<_> = retained
            .into_iter()
            .filter(|row| !state.mounted.contains(row))
            .collect();
        for (_, row) in unused {
            self.remove_node(row);
        }
    }

    /// Index the rows that can contain a keyboard Tab stop. Set this again
    /// when the data changes which row indices can contain controls. Mounted
    /// rows are always visited in their actual focus order.
    pub fn set_windowed_focusable_rows(
        &mut self,
        area: NodeId,
        indices: impl IntoIterator<Item = usize>,
    ) -> bool {
        let Some(state) = self.collections.get_mut(&area) else {
            return false;
        };
        let mut indices: Vec<_> = indices.into_iter().collect();
        indices.sort_unstable();
        indices.dedup();
        state.focusable_rows = Some(indices.into());
        true
    }

    /// Search an owned tree one temporary row at a time. Retained hosts
    /// must use [`Self::probe_windowed_focus_row`] in a fresh borrow per row.
    #[doc(hidden)]
    pub fn find_windowed_focus_row(
        &mut self,
        area: NodeId,
        mut range: Range<usize>,
        reverse: bool,
        mut inspect: impl FnMut(&AppTree, NodeId) -> bool,
    ) -> Option<usize> {
        loop {
            if let ControlFlow::Break(found) =
                self.probe_windowed_focus_row(area, &mut range, reverse, &mut inspect)
            {
                return found;
            }
        }
    }

    /// Advance one candidate in a logical gap. Hosts release their tree and
    /// renderer borrows and drop this probe's retirements before continuing.
    /// A sparse index skips arbitrary runs of non-interactive rows at once.
    #[doc(hidden)]
    pub fn probe_windowed_focus_row(
        &mut self,
        area: NodeId,
        range: &mut Range<usize>,
        reverse: bool,
        inspect: impl FnOnce(&AppTree, NodeId) -> bool,
    ) -> ControlFlow<Option<usize>> {
        let Some(state) = self.collections.get(&area) else {
            return ControlFlow::Break(None);
        };
        range.end = range.end.min(state.spec.count);
        let index = if let Some(indices) = &state.focusable_rows {
            let start = indices.partition_point(|&index| index < range.start);
            let end = indices.partition_point(|&index| index < range.end);
            if start >= end {
                return ControlFlow::Break(None);
            }
            indices[if reverse { end - 1 } else { start }]
        } else if range.start >= range.end {
            return ControlFlow::Break(None);
        } else if reverse {
            range.end - 1
        } else {
            range.start
        };
        if reverse {
            range.end = index;
        } else {
            range.start = index + 1;
        }
        let build = Rc::clone(&state.build);
        let (row, result) = self.build_windowed_row(area, index, &build);
        let found = result.is_ok() && inspect(self, row);
        self.remove_node(row);
        if found {
            ControlFlow::Break(Some(index))
        } else {
            ControlFlow::Continue(())
        }
    }

    /// Let `read` see one row, mounted or not. A mounted row is given as it
    /// is, without the factory. Any other row is built, read and removed
    /// again, with the actions it owns.
    ///
    /// Building and removing that row is not a change of the tree: the
    /// revisions of the area and above and the dirty flag stay as they were,
    /// and a text field of the row cannot take the focus. Only an edit that
    /// the factory makes outside its row moves them. A collection inside the row has
    /// no mounted rows; read them through this method from `read`.
    ///
    /// For a retained tree, call it inside [`crate::tree::Retired::with_borrow`]
    /// so that destructors can borrow the tree again.
    #[doc(hidden)]
    pub fn read_windowed_row<T>(
        &mut self,
        area: NodeId,
        index: usize,
        read: impl FnOnce(&mut Self, NodeId) -> T,
    ) -> Result<T, ReadRowError> {
        let Some(state) = self.collections.get(&area) else {
            return Err(ReadRowError::Missing);
        };
        if index >= state.spec.count {
            return Err(ReadRowError::Missing);
        }
        if let Some(&(_, row)) = state.mounted.iter().find(|(at, _)| *at == index) {
            return Ok(read(self, row));
        }
        let build = Rc::clone(&state.build);
        let depth = self.temporary_rows.len();
        let row = self.push_temporary_row(area);
        let result = catch_unwind(AssertUnwindSafe(|| {
            self.with_owned_actions(row, |tree| build(tree, row, index))
                .map(|()| read(self, row))
                .map_err(ReadRowError::Build)
        }));
        self.remove_node(row);
        self.temporary_rows.truncate(depth);
        result.unwrap_or_else(|panic| resume_unwind(panic))
    }

    fn build_windowed_row(
        &mut self,
        area: NodeId,
        index: usize,
        build: &BuildRow,
    ) -> (NodeId, Result<(), ClassParseError>) {
        let row = self.push_view_unchecked(area, StyleClass::default());
        let result = self.with_owned_actions(row, |tree| build(tree, row, index));
        (row, result)
    }

    pub(crate) fn remove_windowed_row(&mut self, area: NodeId, row: NodeId) {
        if let Some(state) = self.collections.get_mut(&area) {
            state.mounted.retain(|(_, id)| *id != row);
            state.retained.retain(|(_, id)| *id != row);
        }
    }

    /// Rows of `area` that are kept but not among its children.
    pub(crate) fn parked_windowed_rows(&self, area: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        let state = self.collections.get(&area).into_iter();
        state.flat_map(|state| {
            let retained = state.retained.iter();
            retained
                .filter(|row| !state.mounted.contains(row))
                .map(|row| row.1)
        })
    }

    pub(crate) fn take_parked_windowed_rows(&mut self, area: NodeId) -> Vec<NodeId> {
        self.collections
            .remove(&area)
            .map_or_else(Vec::new, |state| {
                self.retire(state.build);
                state
                    .retained
                    .into_iter()
                    .filter_map(|row| (!state.mounted.contains(&row)).then_some(row.1))
                    .collect()
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    #[test]
    fn nested_rollback_releases_only_the_retired_owners_actions() {
        let mut tree = AppTree::new();
        let outer = tree.push_view(tree.root(), "").unwrap();
        let explicit = tree.actions_mut().register_remote();
        assert!(tree.own_action(outer, explicit));
        let before = tree.with_owned_actions(outer, |tree| tree.actions_mut().register_remote());
        let (after, replacement) = tree.with_owned_actions(outer, |tree| {
            let inner = tree.push_view(outer, "").unwrap();
            let retired = tree.with_owned_actions(inner, |tree| {
                let id = tree.actions_mut().register_remote();
                tree.remove_node(inner);
                id
            });
            assert!(!tree.actions().contains(retired));
            let replacement = tree.push_view(tree.root(), "").unwrap();
            let live =
                tree.with_owned_actions(replacement, |tree| tree.actions_mut().register_remote());
            assert_eq!(live.index(), retired.index());
            (tree.actions_mut().register_remote(), live)
        });
        assert!(tree.actions().contains(before) && tree.actions().contains(after));
        assert!(tree.actions().contains(explicit));
        tree.remove_node(outer);
        assert!(!tree.actions().contains(explicit));
        assert!(!tree.actions().contains(before) && !tree.actions().contains(after));
        assert!(tree.actions().contains(replacement));
    }

    #[test]
    fn windowed_row_keeps_explicit_ownership_alongside_build_allocations() {
        let mut tree = AppTree::new();
        let area = tree.push_scroll_area(tree.root(), "").unwrap();
        let existing = tree.actions_mut().register_local(|_| {});
        let allocated = Rc::new(Cell::new(None));
        let captured = Rc::clone(&allocated);
        tree.install_windowed_rows(
            area,
            WindowedRows {
                count: 1,
                row_height: NonZeroU32::new(24).unwrap(),
            },
            move |tree, row, _| {
                assert!(tree.own_action(row, existing));
                let child = tree.push_view(row, "")?;
                let option = tree.register_node_action(child, |_| {}).unwrap();
                let local = tree.actions_mut().register_local(|_| {});
                captured.set(Some((child, option, local)));
                Ok(())
            },
        );
        tree.sync_windowed_rows(area, 0..1).unwrap();
        let (child, option, local) = allocated.get().unwrap();
        tree.remove_node(child).unwrap();
        assert!(!tree.actions().contains(option));
        assert!(tree.actions().contains(existing));
        assert!(tree.actions().contains(local));

        // Row cleanup still knows the old option ID. Its recycled slot
        // belongs to a different generation and must survive the removal.
        let replacement = tree.actions_mut().register_local(|_| {});
        assert_eq!(replacement.index(), option.index());
        tree.remove_node(area).unwrap();
        assert!(tree.actions().contains(replacement));
        assert!(!tree.actions().contains(existing));
        assert!(!tree.actions().contains(local));
    }

    #[test]
    fn issue_275_focus_metadata_skips_text_only_indices_without_mounting_probes() {
        let mut tree = AppTree::new();
        let area = tree.push_scroll_area(tree.root(), "").unwrap();
        let built = Rc::new(RefCell::new(Vec::new()));
        let builds = Rc::clone(&built);
        tree.install_windowed_rows(
            area,
            WindowedRows {
                count: 1_000_000,
                row_height: NonZeroU32::new(24).unwrap(),
            },
            move |_, _, index| {
                builds.borrow_mut().push(index);
                Ok(())
            },
        );
        assert!(tree.set_windowed_focusable_rows(area, [999_999, 0, 999_999]));
        tree.sync_windowed_rows(area, 0..3).unwrap();
        let mounted = tree.mounted_windowed_rows(area).to_vec();
        assert_eq!(
            tree.probe_windowed_focus_row(area, &mut (3..1_000_000), false, |_, _| true),
            ControlFlow::Break(Some(999_999))
        );
        assert_eq!(*built.borrow(), [0, 1, 2, 999_999]);
        assert_eq!(tree.mounted_windowed_rows(area), mounted);
        assert_eq!(tree.nodes().count(), 5);
    }

    #[test]
    fn reading_a_row_leaves_no_trace_and_shows_an_edit_outside_it() {
        let mut tree = AppTree::new();
        let area = tree.push_scroll_area(tree.root(), "").unwrap();
        let other = tree.push_view(tree.root(), "").unwrap();
        let built = Rc::new(RefCell::new(Vec::new()));
        let builds = Rc::clone(&built);
        tree.install_windowed_rows(
            area,
            WindowedRows {
                count: 100,
                row_height: NonZeroU32::new(24).unwrap(),
            },
            move |tree, row, index| {
                builds.borrow_mut().push(index);
                tree.actions_mut().register_local(|_| {});
                let field = tree.push_text_field(row, "value", "", "", false, false, None)?;
                tree.focus_text_field(field);
                match index {
                    7 => return Err(ClassParseError::UnknownToken("row".into())),
                    8 => panic!("row"),
                    9 => {
                        tree.push_view(other, "")?;
                    }
                    _ => {}
                }
                Ok(())
            },
        );
        tree.sync_windowed_rows(area, 0..2).unwrap();
        tree.clear_dirty();
        let revisions = |tree: &AppTree| {
            [tree.root(), area, other].map(|id| tree.subtree_revision(id).unwrap())
        };
        let (before, nodes) = (revisions(&tree), tree.nodes().count());
        let (mounted, actions) = (
            tree.mounted_windowed_rows(area).to_vec(),
            tree.actions().live_ids().count(),
        );
        let focused = tree.focused_text_field();
        let unchanged = |tree: &AppTree| {
            assert_eq!(revisions(tree), before);
            assert!(!tree.is_dirty());
            assert_eq!(tree.nodes().count(), nodes);
            assert_eq!(tree.mounted_windowed_rows(area), mounted);
            assert_eq!(tree.actions().live_ids().count(), actions);
            assert_eq!(tree.focused_text_field(), focused);
        };

        let row = tree.read_windowed_row(area, 1, |_, row| row).unwrap();
        assert_eq!(row, mounted[1].1);
        let read = tree.read_windowed_row(area, 50, |tree, row| tree.get(row).is_some());
        assert!(read.unwrap());
        assert_eq!(*built.borrow(), [0, 1, 50]);
        unchanged(&tree);
        assert!(matches!(
            tree.read_windowed_row(area, 7, |_, _| ()),
            Err(ReadRowError::Build(_))
        ));
        unchanged(&tree);
        assert!(catch_unwind(AssertUnwindSafe(|| tree
            .read_windowed_row(area, 8, |_, _| ())
            .is_ok()))
        .is_err());
        unchanged(&tree);
        for missing in [(area, 100), (other, 0)] {
            assert!(matches!(
                tree.read_windowed_row(missing.0, missing.1, |_, _| ()),
                Err(ReadRowError::Missing)
            ));
        }

        tree.read_windowed_row(area, 9, |_, _| ()).unwrap();
        assert!(tree.is_dirty());
        assert_ne!(tree.subtree_revision(tree.root()), Some(before[0]));
        assert_eq!(tree.subtree_revision(area), Some(before[1]));
    }

    #[test]
    fn custom_control_and_windowed_row_have_independent_action_lifetimes() {
        let mut tree = AppTree::new();
        let area = tree.push_scroll_area(tree.root(), "").unwrap();
        let owner = tree.push_view(tree.root(), "").unwrap();
        let shared = tree.actions_mut().register_local(|_| {});
        let ids = Rc::new(RefCell::new(Vec::new()));
        let allocated = ids.clone();
        tree.install_windowed_rows(
            area,
            WindowedRows {
                count: 1,
                row_height: NonZeroU32::new(24).unwrap(),
            },
            move |tree, row, _| {
                allocated
                    .borrow_mut()
                    .push(tree.actions_mut().register_local(|_| {}));
                tree.push_custom_with_actions(row, "control", "", |actions| {
                    let own = actions.register_local(|_| {});
                    allocated.borrow_mut().push(own);
                    serde_json::json!([shared, own])
                })?;
                // Explicit ownership must supersede the enclosing row scope.
                let explicit = tree.actions_mut().register_local(|_| {});
                assert!(tree.own_action(owner, explicit));
                allocated.borrow_mut().push(explicit);
                allocated
                    .borrow_mut()
                    .push(tree.actions_mut().register_local(|_| {}));
                Ok(())
            },
        );
        tree.sync_windowed_rows(area, 0..1).unwrap();
        let row = tree.mounted_windowed_rows(area)[0].1;
        let leaf = tree.get(row).unwrap().children[0];
        let [before, own, explicit, after] = ids.borrow()[..] else {
            panic!()
        };
        tree.remove_node(leaf);
        assert!(!tree.actions().contains(own));
        assert!(tree.actions().contains(before) && tree.actions().contains(after));
        let replacement = tree.actions_mut().register_local(|_| {});
        tree.remove_node(area);
        assert!(!tree.actions().contains(before) && !tree.actions().contains(after));
        assert!(tree.actions().contains(explicit));
        tree.remove_node(owner);
        assert!(!tree.actions().contains(explicit));
        assert!(tree.actions().contains(shared));
        assert!(tree.actions().contains(replacement));
    }

    #[test]
    fn nested_rows_can_transfer_actions_before_and_after_scope_exit() {
        let mut tree = AppTree::new();
        let area = tree.push_scroll_area(tree.root(), "").unwrap();
        let owner = tree.push_view(tree.root(), "").unwrap();
        let spec = WindowedRows {
            count: 1,
            row_height: NonZeroU32::new(24).unwrap(),
        };
        let ids = Rc::new(Cell::new(None));
        let built = ids.clone();
        tree.install_windowed_rows(area, spec, move |tree, row, _| {
            let outer = tree.actions_mut().register_local(|ctx| ctx.mark_dirty());
            let nested = tree.push_scroll_area(row, "")?;
            let inner = Rc::new(Cell::new(None));
            let allocated = inner.clone();
            tree.install_windowed_rows(nested, spec, move |tree, _, _| {
                assert!(tree.own_action(owner, outer));
                allocated.set(Some(
                    tree.actions_mut().register_local(|ctx| ctx.mark_dirty()),
                ));
                Ok(())
            });
            tree.sync_windowed_rows(nested, 0..1)?;
            let inner = inner.get().unwrap();
            assert!(tree.own_action(owner, inner));
            let tail = tree.actions_mut().register_remote();
            built.set(Some((outer, inner, tail)));
            Ok(())
        });
        tree.sync_windowed_rows(area, 0..1).unwrap();
        let (outer, inner, tail) = ids.get().unwrap();
        tree.sync_windowed_rows(area, 0..0).unwrap();
        assert!(!tree.actions().contains(tail));
        assert!(tree.fire_action(outer).is_dirty());
        assert!(tree.fire_action(inner).is_dirty());
        tree.remove_node(owner);
        assert!(!tree.actions().contains(outer));
        assert!(!tree.actions().contains(inner));
    }

    #[test]
    fn nested_row_rollback_retires_only_actions_of_removed_owners() {
        let mut tree = AppTree::new();
        let area = tree.push_scroll_area(tree.root(), "").unwrap();
        let owner = tree.push_view(tree.root(), "").unwrap();
        let spec = WindowedRows {
            count: 1,
            row_height: NonZeroU32::new(24).unwrap(),
        };
        let ids = Rc::new(Cell::new(None));
        let built = ids.clone();
        tree.install_windowed_rows(area, spec, move |tree, row, _| {
            let survives = tree.actions_mut().register_local(|ctx| ctx.mark_dirty());
            let retired = tree.actions_mut().register_remote();
            let nested = tree.push_scroll_area(row, "")?;
            tree.install_windowed_rows(nested, spec, move |tree, child, _| {
                assert!(tree.own_action(owner, survives));
                assert!(tree.own_action(child, retired));
                Err(ClassParseError::UnknownToken("inner".into()))
            });
            assert!(tree.sync_windowed_rows(nested, 0..1).is_err());
            assert!(!tree.actions().contains(retired));
            let replacement = tree.actions_mut().register_remote();
            assert_eq!(replacement.index(), retired.index());
            assert_ne!(replacement, retired);
            built.set(Some((survives, replacement)));
            Err(ClassParseError::UnknownToken("outer".into()))
        });
        assert!(tree.sync_windowed_rows(area, 0..1).is_err());
        let (survives, replacement) = ids.get().unwrap();
        assert!(tree.mounted_windowed_rows(area).is_empty());
        assert!(!tree.actions().contains(replacement));
        assert!(tree.fire_action(survives).is_dirty());
        tree.remove_node(owner);
        assert!(!tree.actions().contains(survives));
    }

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
