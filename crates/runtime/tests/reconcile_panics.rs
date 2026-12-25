//! What a comparison tells its caller when the code of a component panics.

use std::cell::Cell;
use std::rc::Rc;

use mikui_runtime::reconcile::reconcile;
use mikui_runtime::tree::Retired;
use mikui_runtime::{AppTree, NodeId};

/// A payload whose destructor panics too.
struct Loud;

impl Drop for Loud {
    fn drop(&mut self) {
        panic!("again");
    }
}

#[test]
fn each_hook_is_caught_by_itself_and_listed_children_first() {
    let mut spare = AppTree::new();
    let root = spare.root();
    let outer = spare.push_view(root, "").expect("a view");
    let inner = spare.push_view(outer, "").expect("a view");
    let beside = spare.push_view(outer, "").expect("a view");
    spare.set_after_run(outer, |_, _, _| panic!("outer"));
    spare.set_after_run(inner, |_, _, _| std::panic::panic_any(Loud));
    let ran = Rc::new(Cell::new(false));
    let seen = Rc::clone(&ran);
    spare.set_after_run(beside, move |_, _, _| seen.set(true));

    let mut live = AppTree::new();
    let (parent, mut retired) = (live.root(), Retired::default());
    let outcome = reconcile(&mut live, parent, spare, root, &mut retired).expect("applies");

    let said: Vec<(NodeId, &str)> = outcome
        .panics
        .iter()
        .map(|(nodes, message)| (nodes[0], message.as_str()))
        .collect();
    let expected = [
        (outcome.nodes[&inner], "a value that is not text"),
        (outcome.nodes[&outer], "outer"),
    ];
    assert_eq!(said, expected);
    let above = [outcome.nodes[&inner], outcome.nodes[&outer], live.root()];
    assert_eq!(outcome.panics[0].0, above);
    assert!(ran.get(), "the other hook did not run");
}
