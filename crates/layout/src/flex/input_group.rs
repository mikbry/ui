//! Input Group rows have one flexible viewport. Its current value and the
//! standalone textarea's intrinsic width must never push out the actions.
use super::*;
use mikui_runtime::TextVariant;

pub(super) fn row(node: &Node) -> bool {
    matches!(&node.kind, NodeKind::View(_))
        && matches!(
            node.class.raw().split_whitespace().next(),
            Some("input-group-row" | "input-group-start" | "input-group-end")
        )
}

pub(super) fn layout(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport: f32,
    node: &Node,
    width: f32,
) -> ComputedNode {
    let ids = visible_children(tree, measure, viewport, node);
    let mut children = Vec::with_capacity(ids.len());
    let mut editor = None;
    let mut height = 0.0_f32;
    let mut used = 0.0;
    for id in ids {
        let child = tree.get(id).expect("visible child");
        let computed = match &child.kind {
            NodeKind::Button(button) => {
                let label =
                    measure.measure_text(&button.label, TextVariant::Label, &child.resolved, None);
                ComputedNode::leaf(Size::new(label.size.width + 16.0, 24.0))
            }
            NodeKind::Text(_) => {
                let basis = natural_width(tree, measure, viewport, id);
                ComputedNode::text_leaf(Size::new(basis, 20.0), basis)
            }
            _ => {
                editor = Some(children.len());
                let h = match &child.kind {
                    NodeKind::Custom { props, .. } => {
                        let lines = props["value"]
                            .as_str()
                            .unwrap_or_default()
                            .split('\n')
                            .count();
                        let leading = if viewport < mikui_runtime::BREAKPOINT_MD_PX {
                            24.0
                        } else {
                            20.0
                        };
                        (lines as f32 * leading + 24.0).max(64.0)
                    }
                    _ => 36.0,
                };
                ComputedNode::leaf(Size::new(0.0, h))
            }
        };
        height = height.max(computed.size.height);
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
            13.0 - 7.2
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
        if i == 0 || editor == Some(i) || editor == Some(i - 1) {
            0.0
        } else if joined[i] {
            12.0
        } else {
            8.0
        }
    };
    if let Some(i) = editor {
        let gaps = (0..children.len()).map(gap).sum::<f32>();
        children[i].2.size.width = (width - used - left - right - gaps).max(0.0);
    }
    let (top, bottom) = if node.class.raw().starts_with("input-group-start ") {
        (13.0, 6.0)
    } else if node.class.raw().starts_with("input-group-end ") {
        (6.0, 13.0)
    } else if height > 36.0 {
        let group = tree.get(node.parent.unwrap()).unwrap();
        (
            if group.children.first() == Some(&node.id) {
                1.0
            } else {
                0.0
            },
            if group.children.last() == Some(&node.id) {
                1.0
            } else {
                0.0
            },
        )
    } else {
        (0.0, 0.0)
    };
    let mut x = left;
    for (i, (_, offset, child)) in children.iter_mut().enumerate() {
        x += gap(i);
        *offset = Point::new(x, top + (height - child.size.height) / 2.0);
        x += child.size.width;
    }
    ComputedNode {
        size: Size::new(width, height + top + bottom),
        children,
        text_content_width: None,
        custom_content_offset: None,
    }
}
