//! Hover for a box that takes no pointer: nothing is pressed or clicked there,
//! and what lies under it stays hovered.

use std::collections::HashMap;

use mikui_runtime::{AppTree, NodeId};

use crate::pointer::entry_local_cursor;
use crate::types::{CornerRadii, Point, Rect, Size};
use crate::walker::{HitTestEntry, NodeLayout};

/// A hit entry only for the walk, which places and clips it like any other.
/// The negative width marks it, and `take` removes it.
pub(crate) fn entry(node: NodeId, rect: Rect, corner_radii: CornerRadii) -> HitTestEntry {
    HitTestEntry {
        node,
        rect,
        action: None,
        disabled: false,
        corner_radii,
        clip_rect: None,
        value_rect: Some(Rect::new(rect.origin, Size::new(-1.0, 0.0))),
        transform: None,
        rounded_clip: None,
    }
}

fn is_passive(hit: &HitTestEntry) -> bool {
    hit.value_rect.is_some_and(|rect| rect.size.width < 0.0)
}

#[derive(Default)]
pub(crate) struct PassiveHover {
    /// The boxes of the last walk, each with the number of hits before it.
    boxes: Vec<(HitTestEntry, usize)>,
    /// The place of each node's last hit, once for all boxes. A floating list
    /// is moved there, past its node's place in paint order.
    last_hit: HashMap<NodeId, usize>,
    /// Where each node of that walk comes in paint order.
    order: HashMap<NodeId, usize>,
    pub(crate) hovered: Option<NodeId>,
}

impl PassiveHover {
    /// How many entries the last walk left here.
    #[cfg(all(test, feature = "slug"))]
    pub(crate) fn kept(&self) -> usize {
        self.boxes.len() + self.last_hit.len() + self.order.len()
    }

    /// Move the passive entries out of a walk's hits.
    pub(crate) fn take(&mut self, hits: &mut Vec<HitTestEntry>, layouts: &[NodeLayout]) {
        self.boxes.clear();
        self.last_hit.clear();
        self.order.clear();
        let mut kept = 0;
        hits.retain(|hit| {
            let keep = !is_passive(hit);
            if keep {
                kept += 1;
            } else {
                self.boxes.push((hit.clone(), kept));
            }
            keep
        });
        if self.boxes.is_empty() {
            return;
        }
        self.last_hit
            .extend(hits.iter().enumerate().map(|(at, hit)| (hit.node, at)));
        for (at, layout) in layouts.iter().enumerate() {
            self.order.entry(layout.node).or_insert(at);
        }
    }

    /// The box under `cursor`, unless a hit painted over it is there too.
    pub(crate) fn under(
        &self,
        tree: &AppTree,
        hits: &[HitTestEntry],
        cursor: Point,
    ) -> Option<NodeId> {
        let (entry, before) = self
            .boxes
            .iter()
            .rev()
            .find(|(entry, _)| entry_local_cursor(entry, cursor).is_some())?;
        let found = entry.node;
        let around = |node: NodeId| {
            std::iter::successors(Some(found), |&id| tree.get(id)?.parent).any(|id| id == node)
        };
        let own = self.order.get(&found);
        let over = |node: NodeId| {
            self.last_hit.get(&node).is_some_and(|at| at >= before)
                || self.order.get(&node).is_none_or(|at| Some(at) > own)
        };
        let covered = hits.iter().any(|hit| {
            entry_local_cursor(hit, cursor).is_some() && !around(hit.node) && over(hit.node)
        });
        (!covered).then_some(found)
    }
}
