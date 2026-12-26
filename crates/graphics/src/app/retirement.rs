//! Edits of the owner's tree that drop application payloads, such as rows that
//! are built for a moment.

use mikui_core::components::Mikui;
use mikui_runtime::{tree::Retired, AppTree};
use std::cell::RefCell;

/// Moves when anything in the tree does.
pub(super) fn revision(tree: &AppTree) -> (u64, Option<u64>) {
    (tree.epoch(), tree.subtree_revision(tree.root()))
}

/// Run `edit` on the owner's tree. What it discarded is dropped once the tree
/// is no longer borrowed, so a destructor can use the owner. The flag says
/// whether dropping it changed the tree.
pub(super) fn retiring<T>(
    owner: &RefCell<Mikui>,
    edit: impl FnOnce(&mut AppTree) -> T,
) -> (T, bool) {
    let (result, before_drop) = Retired::with_borrow(owner, |core, retired| {
        let mut tree = retired.scope(core.tree_mut());
        let result = edit(&mut tree);
        (result, revision(&tree))
    });
    let edited = revision(owner.borrow().tree()) != before_drop;
    (result, edited)
}
