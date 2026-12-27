//! Comparison of a view with the live tree, on trees built by hand.

use mikui_runtime::reconcile::{reconcile, reconcile_node, Facts, Outcome, ReconcileError};
use mikui_runtime::rich_text::RichText;
use mikui_runtime::tree::Retired;
use mikui_runtime::{
    AppTree, ButtonVariant, NodeId, NodeKind, StyleClass, TableCellKind, TextVariant, Transform,
    WindowedRows,
};
use serde_json::json;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

fn apply(live: &mut AppTree, build: impl FnOnce(&mut AppTree)) -> Result<(), ReconcileError> {
    let mut spare = AppTree::new();
    build(&mut spare);
    let (root, spare_root) = (live.root(), spare.root());
    let mut retired = Retired::default();
    reconcile(live, root, spare, spare_root, &mut retired).map(drop)
}

fn first_child(tree: &AppTree, id: NodeId) -> NodeId {
    tree.get(id).unwrap().children[0]
}

fn assert_refused(build: impl FnOnce(&mut AppTree), error: ReconcileError) {
    let mut live = AppTree::new();
    live.push_view(live.root(), "kept").unwrap();
    let nodes: Vec<_> = live.nodes().cloned().collect();
    assert_eq!(apply(&mut live, build), Err(error));
    assert_eq!(live.nodes().cloned().collect::<Vec<_>>(), nodes);
    assert_eq!(live.actions().len(), 0);
}

#[test]
fn what_cannot_be_applied_whole_is_refused_before_the_first_write() {
    use ReconcileError::{UnknownId, Unsupported};
    assert_refused(
        |spare| {
            let props = json!({"panel": {"index": 0, "generation": 0}});
            spare.push_custom(spare.root(), "x", props, "").unwrap();
        },
        Unsupported("an id in a property that is not declared"),
    );
    assert_refused(
        |spare| {
            spare.actions_mut().register_local(|_| {});
        },
        Unsupported("an action that no node of the view owns"),
    );
    static PANEL: Facts = Facts {
        node_props: &["panel"],
        ..Facts::NONE
    };
    assert_refused(
        |spare| {
            let props = json!({"panel": {"index": 90, "generation": 0}});
            let id = spare.push_custom(spare.root(), "x", props, "").unwrap();
            spare.set_facts(id, &PANEL);
        },
        UnknownId,
    );
}

#[test]
fn a_declared_node_id_follows_its_node() {
    static PANEL: Facts = Facts {
        node_props: &["panel"],
        ..Facts::NONE
    };
    let build = |tree: &mut AppTree| {
        let root = tree.root();
        let panel = tree.push_view(root, "panel").unwrap();
        let id = tree
            .push_custom(root, "x", json!({ "panel": panel }), "")
            .unwrap();
        tree.set_facts(id, &PANEL);
    };
    let mut live = AppTree::new();
    // Other slots, so that spare and live ids differ.
    let gone = live.push_view(live.root(), "").unwrap();
    live.push_view(live.root(), "other").unwrap();
    live.remove_node(gone);
    apply(&mut live, build).unwrap();
    let children = live.get(live.root()).unwrap().children.clone();
    let NodeKind::Custom { props, .. } = &live.get(children[1]).unwrap().kind else {
        panic!("custom")
    };
    assert_eq!(props["panel"], json!(children[0]));
}

#[test]
fn what_was_attached_while_running_and_the_transform_stay() {
    #[derive(PartialEq)]
    struct FromView;
    #[derive(PartialEq)]
    struct WhileRunning;
    let mut live = AppTree::new();
    apply(&mut live, |spare| {
        let id = spare.push_view(spare.root(), "").unwrap();
        spare.set_binding(id, FromView);
    })
    .unwrap();
    let id = first_child(&live, live.root());
    live.set_binding(id, WhileRunning);
    live.set_opacity(id, 0.5);
    apply(&mut live, |spare| {
        spare.push_view(spare.root(), "").unwrap();
    })
    .unwrap();
    assert!(live.binding::<FromView>(id).is_none());
    assert!(live.binding::<WhileRunning>(id).is_some());
    assert_eq!(live.get(id).unwrap().transform.opacity, 0.5);
}

#[test]
fn rich_text_and_direction_are_compared() {
    fn build(markup: &str, rtl: bool) -> impl FnOnce(&mut AppTree) + '_ {
        move |spare| {
            let view = spare.push_view(spare.root(), "").unwrap();
            spare.set_direction(view, rtl.then_some(mikui_runtime::Direction::Rtl));
            spare.push_rich_text_unchecked(
                view,
                RichText::from_markup(markup),
                TextVariant::Body,
                StyleClass::default(),
            );
        }
    }
    let mut live = AppTree::new();
    apply(&mut live, build("<b>same</b>", false)).unwrap();
    let view = first_child(&live, live.root());
    let text = first_child(&live, view);
    live.clear_dirty();
    apply(&mut live, build("<b>same</b>", false)).unwrap();
    assert!(!live.is_dirty());
    apply(&mut live, build("<em>same</em>", true)).unwrap();
    assert!(live.is_dirty());
    assert_eq!(
        live.local_direction(view),
        Some(mikui_runtime::Direction::Rtl)
    );
    let (_, style) = live.rich_text(text).unwrap().runs().next().unwrap();
    assert!(style.emphasis && !style.strong);
}

#[test]
fn a_class_token_declared_as_own_state_is_kept() {
    static HIDDEN: Facts = Facts {
        own_classes: &["hidden"],
        ..Facts::NONE
    };
    fn build(class: &'static str) -> impl FnOnce(&mut AppTree) {
        move |spare| {
            let id = spare.push_view(spare.root(), class).unwrap();
            spare.set_facts(id, &HIDDEN);
        }
    }
    let mut live = AppTree::new();
    apply(&mut live, build("p-2 hidden")).unwrap();
    let id = first_child(&live, live.root());
    // The component shows itself.
    live.set_class(id, "p-2").unwrap();
    live.clear_dirty();
    apply(&mut live, build("p-2 hidden")).unwrap();
    assert!(!live.is_dirty());
    apply(&mut live, build("p-4 hidden")).unwrap();
    assert_eq!(live.get(id).unwrap().class.raw(), "p-4");
}

#[test]
fn two_actions_of_one_purpose_on_a_node_are_refused() {
    assert_refused(
        |spare| {
            let view = spare.push_view(spare.root(), "").unwrap();
            spare.register_node_action(view, |_| {});
            spare.register_node_action(view, |_| {});
        },
        ReconcileError::Unsupported("two actions of one purpose on a node"),
    );
}

#[test]
fn one_action_named_by_two_buttons_is_refused() {
    assert_refused(
        |spare| {
            let press = spare.actions_mut().register_local(|_| {});
            for label in ["one", "two"] {
                let root = spare.root();
                spare
                    .push_button(root, label, ButtonVariant::Primary, "", Some(press))
                    .unwrap();
            }
        },
        ReconcileError::Unsupported("one action named by two buttons"),
    );
}

#[test]
fn one_action_under_two_property_names_is_refused() {
    static BOTH: Facts = Facts {
        action_props: &["first", "second"],
        ..Facts::NONE
    };
    let refused = ReconcileError::Unsupported("one action under two property names");
    assert_refused(
        |spare| {
            let action = spare.actions_mut().register_local(|_| {});
            let props = json!({ "first": action, "second": action });
            let id = spare.push_custom(spare.root(), "x", props, "").unwrap();
            spare.own_action(id, action);
            spare.set_facts(id, &BOTH);
        },
        refused,
    );
    let refused = ReconcileError::Unsupported("one action under two property names");
    assert_refused(
        |spare| {
            let action = spare.actions_mut().register_local(|_| {});
            let root = spare.root();
            spare
                .push_button(root, "go", ButtonVariant::Primary, "", Some(action))
                .unwrap();
            let props = json!({ "first": action });
            let id = spare.push_custom(root, "x", props, "").unwrap();
            spare.set_facts(id, &BOTH);
        },
        refused,
    );
}

#[test]
fn a_declared_id_that_does_not_parse_is_refused() {
    static DECLARED: Facts = Facts {
        node_props: &["panel"],
        action_props: &["on_go"],
        ..Facts::NONE
    };
    for props in [json!({"panel": "7"}), json!({"on_go": {"index": 0}})] {
        assert_refused(
            |spare| {
                let id = spare.push_custom(spare.root(), "x", props, "").unwrap();
                spare.set_facts(id, &DECLARED);
            },
            ReconcileError::Unsupported("a declared id that cannot be read"),
        );
    }
}

/// A hook runs after the first write, so nothing can be refused any more.
#[test]
fn an_unknown_id_looked_up_after_attaching_is_dropped() {
    use std::cell::Cell;
    use std::rc::Rc;
    let found = Rc::new(Cell::new(None));
    let mut live = AppTree::new();
    live.push_view(live.root(), "").unwrap();
    live.push_view(live.root(), "").unwrap();
    let mut spare = AppTree::new();
    let id = spare.push_view(spare.root(), "").unwrap();
    let seen = found.clone();
    spare.set_after_run(id, move |live, _, ids| {
        // An id the view does not have, whose slot is taken in the live tree.
        let stale = ids.node(NodeId::from_raw(2, 0));
        seen.set(Some(live.get(stale).is_some()));
    });
    let (root, spare_root) = (live.root(), spare.root());
    assert!(live.get(NodeId::from_raw(2, 0)).is_some());
    let mut retired = Retired::default();
    let outcome = reconcile(&mut live, root, spare, spare_root, &mut retired).unwrap();
    if cfg!(debug_assertions) {
        let said = &outcome.panics[0].1;
        assert!(said.contains("an id outside the view"), "{said}");
    } else {
        assert_eq!(found.get(), Some(false));
    }
}

/// Apply to `id` the first top node of what `build` makes.
fn apply_node(
    live: &mut AppTree,
    id: NodeId,
    build: impl FnOnce(&mut AppTree),
) -> Result<Outcome, ReconcileError> {
    let mut spare = AppTree::new();
    build(&mut spare);
    let node = first_child(&spare, spare.root());
    reconcile_node(live, id, spare, node, &mut Retired::default())
}

fn children(tree: &AppTree, id: NodeId) -> Vec<NodeId> {
    tree.get(id).unwrap().children.clone()
}

fn text(tree: &mut AppTree, parent: NodeId, content: &str) -> NodeId {
    tree.push_text(parent, content, TextVariant::Body, "")
        .unwrap()
}

fn content(tree: &AppTree, id: NodeId) -> &str {
    match &tree.get(id).unwrap().kind {
        NodeKind::Text(text) => &text.content,
        _ => panic!("not a text"),
    }
}

fn three_texts() -> (AppTree, Vec<NodeId>) {
    let mut live = AppTree::new();
    for name in ["a", "b", "c"] {
        let root = live.root();
        text(&mut live, root, name);
    }
    let ids = children(&live, live.root());
    live.clear_dirty();
    (live, ids)
}

fn mark(tree: &AppTree) -> (Option<u64>, u64, bool) {
    (
        tree.subtree_revision(tree.root()),
        tree.epoch(),
        tree.is_dirty(),
    )
}

#[test]
fn one_node_is_applied_in_its_place_and_an_equal_one_changes_nothing() {
    let (mut live, ids) = three_texts();
    let before = mark(&live);
    let outcome = apply_node(&mut live, ids[1], |spare| {
        text(spare, spare.root(), "b");
    })
    .unwrap();
    assert!(!outcome.changed);
    assert_eq!(mark(&live), before);

    let outcome = apply_node(&mut live, ids[1], |spare| {
        text(spare, spare.root(), "B");
    })
    .unwrap();
    assert!(outcome.changed);
    assert_eq!(outcome.nodes.values().collect::<Vec<_>>(), [&ids[1]]);
    assert_eq!(children(&live, live.root()), ids);
    assert_eq!(content(&live, ids[1]), "B");
}

#[test]
fn another_kind_takes_the_same_position_and_key() {
    let (mut live, ids) = three_texts();
    live.set_key(ids[1], 7.into());
    let outcome = apply_node(&mut live, ids[1], |spare| {
        let view = spare.push_view(spare.root(), "p-2").unwrap();
        text(spare, view, "inside");
    })
    .unwrap();
    assert!(outcome.changed);
    assert!(live.get(ids[1]).is_none());
    let now = children(&live, live.root());
    assert_eq!([now[0], now[2]], [ids[0], ids[2]]);
    let inside = first_child(&live, now[1]);
    assert_eq!(content(&live, inside), "inside");
    let mut translated: Vec<_> = outcome.nodes.into_values().collect();
    translated.sort_by_key(|id| id.index());
    let mut expected = vec![now[1], inside];
    expected.sort_by_key(|id| id.index());
    assert_eq!(translated, expected);
    // The kept key still matches when the view gives it again.
    apply(&mut live, |spare| {
        let view = spare.push_view(spare.root(), "p-2").unwrap();
        spare.set_key(view, 7.into());
        text(spare, view, "inside");
    })
    .unwrap();
    assert_eq!(children(&live, live.root()), [now[1]]);
}

#[test]
fn a_key_that_a_sibling_has_is_refused() {
    let (mut live, ids) = three_texts();
    live.set_key(ids[0], 1.into());
    let before = mark(&live);
    let refused = apply_node(&mut live, ids[1], |spare| {
        let id = text(spare, spare.root(), "B");
        spare.set_key(id, 1.into());
    });
    assert_eq!(refused.unwrap_err(), ReconcileError::DuplicateKey(1.into()));
    assert_eq!(mark(&live), before);
}

/// A table with one cell, whose text takes its size from the cell.
fn cell(tree: &mut AppTree, size: &str, muted: bool) {
    let table = tree.push_table(tree.root(), "").unwrap();
    let row = tree.push_table_row(table, "").unwrap();
    let cell = tree
        .push_table_cell(row, TableCellKind::Data, size)
        .unwrap();
    let class = if muted { "text-muted-foreground" } else { "" };
    tree.push_text(cell, "x", TextVariant::Body, class).unwrap();
}

#[test]
fn text_of_one_node_inherits_from_the_live_ancestors() {
    let in_cell = |tree: &AppTree| {
        let row = first_child(tree, first_child(tree, tree.root()));
        first_child(tree, first_child(tree, row))
    };
    // Matched, and replaced because it was a view before.
    for replaced in [false, true] {
        let mut live = AppTree::new();
        cell(&mut live, "text-lg", false);
        let mut id = in_cell(&live);
        if replaced {
            let parent = live.get(id).unwrap().parent.unwrap();
            live.remove_node(id);
            id = live.push_view(parent, "").unwrap();
        }
        let outcome = apply_node(&mut live, id, |spare| {
            spare
                .push_text(
                    spare.root(),
                    "x",
                    TextVariant::Body,
                    "text-muted-foreground",
                )
                .unwrap();
        })
        .unwrap();
        assert!(outcome.changed);
        let mut fresh = AppTree::new();
        cell(&mut fresh, "text-lg", true);
        assert_eq!(
            live.get(in_cell(&live)).unwrap().resolved,
            fresh.get(in_cell(&fresh)).unwrap().resolved
        );
    }
}

#[test]
fn a_refused_comparison_leaves_the_live_tree_as_it_was() {
    #[derive(PartialEq)]
    struct Attached;
    let pressed = Rc::new(Cell::new(0));
    let mut live = AppTree::new();
    let count = pressed.clone();
    let press = live
        .actions_mut()
        .register_local(move |_| count.set(count.get() + 1));
    let button = live
        .push_button(live.root(), "go", ButtonVariant::Primary, "", Some(press))
        .unwrap();
    live.set_binding(button, Attached);
    live.clear_dirty();
    let before = mark(&live);
    let revision = live.subtree_revision(button);
    // Two actions of one purpose, which validation refuses.
    let bad = |spare: &mut AppTree| {
        let view = spare.push_view(spare.root(), "").unwrap();
        spare.register_node_action(view, |_| {});
        spare.register_node_action(view, |_| {});
    };
    let root = live.root();
    let refused = ReconcileError::Unsupported("two actions of one purpose on a node");
    assert_eq!(apply(&mut live, bad).unwrap_err(), refused);
    assert_eq!(apply_node(&mut live, button, bad).unwrap_err(), refused);
    assert_eq!(mark(&live), before);
    assert_eq!(live.subtree_revision(button), revision);
    assert_eq!(children(&live, root), [button]);
    assert!(live.binding::<Attached>(button).is_some());
    assert_eq!(live.actions().len(), 1);
    live.fire_action(press);
    assert_eq!(pressed.get(), 1);
}

#[test]
fn what_is_not_a_node_of_its_tree_is_refused() {
    let (mut live, ids) = three_texts();
    let view = |spare: &mut AppTree| {
        spare.push_view(spare.root(), "").unwrap();
    };
    let root = live.root();
    assert_eq!(
        apply_node(&mut live, root, view).unwrap_err(),
        ReconcileError::Unsupported("the root cannot be replaced")
    );
    let spare = AppTree::new();
    let spare_root = spare.root();
    assert_eq!(
        reconcile_node(
            &mut live,
            ids[0],
            spare,
            spare_root,
            &mut Retired::default()
        )
        .unwrap_err(),
        ReconcileError::Unsupported("the spare node is not a node of the view")
    );
    live.remove_node(ids[0]);
    assert_eq!(
        apply_node(&mut live, ids[0], view).unwrap_err(),
        ReconcileError::Unsupported("the live node is gone")
    );
}

#[test]
fn windowed_rows_and_what_is_in_them_are_refused() {
    let mut live = AppTree::new();
    let area = live.push_scroll_area(live.root(), "").unwrap();
    let spec = WindowedRows {
        count: 3,
        row_height: std::num::NonZeroU32::new(10).unwrap(),
    };
    assert!(live.install_windowed_rows(area, spec, |tree, row, _| {
        tree.push_view(row, "")?;
        Ok(())
    }));
    live.sync_windowed_rows(area, 0..2).unwrap();
    let row = live.mounted_windowed_rows(area)[0].1;
    let refused = ReconcileError::Unsupported("windowed rows");
    let view = |spare: &mut AppTree| {
        spare.push_view(spare.root(), "").unwrap();
    };
    for id in [area, row, first_child(&live, row)] {
        assert_eq!(apply_node(&mut live, id, view).unwrap_err(), refused);
    }
    for parent in [area, row] {
        let spare = AppTree::new();
        let spare_root = spare.root();
        let result = reconcile(
            &mut live,
            parent,
            spare,
            spare_root,
            &mut Retired::default(),
        );
        assert_eq!(result.unwrap_err(), refused);
    }
    assert_eq!(live.mounted_windowed_rows(area).len(), 2);
}

#[test]
fn handlers_on_nodes_that_are_left_out_are_not_applied() {
    let (mut live, ids) = three_texts();
    let outcome = apply_node(&mut live, ids[0], |spare| {
        text(spare, spare.root(), "a");
        let other = spare.push_view(spare.root(), "").unwrap();
        spare.register_node_action(other, |_| {});
    })
    .unwrap();
    assert!(!outcome.changed);
    assert_eq!(live.actions().len(), 0);
}

/// Enters the live tree again while it is dropped.
struct Reenter(Rc<RefCell<AppTree>>, Rc<Cell<usize>>);

impl Drop for Reenter {
    fn drop(&mut self) {
        // Panics if the borrow of the comparison is still held.
        self.0.borrow_mut().clear_dirty();
        self.1.set(self.1.get() + 1);
    }
}

#[test]
fn a_replaced_handler_is_dropped_after_the_borrow() {
    let dropped = Rc::new(Cell::new(0));
    let live = Rc::new(RefCell::new(AppTree::new()));
    let view = {
        let mut tree = live.borrow_mut();
        let root = tree.root();
        let view = tree.push_view(root, "").unwrap();
        let held = Reenter(live.clone(), dropped.clone());
        tree.register_node_action(view, move |_| {
            let _held = &held;
        });
        view
    };
    let mut spare = AppTree::new();
    let new = spare.push_view(spare.root(), "").unwrap();
    spare.register_node_action(new, |_| {});
    Retired::with_borrow(&live, |live, retired| {
        reconcile_node(live, view, spare, new, retired)
    })
    .unwrap();
    assert_eq!(dropped.get(), 1);
    // The handler held the tree.
    assert_eq!(Rc::strong_count(&live), 1);
}

#[test]
fn a_composing_field_keeps_its_text() {
    fn field(value: &str) -> impl FnOnce(&mut AppTree) + '_ {
        move |spare| {
            spare
                .push_text_field(spare.root(), value, "", "", false, false, None)
                .unwrap();
        }
    }
    let value = |tree: &AppTree, id| match &tree.get(id).unwrap().kind {
        NodeKind::TextField(field) => (field.value.clone(), field.caret),
        _ => panic!("not a field"),
    };
    let mut live = AppTree::new();
    apply(&mut live, field("Ada")).unwrap();
    let id = first_child(&live, live.root());
    live.edit_text_field(id, "Ada", 1, None);
    // The same text keeps the caret.
    apply(&mut live, field("Ada")).unwrap();
    assert_eq!(value(&live, id), ("Ada".into(), 1));
    live.begin_text_composition(id);
    live.edit_text_field(id, "Adaに", 6, None);
    apply(&mut live, field("Grace")).unwrap();
    assert_eq!(value(&live, id), ("Adaに".into(), 6));
    live.end_text_composition(id);
    apply(&mut live, field("Grace")).unwrap();
    assert_eq!(value(&live, id), ("Grace".into(), 5));
}

#[test]
fn every_change_of_a_fields_text_is_counted() {
    let mut live = AppTree::new();
    let field = |value: &'static str| {
        move |tree: &mut AppTree| {
            let root = tree.root();
            tree.push_text_field(root, value, "", "", false, false, None)
                .unwrap();
        }
    };
    field("abc")(&mut live);
    let root = live.root();
    let id = first_child(&live, root);
    let start = live.text_field_changes(id);

    // A view's text of the same length, and then the same one.
    apply(&mut live, field("def")).unwrap();
    assert_eq!(live.text_field_changes(id), start + 1);
    apply(&mut live, field("def")).unwrap();
    live.set_text_field_value(id, "def", 0, None);
    assert_eq!(live.text_field_changes(id), start + 1);

    live.edit_text_field(id, "ghi", 3, None);
    live.set_text_field_value(id, "jkl", 3, None);
    assert_eq!(live.text_field_changes(id), start + 3);

    // A draft that fails takes its count with it.
    let (_, retired) = live.edit_nodes(|draft| {
        draft.set_text_field_value(id, "mno", 3, None);
        Err::<(), _>(())
    });
    drop(retired);
    assert_eq!(live.text_field_changes(id), start + 3);
}

const ANIMATED: Transform = Transform {
    rotation: 0.25,
    scale: 2.0,
    opacity: 0.8,
};

const DECLARED: Transform = Transform {
    rotation: 0.5,
    scale: 3.0,
    opacity: 0.5,
};

fn apply_declared(live: &mut AppTree, declared: Transform) -> NodeId {
    apply(live, |spare| {
        let id = spare.push_view(spare.root(), "").unwrap();
        spare.declare_transform(id, declared);
        // What a view's build animates stays in the spare tree.
        spare.set_rotation(id, 9.0);
        spare.set_scale(id, 9.0);
        spare.set_opacity(id, 0.1);
    })
    .unwrap();
    first_child(live, live.root())
}

#[test]
fn a_run_writes_the_declaration_and_leaves_the_animation() {
    let mut live = AppTree::new();
    let id = apply_declared(&mut live, DECLARED);
    assert_eq!(live.get(id).unwrap().transform, DECLARED);
    assert_eq!(live.animated_transform(id), Some(Transform::default()));

    live.set_rotation(id, ANIMATED.rotation);
    live.set_scale(id, ANIMATED.scale);
    live.set_opacity(id, ANIMATED.opacity);
    let both = Transform {
        rotation: ANIMATED.rotation + DECLARED.rotation,
        scale: ANIMATED.scale * DECLARED.scale,
        opacity: ANIMATED.opacity * DECLARED.opacity,
    };
    // Off, on again, and another value of each.
    for (declared, drawn) in [
        (Transform::default(), ANIMATED),
        (DECLARED, both),
        (
            Transform {
                opacity: 0.0,
                ..Transform::default()
            },
            Transform {
                opacity: 0.0,
                ..ANIMATED
            },
        ),
        (DECLARED, both),
    ] {
        assert_eq!(apply_declared(&mut live, declared), id);
        assert_eq!(live.declared_transform(id), Some(declared));
        assert_eq!(live.animated_transform(id), Some(ANIMATED));
        assert_eq!(live.get(id).unwrap().transform, drawn);
    }
}

#[test]
fn a_run_with_the_same_declaration_is_not_a_change() {
    let mut live = AppTree::new();
    let id = apply_declared(&mut live, DECLARED);
    live.set_opacity(id, ANIMATED.opacity);
    live.clear_dirty();
    let before = mark(&live);
    apply_declared(&mut live, DECLARED);
    assert_eq!(mark(&live), before);
}

#[test]
fn a_declaration_under_an_animation_at_zero_is_kept() {
    let mut live = AppTree::new();
    let id = apply_declared(&mut live, DECLARED);
    live.set_opacity(id, 0.0);
    live.clear_dirty();
    let before = mark(&live);
    // Nothing that is drawn differs.
    apply_declared(
        &mut live,
        Transform {
            opacity: 0.25,
            ..DECLARED
        },
    );
    assert_eq!(mark(&live), before);
    live.set_opacity(id, 1.0);
    assert_eq!(live.get(id).unwrap().transform.opacity, 0.25);
}
