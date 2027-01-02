//! `md:gap-*` from 768px, where children are placed and where parents are sized.

use mikui_runtime::{AppTree, NodeId, StyleClass, TableCellKind, TableSectionKind};

use super::authored_widths_tests::{view, Boxes};
use super::*;

const GAPS: &str = "gap-2 md:gap-4";

fn boxes(tree: &AppTree, viewport: f32, ids: &[NodeId]) -> Vec<(f32, f32, f32, f32)> {
    let layout = compute_layout(tree, Size::new(viewport, 600.0), &Boxes);
    ids.iter()
        .map(|&id| {
            let rect = layout.get(id).unwrap();
            let (origin, size) = (rect.origin, rect.size);
            (origin.x, origin.y, size.width, size.height)
        })
        .collect()
}

/// A box of `class` that hugs two 40px squares, and the squares.
fn pair(class: &str) -> (AppTree, [NodeId; 3]) {
    let mut tree = AppTree::new();
    let root = tree.root();
    let outer = view(&mut tree, root, "flex items-start");
    let parent = view(&mut tree, outer, class);
    let first = view(&mut tree, parent, "w-10 h-10");
    let second = view(&mut tree, parent, "w-10 h-10");
    (tree, [parent, first, second])
}

#[test]
fn a_row_applies_md_gap_to_its_children_and_its_own_width() {
    let (tree, ids) = pair(&format!("flex {GAPS}"));
    for (viewport, gap) in [(767.0, 8.0), (768.0, 16.0)] {
        assert_eq!(
            boxes(&tree, viewport, &ids),
            [
                (0.0, 0.0, 80.0 + gap, 40.0),
                (0.0, 0.0, 40.0, 40.0),
                (40.0 + gap, 0.0, 40.0, 40.0),
            ],
            "{viewport}px"
        );
    }
}

#[test]
fn a_column_applies_md_gap_to_its_children_and_its_own_height() {
    let (tree, ids) = pair(&format!("flex flex-col {GAPS}"));
    for (viewport, gap) in [(767.0, 8.0), (768.0, 16.0)] {
        assert_eq!(
            boxes(&tree, viewport, &ids),
            [
                (0.0, 0.0, 40.0, 80.0 + gap),
                (0.0, 0.0, 40.0, 40.0),
                (0.0, 40.0 + gap, 40.0, 40.0),
            ],
            "{viewport}px"
        );
    }
}

#[test]
fn a_table_applies_md_gap_between_sections_rows_and_cells() {
    let class = || StyleClass::from_str(GAPS);
    let mut tree = AppTree::new();
    let root = tree.root();
    let table = tree.push_table_unchecked(root, class());
    let mut cells = Vec::new();
    for _ in 0..2 {
        let section = tree.push_table_section_unchecked(table, TableSectionKind::Body, class());
        for _ in 0..2 {
            let row = tree.push_table_row_unchecked(section, class());
            for _ in 0..2 {
                let cell = tree.push_table_cell_unchecked(row, TableCellKind::Data, class());
                view(&mut tree, cell, "w-10 h-10");
                cells.push(cell);
            }
        }
    }
    for (viewport, gap) in [(767.0, 8.0), (768.0, 16.0)] {
        let found = boxes(&tree, viewport, &cells);
        let (x, y, width, height) = found[0];
        let from_first = |n: usize| (found[n].0 - x, found[n].1 - y);
        assert_eq!(from_first(1), (width + gap, 0.0), "{viewport}px cells");
        assert_eq!(from_first(2), (0.0, height + gap), "{viewport}px rows");
        assert_eq!(
            from_first(4),
            (0.0, (height + gap) * 2.0),
            "{viewport}px sections"
        );
    }
}
