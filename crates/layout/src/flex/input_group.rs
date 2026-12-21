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
                    _ => 36.0,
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
    let avail = (width - left - right).max(0.0);
    if editor.is_none() {
        // One item can be wider than any line (a long action label); it is
        // held to the line so it stays inside the group on both sides.
        for slot in children.iter_mut() {
            slot.2.size.width = slot.2.size.width.min(avail);
        }
    }
    let mut lines: Vec<(Vec<usize>, f32)> = Vec::new();
    let (mut cur, mut cur_w, mut cur_h): (Vec<usize>, f32, f32) = (Vec::new(), 0.0, 0.0);
    for (i, slot) in children.iter().enumerate() {
        let (w, h) = (slot.2.size.width, slot.2.size.height);
        if editor.is_none() && !cur.is_empty() && cur_w + gap(i) + w > avail {
            lines.push((std::mem::take(&mut cur), cur_h));
            (cur_w, cur_h) = (0.0, 0.0);
        }
        cur_w += if cur.is_empty() { 0.0 } else { gap(i) } + w;
        cur_h = cur_h.max(h);
        cur.push(i);
    }
    if !cur.is_empty() {
        lines.push((cur, cur_h));
    }
    let height =
        lines.iter().map(|l| l.1).sum::<f32>() + 8.0 * lines.len().saturating_sub(1) as f32;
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
    let mut y = top;
    for (members, line_height) in &lines {
        let mut x = left;
        for (n, &i) in members.iter().enumerate() {
            if n > 0 {
                x += gap(i);
            }
            let child_height = children[i].2.size.height;
            children[i].1 = Point::new(x, y + (line_height - child_height) / 2.0);
            x += children[i].2.size.width;
        }
        y += line_height + 8.0;
    }
    ComputedNode {
        size: Size::new(width, height + top + bottom),
        children,
        text_content_width: None,
        custom_content_offset: None,
    }
}
