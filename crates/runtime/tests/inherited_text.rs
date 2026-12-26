//! What plain text takes from the nodes around it, as CSS inheritance does.

use mikui_runtime::reconcile::{reconcile, reconcile_node};
use mikui_runtime::style::{Leading, TextSize};
use mikui_runtime::tree::Retired;
use mikui_runtime::{
    AppTree, NodeId, ResolvedStyle, StyleClass, TableCellKind, TableSectionKind, TextVariant,
    WindowedRows,
};
use std::num::NonZeroU32;

fn text(tree: &mut AppTree, parent: NodeId, class: &str) -> NodeId {
    tree.push_text(parent, "a", TextVariant::Body, class)
        .unwrap()
}

fn view(tree: &mut AppTree, parent: NodeId, class: &str) -> NodeId {
    tree.push_view(parent, class).unwrap()
}

/// A View directly under the root.
fn top(tree: &mut AppTree, class: &str) -> NodeId {
    view(tree, tree.root(), class)
}

fn style(tree: &AppTree, id: NodeId) -> &ResolvedStyle {
    &tree.get(id).unwrap().resolved
}

fn typed(tree: &AppTree, id: NodeId) -> (Option<TextSize>, Option<Leading>) {
    (style(tree, id).text_size, style(tree, id).leading_variant())
}

fn own(class: &str) -> ResolvedStyle {
    StyleClass::from_str(class).parse().unwrap()
}

/// A table with one cell, and the cell.
fn cell(tree: &mut AppTree, parent: NodeId, class: &str) -> NodeId {
    let table = tree.push_table(parent, class).unwrap();
    let body = tree
        .push_table_section(table, TableSectionKind::Body, "")
        .unwrap();
    let row = tree.push_table_row(body, "").unwrap();
    tree.push_table_cell(row, TableCellKind::Data, "").unwrap()
}

#[test]
fn only_body_text_inherits() {
    let mut tree = AppTree::new();
    let outer = top(&mut tree, "text-sm leading-none");
    let body = text(&mut tree, outer, "");
    assert_eq!(
        typed(&tree, body),
        (Some(TextSize::Sm), Some(Leading::None))
    );
    for variant in [
        TextVariant::Heading1,
        TextVariant::Heading2,
        TextVariant::Heading3,
        TextVariant::Heading4,
        TextVariant::Caption,
        TextVariant::Label,
        TextVariant::Code,
    ] {
        let id = tree.push_text(outer, "a", variant, "").unwrap();
        assert_eq!(style(&tree, id), &own(""), "{variant:?}");
    }
}

#[test]
fn the_nearest_size_wins_through_containers() {
    let mut tree = AppTree::new();
    let outer = top(&mut tree, "text-lg");
    let card = tree.push_card(outer, "").unwrap();
    let area = tree.push_scroll_area(card, "").unwrap();
    let inner = view(&mut tree, area, "text-xs");
    let far = text(&mut tree, area, "");
    let near = text(&mut tree, inner, "");
    let sized_card = tree.push_card(inner, "text-xl").unwrap();
    let in_card = text(&mut tree, sized_card, "");
    let sized_area = tree.push_scroll_area(inner, "text-2xl").unwrap();
    let in_area = text(&mut tree, sized_area, "");
    assert_eq!(typed(&tree, far), (Some(TextSize::Lg), None));
    assert_eq!(typed(&tree, near), (Some(TextSize::Xs), None));
    assert_eq!(typed(&tree, in_card), (Some(TextSize::Xl), None));
    assert_eq!(typed(&tree, in_area), (Some(TextSize::Xl2), None));
}

#[test]
fn a_custom_node_passes_nothing_on() {
    let mut tree = AppTree::new();
    let outer = top(&mut tree, "text-sm leading-none");
    let custom = tree
        .push_custom(outer, "x", serde_json::Value::Null, "text-lg")
        .unwrap();
    let direct = text(&mut tree, custom, "");
    let leaded = view(&mut tree, custom, "leading-tight");
    let below = text(&mut tree, leaded, "");
    assert_eq!(style(&tree, direct), &own(""));
    assert_eq!(typed(&tree, below), (None, Some(Leading::Tight)));
}

#[test]
fn text_nested_in_a_cell_takes_the_table_size() {
    let mut tree = AppTree::new();
    let outer = top(&mut tree, "text-xl leading-none");
    let plain = cell(&mut tree, outer, "");
    let inner = view(&mut tree, plain, "");
    let nested = text(&mut tree, inner, "");
    let xs = cell(&mut tree, outer, "text-xs");
    let inner = view(&mut tree, xs, "");
    let small = text(&mut tree, inner, "");
    let sized = view(&mut tree, xs, "text-lg");
    let large = text(&mut tree, sized, "");
    // What is around a table stops at it.
    assert_eq!(typed(&tree, nested), (Some(TextSize::Sm), None));
    assert_eq!(typed(&tree, small), (Some(TextSize::Xs), None));
    assert_eq!(typed(&tree, large), (Some(TextSize::Lg), None));
}

#[test]
fn a_nearer_size_hides_a_leading_and_a_text_keeps_its_own() {
    let mut tree = AppTree::new();
    let outer = top(&mut tree, "leading-none");
    let inner = view(&mut tree, outer, "text-sm");
    let hidden = text(&mut tree, inner, "");
    let sized = text(&mut tree, outer, "text-xl");
    let outer = top(&mut tree, "text-sm leading-none");
    let leaded = text(&mut tree, outer, "leading-tight");
    let own_size = text(&mut tree, outer, "text-lg");
    assert_eq!(typed(&tree, hidden), (Some(TextSize::Sm), None));
    assert_eq!(style(&tree, sized), &own("text-xl"));
    assert_eq!(
        typed(&tree, leaded),
        (Some(TextSize::Sm), Some(Leading::Tight))
    );
    assert_eq!(style(&tree, own_size), &own("text-lg"));
}

#[test]
fn a_leading_alone_is_passed_on_and_nothing_else_changes_a_style() {
    let mut tree = AppTree::new();
    let outer = top(&mut tree, "leading-relaxed");
    let inner = view(&mut tree, outer, "");
    let leaded = text(&mut tree, inner, "");
    let bare = top(&mut tree, "flex gap-2 font-bold");
    let untouched = text(&mut tree, bare, "font-medium");
    assert_eq!(typed(&tree, leaded), (None, Some(Leading::Relaxed)));
    assert_eq!(style(&tree, untouched), &own("font-medium"));
}

#[test]
fn a_later_class_change_reaches_the_text_below() {
    let mut tree = AppTree::new();
    let outer = top(&mut tree, "");
    let middle = view(&mut tree, outer, "");
    let plain = text(&mut tree, middle, "");
    let own_size = text(&mut tree, middle, "text-lg");
    let sized = view(&mut tree, outer, "text-xl");
    let shielded = text(&mut tree, sized, "");
    let revision = |tree: &AppTree, id| tree.subtree_revision(id).unwrap();
    let kept = [own_size, shielded].map(|id| revision(&tree, id));
    let before = revision(&tree, plain);

    tree.set_class(outer, "text-sm").unwrap();
    assert_eq!(typed(&tree, plain), (Some(TextSize::Sm), None));
    assert!(revision(&tree, plain) > before);
    assert_eq!(revision(&tree, middle), revision(&tree, plain));
    assert_eq!([own_size, shielded].map(|id| revision(&tree, id)), kept);

    // A class that leaves size and leading alone touches no text.
    let before = revision(&tree, plain);
    tree.set_class(outer, "text-sm gap-2").unwrap();
    assert_eq!(revision(&tree, plain), before);

    tree.set_class(middle, "text-xs").unwrap();
    assert_eq!(typed(&tree, plain), (Some(TextSize::Xs), None));
    tree.set_class(middle, "leading-none").unwrap();
    assert_eq!(
        typed(&tree, plain),
        (Some(TextSize::Sm), Some(Leading::None))
    );
    tree.set_class(middle, "").unwrap();
    tree.set_class(outer, "").unwrap();
    assert_eq!(style(&tree, plain), &own(""));
}

#[test]
fn a_change_around_a_text_keeps_what_the_host_set_on_it() {
    let mut tree = AppTree::new();
    let outer = top(&mut tree, "");
    let inner = text(&mut tree, outer, "");
    tree.get_mut(inner).unwrap().resolved.font_bold = true;
    tree.set_class(outer, "text-lg").unwrap();
    assert_eq!(style(&tree, inner).text_size, Some(TextSize::Lg));
    assert!(style(&tree, inner).font_bold);
}

#[test]
fn a_new_variant_takes_or_drops_what_is_around_it() {
    let mut tree = AppTree::new();
    let outer = top(&mut tree, "text-sm");
    let id = tree
        .push_text(outer, "a", TextVariant::Caption, "")
        .unwrap();
    tree.set_text_props(id, "a", TextVariant::Body);
    assert_eq!(typed(&tree, id), (Some(TextSize::Sm), None));
    tree.set_text_props(id, "a", TextVariant::Label);
    assert_eq!(style(&tree, id), &own(""));
}

#[test]
fn a_deep_tree_is_refreshed_without_recursion() {
    let mut tree = AppTree::new();
    let top = top(&mut tree, "");
    let mut at = top;
    for _ in 0..3_000 {
        at = view(&mut tree, at, "");
    }
    let id = text(&mut tree, at, "");
    tree.set_class(top, "text-sm").unwrap();
    assert_eq!(typed(&tree, id), (Some(TextSize::Sm), None));
}

#[test]
fn a_compared_view_follows_the_classes_around_it() {
    let build = |class: &str| {
        let mut tree = AppTree::new();
        let outer = top(&mut tree, class);
        let inner = view(&mut tree, outer, "");
        text(&mut tree, inner, "");
        tree
    };
    let mut live = build("");
    let outer = live.get(live.root()).unwrap().children[0];
    let inner = live.get(outer).unwrap().children[0];
    let id = live.get(inner).unwrap().children[0];
    for (class, size) in [("text-sm", Some(TextSize::Sm)), ("", None)] {
        let spare = build(class);
        let (root, spare_root) = (live.root(), spare.root());
        reconcile(&mut live, root, spare, spare_root, &mut Retired::default()).unwrap();
        assert_eq!(typed(&live, id), (size, None), "{class}");
    }

    // One part of the view built again, under a parent it does not know.
    live.set_class(outer, "text-lg").unwrap();
    let mut spare = AppTree::new();
    let again = top(&mut spare, "");
    text(&mut spare, again, "");
    text(&mut spare, again, "");
    reconcile_node(&mut live, inner, spare, again, &mut Retired::default()).unwrap();
    for &id in &live.get(inner).unwrap().children {
        assert_eq!(typed(&live, id), (Some(TextSize::Lg), None));
    }
}

#[test]
fn a_windowed_row_kept_aside_follows_the_area() {
    let mut tree = AppTree::new();
    let area = tree.push_scroll_area(tree.root(), "").unwrap();
    let spec = WindowedRows {
        count: 4,
        row_height: NonZeroU32::new(24).unwrap(),
    };
    assert!(tree.install_windowed_rows(area, spec, |tree, row, _| {
        tree.push_text(row, "a", TextVariant::Body, "")?;
        Ok(())
    }));
    tree.sync_windowed_rows(area, 0..1).unwrap();
    let row = tree.mounted_windowed_rows(area)[0].1;
    let id = tree.get(row).unwrap().children[0];
    tree.retain_windowed_rows(area);
    tree.sync_windowed_rows(area, 2..3).unwrap();
    tree.set_class(area, "text-sm").unwrap();
    let new_row = tree.mounted_windowed_rows(area)[0].1;
    let new = tree.get(new_row).unwrap().children[0];
    for id in [id, new] {
        assert_eq!(typed(&tree, id), (Some(TextSize::Sm), None));
    }
}
