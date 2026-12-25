//! Declared facts that name ids inside lists, as in `rows.*.go`.

use mikui_runtime::reconcile::{reconcile_node, Facts, ReconcileError};
use mikui_runtime::tree::Retired;
use mikui_runtime::{ActionId, AppTree, NodeId, NodeKind};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::rc::Rc;

static ROWS: Facts = Facts {
    action_props: &["rows.*.go"],
    node_props: &["rows.*.part"],
    ..Facts::NONE
};

type Log = Rc<RefCell<Vec<String>>>;

/// A custom node with one child, and a row for every entry: a hole, or an
/// action that logs `run` and the row's number beside the child's id.
fn list(run: &'static str, log: &Log, rows: &[bool]) -> (AppTree, NodeId) {
    let mut tree = AppTree::new();
    let root = tree.root();
    let custom = tree
        .push_custom(root, "list", json!({}), "")
        .expect("a node");
    let part = tree.push_view(custom, "").expect("a view");
    let rows: Vec<_> = rows
        .iter()
        .enumerate()
        .map(|(at, &filled)| {
            if !filled {
                return Value::Null;
            }
            let log = Rc::clone(log);
            let go = tree
                .register_node_action(custom, move |_| {
                    log.borrow_mut().push(format!("{run} {at}"))
                })
                .expect("a live node");
            json!({ "go": go, "part": part })
        })
        .collect();
    tree.set_custom_props(custom, &json!({ "rows": rows }));
    tree.set_facts(custom, &ROWS);
    (tree, custom)
}

fn rows(tree: &AppTree, id: NodeId) -> Vec<Value> {
    match &tree.get(id).expect("live").kind {
        NodeKind::Custom { props, .. } => props["rows"].as_array().expect("rows").clone(),
        _ => panic!("not custom"),
    }
}

/// Fire every row's action and check that it names the live child.
fn fired(live: &mut AppTree, id: NodeId) -> Vec<bool> {
    let part = live.get(id).expect("live").children[0];
    let rows = rows(live, id);
    rows.iter()
        .map(|row| {
            if row.is_null() {
                return false;
            }
            assert_eq!(row["part"], json!(part));
            let go: ActionId = serde_json::from_value(row["go"].clone()).expect("an action");
            live.fire_action(go);
            true
        })
        .collect()
}

#[test]
fn ids_in_a_list_that_grows_shrinks_and_has_holes_follow_the_live_nodes() {
    let log = Log::default();
    let (mut live, id) = list("first", &log, &[true, false, true]);
    let child = live.get(id).expect("live").children[0];
    for (run, shape) in [
        ("grown", &[true, false, true, true][..]),
        ("shrunk", &[false, true][..]),
        ("empty", &[][..]),
        ("again", &[true][..]),
    ] {
        let (spare, from) = list(run, &log, shape);
        reconcile_node(&mut live, id, spare, from, &mut Retired::default()).expect("applied");
        assert_eq!(live.get(id).expect("live").children, [child]);
        log.borrow_mut().clear();
        assert_eq!(fired(&mut live, id), shape);
        let expected: Vec<_> = (shape.iter().enumerate())
            .filter(|(_, &filled)| filled)
            .map(|(at, _)| format!("{run} {at}"))
            .collect();
        assert_eq!(*log.borrow(), expected);
    }
}

#[test]
fn an_id_in_a_list_that_points_outside_the_view_is_refused() {
    let log = Log::default();
    let (mut live, id) = list("first", &log, &[true]);
    let before = rows(&live, id);
    let (mut spare, from) = list("second", &log, &[true]);
    let root = spare.root();
    let outside = spare.push_view(root, "").expect("a view");
    let mut changed = rows(&spare, from);
    changed[0]["part"] = json!(outside);
    spare.set_custom_props(from, &json!({ "rows": changed }));

    let refused = reconcile_node(&mut live, id, spare, from, &mut Retired::default());

    assert!(matches!(refused, Err(ReconcileError::UnknownId)));
    assert_eq!(rows(&live, id), before);
}
