use super::{AppTree, CornerRadii, NodeKind, Rect};
use mikui_runtime::{view_geometry::ViewGeometry, Node};

/// Derived from the current layout so hiding or removing a sibling also
/// changes the silhouette used for picking.
#[derive(Default)]
pub(super) struct Edges {
    vertical: bool,
    before: bool,
    after: bool,
    /// The space to the other groups, across and down, when this group is
    /// inside another.
    apart: [Option<f32>; 2],
}

impl Edges {
    pub(super) fn for_control(
        tree: &AppTree,
        node: &Node,
        layout: &mikui_layout::LayoutResult,
    ) -> Self {
        let Some(parent) = node.parent.and_then(|id| tree.get(id)) else {
            return Self::default();
        };
        // A grouped overlay occupies one slot through its in-flow trigger.
        let (node, parent) = if mikui_core::components::overlay::parts(tree, parent.id)
            .is_some_and(|(trigger, _)| trigger == node.id)
        {
            let Some(group) = parent.parent.and_then(|id| tree.get(id)) else {
                return Self::default();
            };
            (parent, group)
        } else {
            (node, parent)
        };
        if !matches!(&parent.kind, NodeKind::View(p) if p.button_group.is_some()) {
            return Self::default();
        }
        let visible = |id: &&mikui_runtime::NodeId| layout.get(**id).is_some();
        let vertical = parent.resolved.flex_column;
        // These edges are physical (left/top and right/bottom). Layout
        // mirrors horizontal placement without reordering the tree.
        let mut first = parent.children.iter().find(visible);
        let mut last = parent.children.iter().rfind(visible);
        if !vertical && layout.is_rtl(parent.id) {
            std::mem::swap(&mut first, &mut last);
        }
        let is_group =
            |node: &&Node| matches!(&node.kind, NodeKind::View(p) if p.button_group.is_some());
        let mut apart = [None::<f32>; 2];
        let mut group = parent;
        while let Some(outer) = group.parent.and_then(|id| tree.get(id)).filter(is_group) {
            let geometry = tree.presentation::<ViewGeometry>(outer.id);
            if let Some(gap) = geometry.and_then(|geometry| geometry.gap) {
                let space = &mut apart[usize::from(outer.resolved.flex_column)];
                *space = Some(space.map_or(gap as f32, |near| near.min(gap as f32)));
            }
            group = outer;
        }
        Self {
            apart,
            vertical,
            before: first != Some(&node.id),
            after: last != Some(&node.id),
        }
    }

    /// Whether the control has a neighbour in its group.
    pub(super) fn joined(&self) -> bool {
        self.before || self.after
    }

    pub(super) fn radii(&self, radius: f32) -> CornerRadii {
        let start = if self.before { 0.0 } else { radius };
        let end = if self.after { 0.0 } else { radius };
        CornerRadii {
            top_left: start,
            top_right: if self.vertical { start } else { end },
            bottom_left: if self.vertical { end } else { start },
            bottom_right: end,
        }
    }

    /// Move the leading stroke outside the clip. The preceding button
    /// already owns the seam, and a Quad has one uniform stroke width.
    pub(super) fn chrome(&self, mut rect: Rect, stroke: f32) -> Rect {
        if self.before {
            if self.vertical {
                rect.origin.y -= stroke;
                rect.size.height += stroke;
            } else {
                rect.origin.x -= stroke;
                rect.size.width += stroke;
            }
        }
        rect
    }

    /// A touch extension must never cover a neighbour or its divider.
    pub(super) fn constrain(&self, rect: Rect, mut target: Rect) -> Rect {
        if self.vertical {
            if self.before {
                target.size.height = target.height_end() - rect.origin.y;
                target.origin.y = rect.origin.y;
            }
            if self.after {
                target.size.height = rect.height_end() - target.origin.y;
            }
        } else {
            if self.before {
                target.size.width = target.width_end() - rect.origin.x;
                target.origin.x = rect.origin.x;
            }
            if self.after {
                target.size.width = rect.width_end() - target.origin.x;
            }
        }
        // Nor reach across the space into another group.
        if let Some(space) = self.apart[0] {
            let left = target.origin.x.max(rect.origin.x - space);
            target.size.width = target.width_end().min(rect.width_end() + space) - left;
            target.origin.x = left;
        }
        if let Some(space) = self.apart[1] {
            let top = target.origin.y.max(rect.origin.y - space);
            target.size.height = target.height_end().min(rect.height_end() + space) - top;
            target.origin.y = top;
        }
        target
    }
}
