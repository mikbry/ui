//! Retained row projection through ordinary, transparent Console Views.

use super::{walk_children, Line, Paging, RowStyle, ScrollStats, ScrollWindow, Selectable};
use mikui_runtime::{AppTree, Node, NodeId, NodeKind, ViewProps};
use std::collections::{HashMap, HashSet};

// Bound recursion independently of the number of flat siblings.
const MAX_VIEW_DEPTH: usize = 32;

#[derive(Clone, Copy, PartialEq)]
struct LeafContext {
    ancestor_style: RowStyle,
    ancestor_hidden: bool,
}

impl LeafContext {
    fn for_container(self, tree: &AppTree, node: &Node) -> Self {
        Self {
            ancestor_style: self.ancestor_style.for_node(tree, node),
            // Same visibility probe as the full walker.
            ancestor_hidden: self.ancestor_hidden || tree.is_node_hidden_at(node, f32::INFINITY),
        }
    }
}

struct Leaf {
    node: Node,
    /// What [`Node`] does not hold: a presentation can hide it too.
    hidden: bool,
    context: LeafContext,
    lines: Vec<Line>,
    selectables: Vec<Selectable>,
}

#[derive(Default)]
pub(crate) struct RetainedLayout {
    context: Option<(Node, (u16, u16))>,
    leaves: HashMap<NodeId, Leaf>,
    #[cfg(test)]
    pub work: Work,
}

#[cfg(test)]
#[derive(Default, Debug, PartialEq, Eq)]
pub(crate) struct Work {
    pub projected: usize,
    pub reused: usize,
    pub fallbacks: usize,
}

impl RetainedLayout {
    pub fn build(
        &mut self,
        tree: &AppTree,
        size: (u16, u16),
    ) -> Option<(Vec<Line>, Vec<Selectable>, ScrollStats)> {
        #[cfg(test)]
        {
            self.work = Work::default();
        }
        let Some((root, inputs)) = eligible_leaves(tree) else {
            self.context = None;
            self.leaves.clear();
            #[cfg(test)]
            {
                self.work.fallbacks = 1;
            }
            return None;
        };
        let mut context = root.clone();
        // Root membership/order is assembly state, not an input to a leaf's
        // projection. Insertions project new generational IDs while keeping
        // unaffected leaves, including their selectable/action identities.
        context.children.clear();
        let context = (context, size);
        if self.context.as_ref() != Some(&context) {
            self.leaves.clear();
            self.context = Some(context);
        }
        let mut old = std::mem::take(&mut self.leaves);
        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        let mut stats = ScrollStats {
            max_total_pages: 1,
            term_width: usize::from(size.0).saturating_sub(4),
            ..ScrollStats::default()
        };
        for (node, context) in inputs {
            // Floating Toast rows are composed after the page. Re-evaluate
            // visibility even when every ordinary leaf is reused.
            let hidden = tree.is_node_hidden_at(node, f32::INFINITY);
            if matches!(&node.kind, NodeKind::Custom { type_name, .. }
                if type_name == crate::toast::ToastViewport::TYPE_NAME)
            {
                if !context.ancestor_hidden && !hidden {
                    stats.toast_viewport.get_or_insert(node.id);
                }
                continue;
            }
            let leaf = match old.remove(&node.id).filter(|leaf| {
                leaf.node == *node && leaf.hidden == hidden && leaf.context == context
            }) {
                Some(leaf) => {
                    #[cfg(test)]
                    {
                        self.work.reused += 1;
                    }
                    leaf
                }
                None => {
                    #[cfg(test)]
                    {
                        self.work.projected += 1;
                    }
                    let mut lines = Vec::new();
                    let mut selectables = Vec::new();
                    // Reuse the normal walker, including hidden/style handling.
                    walk_children(
                        tree,
                        &[node.id],
                        &mut lines,
                        &mut selectables,
                        Paging::Top(ScrollWindow::default()),
                        None,
                        &mut stats,
                        context.ancestor_style,
                    );
                    Leaf {
                        node: node.clone(),
                        hidden,
                        context,
                        lines,
                        selectables,
                    }
                }
            };
            let base = selectables.len();
            layout.extend(leaf.lines.iter().cloned().map(|mut line| {
                line.remap_indices(&mut |index| base + index);
                line
            }));
            selectables.extend_from_slice(&leaf.selectables);
            self.leaves.insert(node.id, leaf);
        }
        // Removed leaves drop with `old`; arena slot reuse carries a new id.
        Some((layout, selectables, stats))
    }
}

fn eligible_leaves(tree: &AppTree) -> Option<(&Node, Vec<(&Node, LeafContext)>)> {
    let root = tree.get(tree.root())?;
    if root.id != tree.root()
        || root.parent.is_some()
        || !matches!(root.kind, NodeKind::Root)
        || tree.has_windowed_rows()
    {
        return None;
    }
    let mut leaves = Vec::new();
    collect_leaves(
        tree,
        root,
        LeafContext {
            ancestor_style: RowStyle::default(),
            ancestor_hidden: false,
        }
        .for_container(tree, root),
        0,
        &mut HashSet::from([root.id]),
        &mut leaves,
    )
    .then_some((root, leaves))
}

fn collect_leaves<'a>(
    tree: &'a AppTree,
    parent: &Node,
    context: LeafContext,
    view_depth: usize,
    seen: &mut HashSet<NodeId>,
    leaves: &mut Vec<(&'a Node, LeafContext)>,
) -> bool {
    // Validate hidden subtrees too. Paging, overlays and shared layout
    // measurements belong to the full walker regardless of visibility.
    parent.children.iter().all(|&id| {
        let Some(node) = tree.get(id) else {
            return false;
        };
        if node.id != id || node.parent != Some(parent.id) || !seen.insert(id) {
            return false;
        }
        // The console draws a Select's options from its trigger's props, and
        // never shows the list's nodes.
        if mikui_core::components::select::is_list_panel(tree, id) {
            return true;
        }
        // Conversation rows depend on their enclosing alignment and file
        // state, which the ordinary leaf cache does not include.
        if node.class.conversation().is_some() {
            return false;
        }
        match &node.kind {
            // The normal walker emits no rows or geometry for a plain View.
            // Ratio Views fit and pad their descendants using shared layout.
            NodeKind::View(ViewProps {
                aspect_ratio: None,
                button_group: None,
            }) => {
                // Field containers add spacing after their children, and inline
                // add-ons depend on sibling order, not just leaf data.
                tree.field_slot(node.id).is_none()
                    && !mikui_core::components::input_group::is_group(node)
                    // A Slider's thumbs are empty views, drawn by the walker.
                    && super::slider_root(tree, node.id).is_none()
                    // So is a Tabs' list.
                    && !super::is_tabs_list(tree, node.id)
                    && view_depth < MAX_VIEW_DEPTH
                    && collect_leaves(
                        tree,
                        node,
                        context.for_container(tree, node),
                        view_depth + 1,
                        seen,
                        leaves,
                    )
            }
            _ if is_supported_leaf(node) => {
                leaves.push((node, context));
                true
            }
            _ => false,
        }
    })
}

fn is_supported_leaf(node: &Node) -> bool {
    node.children.is_empty()
        && match &node.kind {
            NodeKind::Text(_) | NodeKind::Button(_) | NodeKind::TextField(_) => true,
            NodeKind::Custom { type_name, .. } => matches!(
                type_name.as_str(),
                "toggle"
                    | "checkbox"
                    | mikui_core::components::combobox::TYPE_NAME
                    | "select"
                    | "radio_group"
                    | "segmented_select"
                    | crate::toast::ToastViewport::TYPE_NAME
            ),
            _ => false,
        }
}

#[cfg(test)]
#[path = "retained_layout_tests.rs"]
mod shown_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_runtime::TextVariant;

    #[test]
    fn eligibility_bounds_view_depth_and_clears_the_cache_on_rejection() {
        let mut tree = AppTree::new();
        let mut parent = tree.root();
        for _ in 0..MAX_VIEW_DEPTH {
            parent = tree.push_view(parent, "").unwrap();
        }
        tree.push_text(parent, "at the limit", TextVariant::Body, "")
            .unwrap();
        let mut cache = RetainedLayout::default();
        let size = (80, 24);
        assert!(cache.build(&tree, size).is_some());
        assert_eq!(cache.work.projected, 1);
        let extra = tree.push_view(parent, "hidden").unwrap();
        assert!(cache.build(&tree, size).is_none());
        assert_eq!(cache.work.fallbacks, 1);
        tree.remove_node(extra).unwrap();
        assert!(cache.build(&tree, size).is_some());
        assert_eq!(cache.work.projected, 1);
    }

    #[test]
    fn eligibility_rejects_duplicate_stale_and_mismatched_child_links() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let view = tree.push_view(root, "").unwrap();
        let row = tree.push_text(view, "row", TextVariant::Body, "").unwrap();
        let other = tree.push_view(root, "").unwrap();
        tree.get_mut(view).unwrap().children.push(row);
        assert!(eligible_leaves(&tree).is_none());
        tree.get_mut(view).unwrap().children.pop();
        tree.get_mut(other).unwrap().children.push(row);
        assert!(eligible_leaves(&tree).is_none());
        tree.remove_node(row).unwrap();
        assert!(eligible_leaves(&tree).is_none());
        tree.get_mut(other).unwrap().children.clear();
        assert!(eligible_leaves(&tree).is_some());
    }
}
