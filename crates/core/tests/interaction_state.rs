use mikui_core::interaction::InteractionState;
use mikui_runtime::props::{ButtonVariant, TextVariant};
use mikui_runtime::{AppTree, NodeId, NodeKind};

struct Nodes {
    view: NodeId,
    button: NodeId,
    field: NodeId,
    area: NodeId,
}

fn tree() -> (AppTree, Nodes) {
    let mut tree = AppTree::new();
    let view = tree.push_view(tree.root(), "").unwrap();
    let button = tree
        .push_button(view, "Go", ButtonVariant::Primary, "", None)
        .unwrap();
    let field = tree
        .push_text_field(view, "hello", "", "", false, false, None)
        .unwrap();
    let area = tree.push_scroll_area(view, "").unwrap();
    let nodes = Nodes {
        view,
        button,
        field,
        area,
    };
    (tree, nodes)
}

/// Every field of the state set to a node of the tree.
fn seeded(tree: &AppTree, nodes: &Nodes) -> InteractionState {
    let mut state = InteractionState::default();
    assert!(!state.bind(tree));
    state.focused_node = Some(nodes.button);
    state.hovered_node = Some(nodes.button);
    state.scroll_offsets.insert(nodes.area, 12.0);
    state.text_offsets.insert(nodes.field, [1.0, 2.0]);
    state.text_field_drag = Some((nodes.field, 2));
    state.text_field_click_gesture = Some(nodes.field);
    state.scroll_pages.push((nodes.area, 3));
    state.focused_scroll_area = Some(nodes.area);
    state
}

fn assert_kept(state: &InteractionState, tree: &AppTree, nodes: &Nodes) {
    assert_eq!(state.focused(tree), Some(nodes.button));
    assert_eq!(state.hovered(tree), Some(nodes.button));
    assert_eq!(state.scroll_offset(tree, nodes.area), Some(12.0));
    assert_eq!(state.text_offset(tree, nodes.field), Some([1.0, 2.0]));
    assert_eq!(state.text_field_drag(tree), Some((nodes.field, 2)));
    assert_eq!(state.text_field_click_gesture(tree), Some(nodes.field));
    assert_eq!(state.scroll_page(tree, nodes.area), Some(3));
    assert_eq!(state.focused_scroll_area(tree), Some(nodes.area));
}

fn assert_reads_nothing(state: &InteractionState, tree: &AppTree, nodes: &Nodes) {
    assert_eq!(state.focused(tree), None);
    assert_eq!(state.hovered(tree), None);
    assert_eq!(state.scroll_offset(tree, nodes.area), None);
    assert_eq!(state.text_offset(tree, nodes.field), None);
    assert_eq!(state.text_field_drag(tree), None);
    assert_eq!(state.text_field_click_gesture(tree), None);
    assert_eq!(state.scroll_page(tree, nodes.area), None);
    assert_eq!(state.focused_scroll_area(tree), None);
}

fn assert_fields_empty(state: &InteractionState) {
    assert_eq!(state.focused_node, None);
    assert_eq!(state.hovered_node, None);
    assert!(state.scroll_offsets.is_empty());
    assert!(state.text_offsets.is_empty());
    assert_eq!(state.text_field_drag, None);
    assert_eq!(state.text_field_click_gesture, None);
    assert!(state.scroll_pages.is_empty());
    assert_eq!(state.focused_scroll_area, None);
}

#[test]
fn state_survives_a_reconcile_that_keeps_the_nodes() {
    let (mut tree, nodes) = tree();
    let mut state = seeded(&tree, &nodes);
    assert!(tree.set_text_field_value(nodes.field, "hello", 4, Some(1)));
    assert!(tree.set_button_label(nodes.button, "Again"));
    tree.push_text(nodes.view, "sibling", TextVariant::Body, "")
        .unwrap();
    let mut order = tree.get(nodes.view).unwrap().children.clone();
    order.reverse();
    assert!(tree.reorder_children(nodes.view, &order));

    assert!(!state.bind(&tree));
    state.prune(&tree);

    assert_kept(&state, &tree, &nodes);
    let Some(NodeKind::TextField(field)) = tree.get(nodes.field).map(|node| &node.kind) else {
        panic!("field");
    };
    assert_eq!((field.caret, field.anchor), (4, Some(1)));
}

#[test]
fn removed_nodes_are_unread_at_once_and_gone_after_prune() {
    let (mut tree, nodes) = tree();
    let mut state = seeded(&tree, &nodes);

    tree.remove_node(nodes.view).unwrap();
    assert_reads_nothing(&state, &tree, &nodes);

    state.prune(&tree);
    assert_fields_empty(&state);
}

#[test]
fn a_recycled_slot_does_not_inherit_state() {
    let (mut tree, nodes) = tree();
    let state = seeded(&tree, &nodes);

    tree.remove_node(nodes.button).unwrap();
    let next = tree
        .push_button(nodes.view, "New", ButtonVariant::Primary, "", None)
        .unwrap();

    assert_eq!(next.index(), nodes.button.index());
    assert_ne!(next, nodes.button);
    assert_eq!(state.focused(&tree), None);
    assert_eq!(state.hovered(&tree), None);
}

#[test]
fn binding_an_unbound_state_keeps_what_was_seeded() {
    let (tree, nodes) = tree();
    let mut state = InteractionState::default();
    state.focused_node = Some(nodes.button);
    assert_eq!(state.focused(&tree), Some(nodes.button));
    assert!(!state.bind(&tree));
    assert_eq!(state.focused_node, Some(nodes.button));
}

#[test]
fn another_tree_clears_although_the_ids_are_equal() {
    let (first, nodes) = tree();
    let (second, other) = tree();
    assert_eq!(nodes.button, other.button);
    assert_eq!(nodes.field, other.field);
    assert_eq!(nodes.area, other.area);
    let mut state = seeded(&first, &nodes);

    assert_reads_nothing(&state, &second, &other);
    assert!(state.bind(&second));
    assert_fields_empty(&state);
    assert!(!state.bind(&second));
}

#[test]
fn pruning_against_another_tree_changes_nothing() {
    let (first, nodes) = tree();
    let second = AppTree::new();
    let mut state = seeded(&first, &nodes);
    state.prune(&second);
    assert_kept(&state, &first, &nodes);
    assert!(state.bind(&second));
}

#[test]
fn two_states_over_equal_ids_are_independent() {
    let (first, nodes) = tree();
    let (second, other) = tree();
    assert_eq!(nodes.button, other.button);
    assert_eq!(nodes.area, other.area);
    let mut left = InteractionState::default();
    let mut right = InteractionState::default();
    left.bind(&first);
    right.bind(&second);

    left.focused_node = Some(nodes.button);
    left.scroll_offsets.insert(nodes.area, 40.0);

    assert_eq!(right.focused(&second), None);
    assert_eq!(right.scroll_offset(&second, other.area), None);
    right.focused_node = Some(other.field);
    right.scroll_offsets.insert(other.area, 7.0);
    assert_eq!(left.focused(&first), Some(nodes.button));
    assert_eq!(left.scroll_offset(&first, nodes.area), Some(40.0));
}

#[test]
fn a_hidden_node_keeps_its_state() {
    let (mut tree, nodes) = tree();
    let mut state = seeded(&tree, &nodes);
    assert!(tree.set_class(nodes.view, "hidden").unwrap());
    assert!(tree.is_hidden_at_viewport(nodes.button, 800.0));

    state.prune(&tree);

    assert_kept(&state, &tree, &nodes);
}
