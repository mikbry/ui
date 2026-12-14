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
