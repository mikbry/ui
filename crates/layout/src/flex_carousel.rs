//! Slide panels are ordinary children. Emit only the visible subset so the
//! skipped slides never enter hit testing, focus order, or the paint list.
use super::*;

pub(super) fn layout(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport: f32,
    node: &Node,
    available: f32,
    state: &mikui_runtime::carousel::CarouselState,
) -> ComputedNode {
    let empty = || ComputedNode::leaf(Size::new(0.0, 0.0));
    let [back, track, forward, rest @ ..] = node.children.as_slice() else {
        return empty();
    };
    let Some(items) = tree.get(*track) else {
        return empty();
    };
    let count = items.children.len();
    let visible = state.visible_count(viewport, count);
    let first = state.first(viewport, count);
    let width = state.track_width(viewport, available);
    let vertical = state.vertical;
    let gap = f32::from(state.gap);
    let inset = f32::from(state.inset);
    let cell = ((if vertical { 270.0 } else { width }) + gap) / visible as f32;
    let slide_width = ((if vertical { width } else { cell - gap }) - inset * 2.0).max(0.0);
    let mut slides = ComputedNode::leaf(Size::new(width, if vertical { 270.0 } else { 0.0 }));
    for (index, &slide) in items.children.iter().skip(first).take(visible).enumerate() {
        let offset = index as f32 * cell + inset;
        let pos = if vertical {
            Point::new(inset, offset)
        } else {
            Point::new(offset, inset)
        };
        let child = if vertical {
            let height = (cell - gap - inset * 2.0).max(0.0);
            layout_subtree_inner(
                tree,
                measure,
                viewport,
                slide,
                slide_width,
                Some(height),
                true,
                true,
            )
        } else {
            let child =
                layout_subtree_forced_width(tree, measure, viewport, slide, slide_width, None);
            slides.size.height = slides.size.height.max(child.size.height + inset * 2.0);
            child
        };
        slides.children.push((slide, pos, child));
    }
    let height = slides.size.height;
    let outer = if vertical { width } else { width + 96.0 };
    let total_height = if vertical { height + 96.0 } else { height };
    let mut root = ComputedNode::leaf(Size::new(outer, total_height));
    let track_origin = if vertical {
        Point::new(0.0, 48.0)
    } else {
        Point::new(48.0, 0.0)
    };
    let control = |id, end| {
        let button = layout_subtree(tree, measure, viewport, id, outer, None);
        let x = if vertical {
            (outer - button.size.width) * 0.5
        } else if end {
            outer - button.size.width
        } else {
            0.0
        };
        let y = if !vertical {
            (height - button.size.height) * 0.5
        } else if end {
            total_height - button.size.height
        } else {
            0.0
        };
        (id, Point::new(x, y), button)
    };
    root.children.push(control(*back, false));
    root.children.push((*track, track_origin, slides));
    root.children.push(control(*forward, true));
    if let Some(&id) = rest.first() {
        let text = layout_subtree(tree, measure, viewport, id, outer, None);
        let origin = Point::new((outer - text.size.width) * 0.5, total_height + 8.0);
        root.size.height += text.size.height + 16.0;
        root.children.push((id, origin, text));
    }
    root
}
