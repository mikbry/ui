//! A press on a blank place of a focus group or a tab panel: whose focus it
//! drops, and where the Tab key goes on from, as in a browser.

use crate::{pointer::hit_entry, rect_contains, types::Point, HitTestEntry, NodeLayout};
use mikui_core::components::tabs::{element, TabsPart};
use mikui_core::components::view_input::{TabStopOnly, TabindexFocus, ViewInput};
use mikui_runtime::{AppTree, NodeId};
use std::iter::successors;

/// Whether the focus on `id` goes on the way down of a press on a blank place.
pub fn drops(tree: &AppTree, id: NodeId) -> bool {
    tree.presentation::<TabStopOnly>(id).is_some() || group(tree, id).is_some()
}

/// The root of the marked group `id` is a member of.
pub fn group(tree: &AppTree, id: NodeId) -> Option<NodeId> {
    ViewInput::owner(tree, id, false).filter(|&root| {
        tree.presentation::<TabindexFocus>(root).is_some()
            && tree
                .binding::<ViewInput>(root)
                .is_some_and(|input| input.interactive.contains(&id))
    })
}

/// Whether `id` is the list of a disabled `Tabs`: it has no tab to press, and
/// what it lies over must not get the press either.
pub fn stops_press(tree: &AppTree, id: NodeId) -> bool {
    element(tree, id).is_some_and(|it| it.part == TabsPart::List && it.disabled)
}

/// Whether nothing at `at` takes a press.
pub fn blank(tree: &AppTree, hits: &[HitTestEntry], at: Point) -> bool {
    hit_entry(hits, at).is_none_or(|hit| stops_press(tree, hit.node))
}

/// The innermost node at `at`, if it is in a group or a panel.
pub fn under(tree: &AppTree, layouts: &[NodeLayout], at: Point) -> Option<NodeId> {
    let path = |id| successors(Some(id), |&id| tree.get(id)?.parent);
    let found = layouts
        .iter()
        .filter(|l| rect_contains(l.rect, at))
        .max_by_key(|l| path(l.node).count())?
        .node;
    path(found)
        .any(|id| {
            tree.presentation::<TabindexFocus>(id).is_some()
                || tree.presentation::<TabStopOnly>(id).is_some()
        })
        .then_some(found)
}

/// The stop of `order` after `place` in the tree, or before it with `reverse`.
/// `None` once `place` has left the tree, `Some(None)` with no stop that way.
pub fn next(
    tree: &AppTree,
    order: &[NodeId],
    place: NodeId,
    reverse: bool,
) -> Option<Option<NodeId>> {
    let mut seen = Vec::new();
    let mut pending = vec![tree.root()];
    while let Some(id) = pending.pop() {
        seen.push(id);
        if let Some(node) = tree.get(id) {
            pending.extend(node.children.iter().rev().copied());
        }
    }
    let position = |id| seen.iter().position(|&found| found == id);
    let from = position(place)?;
    let mut stops = order.iter().copied();
    Some(if reverse {
        stops.rfind(|&id| position(id).is_some_and(|at| at < from))
    } else {
        stops.find(|&id| position(id).is_some_and(|at| at > from))
    })
}
