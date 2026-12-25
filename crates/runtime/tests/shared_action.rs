//! Comparing or removing one of two live buttons that share an action must
//! leave the other one's handler alone.

use std::cell::RefCell;
use std::rc::Rc;

use mikui_runtime::reconcile::{reconcile, reconcile_node, Facts};
use mikui_runtime::tree::Retired;
use mikui_runtime::{ActionId, AppTree, ButtonVariant, NodeId, NodeKind};

type Fired = Rc<RefCell<Vec<&'static str>>>;

fn handler(tree: &mut AppTree, fired: &Fired, name: &'static str) -> ActionId {
    let fired = Rc::clone(fired);
    tree.actions_mut()
        .register_local(move |_| fired.borrow_mut().push(name))
}

fn button(tree: &mut AppTree, label: &str, action: Option<ActionId>) -> NodeId {
    let root = tree.root();
    tree.push_button(root, label, ButtonVariant::Primary, "", action)
        .expect("a button")
}

fn press(tree: &mut AppTree, id: NodeId) {
    let NodeKind::Button(found) = &tree.get(id).expect("live").kind else {
        panic!("not a button");
    };
    let action = found.on_press.expect("a handler");
    tree.fire_action(action);
}

/// Give `id` a new button with a handler of its own.
fn compare(tree: &mut AppTree, id: NodeId, fired: &Fired) {
    let mut spare = AppTree::new();
    let new = handler(&mut spare, fired, "new");
    let node = button(&mut spare, "changed", Some(new));
    let mut retired = Retired::default();
    reconcile_node(tree, id, spare, node, &mut retired).expect("applies");
}

fn only_the_compared_button_changes(tree: &mut AppTree, one: NodeId, other: NodeId, fired: &Fired) {
    compare(tree, one, fired);
    press(tree, one);
    press(tree, other);
    assert_eq!(*fired.borrow(), ["new", "shared"]);
}

#[test]
fn buttons_pushed_with_one_action() {
    let (mut tree, fired) = (AppTree::new(), Fired::default());
    let shared = handler(&mut tree, &fired, "shared");
    let one = button(&mut tree, "one", Some(shared));
    let other = button(&mut tree, "other", Some(shared));
    only_the_compared_button_changes(&mut tree, one, other, &fired);
}

#[test]
fn a_button_given_the_action_by_set_button_props() {
    let (mut tree, fired) = (AppTree::new(), Fired::default());
    let shared = handler(&mut tree, &fired, "shared");
    let one = button(&mut tree, "one", Some(shared));
    let other = button(&mut tree, "other", None);
    tree.set_button_props(other, "other", ButtonVariant::Primary, Some(shared));
    only_the_compared_button_changes(&mut tree, one, other, &fired);
}

/// A comparison removes a button that the new view does not have. That must not
/// take the handler that a button outside of what is compared still names.
#[test]
fn removing_one_button_by_a_comparison_keeps_the_handler_of_the_other() {
    let (mut tree, fired) = (AppTree::new(), Fired::default());
    let shared = handler(&mut tree, &fired, "shared");
    let root = tree.root();
    let holder = tree.push_view(root, "").expect("a view");
    tree.push_button(holder, "one", ButtonVariant::Primary, "", Some(shared))
        .expect("a button");
    let other = button(&mut tree, "other", Some(shared));

    let mut spare = AppTree::new();
    let spare_root = spare.root();
    let empty = spare.push_view(spare_root, "").expect("a view");
    let mut retired = Retired::default();
    reconcile_node(&mut tree, holder, spare, empty, &mut retired).expect("applies");

    press(&mut tree, other);
    assert_eq!(*fired.borrow(), ["shared"]);
}

/// The action stays while a button names it, and goes with the last one.
#[test]
fn buttons_removed_one_by_one_take_the_handler_with_the_last() {
    let (mut tree, fired) = (AppTree::new(), Fired::default());
    let shared = handler(&mut tree, &fired, "shared");
    let buttons = ["one", "two", "three"].map(|label| button(&mut tree, label, Some(shared)));
    for (gone, &id) in buttons.iter().enumerate() {
        assert!(tree.actions().contains(shared), "freed after {gone}");
        press(&mut tree, id);
        tree.remove_node(id);
    }
    assert!(!tree.actions().contains(shared), "the handler stayed");
    assert_eq!(*fired.borrow(), ["shared"; 3]);
}

#[test]
fn buttons_removed_by_one_comparison_take_the_handler_with_them() {
    let (mut tree, fired) = (AppTree::new(), Fired::default());
    let shared = handler(&mut tree, &fired, "shared");
    button(&mut tree, "one", Some(shared));
    button(&mut tree, "other", Some(shared));
    let spare = AppTree::new();
    let (root, from) = (tree.root(), spare.root());
    let mut retired = Retired::default();
    reconcile(&mut tree, root, spare, from, &mut retired).expect("applies");
    assert!(!tree.actions().contains(shared), "the handler stayed");
}

/// The last to name the action is not a button, and owns it only by then.
#[test]
fn a_custom_node_that_names_the_handler_keeps_it_and_takes_it() {
    static FACTS: Facts = Facts {
        action_props: &["on_pick"],
        ..Facts::NONE
    };
    let (mut tree, fired) = (AppTree::new(), Fired::default());
    let shared = handler(&mut tree, &fired, "shared");
    let one = button(&mut tree, "one", Some(shared));
    let root = tree.root();
    let props = serde_json::json!({ "on_pick": shared });
    let picker = tree
        .push_custom(root, "picker", props, "")
        .expect("a custom node");
    tree.set_facts(picker, &FACTS);
    tree.remove_node(one);
    assert!(tree.actions().contains(shared), "freed under its namer");
    tree.remove_node(picker);
    assert!(!tree.actions().contains(shared), "the handler stayed");
}

/// A button that was given another action no longer holds the old one.
#[test]
fn a_button_that_names_another_action_does_not_keep_the_old_one() {
    let (mut tree, fired) = (AppTree::new(), Fired::default());
    let shared = handler(&mut tree, &fired, "shared");
    let other = handler(&mut tree, &fired, "other");
    let one = button(&mut tree, "one", Some(shared));
    let two = button(&mut tree, "two", Some(shared));
    tree.set_button_props(two, "two", ButtonVariant::Primary, Some(other));
    tree.remove_node(one);
    assert!(!tree.actions().contains(shared), "the handler stayed");
    assert!(tree.actions().contains(other));
}

/// The first comparison of `count` buttons that share one action.
fn compare_sharing(count: u32) -> std::time::Duration {
    let (mut live, fired) = (AppTree::new(), Fired::default());
    let shared = handler(&mut live, &fired, "shared");
    let mut spare = AppTree::new();
    for _ in 0..count {
        button(&mut live, "old", Some(shared));
        let own = handler(&mut spare, &fired, "new");
        button(&mut spare, "new", Some(own));
    }
    let (root, from) = (live.root(), spare.root());
    let mut retired = Retired::default();
    let start = std::time::Instant::now();
    reconcile(&mut live, root, spare, from, &mut retired).expect("applies");
    start.elapsed()
}

/// Sizes 4 apart: in proportion is about 4 times the time, the square 16. The
/// best of three, taking turns, so that a busy machine does not decide.
#[test]
fn many_buttons_sharing_one_action_compare_in_proportion() {
    let mut best = [std::time::Duration::MAX; 2];
    for _ in 0..3 {
        for (best, count) in best.iter_mut().zip([1_000, 4_000]) {
            *best = (*best).min(compare_sharing(count));
        }
    }
    let ratio = best[1].as_secs_f64() / best[0].as_secs_f64();
    assert!(
        ratio < 8.0,
        "{best:?}: {ratio:.1} times for 4 times the buttons"
    );
}

/// A comparison itself cannot make two buttons share: it refuses such a view.
#[test]
fn a_comparison_refuses_two_buttons_with_one_action() {
    let (mut live, fired) = (AppTree::new(), Fired::default());
    let mut spare = AppTree::new();
    let shared = handler(&mut spare, &fired, "shared");
    button(&mut spare, "one", Some(shared));
    button(&mut spare, "other", Some(shared));
    let (root, from) = (live.root(), spare.root());
    let mut retired = Retired::default();
    assert!(reconcile(&mut live, root, spare, from, &mut retired).is_err());
}

/// A handler whose captured value panics when it is dropped must not leave the
/// removed node in the list of its parent.
#[test]
#[cfg_attr(target_arch = "wasm32", ignore = "a panic cannot be caught")]
fn a_handler_that_panics_when_dropped_leaves_no_removed_child() {
    struct Loud;
    impl Drop for Loud {
        fn drop(&mut self) {
            panic!("dropped");
        }
    }
    for many in [false, true] {
        let (mut tree, fired) = (AppTree::new(), Fired::default());
        let loud = Loud;
        let action = tree.actions_mut().register_local(move |_| {
            let _keep = &loud;
        });
        let one = button(&mut tree, "one", Some(action));
        let own = handler(&mut tree, &fired, "own");
        let two = button(&mut tree, "two", Some(own));
        let kept = button(&mut tree, "kept", None);
        let removal = std::panic::AssertUnwindSafe(|| {
            if many {
                tree.remove_nodes(&[one, two]);
            } else {
                tree.remove_node(one);
            }
        });
        assert!(std::panic::catch_unwind(removal).is_err());
        let left = if many { vec![kept] } else { vec![two, kept] };
        let root = tree.root();
        assert_eq!(tree.get(root).expect("the root").children, left);
        assert_eq!(tree.actions().contains(own), !many, "the other handler");
    }
}

/// Two such handlers in one removal: a second panic while the first unwinds
/// would end the process.
#[test]
#[cfg_attr(target_arch = "wasm32", ignore = "a panic cannot be caught")]
fn two_handlers_that_panic_when_dropped_give_the_caller_the_first_panic() {
    struct Loud(&'static str, Rc<RefCell<Vec<&'static str>>>);
    impl Drop for Loud {
        fn drop(&mut self) {
            self.1.borrow_mut().push(self.0);
            std::panic::panic_any(self.0);
        }
    }
    let (mut tree, dropped) = (AppTree::new(), Fired::default());
    let buttons = ["one", "two", "three"].map(|name| {
        let loud = Loud(name, Rc::clone(&dropped));
        let action = tree.actions_mut().register_local(move |_| {
            let _keep = &loud;
        });
        button(&mut tree, name, Some(action))
    });
    let removal = std::panic::AssertUnwindSafe(|| tree.remove_nodes(&buttons));
    let panic = std::panic::catch_unwind(removal).expect_err("a panic");
    assert_eq!(panic.downcast_ref(), Some(&"one"));
    assert_eq!(*dropped.borrow(), ["one", "two", "three"]);
    let root = tree.root();
    assert!(tree.get(root).expect("the root").children.is_empty());
}

/// Removing buttons that share an action looks through what still names it
/// once, not once for each button.
#[test]
fn removing_many_buttons_reads_a_long_namer_once() {
    static FACTS: Facts = Facts {
        action_props: &["items.*.on_pick"],
        ..Facts::NONE
    };
    let time = |count: usize| {
        let (mut tree, fired) = (AppTree::new(), Fired::default());
        let shared = handler(&mut tree, &fired, "shared");
        let root = tree.root();
        let holder = tree.push_view(root, "").expect("a view");
        let items = vec![serde_json::json!({ "on_pick": shared }); count];
        let menu = tree
            .push_custom(root, "menu", serde_json::json!({ "items": items }), "")
            .expect("a custom node");
        tree.set_facts(menu, &FACTS);
        for _ in 0..count {
            tree.push_button(holder, "one", ButtonVariant::Primary, "", Some(shared))
                .expect("a button");
        }
        let start = std::time::Instant::now();
        tree.remove_node(holder);
        let took = start.elapsed();
        assert!(tree.actions().contains(shared));
        took
    };
    let mut best = [std::time::Duration::MAX; 2];
    for _ in 0..3 {
        for (best, count) in best.iter_mut().zip([500, 2_000]) {
            *best = (*best).min(time(count));
        }
    }
    let ratio = best[1].as_secs_f64() / best[0].as_secs_f64();
    assert!(ratio < 8.0, "{best:?}: {ratio:.1} times for 4 times both");
}
