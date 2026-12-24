//! Native Tab traversal across mounted stops and lazy collection rows.

use super::WgpuApp;
use crate::walker::{WindowedTabGap, WindowedTabTarget};
use mikui_core::components::Mikui;
use mikui_runtime::{tree::Retired, AppTree, NodeId};
use std::{cell::RefCell, collections::HashMap, ops::ControlFlow, rc::Rc};

struct TabCursor {
    order: Vec<NodeId>,
    origin: Option<NodeId>,
    reverse: bool,
}

impl TabCursor {
    // Find the last stop before the insertion point in traversal order.
    // If retirement removed the origin, use its nearest surviving neighbor
    // on that side. No anchor means start at the corresponding edge.
    fn anchor(&self, live: &[NodeId]) -> Option<usize> {
        let origin = self.origin?;
        if let Some(position) = live.iter().position(|&id| id == origin) {
            return Some(position);
        }
        let index = self.order.iter().position(|&id| id == origin)?;
        let positions: HashMap<_, _> = live.iter().copied().zip(0..).collect();
        let position = |id: &NodeId| positions.get(id).copied();
        if self.reverse {
            self.order[index + 1..].iter().find_map(position)
        } else {
            self.order[..index].iter().rev().find_map(position)
        }
    }

    fn next(&self, live: &[NodeId]) -> Option<NodeId> {
        let anchor = self.anchor(live);
        if self.reverse {
            live[..anchor.unwrap_or(live.len())]
                .last()
                .or(live.last())
                .copied()
        } else {
            live.get(anchor.map_or(0, |i| i + 1))
                .or(live.first())
                .copied()
        }
    }
}

/// Temporary rows themselves touch the tree. Compare revisions only across
/// the destruction of their payloads, outside the owner's mutable borrow.
struct TabRetirement<'a> {
    owner: &'a RefCell<Mikui>,
    edited: bool,
    combobox_editor: bool,
}

impl TabRetirement<'_> {
    fn run<T>(&mut self, edit: impl FnOnce(&mut AppTree) -> T) -> T {
        let revision = |tree: &AppTree| (tree.epoch(), tree.subtree_revision(tree.root()));
        let (result, before_drop) = Retired::with_borrow(self.owner, |core, retired| {
            let mut tree = retired.scope(core.tree_mut());
            let result = edit(&mut tree);
            (result, revision(&tree))
        });
        self.edited |= revision(self.owner.borrow().tree()) != before_drop;
        result
    }

    fn next(&mut self, gap: &mut WindowedTabGap, width: f32) -> Option<WindowedTabTarget> {
        // The temporary row has no retained editor yet. Its owner is a
        // reason to mount the row, never a focus stop in its own right.
        let combobox_editor = self.combobox_editor;
        let pending_stop = |node: &mikui_runtime::Node| {
            combobox_editor && super::combobox::snapshot(node).is_some_and(|state| !state.disabled)
        };
        loop {
            let step = self.run(|tree| gap.probe(tree, width, pending_stop));
            if let ControlFlow::Break(target) = step {
                let target = target?;
                let spec = self.owner.borrow().tree().windowed_rows(target.area)?;
                if target.index < spec.count {
                    return Some(target);
                }
            }
        }
    }
}

impl WgpuApp {
    pub(super) fn tab_target(&mut self, reverse: bool) -> (Option<NodeId>, bool) {
        let Some(core) = self.core.as_ref().map(Rc::clone) else {
            return (None, false);
        };
        let cursor = TabCursor {
            order: self.tab_order(),
            origin: self.interaction.focused_node,
            reverse,
        };
        let gaps = crate::windowed_tab_gaps(
            core.borrow().tree(),
            &cursor.order,
            cursor.origin,
            reverse,
            true,
        );
        if gaps.is_empty() {
            return (cursor.next(&cursor.order), false);
        }

        // Consume only the original gaps. Reentrant edits must not restart
        // the search or cause a failed row to be probed indefinitely.
        let mut retirement = TabRetirement {
            owner: &core,
            edited: false,
            combobox_editor: self.registry.as_ref().is_some_and(|r| r.combobox_geometry),
        };
        let width = self.scene.viewport.width;
        for mut gap in gaps {
            {
                let core = core.borrow();
                if !self.sidebar_allows(core.tree(), gap.area)
                    || !self.overlay_allows(core.tree(), gap.area)
                {
                    continue;
                }
            }
            let mut original_offsets = None;
            while let Some(target) = retirement.next(&mut gap, width) {
                original_offsets.get_or_insert_with(|| {
                    core.borrow_mut().tree_mut().retain_windowed_rows(gap.area);
                    self.interaction.scroll_offsets.clone()
                });
                self.interaction
                    .scroll_offsets
                    .insert(gap.area, target.offset);
                if !self.try_rebuild_scene_from_tree()
                    || target
                        .focus(core.borrow().tree(), &self.tab_order(), reverse)
                        .is_none()
                {
                    continue;
                }

                // Releasing the original window can invalidate a mounted
                // candidate. Keep scanning the unconsumed part of this gap.
                retirement.run(|tree| tree.release_windowed_rows(gap.area));
                original_offsets = None;
                self.clear_retired_focus();
                if let Some(id) = target.focus(core.borrow().tree(), &self.tab_order(), reverse) {
                    return (Some(id), retirement.edited);
                }
            }
            if let Some(offsets) = original_offsets {
                self.interaction.scroll_offsets = offsets;
                self.rebuild_scene_from_tree();
                retirement.run(|tree| tree.release_windowed_rows(gap.area));
            }
        }

        self.clear_retired_focus();
        (cursor.next(&self.tab_order()), retirement.edited)
    }
}
