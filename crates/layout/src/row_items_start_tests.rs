//! `items-start` on a row: its children keep their own heights.

use mikui_runtime::AppTree;

use super::authored_widths_tests::{view, Boxes};
use super::*;

/// The y and height of a low box beside one 40 px high, in a row of these classes.
fn low_box(row: &str) -> (f32, f32) {
    let mut tree = AppTree::new();
    let root = tree.root();
    let row = view(&mut tree, root, row);
    let low = view(&mut tree, row, "w-10");
    view(&mut tree, low, "w-10 h-3");
    view(&mut tree, row, "w-10 h-10");
    let layout = compute_layout(&tree, Size::new(800.0, 600.0), &Boxes);
    let rect = layout.get(low).unwrap();
    (rect.origin.y, rect.size.height)
}

#[test]
fn a_row_with_items_start_stretches_no_child() {
    assert_eq!(low_box("flex w-80 items-start"), (0.0, 12.0));
    assert_eq!(low_box("flex w-80"), (0.0, 40.0));
}
