use super::{RadioGroup, RadioItem};
use crate::components::{
    view_input::{ViewEvent, ViewInput, ViewResponse},
    Mikui, View,
};
use mikui_runtime::{
    tree_access_semantics, view_geometry::ElementAttributes, AccessRole, AppTree, Direction,
    NodeId, NodeKind,
};
use std::cell::RefCell;
use std::rc::Rc;

fn attr<'a>(tree: &'a AppTree, id: NodeId, name: &str) -> Option<&'a str> {
    tree.presentation::<ElementAttributes>(id)?
        .0
        .iter()
        .find(|(k, _)| *k == name)
        .map(|(_, value)| value.as_str())
}
fn group(tree: &AppTree) -> NodeId {
    tree.nodes()
        .find(|node| attr(tree, node.id, "role") == Some("radiogroup"))
        .unwrap()
        .id
}
fn checked(tree: &AppTree, id: NodeId) -> bool {
    tree_access_semantics(tree, tree.get(id).unwrap()).role == AccessRole::Radio(true)
}
#[test]
fn value_selection_roves_and_notifies_only_on_change() {
    let changes = Rc::new(RefCell::new(Vec::new()));
    let log = changes.clone();
    let mut app = Mikui::new().child(
        View::new().direction(Direction::Rtl).child(
            RadioGroup::fields("Density")
                .fieldset("Pick one")
                .required(true)
                .item(
                    RadioItem::new("one", "First")
                        .id("a")
                        .description("Optional"),
                )
                .item(RadioItem::new("two", "Second").disabled(true))
                .item(RadioItem::new("three", "Third").invalid(true))
                .on_change(move |value| log.borrow_mut().push(value.to_owned())),
        ),
    );
    let tree = app.tree_mut();
    let root = group(tree);
    let response = tree.binding::<ViewResponse>(root).unwrap().clone();
    let [a, b, c] = tree.get(root).unwrap().children[..] else {
        panic!()
    };
    assert!(tree
        .nodes()
        .all(|n| !matches!(n.kind, NodeKind::Custom { .. })));
    assert_eq!(attr(tree, root, "aria-required"), Some("true"));
    assert_eq!(attr(tree, root, "aria-description"), Some("Pick one"));
    assert_eq!(attr(tree, a, "aria-description"), Some("Optional"));
    assert_eq!(attr(tree, a, "id"), Some("a"));
    assert_eq!(attr(tree, c, "aria-invalid"), Some("true"));
    assert!(![a, b, c].into_iter().any(|id| checked(tree, id)));
    assert_eq!(attr(tree, a, "tabindex"), Some("0"));
    assert!(!ViewInput::interactive(tree, b));
    assert!(!ViewInput::dispatch(
        tree,
        root,
        ViewEvent::Activate(b),
        320.
    ));
    assert!(ViewInput::dispatch(
        tree,
        root,
        ViewEvent::Key(a, " "),
        320.
    ));
    assert!(changes.borrow().is_empty());
    assert!(checked(tree, a));
    response.take_notification().unwrap()();
    assert!(ViewInput::dispatch(
        tree,
        root,
        ViewEvent::Activate(a),
        320.
    ));
    assert!(response.take_notification().is_none());
    assert!(ViewInput::dispatch(
        tree,
        root,
        ViewEvent::Key(a, "ArrowLeft"),
        320.
    ));
    assert_eq!(ViewInput::focus_target(tree, a), Some(c));
    assert!(checked(tree, c));
    response.take_notification().unwrap()();
    assert_eq!(attr(tree, c, "tabindex"), Some("0"));
    assert_eq!(attr(tree, a, "tabindex"), Some("-1"));
    for key in ["Home", "End", "Enter"] {
        assert!(!ViewInput::dispatch(
            tree,
            root,
            ViewEvent::Key(c, key),
            320.
        ));
    }
    assert!(ViewInput::dispatch(
        tree,
        root,
        ViewEvent::Activate(a),
        320.
    ));
    response.take_notification().unwrap()();
    assert_eq!(&*changes.borrow(), &["one", "three", "one"]);
    tree.remove_node(a);
    ViewInput::resize_all(tree, 320.);
    assert_eq!(ViewInput::focus_target(tree, c), Some(c));
    assert!(!checked(tree, c));
    assert!(ViewInput::dispatch(
        tree,
        root,
        ViewEvent::Key(c, "ArrowDown"),
        320.
    ));
    assert!(checked(tree, c));
    response.take_notification().unwrap()();
    assert_eq!(&*changes.borrow(), &["one", "three", "one", "three"]);
}
#[test]
fn checked_disabled_item_keeps_selection_without_the_tab_stop() {
    for disabled in [true, false] {
        let mut app = Mikui::new().child(
            RadioGroup::fields("Days")
                .item(RadioItem::new("m", "Monday").disabled(true))
                .item(RadioItem::new("m", "Duplicate"))
                .item(RadioItem::new("t", "Tuesday"))
                .default_value("m")
                .disabled(disabled),
        );
        let tree = app.tree_mut();
        let root = group(tree);
        let [m, t] = tree.get(root).unwrap().children[..] else {
            panic!()
        };
        assert_eq!(attr(tree, m, "aria-label"), Some("Monday"));
        assert!(checked(tree, m));
        assert_eq!(attr(tree, m, "tabindex"), None);
        assert_eq!(attr(tree, t, "tabindex"), (!disabled).then_some("0"));
        assert_eq!(
            ViewInput::dispatch(tree, root, ViewEvent::Activate(t), 320.),
            !disabled
        );
        assert_eq!(checked(tree, t), !disabled);
    }
}

fn three_choices() -> Mikui {
    Mikui::new().child(
        RadioGroup::fields("Days")
            .item(RadioItem::new("a", "A"))
            .item(RadioItem::new("b", "B"))
            .item(RadioItem::new("c", "C"))
            .default_value("a"),
    )
}
#[test]
fn reordered_radio_moves_to_visual_next() {
    let mut app = three_choices();
    let tree = app.tree_mut();
    let root = tree.get(tree.root()).unwrap().children[0];
    ViewInput::resize_all(tree, 320.);
    let [a, b, c] = tree.get(root).unwrap().children[..] else {
        panic!()
    };
    assert!(tree.reorder_children(root, &[a, c, b]));
    ViewInput::resize_all(tree, 320.);
    assert!(ViewInput::dispatch(
        tree,
        root,
        ViewEvent::Key(a, "ArrowDown"),
        320.
    ));
    assert_eq!(
        ViewInput::focus_target(tree, a),
        Some(c),
        "A -> C expected, old B is {:?}",
        b
    );
    assert!(checked(tree, c));
    assert!(!checked(tree, b));
}
#[test]
fn hidden_radio_is_skipped() {
    let mut app = three_choices();
    let tree = app.tree_mut();
    let root = tree.get(tree.root()).unwrap().children[0];
    let [a, b, c] = tree.get(root).unwrap().children[..] else {
        panic!()
    };
    tree.set_class(b, "hidden").unwrap();
    ViewInput::resize_all(tree, 320.);
    assert!(tree.is_hidden_at_viewport(b, 320.));
    assert!(ViewInput::dispatch(
        tree,
        root,
        ViewEvent::Key(a, "ArrowDown"),
        320.
    ));
    assert_eq!(
        ViewInput::focus_target(tree, a),
        Some(c),
        "focus must skip hidden B {:?}",
        b
    );
}

#[test]
fn selected_choice_recovers_its_tab_stop_when_visible_again_at_the_same_width() {
    let mut app = three_choices();
    let tree = app.tree_mut();
    let root = group(tree);
    let [a, b, _] = tree.get(root).unwrap().children[..] else {
        panic!("expected three choices");
    };
    let original = tree.get(a).unwrap().class.raw().to_owned();
    let response = tree.binding::<ViewResponse>(root).unwrap().clone();
    ViewInput::resize_all(tree, 320.);
    assert_eq!(attr(tree, a, "tabindex"), Some("0"));

    tree.set_class(a, &format!("{original} hidden")).unwrap();
    ViewInput::resize_all(tree, 320.);
    assert_eq!(ViewInput::focus_target(tree, b), Some(b));
    assert!(!ViewInput::interactive(tree, a));
    assert_eq!(attr(tree, a, "tabindex"), Some("-1"));
    assert!(checked(tree, a));
    assert!(!checked(tree, b));
    assert!(!ViewInput::dispatch(
        tree,
        root,
        ViewEvent::Activate(a),
        320.
    ));
    assert!(response.take_notification().is_none());

    tree.set_class(a, &original).unwrap();
    ViewInput::resize_all(tree, 320.);
    assert!(ViewInput::interactive(tree, a));
    assert_eq!(ViewInput::focus_target(tree, b), Some(a));
    assert_eq!(attr(tree, a, "tabindex"), Some("0"));
    assert!(checked(tree, a));
    assert!(!checked(tree, b));
    assert!(response.take_notification().is_none());
}

#[test]
fn live_order_routes_callbacks_by_value_after_reorder_and_removal() {
    let changes = Rc::new(RefCell::new(Vec::new()));
    let mut app = Mikui::new().child(
        RadioGroup::fields("Days")
            .item(RadioItem::new("a", "A"))
            .item(RadioItem::new("b", "B"))
            .item(RadioItem::new("c", "C"))
            .default_value("a")
            .on_change({
                let changes = changes.clone();
                move |value| changes.borrow_mut().push(value.to_owned())
            }),
    );
    let tree = app.tree_mut();
    let root = group(tree);
    let response = tree.binding::<ViewResponse>(root).unwrap().clone();
    let [a, b, c] = tree.get(root).unwrap().children[..] else {
        panic!("expected three choices");
    };
    assert!(tree.reorder_children(root, &[a, c, b]));
    assert!(ViewInput::dispatch(
        tree,
        root,
        ViewEvent::Key(a, "ArrowDown"),
        320.
    ));
    response.take_notification().unwrap()();
    assert!(checked(tree, c));
    tree.remove_node(c);
    let unrelated = tree.push_view(root, "").unwrap();
    ViewInput::resize_all(tree, 320.);
    assert!(!checked(tree, a));
    assert!(!checked(tree, b));
    assert_eq!(ViewInput::focus_target(tree, b), Some(a));
    assert!(response.take_notification().is_none());
    assert!(!ViewInput::dispatch(
        tree,
        root,
        ViewEvent::Activate(unrelated),
        320.
    ));

    assert!(ViewInput::dispatch(
        tree,
        root,
        ViewEvent::Key(a, "ArrowDown"),
        320.
    ));
    response.take_notification().unwrap()();
    assert!(checked(tree, b));
    assert_eq!(&*changes.borrow(), &["c", "b"]);
}
