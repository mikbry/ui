use mikui_runtime::AppTree;
use std::rc::Rc;

#[test]
fn presentation_and_bindings_are_independent_and_retire_with_the_node() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let id = tree.push_view(root, "").unwrap();
    let owner = Rc::new(8);
    let weak = Rc::downgrade(&owner);
    tree.set_binding(id, owner);
    tree.set_binding(id, 1_u32);
    tree.set_presentation(id, 2_u32);
    assert_eq!(tree.binding::<u32>(id), Some(&1));
    assert_eq!(tree.presentation::<u32>(id), Some(&2));
    let before = tree.subtree_revision(root);
    tree.set_binding(id, 1_u32);
    tree.set_presentation(id, 2_u32);
    assert_eq!(tree.subtree_revision(root), before);
    tree.set_presentation(id, 3_u32);
    assert_ne!(tree.subtree_revision(root), before);
    assert!(weak.upgrade().is_some());
    tree.remove_node(id);
    assert!(weak.upgrade().is_none());
    let other = tree.push_view(root, "").unwrap();
    assert_eq!(other.index(), id.index());
    tree.set_binding(id, 42_u32);
    assert_eq!(tree.binding::<u32>(other), None);
    assert_eq!(tree.presentation::<u32>(other), None);
}

#[test]
fn failed_draft_never_publishes_replaced_values() {
    let mut tree = AppTree::new();
    let id = tree.root();
    tree.set_binding(id, 1_u32);
    tree.set_presentation(id, 2_u32);
    let (result, retired) = tree.edit_nodes(|draft| {
        draft.set_binding(id, 3_u32);
        draft.set_presentation(id, 4_u32);
        Err::<(), _>("rollback")
    });
    drop(retired);
    assert_eq!(result, Err("rollback"));
    assert_eq!(tree.binding::<u32>(id), Some(&1));
    assert_eq!(tree.presentation::<u32>(id), Some(&2));
}
