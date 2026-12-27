//! A text field's change handler and the values actions carry.

use mikui_runtime::interact::{self, Selector};
use mikui_runtime::{ActionValue, AppTree, NodeId, RuntimeCtx};
use std::cell::RefCell;
use std::rc::Rc;

type Seen = Rc<RefCell<Vec<String>>>;

fn field(tree: &mut AppTree, value: &str, class: &str) -> NodeId {
    let root = tree.root();
    tree.push_text_field(root, value, "Name", class, false, false, None)
        .unwrap()
}

fn listen(tree: &mut AppTree, id: NodeId) -> Seen {
    let seen = Seen::default();
    let log = seen.clone();
    let action = tree.actions_mut().register_local(move |ctx| {
        if let Some(ActionValue::Text(text)) = ctx.take_value() {
            log.borrow_mut().push(text);
        }
    });
    assert!(tree.set_text_change_action(id, action));
    seen
}

fn setup(value: &str) -> (AppTree, NodeId, Seen) {
    let mut tree = AppTree::new();
    let id = field(&mut tree, value, "");
    let seen = listen(&mut tree, id);
    (tree, id, seen)
}

/// What a host does after releasing its borrows.
fn fire(tree: &mut AppTree) {
    while let Some((action, value)) = tree.take_action_report() {
        tree.fire_action_with(action, value);
    }
}

fn edit(tree: &mut AppTree, id: NodeId, value: &str) -> bool {
    tree.edit_text_field(id, value, value.len(), None)
}

#[test]
fn each_report_reaches_the_handler_once_and_in_order() {
    let (mut tree, id, seen) = setup("");
    assert!(edit(&mut tree, id, "a"));
    assert!(edit(&mut tree, id, "ab"));
    assert!(seen.borrow().is_empty(), "the edit call runs no handler");
    fire(&mut tree);
    fire(&mut tree);
    assert_eq!(*seen.borrow(), ["a", "ab"]);
}

#[test]
fn the_reported_text_is_the_normalised_one() {
    let (mut tree, id, seen) = setup("");
    edit(&mut tree, id, "a\r\nb");
    fire(&mut tree);
    assert_eq!(*seen.borrow(), ["ab"]);
}

#[test]
fn only_a_users_change_of_the_text_is_reported() {
    let (mut tree, id, seen) = setup("abc");
    // Caret, equal value and a line break that normalises away.
    assert!(tree.edit_text_field(id, "abc", 1, Some(0)));
    assert!(!tree.edit_text_field(id, "abc", 1, Some(0)));
    tree.edit_text_field(id, "abc\n", 1, Some(0));
    // Program writes.
    assert!(tree.set_text_field_value(id, "one", 0, None));
    assert!(tree.set_text_field_state(id, "two", 0, None, "Name", false));
    // A disabled field takes the write and stays quiet.
    assert!(tree.set_text_field_state(id, "two", 0, None, "Name", true));
    assert!(edit(&mut tree, id, "three"));
    fire(&mut tree);
    assert!(seen.borrow().is_empty());

    let read_only = field(&mut tree, "x", "readonly");
    let quiet = listen(&mut tree, read_only);
    assert!(!edit(&mut tree, read_only, "y"));
    fire(&mut tree);
    assert!(quiet.borrow().is_empty());
}

#[test]
fn a_value_is_only_there_when_fired_with_one() {
    let mut tree = AppTree::new();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let log = seen.clone();
    let action = tree
        .actions_mut()
        .register_local(move |ctx| log.borrow_mut().push(ctx.value().cloned()));
    tree.actions().fire(action);
    tree.fire_action(action);
    tree.actions().fire_with(action, ActionValue::Bool(true));
    tree.fire_action_with(action, ActionValue::Index(2));
    assert_eq!(
        *seen.borrow(),
        [
            None,
            None,
            Some(ActionValue::Bool(true)),
            Some(ActionValue::Index(2))
        ]
    );
    let stale = action;
    tree.actions_mut().remove(action);
    tree.fire_action_with(stale, ActionValue::Number(1.0));
    tree.actions().fire_with(stale, ActionValue::Number(1.0));
    assert_eq!(seen.borrow().len(), 4);
}

#[test]
fn removing_the_node_drops_the_handler_and_its_report() {
    let mut tree = AppTree::new();
    let id = field(&mut tree, "", "");
    let held = Rc::new(());
    let weak = Rc::downgrade(&held);
    let action = tree.actions_mut().register_local(move |_| {
        let _ = &held;
        panic!("a removed handler ran");
    });
    tree.set_text_change_action(id, action);
    edit(&mut tree, id, "a");
    tree.remove_node(id);
    assert!(weak.upgrade().is_none());
    assert!(tree.take_action_report().is_none());
}

#[test]
fn replacing_the_handler_removes_the_previous_one() {
    let (mut tree, id, first) = setup("");
    let previous = tree.text_change_action(id).unwrap();
    let second = listen(&mut tree, id);
    assert!(!tree.actions().contains(previous));
    edit(&mut tree, id, "a");
    fire(&mut tree);
    assert!(first.borrow().is_empty());
    assert_eq!(*second.borrow(), ["a"]);
}

#[test]
fn a_staged_edit_neither_loses_nor_doubles_a_report() {
    let (mut tree, id, seen) = setup("");
    edit(&mut tree, id, "before");
    let (result, retired) = tree.edit_nodes(|draft| {
        edit(draft, id, "staged");
        Ok::<_, ()>(())
    });
    result.unwrap();
    drop(retired);
    let (result, retired) = tree.edit_nodes(|draft| {
        edit(draft, id, "discarded");
        Err::<(), _>(())
    });
    assert!(result.is_err());
    drop(retired);
    fire(&mut tree);
    assert_eq!(*seen.borrow(), ["before", "staged"]);
}

#[test]
fn a_composition_reports_once_when_it_changed_the_value() {
    let (mut tree, id, seen) = setup("a");
    let revision = tree.subtree_revision(id);
    tree.begin_text_composition(id);
    assert_eq!(tree.subtree_revision(id), revision);
    edit(&mut tree, id, "an");
    tree.begin_text_composition(id);
    edit(&mut tree, id, "a\u{306b}");
    fire(&mut tree);
    assert!(seen.borrow().is_empty());
    tree.end_text_composition(id);
    tree.end_text_composition(id);
    fire(&mut tree);
    assert_eq!(*seen.borrow(), ["a\u{306b}"]);
}

#[test]
fn a_cancelled_composition_and_a_lone_end_report_nothing() {
    let (mut tree, id, seen) = setup("a");
    tree.end_text_composition(id);
    tree.begin_text_composition(id);
    edit(&mut tree, id, "an");
    edit(&mut tree, id, "a");
    tree.end_text_composition(id);
    fire(&mut tree);
    assert!(seen.borrow().is_empty());
}

#[test]
fn a_program_write_waits_for_a_composition_and_the_typed_text_is_reported() {
    let (mut tree, id, seen) = setup("a");
    tree.begin_text_composition(id);
    edit(&mut tree, id, "an");
    assert!(!tree.set_text_field_value(id, "host", 4, None));
    tree.end_text_composition(id);
    fire(&mut tree);
    assert_eq!(*seen.borrow(), ["an"]);
}

/// The field holds `Rocket` and shows `東京` in a composition. A program
/// writes another text, the input method's next update puts `東京` back, and
/// the user ends with `last`.
fn reports_after_a_passing_write(last: &str) -> Vec<String> {
    let (mut tree, id, seen) = setup("Rocket");
    tree.begin_text_composition(id);
    edit(&mut tree, id, "東京");
    tree.set_text_field_value(id, "", 0, None);
    edit(&mut tree, id, "東京");
    edit(&mut tree, id, last);
    tree.end_text_composition(id);
    fire(&mut tree);
    let reports = seen.borrow().clone();
    reports
}

#[test]
fn returning_to_the_start_text_after_a_program_write_reports_nothing() {
    assert!(reports_after_a_passing_write("Rocket").is_empty());
}

#[test]
fn emptying_the_field_after_a_program_write_reports_once() {
    assert_eq!(reports_after_a_passing_write(""), [""]);
}

#[test]
fn a_composition_follows_a_staged_edit_and_ends_with_its_node() {
    let (mut tree, id, seen) = setup("a");
    let (_, retired) = tree.edit_nodes(|draft| {
        draft.begin_text_composition(id);
        Ok::<_, ()>(())
    });
    drop(retired);
    edit(&mut tree, id, "an");
    assert!(tree.take_action_report().is_none());
    tree.remove_node(id);
    tree.end_text_composition(id);
    assert!(tree.take_action_report().is_none());
    assert!(seen.borrow().is_empty());
}

#[test]
fn set_value_acts_for_a_user() {
    let (mut tree, id, seen) = setup("");
    interact::set_value(&mut tree, Selector::Id(id), "typed").unwrap();
    assert_eq!(*seen.borrow(), ["typed"]);
    assert!(tree.take_action_report().is_none());
}

#[test]
fn debug_output_never_shows_a_reported_or_remembered_text() {
    let value = ActionValue::Text("hunter2".into());
    let ctx = RuntimeCtx::with_value(value.clone());
    let (mut tree, id, _seen) = setup("hunter2-before");
    tree.begin_text_composition(id);
    edit(&mut tree, id, "hunter2");
    let other = field(&mut tree, "", "");
    let _other = listen(&mut tree, other);
    edit(&mut tree, other, "hunter2-queued");
    for text in [
        format!("{value:?}"),
        format!("{ctx:#?}"),
        format!("{tree:#?}"),
    ] {
        assert!(!text.contains("hunter2"), "{text}");
    }
}

#[cfg(feature = "snapshot")]
#[test]
fn a_handler_does_not_change_the_snapshot() {
    use mikui_runtime::snapshot::TreeSnapshot;
    let mut plain = AppTree::new();
    field(&mut plain, "a", "");
    let (listening, ..) = setup("a");
    assert_eq!(
        TreeSnapshot::of(&plain).to_json(),
        TreeSnapshot::of(&listening).to_json()
    );
}
