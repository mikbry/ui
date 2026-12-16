use mikui_runtime::AppTree;

#[test]
#[cfg(feature = "snapshot")]
fn public_node_literals_keep_the_original_schema() {
    use mikui_runtime::{
        snapshot::{KindSnapshot, NodeSnapshot, TreeSnapshot},
        Node, NodeKind,
    };
    let tree = AppTree::new();
    let id = tree.root();
    let root = tree.get(id).unwrap();
    let node = Node {
        id,
        parent: None,
        children: Vec::new(),
        kind: NodeKind::Root,
        class: root.class.clone(),
        resolved: root.resolved.clone(),
        transform: root.transform,
    };
    let snapshot = NodeSnapshot {
        id,
        parent: None,
        kind: KindSnapshot::Root,
        class: String::new(),
        resolved: root.resolved.clone(),
        transform: root.transform,
        layout: None,
        theme: None,
        children: Vec::new(),
    };
    assert_eq!(node, *root);
    assert_eq!(
        serde_json::to_value(snapshot).unwrap(),
        serde_json::to_value(&TreeSnapshot::of(&tree).nodes[0]).unwrap()
    );
    assert!(serde_json::to_value(node).unwrap().get("field").is_none());
}

#[test]
fn failed_registration_restores_the_outer_action_scope() {
    use std::panic::{catch_unwind, AssertUnwindSafe};
    let mut tree = AppTree::new();
    let root = tree.root();
    let shared = tree.actions_mut().register_local(|_| {});
    let mut leaked = None;
    let failed = catch_unwind(AssertUnwindSafe(|| {
        let _ = tree.push_custom_with_actions(root, "bad", "", |actions| {
            leaked = Some(actions.register_local(|_| {}));
            panic!("registration failed");
        });
    }));
    assert!(failed.is_err());
    assert!(tree.get(root).unwrap().children.is_empty());
    assert!(!tree.actions().contains(leaked.unwrap()));
    let mut owned = None;
    let leaf = tree
        .push_custom_with_actions(root, "good", "", |actions| {
            owned = Some(actions.register_local(|_| {}));
            Default::default()
        })
        .unwrap();
    assert!(tree.actions().contains(owned.unwrap()));
    tree.remove_node(leaf);
    assert!(!tree.actions().contains(owned.unwrap()));
    assert!(tree.actions().contains(shared));
}

#[test]
fn staged_action_transfer_keeps_only_the_committed_owner() {
    for commit in [false, true] {
        let mut tree = AppTree::new();
        let first = tree.push_view(tree.root(), "").unwrap();
        let second = tree.push_view(tree.root(), "").unwrap();
        let action = tree.actions_mut().register_local(|ctx| ctx.mark_dirty());
        assert!(tree.own_action(first, action));
        let (result, retired) = tree.edit_nodes(|draft| {
            assert!(draft.own_action(second, action));
            commit.then_some(()).ok_or(())
        });
        assert_eq!(result.is_ok(), commit);
        drop(retired);
        let (former, owner) = if commit {
            (first, second)
        } else {
            (second, first)
        };
        tree.remove_node(former);
        assert!(tree.fire_action(action).is_dirty());
        tree.remove_node(owner);
        assert!(!tree.actions().contains(action));
    }
}
