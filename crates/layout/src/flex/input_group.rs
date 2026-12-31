//! Input Group rows have one flexible viewport. Its current value and the
//! standalone textarea's intrinsic width must never push out the actions.
use super::{measured_row, *};
use mikui_runtime::TextVariant;

pub(super) fn row(node: &Node) -> bool {
    matches!(&node.kind, NodeKind::View(_))
        && matches!(
            node.class.raw().split_whitespace().next(),
            Some("input-group-row" | "input-group-start" | "input-group-end")
        )
}

fn icon(node: &Node) -> bool {
    node.class
        .raw()
        .split_whitespace()
        .any(|c| c == "input-group-addon-icon")
}

/// The side of a button sized as a square, such as an icon button.
fn icon_side(button: &mikui_runtime::ButtonProps) -> Option<f32> {
    let details = button.details.as_ref()?;
    let metrics = mikui_style::button::button(details.size?.as_str(), details.href.is_some());
    metrics.square.then_some(metrics.height as f32)
}

pub(super) fn layout(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport: f32,
    node: &Node,
    width: f32,
) -> ComputedNode {
    let ids = visible_children(tree, measure, viewport, node);
    let group = tree.get(node.parent.unwrap()).unwrap();
    // With a block add-on the group is a column, and its editor is shorter.
    let stacked = group.children.iter().any(|id| {
        tree.get(*id).is_some_and(|row| {
            let class = row.class.raw();
            class.starts_with("input-group-start ") || class.starts_with("input-group-end ")
        })
    });
    let mut children = Vec::with_capacity(ids.len());
    let mut spacers = Vec::with_capacity(ids.len());
    let mut editor = None;
    let mut used = 0.0;
    let metrics = mikui_style::input_group::metrics(group.class.raw());
    for id in ids {
        let child = tree.get(id).expect("visible child");
        let spacer = tree
            .presentation::<mikui_runtime::view_geometry::ViewGeometry>(id)
            .filter(|geometry| {
                geometry.fill
                    && matches!(&child.kind, NodeKind::View(_))
                    && child.children.is_empty()
            })
            .map(|geometry| geometry.grow.unwrap_or(1));
        spacers.push(spacer);
        let computed = match &child.kind {
            _ if spacer.is_some() => ComputedNode::leaf(Size::new(0.0, 0.0)),
            NodeKind::Button(button) => {
                let size = match square_side(tree, child, viewport).or_else(|| icon_side(button)) {
                    Some(side) => Size::new(side, side),
                    None => measure.input_group_action(tree, child).map_or_else(
                        || {
                            let label = measure.measure_text(
                                &button.label,
                                TextVariant::Label,
                                &child.resolved,
                                None,
                            );
                            Size::new(label.size.width + 16.0, 24.0)
                        },
                        |own| own.size,
                    ),
                };
                ComputedNode::leaf(size)
            }
            NodeKind::Text(text) => {
                let line = measure_node_text(tree, id, measure, text, &child.resolved, None);
                let (pad_x, pad_y) = leaf_padding_px(&child.resolved);
                let basis =
                    square_side(tree, child, viewport).unwrap_or(line.size.width + pad_x * 2.0);
                let height = line.size.height + pad_y * 2.0;
                ComputedNode::text_leaf(Size::new(basis, height), basis)
            }
            // Preserve a passive leaf's measured box. Only the flexible
            // editor should receive the remaining width and viewport height.
            _ if child.resolved.shrink_0 && !child.resolved.flex_grow => {
                let basis = natural_width(tree, measure, viewport, id);
                layout_subtree(tree, measure, viewport, id, basis.min(width), None)
            }
            _ => {
                editor = Some(children.len());
                let h = match &child.kind {
                    NodeKind::Custom { props, .. } => {
                        // The configured contract: explicit height, then the
                        // `height` prop, then `rows` lines of the viewport's
                        // line height plus the editor's 12px padding. Content
                        // scrolls inside; it never grows the group.
                        let leading = if viewport < mikui_runtime::BREAKPOINT_MD_PX {
                            24.0
                        } else {
                            20.0
                        };
                        let rows = props.get("rows").and_then(|v| v.as_u64()).unwrap_or(3) as f32;
                        explicit_height_px(&child.resolved)
                            .or_else(|| {
                                props
                                    .get("height")
                                    .and_then(|v| v.as_f64())
                                    .map(|v| v as f32)
                            })
                            .unwrap_or((rows * leading + 24.0).max(64.0))
                    }
                    _ if stacked => metrics.stacked_height,
                    _ => metrics.height,
                };
                ComputedNode::leaf(Size::new(0.0, h))
            }
        };
        used += computed.size.width;
        children.push((id, Point::new(0.0, 0.0), computed));
    }
    let edge = |slots: &[(NodeId, Point, ComputedNode)]| {
        if slots.is_empty() {
            1.0
        } else if slots
            .iter()
            .any(|(id, _, _)| matches!(tree.get(*id).unwrap().kind, NodeKind::Button(_)))
        {
            metrics.button_inset
        } else if slots.iter().all(|(id, _, _)| icon(tree.get(*id).unwrap())) {
            // The border and the DOM's 8px margin.
            9.0
        } else {
            13.0
        }
    };
    let (left, right) = editor.map_or((13.0, 13.0), |i| {
        (edge(&children[..i]), edge(&children[i + 1..]))
    });
    // Gaps belong *within* an add-on. The inset at its boundary with
    // the editor is part of the editor's clickable, scrollable box.
    // A text add-on runs straight into its action with the add-on's own
    // 12px padding, matching the DOM's `p:has(+ button)` rule.
    let text_then_action = |i: usize| {
        i > 0
            && matches!(
                tree.get(children[i - 1].0).map(|n| &n.kind),
                Some(NodeKind::Text(_))
            )
            && matches!(
                tree.get(children[i].0).map(|n| &n.kind),
                Some(NodeKind::Button(_))
            )
    };
    let joined: Vec<bool> = (0..children.len()).map(text_then_action).collect();
    let gap = |i: usize| {
        if i == 0 || spacers[i].is_some() || editor == Some(i) || editor == Some(i - 1) {
            0.0
        } else if joined[i] {
            12.0
        } else {
            8.0
        }
    };
    if let Some(i) = editor {
        let gaps = (0..children.len()).map(gap).sum::<f32>();
        let (id, _, child) = &mut children[i];
        child.size.width = (width - used - left - right - gaps).max(0.0);
        let node = tree.get(*id).expect("visible editor");
        if let Some(height) = text_content_height(tree, measure, viewport, node, child.size.width) {
            child.size.height = height;
        }
    }
    // Block rows have no flexible editor. When their label and action do not
    // fit side by side they flow onto further lines, so an action is never
    // pushed past the group's edge (left in RTL once mirrored).
    let mut items: Vec<_> = children
        .iter()
        .enumerate()
        .map(|(i, (_, origin, child))| measured_row::Item {
            rect: Rect::new(*origin, child.size),
            gap_before: gap(i),
            spacer: spacers[i],
        })
        .collect();
    let height = measured_row::layout(
        &mut items,
        (width - left - right).max(0.0),
        editor.is_none(),
        8.0,
    );
    let (top, bottom) = if node.class.raw().starts_with("input-group-start ") {
        (8.0, 6.0)
    } else if node.class.raw().starts_with("input-group-end ") {
        (6.0, 8.0)
    } else {
        (0.0, 0.0)
    };
    // The group's border lies outside its first and last row.
    let (first, last) = (
        group.children.first() == Some(&node.id),
        group.children.last() == Some(&node.id),
    );
    let inset = stacked || height > metrics.height;
    let top = top + if inset && first { 1.0 } else { 0.0 };
    let bottom = bottom + if inset && last { 1.0 } else { 0.0 };
    for ((_, origin, child), item) in children.iter_mut().zip(items) {
        *origin = Point::new(left + item.rect.origin.x, top + item.rect.origin.y);
        child.size = item.rect.size;
    }
    ComputedNode {
        size: Size::new(width, height + top + bottom),
        children,
        text_content_width: None,
        text_wrap_width: None,
        custom_content_offset: None,
    }
}
