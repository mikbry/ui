//! Which shared hover presentations apply under the pointer.

use mikui_runtime::{AppTree, NodeId};

/// The pointer is over `node` or inside it, as CSS `:hover` matches, and
/// `node` is enabled.
pub(crate) fn within(tree: &AppTree, pointer: Option<NodeId>, node: NodeId) -> bool {
    pointer.is_some_and(|id| mikui_core::components::overlay::contains(tree, node, id))
        && !tree.inherits_disabled(node)
}

/// Whether the pointer arriving on `id` changes paint that a shared hover
/// presentation describes.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn reacts(tree: &AppTree, id: NodeId) -> bool {
    use mikui_style::element::{HoverFill, HoverForeground, HoverRing, HoverUnderline};
    if crate::walker::view_disabled(tree, id) {
        return false;
    }
    let own = tree.presentation::<HoverUnderline>(id).is_some()
        || tree.presentation::<HoverRing>(id).is_some();
    own || std::iter::successors(Some(id), |&id| tree.get(id)?.parent).any(|id| {
        tree.presentation::<HoverFill>(id).is_some()
            || tree.presentation::<HoverForeground>(id).is_some()
    })
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use mikui_style::element::{HoverFill, Paint};

    #[test]
    fn a_node_inside_a_hover_fill_reacts_and_a_disabled_one_does_not() {
        let mut tree = AppTree::new();
        let card = tree.push_view(tree.root(), "").unwrap();
        let inside = tree.push_view(card, "").unwrap();
        assert!(!reacts(&tree, inside));
        tree.set_presentation(card, HoverFill(Paint::Muted));
        assert!(reacts(&tree, inside) && reacts(&tree, card));
        assert!(within(&tree, Some(inside), card));
        assert!(!within(&tree, Some(card), inside));
        let root = tree.root();
        tree.set_presentation(root, mikui_runtime::view_geometry::DisabledScope);
        assert!(!reacts(&tree, inside));
        assert!(!within(&tree, Some(inside), card));
    }
}
