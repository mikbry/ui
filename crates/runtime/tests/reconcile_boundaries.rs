//! What a comparison must not reach beyond: nodes outside it, removed nodes,
//! and the borrow of the live tree.

use mikui_runtime::reconcile::{reconcile, reconcile_node, Facts, Ids, ReconcileError, RemapIds};
use mikui_runtime::tree::Retired;
use mikui_runtime::{ActionId, AppTree, ButtonVariant, NodeId, NodeKind};
use serde_json::json;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

type Log = Rc<RefCell<Vec<&'static str>>>;

fn handler(tree: &mut AppTree, log: &Log, name: &'static str) -> ActionId {
    let log = log.clone();
    tree.actions_mut()
        .register_local(move |_| log.borrow_mut().push(name))
}

fn button(tree: &mut AppTree, label: &str, press: ActionId) -> NodeId {
    let root = tree.root();
    tree.push_button(root, label, ButtonVariant::Primary, "", Some(press))
        .unwrap()
}

fn press_of(tree: &AppTree, id: NodeId) -> ActionId {
    match &tree.get(id).unwrap().kind {
        NodeKind::Button(button) => button.on_press.expect("a press"),
        _ => panic!("not a button"),
    }
}

/// Apply a button with a new handler to `id` alone.
fn update(live: &mut AppTree, id: NodeId, log: &Log, name: &'static str) {
    let mut spare = AppTree::new();
    let press = handler(&mut spare, log, name);
    let from = button(&mut spare, "new", press);
    reconcile_node(live, id, spare, from, &mut Retired::default()).unwrap();
}

#[test]
fn a_press_shared_with_a_button_outside_keeps_its_handler_there() {
    let log = Log::default();
    let mut live = AppTree::new();
    let shared = handler(&mut live, &log, "old");
    let one = button(&mut live, "one", shared);
    let two = button(&mut live, "two", shared);

    update(&mut live, one, &log, "new");
    live.fire_action(press_of(&live, two));
    live.fire_action(press_of(&live, one));
    assert_eq!(*log.borrow(), ["old", "new"]);

    // Later runs reuse the action the button got.
    let own = press_of(&live, one);
    let slots = live.actions().len();
    update(&mut live, one, &log, "newer");
    assert_eq!(press_of(&live, one), own);
    assert_eq!(live.actions().len(), slots);
}

#[test]
fn a_press_that_a_button_outside_shares_is_not_removed() {
    let log = Log::default();
    let mut live = AppTree::new();
    let shared = handler(&mut live, &log, "old");
    let one = button(&mut live, "one", shared);
    let two = button(&mut live, "two", shared);

    let mut spare = AppTree::new();
    let root = spare.root();
    let from = spare
        .push_button(root, "one", ButtonVariant::Primary, "", None)
        .unwrap();
    reconcile_node(&mut live, one, spare, from, &mut Retired::default()).unwrap();
    live.fire_action(press_of(&live, two));
    assert_eq!(*log.borrow(), ["old"]);
}

#[test]
fn an_action_that_a_custom_node_outside_names_keeps_its_handler_there() {
    static GO: Facts = Facts {
        action_props: &["go"],
        ..Facts::NONE
    };
    let log = Log::default();
    let mut live = AppTree::new();
    let shared = handler(&mut live, &log, "old");
    let one = button(&mut live, "one", shared);
    let root = live.root();
    let custom = live
        .push_custom(root, "x", json!({ "go": shared }), "")
        .unwrap();
    live.set_facts(custom, &GO);

    update(&mut live, one, &log, "new");
    live.fire_action(shared);
    assert_eq!(*log.borrow(), ["old"]);
}

#[test]
fn an_action_named_by_props_set_later_keeps_its_handler_there() {
    static GO: Facts = Facts {
        action_props: &["go"],
        ..Facts::NONE
    };
    let log = Log::default();
    let mut live = AppTree::new();
    let shared = handler(&mut live, &log, "old");
    let one = button(&mut live, "one", shared);
    let root = live.root();
    let custom = live
        .push_custom(root, "x", json!({ "go": null }), "")
        .unwrap();
    live.set_facts(custom, &GO);
    live.set_custom_props(custom, &json!({ "go": shared }));

    update(&mut live, one, &log, "new");
    live.fire_action(shared);
    assert_eq!(*log.borrow(), ["old"]);
}

/// An attachment whose destructor reads the live tree.
#[derive(PartialEq)]
struct Reads(Watch);

#[derive(Clone)]
struct Watch {
    live: Weak<RefCell<AppTree>>,
    refused: Rc<Cell<usize>>,
}

impl PartialEq for Watch {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Drop for Reads {
    fn drop(&mut self) {
        if let Some(live) = self.0.live.upgrade() {
            if live.try_borrow().is_err() {
                self.0.refused.set(self.0.refused.get() + 1);
            }
        }
    }
}

impl RemapIds for Reads {
    fn remap_ids(&self, _: &Ids) -> Self {
        Self(self.0.clone())
    }
}

#[test]
fn a_remapped_copy_is_dropped_after_the_live_borrow() {
    let owner = Rc::new(RefCell::new(AppTree::new()));
    let watch = Watch {
        live: Rc::downgrade(&owner),
        refused: Rc::default(),
    };
    let mut spare = AppTree::new();
    let id = spare.push_view(spare.root(), "").unwrap();
    spare.set_binding(id, Reads(watch.clone()));
    spare.declare_ids::<Reads>(id);
    Retired::with_borrow(&owner, |live, retired| {
        let (root, spare_root) = (live.root(), spare.root());
        reconcile(live, root, spare, spare_root, retired)
    })
    .unwrap();
    assert_eq!(
        watch.refused.get(),
        0,
        "dropped while the tree was borrowed"
    );
}

fn keyed_field(tree: &mut AppTree, key: Option<&str>, value: &str) -> NodeId {
    let root = tree.root();
    let id = tree
        .push_text_field(root, value, "", "", false, false, None)
        .unwrap();
    if let Some(key) = key {
        tree.set_key(id, key.into());
    }
    id
}

fn apply_field(live: &mut AppTree, id: NodeId, key: Option<&str>) -> NodeId {
    let mut spare = AppTree::new();
    let from = keyed_field(&mut spare, key, "");
    let outcome = reconcile_node(live, id, spare, from, &mut Retired::default()).unwrap();
    outcome.nodes[&from]
}

fn value(tree: &AppTree, id: NodeId) -> &str {
    match &tree.get(id).unwrap().kind {
        NodeKind::TextField(field) => &field.value,
        _ => panic!("not a field"),
    }
}

#[test]
fn another_key_replaces_a_single_node() {
    let mut live = AppTree::new();
    let first = keyed_field(&mut live, Some("first"), "typed");
    // Without a key the live one is kept, and so is its node.
    assert_eq!(apply_field(&mut live, first, None), first);
    assert_eq!(apply_field(&mut live, first, Some("first")), first);

    let second = apply_field(&mut live, first, Some("second"));
    assert_ne!(second, first);
    assert!(live.get(first).is_none());
    assert_eq!(value(&live, second), "");
    assert_eq!(live.get(live.root()).unwrap().children, [second]);
}

#[test]
fn an_id_in_props_that_are_not_an_object_is_refused() {
    let id = json!({"index": 0, "generation": 0});
    for props in [json!([id]), json!([[{ "at": id }]]), id.clone()] {
        let mut live = AppTree::new();
        let mut spare = AppTree::new();
        spare.push_custom(spare.root(), "x", props, "").unwrap();
        let (root, spare_root) = (live.root(), spare.root());
        let mut retired = Retired::default();
        let result = reconcile(&mut live, root, spare, spare_root, &mut retired);
        assert_eq!(
            result.map(drop),
            Err(ReconcileError::Unsupported(
                "an id in a property that is not declared"
            ))
        );
        assert!(live.get(root).unwrap().children.is_empty());
    }
}

#[test]
fn a_removed_spare_parent_is_an_error() {
    let mut live = AppTree::new();
    live.push_view(live.root(), "kept").unwrap();
    let nodes: Vec<_> = live.nodes().cloned().collect();
    let mut spare = AppTree::new();
    let gone = spare.push_view(spare.root(), "").unwrap();
    spare.remove_node(gone);
    let root = live.root();
    let result = reconcile(&mut live, root, spare, gone, &mut Retired::default());
    assert!(matches!(result, Err(ReconcileError::Unsupported(_))));
    assert_eq!(live.nodes().cloned().collect::<Vec<_>>(), nodes);
}

/// A run whose only node has `props`, with `facts`, and a second one that
/// they may name.
fn apply_props(
    facts: &'static Facts,
    props: impl Fn(NodeId, ActionId) -> serde_json::Value,
) -> Result<serde_json::Value, ReconcileError> {
    let mut live = AppTree::new();
    // The ids of the two trees differ.
    for _ in 0..3 {
        live.push_view(live.root(), "").unwrap();
        live.actions_mut().register_local(|_| {});
    }
    let parent = live.push_view(live.root(), "").unwrap();
    let mut spare = AppTree::new();
    let root = spare.root();
    let target = spare.push_view(root, "").unwrap();
    let action = spare.actions_mut().register_local(|_| {});
    let id = spare
        .push_custom(root, "x", props(target, action), "")
        .unwrap();
    spare.set_facts(id, facts);
    spare.own_actions(id, [action]);
    let outcome = reconcile(&mut live, parent, spare, root, &mut Retired::default())?;
    let NodeKind::Custom { props, .. } = &live.get(outcome.nodes[&id]).unwrap().kind else {
        panic!("a custom node")
    };
    Ok(props.clone())
}

#[test]
fn a_member_whose_name_looks_like_a_path_is_not_the_declared_one() {
    static FACTS: Facts = Facts {
        node_props: &["info.at", "list.*.at"],
        action_props: &["on.press", "all.*"],
        ..Facts::NONE
    };
    let undeclared = Err(ReconcileError::Unsupported(
        "an id in a property that is not declared",
    ));
    type Props = fn(NodeId, ActionId) -> serde_json::Value;
    let alike: [Props; 4] = [
        |node, _| json!({ "info.at": node }),
        |node, _| json!({ "list": { "*": { "at": node } } }),
        |_, action| json!({ "on.press": action }),
        |_, action| json!({ "all": { "*": action } }),
    ];
    for props in alike {
        assert_eq!(apply_props(&FACTS, props), undeclared);
    }
    // The declared ones are found and translated.
    let nodes = |node, _| json!({ "info": { "at": node }, "list": [{ "at": node }] });
    let live = apply_props(&FACTS, nodes).unwrap();
    assert_eq!(live["info"]["at"], live["list"][0]["at"]);
    assert_ne!(live["info"]["at"]["index"], 1);
    let press = |_, action| json!({ "on": { "press": action } });
    let live = apply_props(&FACTS, press).unwrap();
    assert_ne!(live["on"]["press"]["index"], 0);
    let all = |_, action| json!({ "all": [action] });
    let live = apply_props(&FACTS, all).unwrap();
    assert_ne!(live["all"][0]["index"], 0);
}
