use super::{AppTree, CornerRadii, NodeKind, Rect};
use mikui_runtime::{view_geometry::ViewGeometry, Node, NodeId};
use mikui_style::measured::shadcn_nova::button_group::{root_border_width, Orientation, Position};

/// The group a control is joined in, and the child of it that holds the
/// control.
fn member<'a>(tree: &'a AppTree, node: &'a Node) -> Option<(&'a Node, &'a Node)> {
    let parent = tree.get(node.parent?)?;
    // A grouped overlay occupies one slot through its in-flow trigger.
    let (node, group) = if mikui_core::components::overlay::parts(tree, parent.id)
        .is_some_and(|(trigger, _)| trigger == node.id)
    {
        (parent, tree.get(parent.parent?)?)
    } else {
        (node, parent)
    };
    is_group(&group).then_some((node, group))
}

fn is_group(node: &&Node) -> bool {
    matches!(&node.kind, NodeKind::View(p) if p.button_group.is_some())
}

/// Whether any Button Group is around `id`. The content of a popup is not part
/// of the group its trigger is in.
pub(super) fn inside(tree: &AppTree, id: NodeId) -> bool {
    let mut at = id;
    while !mikui_core::components::overlay::is_panel(tree, at) {
        let Some(parent) = tree.get(at).and_then(|node| node.parent) else {
            break;
        };
        if tree.get(parent).is_some_and(|node| is_group(&node)) {
            return true;
        }
        at = parent;
    }
    false
}

/// Which sides of a segment have no border, as left, top, right and bottom.
/// `before` and `after` are in the order of the tree.
fn lacks(rtl: bool, vertical: bool, before: bool, after: bool) -> [bool; 4] {
    let orientation = if vertical {
        Orientation::Vertical
    } else {
        Orientation::Horizontal
    };
    let position = match (before, after) {
        (false, false) => Position::Only,
        (false, true) => Position::First,
        (true, false) => Position::Last,
        (true, true) => Position::Middle,
    };
    let own = root_border_width(rtl, position, orientation);
    let full = root_border_width(rtl, Position::Only, orientation);
    [
        own.left < full.left,
        own.top < full.top,
        own.right < full.right,
        own.bottom < full.bottom,
    ]
}

/// The width a segment gives up with the border it does not have. A height is
/// the Button's own, so a vertical group takes none.
pub(super) fn joined_border(tree: &AppTree, id: NodeId, viewport_width: f32) -> f32 {
    // Only these are drawn with a group's edges. A Button of a fixed size
    // keeps it.
    let joins = |node: &&Node| match &node.kind {
        NodeKind::Button(button) => !button.details.as_ref().is_some_and(|details| {
            let size = details.size.map(mikui_runtime::ButtonSize::as_str);
            mikui_style::button::sized(size, details.has_adornments(), details.href.is_some())
                .is_some_and(|metrics| metrics.square)
        }),
        NodeKind::TextField(_) => true,
        _ => false,
    };
    let Some((node, group)) = tree
        .get(id)
        .filter(joins)
        .and_then(|node| member(tree, node))
    else {
        return 0.0;
    };
    let before = group
        .children
        .iter()
        .take_while(|&&child| child != node.id)
        .any(|&child| !tree.is_hidden_at_viewport(child, viewport_width));
    if group.resolved.flex_column || !before {
        return 0.0;
    }
    let width = |position| root_border_width(false, position, Orientation::Horizontal).left;
    width(Position::Only) - width(Position::Last)
}

/// Derived from the current layout so hiding or removing a sibling also
/// changes the silhouette used for picking.
#[derive(Default)]
pub(super) struct Edges {
    vertical: bool,
    before: bool,
    after: bool,
    /// The sides without a border, as left, top, right and bottom.
    open: [bool; 4],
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
        let Some((node, parent)) = member(tree, node) else {
            return Self::default();
        };
        let visible = |id: &&mikui_runtime::NodeId| layout.get(**id).is_some();
        let vertical = parent.resolved.flex_column;
        // These edges are physical (left/top and right/bottom). Layout
        // mirrors horizontal placement without reordering the tree.
        let mut first = parent.children.iter().find(visible);
        let mut last = parent.children.iter().rfind(visible);
        let rtl = layout.is_rtl(parent.id);
        let open = lacks(
            rtl,
            vertical,
            first != Some(&node.id),
            last != Some(&node.id),
        );
        if !vertical && rtl {
            std::mem::swap(&mut first, &mut last);
        }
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
            open,
            apart,
            vertical,
            before: first != Some(&node.id),
            after: last != Some(&node.id),
        }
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

    /// The box as the border draws it and its content sits in it: wider by
    /// the border on a side that has none. What is past `rect` is clipped.
    pub(super) fn chrome(&self, mut rect: Rect, stroke: f32) -> Rect {
        let [left, top, right, bottom] = self.open.map(|open| if open { stroke } else { 0.0 });
        rect.origin.x -= left;
        rect.origin.y -= top;
        rect.size.width += left + right;
        rect.size.height += top + bottom;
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

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::{overlay, Button, ButtonGroup, DropdownMenu, MenuEntry, Mikui};
    use mikui_runtime::ButtonVariant;

    #[test]
    fn what_a_menus_content_holds_is_not_part_of_the_group() {
        let mut app =
            Mikui::new().child(ButtonGroup::new().child(Button::new("Snooze")).child(
                DropdownMenu::new(Button::new("More")).entries([MenuEntry::new("Archive")]),
            ));
        let tree = app.tree_mut();
        let group = tree.get(tree.root()).unwrap().children[0];
        let root = tree.get(group).unwrap().children[1];
        let (trigger, panel) = overlay::parts(tree, root).unwrap();
        let held = tree
            .push_button(panel, "Inside", ButtonVariant::Primary, "", None)
            .unwrap();
        assert!(inside(tree, trigger));
        assert!(!inside(tree, held));
        assert!(member(tree, tree.get(held).unwrap()).is_none());
    }
}
