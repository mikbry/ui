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

#[test]
fn equal_and_stale_payloads_wait_for_the_tree_borrow_to_end() {
    use mikui_runtime::tree::Retired;
    use std::cell::RefCell;
    let owner = RefCell::new(AppTree::new());
    let mut retired = Retired::default();
    let equal = Rc::new(1);
    let stale = Rc::new(2);
    let first = Rc::downgrade(&equal);
    let second = Rc::downgrade(&stale);
    {
        let mut tree = owner.borrow_mut();
        let mut tree = retired.scope(&mut tree);
        let id = tree.root();
        tree.set_binding(id, Rc::new(1));
        tree.set_binding(id, equal);
        let removed = tree.push_view(id, "").unwrap();
        tree.remove_node(removed);
        tree.set_presentation(removed, stale);
        assert!(first.upgrade().is_some() && second.upgrade().is_some());
    }
    drop(retired);
    assert!(first.upgrade().is_none() && second.upgrade().is_none());
}

#[test]
fn a_cleared_presentation_leaves_the_binding_and_the_other_types() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let id = tree.push_view(root, "").unwrap();
    tree.set_binding(id, 1_u32);
    tree.set_presentation(id, 2_u32);
    tree.set_presentation(id, 3_u8);
    let before = tree.subtree_revision(root);
    tree.clear_presentation::<u32>(id);
    assert_eq!(tree.presentation::<u32>(id), None);
    assert_eq!(tree.binding::<u32>(id), Some(&1));
    assert_eq!(tree.presentation::<u8>(id), Some(&3));
    let cleared = tree.subtree_revision(root);
    assert_ne!(cleared, before);
    tree.clear_presentation::<u32>(id);
    assert_eq!(tree.subtree_revision(root), cleared);
}
