//! A child that a renderer adds after a view has run lives with its owner.

use mikui_runtime::reconcile::{path_below, reconcile, reconcile_node};
use mikui_runtime::tree::Retired;
use mikui_runtime::{AppTree, NodeId, NodeKind, TableCellKind, TableSectionKind, TextVariant};
use serde_json::json;

/// An owner whose view children are Texts with these keys.
fn view(tree: &mut AppTree, keys: &[&str]) {
    let owner = tree
        .push_custom(tree.root(), "owner", json!({}), "")
        .unwrap();
    for &key in keys {
        let id = tree.push_text(owner, key, TextVariant::Body, "").unwrap();
        tree.set_key(id, key.into());
    }
}

fn spare(keys: &[&str]) -> AppTree {
    let mut spare = AppTree::new();
    view(&mut spare, keys);
    spare
}

fn run(live: &mut AppTree, spare: AppTree) {
    let (root, spare_root) = (live.root(), spare.root());
    let mut retired = Retired::default();
    reconcile(live, root, spare, spare_root, &mut retired).unwrap();
}

fn children(tree: &AppTree, id: NodeId) -> Vec<NodeId> {
    tree.get(id).unwrap().children.clone()
}

fn texts(tree: &AppTree, ids: &[NodeId]) -> Vec<String> {
    ids.iter()
        .map(|&id| match &tree.get(id).unwrap().kind {
            NodeKind::Text(text) => text.content.clone(),
            _ => "added".to_owned(),
        })
        .collect()
}

/// A screen with a focused field that a renderer added under the owner.
fn screen(keys: &[&str]) -> (AppTree, NodeId, NodeId) {
    let mut live = AppTree::new();
    run(&mut live, spare(keys));
    let owner = children(&live, live.root())[0];
    let field = live
        .push_text_field(owner, "", "", "", false, false, None)
        .unwrap();
    live.set_added_by_renderer(field);
    live.set_text_field_state(field, "typed", 3, Some(1), "Find", false);
    live.focus_text_field(field);
    (live, owner, field)
}

fn assert_kept(tree: &AppTree, field: NodeId) {
    assert!(tree.is_added_by_renderer(field));
    assert_eq!(tree.focused_text_field(), Some(field));
    let NodeKind::TextField(state) = &tree.get(field).unwrap().kind else {
        panic!("a field");
    };
    assert_eq!(
        (state.value.as_str(), state.caret, state.anchor),
        ("typed", 3, Some(1))
    );
}

#[test]
fn a_declared_child_survives_runs_and_an_equal_run_changes_nothing() {
    let (mut live, owner, field) = screen(&[]);
    for _ in 0..2 {
        let revision = live.subtree_revision(live.root());
        run(&mut live, spare(&[]));
        assert_eq!(children(&live, owner), [field]);
        assert_eq!(live.subtree_revision(live.root()), revision);
        assert_kept(&live, field);
    }
}

#[test]
fn it_stays_behind_the_view_children_while_they_change() {
    let (mut live, owner, field) = screen(&["a", "b"]);
    for keys in [
        &["b", "a"][..],
        &["b", "new", "a"],
        &["new"],
        &[],
        &["a", "b"],
    ] {
        run(&mut live, spare(keys));
        let now = children(&live, owner);
        let mut expected: Vec<_> = keys.iter().map(|key| key.to_string()).collect();
        expected.push("added".to_owned());
        assert_eq!(texts(&live, &now), expected);
        assert_eq!(now.last(), Some(&field));
        assert_kept(&live, field);
    }
}

#[test]
fn an_extra_child_that_is_not_declared_is_removed() {
    let (mut live, owner, field) = screen(&["a"]);
    let other = live
        .push_text_field(owner, "", "", "", false, false, None)
        .unwrap();
    run(&mut live, spare(&["a"]));
    assert!(live.get(other).is_none());
    assert_eq!(children(&live, owner).len(), 2);
    assert_kept(&live, field);
}

#[test]
fn it_goes_with_a_removed_or_replaced_owner_and_its_slot_is_not_declared() {
    // Another kind in its place, then nothing at all.
    for replaced in [true, false] {
        let (mut live, owner, field) = screen(&[]);
        let mut next = AppTree::new();
        if replaced {
            next.push_custom(next.root(), "another", json!({}), "")
                .unwrap();
        }
        run(&mut live, next);
        assert!(live.get(owner).is_none());
        assert!(live.get(field).is_none());
        assert!(!live.is_added_by_renderer(field));
        assert_eq!(live.focused_text_field(), None);
        // Both freed slots are taken again.
        for _ in 0..2 {
            let reused = live.push_view(live.root(), "").unwrap();
            assert!(!live.is_added_by_renderer(reused));
        }
    }
}

#[test]
fn a_reused_slot_is_not_declared() {
    let (mut live, owner, field) = screen(&[]);
    live.remove_node(field);
    let reused = live.push_view(owner, "").unwrap();
    assert_eq!(reused.index(), field.index());
    assert!(!live.is_added_by_renderer(reused));
    run(&mut live, spare(&[]));
    assert!(live.get(reused).is_none());
}

#[test]
fn a_draft_keeps_the_declaration() {
    let (mut live, _, field) = screen(&[]);
    let (result, retired) = live.edit_nodes(|draft| {
        assert!(draft.is_added_by_renderer(field));
        Ok::<_, ()>(())
    });
    drop(retired);
    result.unwrap();
    assert!(live.is_added_by_renderer(field));
}

#[test]
fn it_does_not_shift_the_position_of_a_view_child() {
    let mut live = AppTree::new();
    let owner = live
        .push_custom(live.root(), "owner", json!({}), "")
        .unwrap();
    let added = live
        .push_text(owner, "added", TextVariant::Body, "")
        .unwrap();
    let own = live.push_text(owner, "own", TextVariant::Body, "").unwrap();
    let before = path_below(&live, own, owner, 0);
    live.set_added_by_renderer(added);
    let after = path_below(&live, own, owner, 0);
    assert_ne!(before, after);
    live.remove_node(added);
    assert_eq!(path_below(&live, own, owner, 0), after);
}

#[test]
fn the_comparison_of_one_node_keeps_it_too() {
    let (mut live, owner, field) = screen(&["a"]);
    for keys in [&["a"][..], &["b"], &[]] {
        let next = spare(keys);
        let node = children(&next, next.root())[0];
        let mut retired = Retired::default();
        reconcile_node(&mut live, owner, next, node, &mut retired).unwrap();
        assert_eq!(children(&live, owner).last(), Some(&field));
        assert_eq!(children(&live, owner).len(), keys.len() + 1);
        assert_kept(&live, field);
    }
}

#[test]
fn it_is_not_matched_to_a_view_child_of_its_kind() {
    let (mut live, owner, field) = screen(&[]);
    let mut next = spare(&[]);
    let next_owner = children(&next, next.root())[0];
    next.push_text_field(next_owner, "new", "", "", false, false, None)
        .unwrap();
    run(&mut live, next);
    let now = children(&live, owner);
    assert_eq!(now.len(), 2);
    assert_ne!(now[0], field);
    assert_eq!(now[1], field);
    assert_kept(&live, field);
}

#[test]
fn it_stays_under_the_live_parent_and_beside_a_replaced_node() {
    // Under the parent whose children the view gives.
    let mut live = AppTree::new();
    run(&mut live, spare(&[]));
    let added = live.push_view(live.root(), "").unwrap();
    live.set_added_by_renderer(added);
    let owner = children(&live, live.root())[0];
    let mut next = spare(&[]);
    next.push_view(next.root(), "").unwrap();
    run(&mut live, next);
    let now = children(&live, live.root());
    assert_eq!((now[0], now.len(), now[2]), (owner, 3, added));

    // Beside the one node that is compared, and replaced.
    let mut next = AppTree::new();
    let node = next
        .push_custom(next.root(), "another", json!({}), "")
        .unwrap();
    let mut retired = Retired::default();
    reconcile_node(&mut live, owner, next, node, &mut retired).unwrap();
    let after = children(&live, live.root());
    assert_ne!(after[0], owner);
    assert_eq!(after[1..], now[1..]);
    assert!(live.is_added_by_renderer(added));
}

#[test]
fn text_it_takes_from_a_table_cell_is_refreshed() {
    let cell = |class: &str| {
        let mut tree = AppTree::new();
        let table = tree.push_table(tree.root(), "").unwrap();
        let section = tree
            .push_table_section(table, TableSectionKind::Body, "")
            .unwrap();
        let row = tree.push_table_row(section, "").unwrap();
        tree.push_table_cell(row, TableCellKind::Data, class)
            .unwrap();
        tree
    };
    let find = |tree: &AppTree| {
        let found = tree
            .nodes()
            .find(|node| matches!(node.kind, NodeKind::TableCell(_)));
        found.unwrap().id
    };
    let mut live = AppTree::new();
    run(&mut live, cell("text-xs"));
    let owner = find(&live);
    let text = live
        .push_text(owner, "added", TextVariant::Body, "")
        .unwrap();
    live.set_added_by_renderer(text);
    let small = live.get(text).unwrap().resolved.clone();
    run(&mut live, cell("text-lg"));
    assert_ne!(live.get(text).unwrap().resolved, small);
}

#[test]
fn a_cells_column_count_is_updated_in_place() {
    let cell = |col_span: u16| {
        let mut tree = AppTree::new();
        let table = tree.push_table(tree.root(), "").unwrap();
        let section = tree
            .push_table_section(table, TableSectionKind::Body, "")
            .unwrap();
        let row = tree.push_table_row(section, "").unwrap();
        let cell = tree.push_table_cell(row, TableCellKind::Data, "").unwrap();
        tree.set_table_cell_col_span(cell, col_span);
        tree
    };
    let found = |tree: &AppTree| {
        let found = tree.nodes().find_map(|node| match &node.kind {
            NodeKind::TableCell(props) => Some((node.id, props.col_span)),
            _ => None,
        });
        found.unwrap()
    };
    let mut live = AppTree::new();
    run(&mut live, cell(1));
    let (id, _) = found(&live);
    for (given, kept) in [(3, 3), (0, 1), (2000, 1000)] {
        let before = live.subtree_revision(live.root());
        run(&mut live, cell(given));
        assert_eq!(found(&live), (id, kept));
        assert_ne!(live.subtree_revision(live.root()), before, "{given}");
    }
}
