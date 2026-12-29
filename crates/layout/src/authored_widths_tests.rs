//! `w-full`, `w-a/b`, named `max-w-*` and `aspect-video`, with the boxes a
//! browser gives for the same classes.

use mikui_runtime::{AppTree, ButtonVariant, Direction, NodeId, ResolvedStyle, TextVariant};

use super::*;

/// Custom leaves measure as a skeleton does: authored sizes, else 100 x 16.
/// A vertical separator is 1 px thick, as every backend draws it.
pub(crate) struct Boxes;

impl LeafMeasure for Boxes {
    fn measure_text(
        &self,
        content: &str,
        _: TextVariant,
        _: &ResolvedStyle,
        _: Option<f32>,
    ) -> Measured {
        Measured::new(content.len() as f32 * 8.0, 20.0)
    }

    fn measure_button(
        &self,
        label: &str,
        _: ButtonVariant,
        _: &ResolvedStyle,
        _: Option<f32>,
    ) -> Measured {
        Measured::new(label.len() as f32 * 8.0 + 32.0, 36.0)
    }

    fn measure_text_field(
        &self,
        _: &str,
        _: &str,
        _: &ResolvedStyle,
        width: Option<f32>,
    ) -> Measured {
        Measured::new(width.unwrap_or(64.0), 28.0)
    }

    fn measure_custom(
        &self,
        _: &str,
        props: &serde_json::Value,
        style: &ResolvedStyle,
        _: Option<f32>,
    ) -> Measured {
        let own = props["width"]
            .as_f64()
            .map(|w| w as f32)
            .or_else(|| explicit_width_px(style));
        let upright = props["orientation"] == "vertical";
        let width = own.unwrap_or(if upright { 1.0 } else { 100.0 });
        let height =
            explicit_height_px(style).or_else(|| props["height"].as_f64().map(|h| h as f32));
        Measured::new(width, height.unwrap_or(16.0))
    }
}

pub(crate) fn view(tree: &mut AppTree, parent: NodeId, class: &str) -> NodeId {
    tree.push_view(parent, class).unwrap()
}

pub(crate) fn custom(tree: &mut AppTree, parent: NodeId, kind: &str, class: &str) -> NodeId {
    tree.push_custom(parent, kind, serde_json::json!({}), class)
        .unwrap()
}

fn bar(tree: &mut AppTree, parent: NodeId, class: &str) -> NodeId {
    custom(tree, parent, "skeleton", class)
}

fn rects(tree: &AppTree, width: f32, ids: &[NodeId]) -> Vec<(f32, f32, f32)> {
    let layout = compute_layout(tree, Size::new(width, 600.0), &Boxes);
    ids.iter()
        .map(|&id| {
            let rect = layout.get(id).unwrap();
            (rect.origin.x, rect.size.width, rect.size.height)
        })
        .collect()
}

fn widths(tree: &AppTree, width: f32, ids: &[NodeId]) -> Vec<f32> {
    rects(tree, width, ids)
        .iter()
        .map(|rect| rect.1.round())
        .collect()
}

#[test]
fn named_caps_hold_in_a_wide_parent_and_yield_in_a_narrow_one() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let boxed = view(&mut tree, root, "max-w-xs");
    let slider = custom(&mut tree, root, "slider", "w-full max-w-xs");
    let fixed = bar(&mut tree, root, "w-96 max-w-xs");
    assert_eq!(widths(&tree, 800.0, &[boxed, slider, fixed]), [320.0; 3]);
    assert_eq!(widths(&tree, 200.0, &[boxed, slider]), [200.0; 2]);
}

#[test]
fn a_share_is_of_the_parent_under_centering_and_stretch() {
    for class in ["flex flex-col w-80", "flex flex-col w-80 items-center"] {
        let mut tree = AppTree::new();
        let root = tree.root();
        let column = view(&mut tree, root, class);
        let half = view(&mut tree, column, "w-1/2");
        let third = bar(&mut tree, column, "w-2/3");
        let full = bar(&mut tree, column, "w-full");
        let capped = bar(&mut tree, column, "w-3/4 max-w-20");
        assert_eq!(
            widths(&tree, 800.0, &[half, third, full, capped]),
            [160.0, 213.0, 320.0, 80.0],
            "{class}"
        );
    }
}

#[test]
fn a_nested_share_is_taken_once_per_level() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let outer = view(&mut tree, root, "w-96");
    let middle = view(&mut tree, outer, "w-2/3");
    let row = view(&mut tree, middle, "flex");
    let inner = view(&mut tree, row, "w-1/2");
    let leaf = bar(&mut tree, inner, "w-1/2");
    assert_eq!(
        widths(&tree, 800.0, &[middle, inner, leaf]),
        [256.0, 128.0, 64.0]
    );
}

#[test]
fn a_row_resolves_shares_against_its_own_width() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let row = view(&mut tree, root, "flex gap-4 w-80");
    let third = view(&mut tree, row, "w-1/3");
    let leaf = bar(&mut tree, row, "w-1/4");
    assert_eq!(
        rects(&tree, 800.0, &[third, leaf])
            .iter()
            .map(|r| (r.0.round(), r.1.round()))
            .collect::<Vec<_>>(),
        [(0.0, 107.0), (123.0, 80.0)]
    );

    // A full-width leaf gives way to its siblings.
    let full_row = view(&mut tree, root, "flex gap-4 w-80");
    let full = bar(&mut tree, full_row, "w-full");
    let fixed = view(&mut tree, full_row, "w-24 shrink-0");
    assert_eq!(widths(&tree, 800.0, &[full, fixed]), [208.0, 96.0]);

    let wrap = view(&mut tree, root, "flex flex-wrap w-25");
    let thirds: Vec<NodeId> = (0..3).map(|_| view(&mut tree, wrap, "w-1/3 h-4")).collect();
    let layout = compute_layout(&tree, Size::new(800.0, 600.0), &Boxes);
    let tops: Vec<f32> = thirds
        .iter()
        .map(|&id| layout.get(id).unwrap().origin.y)
        .collect();
    assert_eq!(tops, [tops[0]; 3]);
}

#[test]
fn a_growing_leaf_takes_the_space_left_and_starts_from_nothing() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let row = view(&mut tree, root, "flex gap-4");
    let grown = bar(&mut tree, row, "flex-1");
    let fixed = view(&mut tree, row, "w-24 shrink-0");
    assert_eq!(widths(&tree, 320.0, &[grown, fixed]), [208.0, 96.0]);
    // Narrower than the default width plus the sibling: no overflow.
    assert_eq!(rects(&tree, 120.0, &[grown, fixed])[0].1, 8.0);
    assert_eq!(rects(&tree, 120.0, &[grown, fixed])[1].0, 24.0);
}

#[test]
fn leaves_without_these_classes_keep_their_measured_width() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let column = view(&mut tree, root, "flex flex-col w-80");
    let plain = custom(&mut tree, column, "badge", "");
    let tall = custom(&mut tree, column, "widget", "flex-1");
    // Its painter draws at its own width.
    let toggle = custom(&mut tree, column, "toggle", "w-full");
    let row = view(&mut tree, root, "flex w-80");
    let beside = custom(&mut tree, row, "badge", "");
    let asked = custom(&mut tree, column, "widget", "w-full");
    // Only the Nova badge's painter fills the box it is given.
    let badge = custom(&mut tree, column, "badge", "w-full");
    let nova = tree
        .push_custom(column, "badge", serde_json::json!({"nova": true}), "w-full")
        .unwrap();
    assert_eq!(
        widths(
            &tree,
            800.0,
            &[plain, tall, toggle, beside, asked, badge, nova]
        ),
        [100.0, 100.0, 100.0, 100.0, 320.0, 100.0, 320.0]
    );
}

#[test]
fn a_part_width_button_takes_its_share() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let column = view(&mut tree, root, "flex flex-col w-80 items-center");
    let button = tree
        .push_button(column, "ok", ButtonVariant::Primary, "w-1/2", None)
        .unwrap();
    assert_eq!(widths(&tree, 800.0, &[button]), [160.0]);
}

#[test]
fn aspect_video_follows_the_final_width() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let column = view(&mut tree, root, "flex flex-col w-80 items-center");
    let leaf = bar(&mut tree, column, "w-full aspect-video");
    let empty = view(&mut tree, column, "w-full aspect-video");
    let short = view(
        &mut tree,
        column,
        "w-full aspect-video flex flex-col justify-center",
    );
    let child = view(&mut tree, short, "h-5");
    let tall = view(&mut tree, column, "w-full aspect-video");
    view(&mut tree, tall, "h-60");
    let fixed = view(&mut tree, column, "w-full h-10 aspect-video");
    let heights: Vec<f32> = rects(&tree, 800.0, &[leaf, empty, short, tall, fixed])
        .iter()
        .map(|rect| rect.2)
        .collect();
    assert_eq!(heights, [180.0, 180.0, 180.0, 240.0, 40.0]);
    let layout = compute_layout(&tree, Size::new(800.0, 600.0), &Boxes);
    let centered = layout.get(child).unwrap().origin.y - layout.get(short).unwrap().origin.y;
    assert_eq!(centered, 80.0);
}

#[test]
fn a_capped_box_mirrors_in_a_right_to_left_parent() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let column = view(&mut tree, root, "flex flex-col w-96");
    tree.set_direction(column, Some(Direction::Rtl));
    let capped = view(&mut tree, column, "max-w-xs h-4");
    let half = bar(&mut tree, column, "w-1/2");
    assert_eq!(
        rects(&tree, 800.0, &[capped, half]),
        [(64.0, 320.0, 16.0), (192.0, 192.0, 16.0)]
    );
}

fn sized_bar(tree: &mut AppTree, parent: NodeId, class: &str) -> NodeId {
    tree.push_custom(
        parent,
        "skeleton",
        serde_json::json!({"width": 96.0}),
        class,
    )
    .unwrap()
}

#[test]
fn a_row_slot_is_the_width_of_the_box_in_it() {
    let mut tree = AppTree::new();
    let root = tree.root();
    for kind in ["toggle", "skeleton"] {
        let row = view(&mut tree, root, "flex w-80");
        let first = if kind == "skeleton" {
            sized_bar(&mut tree, row, "w-1/4")
        } else {
            custom(&mut tree, row, kind, "w-1/2")
        };
        let next = view(&mut tree, row, "w-4");
        let measured = if kind == "skeleton" { 96.0 } else { 100.0 };
        let found = rects(&tree, 800.0, &[first, next]);
        assert_eq!((found[0].1, found[1].0), (measured, measured), "{kind}");
    }
}

#[test]
fn a_growing_video_box_takes_the_height_it_grew_to() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let column = view(&mut tree, root, "flex flex-col w-80 h-100");
    let leaf = bar(&mut tree, column, "flex-1 aspect-video");
    assert_eq!(rects(&tree, 800.0, &[leaf])[0].2, 400.0);
}

#[test]
fn text_takes_its_share_in_a_column_and_in_a_row() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let column = view(&mut tree, root, "flex flex-col w-80 items-center");
    let below = tree
        .push_text(column, "ab", TextVariant::Body, "w-1/2")
        .unwrap();
    let row = view(&mut tree, root, "flex w-80");
    let beside = tree
        .push_text(row, "ab", TextVariant::Body, "w-1/4")
        .unwrap();
    let next = view(&mut tree, row, "w-4");
    let found = rects(&tree, 800.0, &[below, beside, next]);
    assert_eq!((found[0].0, found[0].1), (80.0, 160.0));
    assert_eq!((found[1].1, found[2].0), (80.0, 80.0));
}

#[test]
fn an_authored_width_is_not_a_growing_skeletons_basis() {
    let mut tree = AppTree::new();
    let root = tree.root();
    // Sized by its content, the row still reserves the authored 96 px.
    let centered = view(&mut tree, root, "flex flex-col w-80 items-center");
    let hugging = view(&mut tree, centered, "flex");
    let only = sized_bar(&mut tree, hugging, "flex-1");
    assert_eq!(widths(&tree, 800.0, &[hugging, only]), [96.0, 96.0]);

    // With space to share, it starts from nothing.
    let row = view(&mut tree, root, "flex w-80");
    let authored = sized_bar(&mut tree, row, "flex-1");
    let other = view(&mut tree, row, "flex-1");
    assert_eq!(widths(&tree, 800.0, &[authored, other]), [160.0, 160.0]);

    // Growing is along the column, so the inline width stays.
    let column = view(&mut tree, root, "flex flex-col w-80 items-center");
    let kept = sized_bar(&mut tree, column, "flex-1 w-full");
    assert_eq!(widths(&tree, 800.0, &[kept]), [96.0]);
}

#[test]
fn a_height_cap_applies_to_the_ratio_before_children_are_placed() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let capped = view(
        &mut tree,
        root,
        "w-80 aspect-video max-h-20 flex flex-col justify-center",
    );
    let child = view(&mut tree, capped, "h-5");
    let layout = compute_layout(&tree, Size::new(800.0, 600.0), &Boxes);
    let (outer, inner) = (layout.get(capped).unwrap(), layout.get(child).unwrap());
    assert_eq!(outer.size.height, 80.0);
    assert_eq!(inner.origin.y - outer.origin.y, 30.0);
}

#[test]
fn a_button_takes_the_width_its_classes_author() {
    let mut tree = AppTree::new();
    let root = tree.root();
    // "Go" measures 48 px.
    let button = |tree: &mut AppTree, parent, class: &str| {
        tree.push_button(parent, "Go", ButtonVariant::Outline, class, None)
            .unwrap()
    };
    let column = view(&mut tree, root, "flex flex-col w-80");
    let plain = button(&mut tree, column, "");
    let fixed = button(&mut tree, column, "w-53");
    let capped = button(&mut tree, column, "w-53 max-w-40");
    let full = button(&mut tree, column, "w-full");
    let wide = button(&mut tree, column, "md:w-40");
    assert_eq!(
        widths(&tree, 800.0, &[plain, fixed, capped, full, wide]),
        [48.0, 212.0, 160.0, 320.0, 160.0]
    );
    assert_eq!(widths(&tree, 640.0, &[wide]), [48.0]);
    // A full width gives way to a fixed one from its breakpoint on.
    let until = button(&mut tree, column, "w-full md:w-40");
    assert_eq!(widths(&tree, 640.0, &[until]), [320.0]);
    assert_eq!(widths(&tree, 800.0, &[until]), [160.0]);
    // One that also grows still fills what its row gives it.
    let line = view(&mut tree, root, "flex w-80");
    let grown = button(&mut tree, line, "flex-1 w-full md:w-40");
    assert_eq!(widths(&tree, 800.0, &[grown]), [320.0]);
    // It is also what a row and a parent sized by its content make room for.
    let row = view(&mut tree, root, "flex");
    let first = button(&mut tree, row, "w-32");
    let second = button(&mut tree, row, "");
    assert_eq!(
        rects(&tree, 800.0, &[first, second])
            .iter()
            .map(|r| (r.0, r.1))
            .collect::<Vec<_>>(),
        [(0.0, 128.0), (128.0, 48.0)]
    );
    let outer = view(&mut tree, root, "flex flex-col items-center");
    let hugging = view(&mut tree, outer, "flex flex-col");
    button(&mut tree, hugging, "w-53");
    assert_eq!(widths(&tree, 800.0, &[hugging]), [212.0]);
}

/// A Calendar's buttons author the next step of the scale beside their exact
/// side, 38 px.
#[test]
fn a_square_button_keeps_its_side() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let button = tree
        .push_button(root, "", ButtonVariant::Ghost, "w-10 h-10", None)
        .unwrap();
    tree.set_presentation(button, mikui_runtime::view_geometry::Square(38));
    let [(_, width, ..)] = rects(&tree, 800.0, &[button])[..] else {
        panic!("one box");
    };
    assert_eq!(width, 38.0);
}

#[test]
fn a_full_width_box_starts_from_the_whole_row_and_shrinks_by_that_basis() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let row = view(&mut tree, root, "flex gap-5 w-80");
    let full = view(&mut tree, row, "w-full flex flex-col");
    bar(&mut tree, full, "w-20");
    let fixed = view(&mut tree, row, "w-32 flex flex-col");
    bar(&mut tree, fixed, "w-10");
    // 320 and 128 share the 148 px that are missing.
    assert_eq!(widths(&tree, 800.0, &[full, fixed]), [214.0, 86.0]);
}

/// Fields that cannot go below 92 px, as a browser's time field.
struct FlooredFields;

impl LeafMeasure for FlooredFields {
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

    fn text_field_min_width(
        &self,
        _: &mikui_runtime::TextFieldProps,
        _: &ResolvedStyle,
    ) -> Option<f32> {
        Some(92.0)
    }
}

#[test]
fn a_shrinking_column_stops_at_its_fields_own_floor() {
    let mut tree = AppTree::new();
    let root = tree.root();
    let row = view(&mut tree, root, "flex gap-5 w-80");
    let full = view(&mut tree, row, "w-full flex flex-col");
    let fixed = view(&mut tree, row, "w-32 flex flex-col");
    tree.push_text_field(fixed, "10:30:00", "", "w-full", false, false, None)
        .unwrap();
    let layout = compute_layout(&tree, Size::new(800.0, 600.0), &FlooredFields);
    let widths = [full, fixed].map(|id| layout.get(id).unwrap().size.width.round());
    assert_eq!(widths, [208.0, 92.0]);
}
