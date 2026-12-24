//! Shared by the comparison trial's tests.
#![allow(dead_code)]

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use mikui_core::components::trial::Trial;
use mikui_runtime::reconcile::Ids;
use mikui_runtime::{AppTree, NodeId, NodeKind};
use serde_json::Value;

/// Every node below `id`, parents first.
pub fn below(tree: &AppTree, id: NodeId) -> Vec<NodeId> {
    let mut found = Vec::new();
    for &child in &tree.get(id).unwrap().children {
        found.push(child);
        found.extend(below(tree, child));
    }
    found
}

pub fn find(tree: &AppTree, wanted: impl Fn(&NodeKind) -> bool) -> Vec<NodeId> {
    let nodes = below(tree, tree.root()).into_iter();
    nodes
        .filter(|&id| wanted(&tree.get(id).unwrap().kind))
        .collect()
}

pub fn checkboxes(tree: &AppTree) -> Vec<NodeId> {
    find(
        tree,
        |kind| matches!(kind, NodeKind::Custom { type_name, .. } if type_name == "checkbox"),
    )
}

pub fn buttons(tree: &AppTree) -> Vec<NodeId> {
    find(tree, |kind| matches!(kind, NodeKind::Button(_)))
}

pub fn texts(tree: &AppTree) -> Vec<(NodeId, String)> {
    find(tree, |kind| matches!(kind, NodeKind::Text(_)))
        .into_iter()
        .map(|id| match &tree.get(id).unwrap().kind {
            NodeKind::Text(text) => (id, text.content.clone()),
            _ => unreachable!(),
        })
        .collect()
}

pub fn checked(tree: &AppTree, id: NodeId) -> bool {
    match &tree.get(id).unwrap().kind {
        NodeKind::Custom { props, .. } => props["checked"] == true,
        _ => panic!("not a checkbox"),
    }
}

/// Press a checkbox as a host does.
pub fn press_checkbox(trial: &Trial, id: NodeId) {
    let action = mikui_core::components::checkbox::activate(&mut trial.live.borrow_mut(), id);
    if let Some(action) = action {
        trial.live.borrow_mut().fire_action(action);
    }
}

pub fn on_press(tree: &AppTree, id: NodeId) -> Option<mikui_runtime::ActionId> {
    match &tree.get(id).unwrap().kind {
        NodeKind::Button(button) => button.on_press,
        _ => panic!("not a button"),
    }
}

pub fn press_button(trial: &Trial, id: NodeId) {
    let action = on_press(&trial.live.borrow(), id).expect("a handler");
    trial.live.borrow_mut().fire_action(action);
}

/// What a run that changes nothing must leave alone. Clears the dirty flag.
pub fn marks(trial: &Trial) -> (Option<u64>, u64) {
    let mut tree = trial.live.borrow_mut();
    tree.clear_dirty();
    (tree.subtree_revision(tree.root()), tree.epoch())
}

pub fn assert_untouched(trial: &Trial, before: (Option<u64>, u64)) {
    let tree = trial.live.borrow();
    assert_eq!(
        (tree.subtree_revision(tree.root()), tree.epoch()),
        before,
        "the revision moved"
    );
    assert!(!tree.is_dirty(), "the tree is dirty");
}

/// The values of ids differ between any two trees.
fn without_ids(value: &Value) -> Value {
    match value {
        Value::Object(map) if map.len() == 2 && map.contains_key("generation") => "id".into(),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(name, value)| (name.clone(), without_ids(value)))
                .collect(),
        ),
        value => value.clone(),
    }
}

fn describe(tree: &AppTree, id: NodeId, own: &[&str]) -> String {
    let node = tree.get(id).unwrap();
    let mut kind = node.kind.clone();
    match &mut kind {
        NodeKind::Button(button) => {
            if let Some(action) = button.on_press {
                assert!(tree.actions().get(action).is_some(), "a dead on_press");
                button.on_press = Some(mikui_runtime::ActionId::from_raw(0, 0));
            }
        }
        NodeKind::Custom { props, .. } => {
            for name in ["on_check_action", "on_uncheck_action"] {
                if let Some(action) = props.get(name).filter(|value| !value.is_null()) {
                    let action = serde_json::from_value(action.clone()).unwrap();
                    assert!(tree.actions().get(action).is_some(), "a dead action");
                }
            }
            *props = without_ids(props);
            for name in own {
                props.as_object_mut().unwrap().remove(*name);
            }
        }
        _ => {}
    }
    let rich = tree
        .rich_text(id)
        .map(|text| format!("{:?}", text.runs().collect::<Vec<_>>()));
    format!(
        "{kind:?} class={:?} resolved={:?} direction={:?} field={:?} rich={rich:?} decided={} children={}",
        node.class.raw(),
        node.resolved,
        tree.local_direction(id),
        tree.field_slot(id),
        tree.is_decided(id),
        node.children.len(),
    )
}

/// The live tree equals one built fresh from the same input, ids aside, and
/// with the custom props named in `own` aside.
pub fn assert_like_fresh(trial: &Trial, fresh: &AppTree, own: &[&str]) {
    let live = trial.live.borrow();
    let ours = below(&live, live.root());
    let theirs = below(fresh, fresh.root());
    assert_eq!(ours.len(), theirs.len(), "node count");
    let map: HashMap<_, _> = theirs.iter().copied().zip(ours.iter().copied()).collect();
    let ids = Ids::new(map, HashMap::new());
    for (&mine, &other) in ours.iter().zip(&theirs) {
        assert_eq!(describe(&live, mine, own), describe(fresh, other, own));
        assert!(
            live.attachments_match(mine, fresh, other, &ids),
            "attachments differ: {:?} and {:?}",
            live.attachment_types(mine),
            fresh.attachment_types(other),
        );
    }
}

/// Counts its own drop.
pub struct Token(pub Rc<Cell<usize>>);

impl Drop for Token {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
    }
}

/// Enters the live tree again while it is dropped.
pub struct Reenter(pub Weak<RefCell<AppTree>>, pub Rc<Cell<usize>>);

impl Drop for Reenter {
    fn drop(&mut self) {
        if let Some(tree) = self.0.upgrade() {
            // Panics if the borrow of the run is still held.
            tree.borrow_mut().clear_dirty();
        }
        self.1.set(self.1.get() + 1);
    }
}
