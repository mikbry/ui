//! Shared by the tests of the comparison of a view with the live tree.
#![allow(dead_code)]

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use mikui_core::components::{Component, Mikui};
use mikui_runtime::reconcile::{reconcile, Ids, Outcome, ReconcileError};
use mikui_runtime::tree::Retired;
use mikui_runtime::{AppTree, NodeId, NodeKind};
use serde_json::Value;

/// A live tree whose root has the view's output as its children.
#[derive(Default)]
pub struct Screen {
    pub live: Rc<RefCell<AppTree>>,
}

impl Screen {
    /// A screen that has applied `view` once.
    pub fn new(view: impl Component + 'static) -> Self {
        let screen = Self::default();
        screen.run(view).expect("the first run applies");
        screen
    }

    /// Lower a view's output into a tree of its own.
    pub fn build(&self, view: impl Component + 'static) -> AppTree {
        Mikui::new().child(view).into_parts().0
    }

    pub fn apply(&self, spare: AppTree) -> Result<Outcome, ReconcileError> {
        let root = self.root();
        let spare_root = spare.root();
        Retired::with_borrow(&self.live, |live, retired| {
            reconcile(live, root, spare, spare_root, retired)
        })
    }

    /// Build and apply.
    pub fn run(&self, view: impl Component + 'static) -> Result<Outcome, ReconcileError> {
        self.apply(self.build(view))
    }

    pub fn root(&self) -> NodeId {
        self.live.borrow().root()
    }
}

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
pub fn press_checkbox(screen: &Screen, id: NodeId) {
    let action = mikui_core::components::checkbox::activate(&mut screen.live.borrow_mut(), id);
    if let Some(action) = action {
        screen.live.borrow_mut().fire_action(action);
    }
}

pub fn on_press(tree: &AppTree, id: NodeId) -> Option<mikui_runtime::ActionId> {
    match &tree.get(id).unwrap().kind {
        NodeKind::Button(button) => button.on_press,
        _ => panic!("not a button"),
    }
}

pub fn press_button(screen: &Screen, id: NodeId) {
    let action = on_press(&screen.live.borrow(), id).expect("a handler");
    screen.live.borrow_mut().fire_action(action);
}

/// What a run that changes nothing must leave alone. Clears the dirty flag.
pub fn marks(screen: &Screen) -> (Option<u64>, u64) {
    let mut tree = screen.live.borrow_mut();
    tree.clear_dirty();
    (tree.subtree_revision(tree.root()), tree.epoch())
}

pub fn assert_untouched(screen: &Screen, before: (Option<u64>, u64)) {
    let tree = screen.live.borrow();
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
        Value::Array(items) => Value::Array(items.iter().map(without_ids).collect()),
        value => value.clone(),
    }
}

pub fn describe(tree: &AppTree, id: NodeId, own: &[&str]) -> String {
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
            for name in [
                "on_check_action",
                "on_uncheck_action",
                "on_toggle_action",
                "on_close_action",
            ] {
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
        "{kind:?} class={:?} resolved={:?} direction={:?} field={:?} rich={rich:?} transform={:?} children={}",
        node.class.raw(),
        node.resolved,
        tree.local_direction(id),
        tree.field_slot(id),
        node.transform,
        node.children.len(),
    )
}

/// The live tree equals one built fresh from the same input, ids aside, and
/// with the custom props named in `own` aside.
pub fn assert_like_fresh(screen: &Screen, fresh: &AppTree, own: &[&str]) {
    assert_trees_alike(&screen.live.borrow(), fresh, own);
}

/// [`assert_like_fresh`] for a live tree that no [`Screen`] holds.
pub fn assert_trees_alike(live: &AppTree, fresh: &AppTree, own: &[&str]) {
    assert_trees_alike_but(live, fresh, own, &[]);
}

/// [`assert_trees_alike`], leaving out the attachments of a node that carries
/// exactly the `unlike` types.
pub fn assert_trees_alike_but(live: &AppTree, fresh: &AppTree, own: &[&str], unlike: &[&str]) {
    let ours = below(live, live.root());
    let theirs = below(fresh, fresh.root());
    assert_eq!(ours.len(), theirs.len(), "node count");
    let map: HashMap<_, _> = theirs.iter().copied().zip(ours.iter().copied()).collect();
    let actions = map.iter().filter_map(|(&theirs, &ours)| {
        Some((
            fresh.text_change_action(theirs)?,
            live.text_change_action(ours)?,
        ))
    });
    let actions = actions.collect();
    let ids = Ids::new(map, actions);
    for (&mine, &other) in ours.iter().zip(&theirs) {
        assert_eq!(describe(live, mine, own), describe(fresh, other, own));
        let left_out = !unlike.is_empty() && live.attachment_types(mine) == unlike;
        assert!(
            left_out || live.attachments_match(mine, fresh, other, &ids),
            "attachments differ: {:?} and {:?}",
            live.attachment_types(mine),
            fresh.attachment_types(other),
        );
    }
}

pub fn disclosures(tree: &AppTree) -> Vec<NodeId> {
    find(
        tree,
        |kind| matches!(kind, NodeKind::Custom { type_name, .. } if type_name == "disclosure_trigger"),
    )
}

/// Press a disclosure trigger as a host does.
pub fn press_disclosure(tree: &mut AppTree, id: NodeId) {
    let action = mikui_core::components::disclosure::toggle_disclosure(tree, id);
    if let Some(Some(action)) = action {
        tree.fire_action(action);
    }
}

/// Press the `index`th disclosure of a screen.
pub fn press_item(screen: &Screen, index: usize) {
    let id = disclosures(&screen.live.borrow())[index];
    press_disclosure(&mut screen.live.borrow_mut(), id);
}

/// What the triggers show.
pub fn open_items(screen: &Screen) -> Vec<bool> {
    let tree = screen.live.borrow();
    disclosures(&tree)
        .into_iter()
        .map(|id| mikui_core::components::disclosure::is_disclosure_open(&tree, id))
        .collect()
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

/// Measures every leaf as nothing, for a tree of views only.
pub struct Nothing;

impl mikui_layout::LeafMeasure for Nothing {
    fn measure_text(
        &self,
        _: &str,
        _: mikui_runtime::TextVariant,
        _: &mikui_runtime::ResolvedStyle,
        _: Option<f32>,
    ) -> mikui_layout::Measured {
        mikui_layout::Measured::default()
    }
    fn measure_button(
        &self,
        _: &str,
        _: mikui_runtime::ButtonVariant,
        _: &mikui_runtime::ResolvedStyle,
        _: Option<f32>,
    ) -> mikui_layout::Measured {
        mikui_layout::Measured::default()
    }
    fn measure_text_field(
        &self,
        _: &str,
        _: &str,
        _: &mikui_runtime::ResolvedStyle,
        _: Option<f32>,
    ) -> mikui_layout::Measured {
        mikui_layout::Measured::default()
    }
}
