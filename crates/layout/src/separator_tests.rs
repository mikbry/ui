//! A `Separator` takes the width of its column or the height of its row, with
//! the boxes a browser gives for `width: 100%` and `align-self: stretch`.

use mikui_runtime::{AppTree, ButtonVariant, NodeId, NodeKind, ResolvedStyle, TextVariant};
use serde_json::json;

use super::authored_widths_tests::{custom, view, Boxes};
use super::*;

fn rule(tree: &mut AppTree, parent: NodeId, class: &str) -> NodeId {
    custom(tree, parent, "separator", class)
}

fn upright(tree: &mut AppTree, parent: NodeId, class: &str) -> NodeId {
    let props = json!({"orientation": "vertical"});
    tree.push_custom(parent, "separator", props, class).unwrap()
}

fn text(tree: &mut AppTree, parent: NodeId, content: &str) -> NodeId {
    tree.push_text(parent, content, TextVariant::Body, "")
        .unwrap()
}

/// x, y, width and height of each node, from its parent's corner.
fn boxes(tree: &AppTree, ids: &[NodeId]) -> Vec<[f32; 4]> {
    let layout = compute_layout(tree, Size::new(800.0, 600.0), &Boxes);
    ids.iter()
        .map(|&id| {
            let rect = layout.get(id).unwrap();
            let parent = tree.get(id).unwrap().parent.unwrap();
            let origin = layout.get(parent).map_or(Point::ZERO, |p| p.origin);
            [
                rect.origin.x - origin.x,
                rect.origin.y - origin.y,
                rect.size.width,
                rect.size.height,
            ]
        })
        .collect()
}

fn widths(tree: &AppTree, ids: &[NodeId]) -> Vec<f32> {
    boxes(tree, ids).iter().map(|b| b[2]).collect()
}

/// y and height.
fn spans(tree: &AppTree, ids: &[NodeId]) -> Vec<(f32, f32)> {
    boxes(tree, ids).iter().map(|b| (b[1], b[3])).collect()
}

#[test]
fn a_horizontal_one_spans_its_column() {
    for class in ["flex flex-col w-80", "flex flex-col w-80 items-center"] {
        let mut tree = AppTree::new();
        let root = tree.root();
        let column = view(&mut tree, root, class);
        let full = rule(&mut tree, column, "");
        let capped = rule(&mut tree, column, "max-w-20");
        let half = rule(&mut tree, column, "w-1/2");
        let own = rule(&mut tree, column, "w-10");
        assert_eq!(
            widths(&tree, &[full, capped, half, own]),
            [320.0, 80.0, 160.0, 40.0],
            "{class}"
        );
    }
}

#[test]
fn it_does_not_widen_a_parent_that_hugs_its_content() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let centered = view(&mut tree, root, "flex flex-col w-80 items-center");
    let hugging = view(&mut tree, centered, "flex flex-col");
    text(&mut tree, hugging, "ab");
    let full = rule(&mut tree, hugging, "");
    let half = rule(&mut tree, hugging, "w-1/2");
    assert_eq!(widths(&tree, &[hugging, full, half]), [16.0, 16.0, 8.0]);
}

#[test]
fn a_narrow_row_shrinks_the_others_and_not_the_separator() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let row = view(&mut tree, root, "flex w-80");
    let full = rule(&mut tree, row, "");
    let beside = view(&mut tree, row, "w-40");
    text(&mut tree, beside, "ab");
    assert_eq!(widths(&tree, &[full, beside]), [320.0, 16.0]);
}

#[test]
fn two_growing_ones_share_the_space_beside_a_text() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let row = view(&mut tree, root, "flex items-center w-40");
    let before = rule(&mut tree, row, "flex-1");
    let label = text(&mut tree, row, "abcd");
    let after = rule(&mut tree, row, "flex-1");
    assert_eq!(widths(&tree, &[before, label, after]), [64.0, 32.0, 64.0]);
}

#[test]
fn a_vertical_one_takes_the_height_of_its_row() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let fixed = view(&mut tree, root, "flex h-5 items-center w-80");
    text(&mut tree, fixed, "ab");
    let in_fixed = upright(&mut tree, fixed, "");

    let centered = view(&mut tree, root, "flex items-center w-80");
    let label = text(&mut tree, centered, "ab");
    view(&mut tree, centered, "w-4 h-10");
    let in_centered = upright(&mut tree, centered, "");

    let stretched = view(&mut tree, root, "flex w-80");
    view(&mut tree, stretched, "w-4 h-10");
    let in_stretched = upright(&mut tree, stretched, "");

    assert_eq!(
        spans(&tree, &[in_fixed, in_centered, label, in_stretched]),
        [(0.0, 20.0), (0.0, 40.0), (10.0, 20.0), (0.0, 40.0)]
    );
    let rows = spans(&tree, &[fixed, centered]);
    assert_eq!((rows[0].1, rows[1].1), (20.0, 40.0));
}

#[test]
fn each_wrapped_line_has_its_own_height() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let row = view(&mut tree, root, "flex flex-wrap w-40");
    view(&mut tree, row, "w-30 h-8");
    let first = upright(&mut tree, row, "");
    view(&mut tree, row, "w-30 h-4");
    let second = upright(&mut tree, row, "");
    assert_eq!(spans(&tree, &[first, second]), [(0.0, 32.0), (32.0, 16.0)]);
}

#[test]
fn a_vertical_one_keeps_its_own_height() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let row = view(&mut tree, root, "flex h-10 items-center w-80");
    let classed = upright(&mut tree, row, "h-4");
    let props = json!({"orientation": "vertical", "height": 12.0});
    let numeric = tree.push_custom(row, "separator", props, "").unwrap();
    let column = view(&mut tree, root, "flex flex-col w-80");
    let props = json!({"width": 40.0});
    let narrow = tree.push_custom(column, "separator", props, "").unwrap();
    assert_eq!(
        spans(&tree, &[classed, numeric]),
        [(0.0, 16.0), (0.0, 12.0)]
    );
    assert_eq!(widths(&tree, &[narrow]), [40.0]);
}

#[test]
fn a_column_gives_a_vertical_one_no_height() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let auto = view(&mut tree, root, "flex flex-col w-80");
    text(&mut tree, auto, "ab");
    let flat = upright(&mut tree, auto, "");
    let definite = view(&mut tree, root, "flex flex-col w-80 h-40");
    let tall = upright(&mut tree, definite, "");
    let bare = upright(&mut tree, root, "");
    assert_eq!(spans(&tree, &[flat, tall]), [(20.0, 0.0), (0.0, 0.0)]);
    assert_eq!(spans(&tree, &[auto])[0].1, 20.0);
    assert_eq!(spans(&tree, &[bare])[0].1, 0.0);
}

#[test]
fn a_vertical_one_follows_the_final_height_of_its_row() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let outer = view(&mut tree, root, "flex h-10 w-80");
    let nested = view(&mut tree, outer, "flex");
    let stretched = upright(&mut tree, nested, "");
    let capped_row = view(&mut tree, root, "flex h-40 max-h-10 w-80");
    let in_row = upright(&mut tree, capped_row, "");
    let capped_column = view(&mut tree, root, "flex flex-col h-40 max-h-10 w-80");
    let in_column = upright(&mut tree, capped_column, "");
    assert_eq!(
        spans(&tree, &[stretched, in_row, in_column]),
        [(0.0, 40.0), (0.0, 40.0), (0.0, 0.0)]
    );
}

#[test]
fn a_vertical_one_is_as_high_as_a_row_of_equal_columns() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let row = view(&mut tree, root, "flex w-80");
    tree.set_presentation(
        row,
        mikui_runtime::view_geometry::ViewGeometry {
            equal_children: true,
            ..Default::default()
        },
    );
    let between = upright(&mut tree, row, "");
    view(&mut tree, row, "h-10");
    assert_eq!(spans(&tree, &[row, between]), [(0.0, 40.0); 2]);
}

#[test]
fn a_growing_vertical_one_leaves_room_in_its_column() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let column = view(&mut tree, root, "flex flex-col h-20 w-80");
    let growing = upright(&mut tree, column, "flex-1");
    let below = view(&mut tree, column, "h-5");
    assert_eq!(spans(&tree, &[growing, below]), [(0.0, 60.0), (60.0, 20.0)]);
}

#[test]
fn a_button_group_keeps_its_boxes() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let mut found = Vec::new();
    for (axis, vertical) in [("flex", true), ("flex flex-col", false)] {
        let row = view(&mut tree, root, "flex items-center w-100");
        let group = view(&mut tree, row, axis);
        let NodeKind::View(props) = &mut tree.get_mut(group).unwrap().kind else {
            unreachable!()
        };
        props.button_group = Some("Edit".into());
        let first = tree
            .push_button(group, "a", ButtonVariant::Primary, "", None)
            .unwrap();
        let between = if vertical {
            upright(&mut tree, group, "")
        } else {
            rule(&mut tree, group, "")
        };
        tree.push_button(group, "b", ButtonVariant::Primary, "", None)
            .unwrap();
        let beside = view(&mut tree, row, "w-4");
        found.extend([group, first, between, beside]);
    }
    assert_eq!(
        boxes(&tree, &found),
        [
            [0.0, 0.0, 81.0, 36.0],
            [0.0, 0.0, 40.0, 36.0],
            [40.0, 0.0, 1.0, 36.0],
            [81.0, 18.0, 16.0, 0.0],
            [0.0, 0.0, 40.0, 88.0],
            [0.0, 0.0, 40.0, 36.0],
            [0.0, 36.0, 40.0, 16.0],
            [40.0, 44.0, 16.0, 0.0],
        ]
    );
}

/// A separator that a renderer replaced with a box of its own with padding.
struct Replaced;

impl LeafMeasure for Replaced {
    fn measure_text(
        &self,
        content: &str,
        variant: TextVariant,
        style: &ResolvedStyle,
        width: Option<f32>,
    ) -> Measured {
        Boxes.measure_text(content, variant, style, width)
    }

    fn measure_button(
        &self,
        label: &str,
        variant: ButtonVariant,
        style: &ResolvedStyle,
        width: Option<f32>,
    ) -> Measured {
        Boxes.measure_button(label, variant, style, width)
    }

    fn measure_text_field(
        &self,
        value: &str,
        placeholder: &str,
        style: &ResolvedStyle,
        width: Option<f32>,
    ) -> Measured {
        Boxes.measure_text_field(value, placeholder, style, width)
    }

    fn measure_custom(
        &self,
        kind: &str,
        props: &serde_json::Value,
        style: &ResolvedStyle,
        width: Option<f32>,
    ) -> Measured {
        Boxes.measure_custom(kind, props, style, width)
    }

    fn custom_container_insets(&self, node: &mikui_runtime::Node) -> Option<Insets> {
        matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == "separator")
            .then_some(Insets {
                left: 4.0,
                top: 4.0,
                right: 4.0,
                bottom: 4.0,
            })
    }
}

#[test]
fn a_replaced_one_with_insets_keeps_its_own_box() {
    let mut tree = AppTree::new();
    let root = tree.root();
    // A centred row, where only `height: 100%` would give it the row's height.
    let row = view(&mut tree, root, "flex items-center w-80");
    view(&mut tree, row, "h-10");
    let replaced = upright(&mut tree, row, "");
    let layout = compute_layout(&tree, Size::new(800.0, 600.0), &Replaced);
    assert_eq!(layout.get(replaced).unwrap().size.height, 8.0);
}

/// y and height of each of `ids`, then the height of their parent.
fn capped(tree: &AppTree, parent: NodeId, ids: &[NodeId]) -> (Vec<(f32, f32)>, f32) {
    (spans(tree, ids), spans(tree, &[parent])[0].1)
}

/// The separator of a row, after the box beside it if there is one.
fn in_a_row(class: &str, beside: Option<&str>, sep: &str) -> (Vec<(f32, f32)>, f32) {
    let mut tree = AppTree::new();
    let root = tree.root();
    let row = view(&mut tree, root, class);
    let beside = beside.map(|class| view(&mut tree, row, class));
    let mut ids = vec![upright(&mut tree, row, sep)];
    ids.extend(beside);
    capped(&tree, row, &ids)
}

/// The separator of a column, then the 20 px box after it.
fn in_a_column(class: &str, sep: &str) -> (Vec<(f32, f32)>, f32) {
    let mut tree = AppTree::new();
    let root = tree.root();
    let column = view(&mut tree, root, class);
    let sep = upright(&mut tree, column, sep);
    let next = view(&mut tree, column, "h-5");
    capped(&tree, column, &[sep, next])
}

#[test]
fn its_own_cap_holds_in_a_row_of_definite_height() {
    assert_eq!(
        in_a_row("flex h-10 items-center w-80", None, "max-h-4"),
        (vec![(0.0, 16.0)], 40.0)
    );
    assert_eq!(
        in_a_row("flex h-10 w-80", None, "max-h-4"),
        (vec![(0.0, 16.0)], 40.0)
    );
}

#[test]
fn its_own_cap_holds_in_a_row_of_automatic_height() {
    assert_eq!(
        in_a_row("flex items-center w-80", Some("w-4 h-10"), "max-h-4"),
        (vec![(0.0, 16.0), (0.0, 40.0)], 40.0)
    );
    assert_eq!(
        in_a_row("flex w-80", Some("w-4 h-10"), "max-h-4"),
        (vec![(0.0, 16.0), (0.0, 40.0)], 40.0)
    );
}

#[test]
fn its_own_cap_limits_an_authored_height() {
    assert_eq!(
        in_a_row("flex items-center w-80", Some("w-4 h-10"), "h-4 max-h-2"),
        (vec![(0.0, 8.0), (0.0, 40.0)], 40.0)
    );

    let mut tree = AppTree::new();
    let root = tree.root();
    let row = view(&mut tree, root, "flex h-10 items-center w-80");
    let props = json!({"orientation": "vertical", "height": 32.0});
    let numeric = tree
        .push_custom(row, "separator", props, "max-h-4")
        .unwrap();
    assert_eq!(capped(&tree, row, &[numeric]), (vec![(0.0, 16.0)], 40.0));
}

#[test]
fn its_own_cap_holds_in_a_column() {
    // Only a growing one has a height there.
    for (sep, height) in [("max-h-4", 0.0), ("flex-1 max-h-4", 16.0)] {
        assert_eq!(
            in_a_column("flex flex-col h-40 w-80", sep),
            (vec![(0.0, height), (height, 20.0)], 160.0),
            "{sep}"
        );
    }
}

#[test]
fn the_cap_of_a_column_is_applied_before_its_children_are_placed() {
    let class = "flex flex-col h-40 max-h-10 w-80";
    assert_eq!(
        in_a_column(class, ""),
        (vec![(0.0, 0.0), (0.0, 20.0)], 40.0)
    );
    assert_eq!(
        in_a_column(class, "flex-1"),
        (vec![(0.0, 20.0), (20.0, 20.0)], 40.0)
    );
    assert_eq!(
        in_a_column("flex flex-col h-40 max-h-10 p-2 w-80", ""),
        (vec![(8.0, 0.0), (8.0, 20.0)], 40.0)
    );
}

#[test]
fn the_cap_of_a_row_is_applied_before_its_children_are_placed() {
    for (class, sep, expected) in [
        (
            "flex flex-wrap h-40 max-h-10 w-80",
            "",
            [(0.0, 40.0), (0.0, 20.0)],
        ),
        (
            "flex flex-wrap items-center h-40 max-h-10 w-80",
            "",
            [(0.0, 40.0), (10.0, 20.0)],
        ),
        (
            "flex flex-wrap items-center h-40 max-h-10 w-80",
            "max-h-4",
            [(0.0, 16.0), (10.0, 20.0)],
        ),
        (
            "flex items-center h-40 max-h-10 w-80",
            "",
            [(0.0, 40.0), (10.0, 20.0)],
        ),
    ] {
        assert_eq!(
            in_a_row(class, Some("w-4 h-5"), sep),
            (expected.to_vec(), 40.0),
            "{class} {sep}"
        );
    }
}

#[test]
fn a_row_of_automatic_height_with_a_cap_gives_its_separator_no_more() {
    for class in ["flex flex-wrap max-h-10 w-80", "flex max-h-10 w-80"] {
        assert_eq!(
            in_a_row(class, Some("w-4 h-40"), ""),
            (vec![(0.0, 40.0), (0.0, 160.0)], 40.0),
            "{class}"
        );
    }
}

#[test]
fn its_own_cap_holds_in_a_row_stretched_by_its_parent() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let outer = view(&mut tree, root, "flex h-10 w-80");
    let row = view(&mut tree, outer, "flex items-center");
    let sep = upright(&mut tree, row, "max-h-4");
    assert_eq!(capped(&tree, row, &[sep]), (vec![(0.0, 16.0)], 40.0));
}

#[test]
fn its_own_cap_holds_in_a_row_that_learns_its_height_late() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let row = view(&mut tree, root, "flex items-center w-80");
    tree.set_presentation(
        row,
        mikui_runtime::view_geometry::ViewGeometry {
            equal_children: true,
            ..Default::default()
        },
    );
    let sep = upright(&mut tree, row, "max-h-4");
    view(&mut tree, row, "h-10");
    assert_eq!(capped(&tree, row, &[sep]), (vec![(0.0, 16.0)], 40.0));
}

#[test]
fn its_own_cap_holds_in_a_button_group() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let group = view(&mut tree, root, "flex");
    let NodeKind::View(props) = &mut tree.get_mut(group).unwrap().kind else {
        unreachable!()
    };
    props.button_group = Some("Edit".into());
    tree.push_button(group, "a", ButtonVariant::Primary, "", None)
        .unwrap();
    let sep = upright(&mut tree, group, "max-h-4");
    assert_eq!(capped(&tree, group, &[sep]), (vec![(0.0, 16.0)], 36.0));
}
