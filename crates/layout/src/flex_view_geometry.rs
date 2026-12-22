use super::*;
use mikui_runtime::view_geometry::ViewGeometry;

pub(super) fn for_node(tree: &AppTree, id: NodeId) -> ViewGeometry {
    tree.presentation::<ViewGeometry>(id)
        .copied()
        .unwrap_or_default()
}

/// Allocate equal main-axis cells, using the intrinsic height for an auto-height row.
pub(super) fn equal_children(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport: f32,
    node: &Node,
    direction: Direction,
    width: f32,
    height: Option<f32>,
) -> (Vec<(NodeId, Point, ComputedNode)>, f32) {
    let ids = visible_children(tree, measure, viewport, node);
    if ids.is_empty() {
        return (Vec::new(), 0.0);
    }
    let geometry = for_node(tree, node.id);
    let gap = geometry.gap.unwrap_or_default() as f32;
    let gaps = gap * ids.len().saturating_sub(1) as f32;
    let share = |extent: f32| (extent - gaps).max(0.0) / ids.len() as f32;
    let horizontal = direction == Direction::Row;
    let cell_width = if horizontal { share(width) } else { width };
    let cell_height = if horizontal {
        height
    } else {
        height.map(share)
    };
    let mut offset = 0.0_f32;
    let mut cross_height = 0.0_f32;
    let children = ids
        .into_iter()
        .map(|id| {
            let child = layout_subtree_inner(
                tree,
                measure,
                viewport,
                id,
                cell_width,
                cell_height,
                true,
                cell_height.is_some(),
            );
            let at = if horizontal {
                cross_height = cross_height.max(child.size.height);
                Point::new(offset, 0.0)
            } else {
                Point::new(0.0, offset)
            };
            offset += if horizontal {
                cell_width
            } else {
                child.size.height
            };
            offset += gap;
            (id, at, child)
        })
        .collect();
    (
        children,
        if horizontal {
            cross_height
        } else {
            offset - gap
        },
    )
}
