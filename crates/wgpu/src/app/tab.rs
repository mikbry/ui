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
        loop {
            if let ControlFlow::Break(target) = self.run(|tree| gap.probe(tree, width)) {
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
            order: self.focus_order(),
            origin: self.focused_node,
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
        };
        let mut resolved = None;
        let width = self.scene.viewport.width;
        for mut gap in gaps {
            if !self.sidebar_allows(core.borrow().tree(), gap.area) {
                continue;
            }
            let Some(mut target) = retirement.next(&mut gap, width) else {
                continue;
            };
            let original_offsets = self.scroll_offsets.clone();
            core.borrow_mut().tree_mut().retain_windowed_rows(gap.area);
            loop {
                self.scroll_offsets.insert(gap.area, target.offset);
                if self.try_rebuild_scene_from_tree()
                    && target
                        .focus(core.borrow().tree(), &self.focus_order(), reverse)
                        .is_some()
                {
                    resolved = Some(target);
                    break;
                }
                let Some(next) = retirement.next(&mut gap, width) else {
                    self.scroll_offsets = original_offsets;
                    self.rebuild_scene_from_tree();
                    break;
                };
                target = next;
            }
            retirement.run(|tree| tree.release_windowed_rows(gap.area));
            if resolved.is_some() {
                break;
            }
        }

        self.clear_retired_focus();
        let live = self.focus_order();
        let target = resolved
            .and_then(|row| row.focus(core.borrow().tree(), &live, reverse))
            .or_else(|| cursor.next(&live));
        (target, retirement.edited)
    }
}
