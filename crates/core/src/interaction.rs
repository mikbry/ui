//! Interaction state of one window: focus, hover, scroll and text gestures.
//!
//! The window owns one [`InteractionState`] beside its tree. The state is tied
//! to one tree and to the nodes of that tree, so a host needs no hand-written
//! reset when a node goes away or the tree is replaced.
//!
//! Not kept here: the focused text field and a field's caret and selection
//! stay on the tree; in DOM mounts the browser owns focus, scroll and
//! selection; pointer and clock based gestures and the last layout's results
//! stay in the host until it is ported.

use std::collections::HashMap;
use std::sync::Weak;

use mikui_runtime::{AppTree, NodeId};

/// Focus, hover, scroll and text-gesture state of one window.
///
/// The fields are plain data. The read methods take the tree and answer only
/// for live nodes of the tree the state is bound to.
#[derive(Clone, Debug, Default)]
pub struct InteractionState {
    pub focused_node: Option<NodeId>,
    pub hovered_node: Option<NodeId>,
    /// Scroll offset of each scroll area, in logical pixels.
    pub scroll_offsets: HashMap<NodeId, f32>,
    /// Text offset of each editor scrolled on both axes.
    pub text_offsets: HashMap<NodeId, [f32; 2]>,
    /// Field and anchor byte offset of a selection drag.
    pub text_field_drag: Option<(NodeId, usize)>,
    /// Field that owns the current press.
    pub text_field_click_gesture: Option<NodeId>,
    /// Page of each scroll area, for hosts that scroll by page.
    pub scroll_pages: Vec<(NodeId, usize)>,
    /// Scroll area that paging keys act on.
    pub focused_scroll_area: Option<NodeId>,
    tree: Option<Weak<()>>,
}

impl InteractionState {
    /// Tie the state to `tree`. Returns `true` when the state was tied to
    /// another tree, in which case every field is cleared.
    ///
    /// The first call keeps what is already set.
    pub fn bind(&mut self, tree: &AppTree) -> bool {
        let identity = tree.identity();
        match &self.tree {
            Some(bound) if bound.ptr_eq(&identity) => false,
            Some(_) => {
                *self = Self {
                    tree: Some(identity),
                    ..Self::default()
                };
                true
            }
            None => {
                self.tree = Some(identity);
                false
            }
        }
    }

    /// Drop every id that no longer names a node of `tree`. A node that is
    /// hidden, clipped or not laid out keeps its state.
    ///
    /// Does nothing when the state is bound to another tree.
    pub fn prune(&mut self, tree: &AppTree) {
        if !self.reads(tree) {
            return;
        }
        let live = |id: NodeId| tree.get(id).is_some();
        self.focused_node = self.focused_node.filter(|&id| live(id));
        self.hovered_node = self.hovered_node.filter(|&id| live(id));
        self.scroll_offsets.retain(|&id, _| live(id));
        self.text_offsets.retain(|&id, _| live(id));
        self.text_field_drag = self.text_field_drag.filter(|&(id, _)| live(id));
        self.text_field_click_gesture = self.text_field_click_gesture.filter(|&id| live(id));
        self.scroll_pages.retain(|&(id, _)| live(id));
        self.focused_scroll_area = self.focused_scroll_area.filter(|&id| live(id));
    }

    /// Whether `tree` is the bound tree, or none is bound yet.
    fn reads(&self, tree: &AppTree) -> bool {
        self.tree
            .as_ref()
            .is_none_or(|bound| bound.ptr_eq(&tree.identity()))
    }

    /// Whether `id` can be answered for: a live node of the bound tree.
    fn answers(&self, tree: &AppTree, id: NodeId) -> bool {
        self.reads(tree) && tree.get(id).is_some()
    }

    pub fn focused(&self, tree: &AppTree) -> Option<NodeId> {
        self.focused_node.filter(|&id| self.answers(tree, id))
    }

    pub fn hovered(&self, tree: &AppTree) -> Option<NodeId> {
        self.hovered_node.filter(|&id| self.answers(tree, id))
    }

    pub fn scroll_offset(&self, tree: &AppTree, area: NodeId) -> Option<f32> {
        self.answers(tree, area)
            .then(|| self.scroll_offsets.get(&area).copied())
            .flatten()
    }

    pub fn text_offset(&self, tree: &AppTree, editor: NodeId) -> Option<[f32; 2]> {
        self.answers(tree, editor)
            .then(|| self.text_offsets.get(&editor).copied())
            .flatten()
    }

    pub fn text_field_drag(&self, tree: &AppTree) -> Option<(NodeId, usize)> {
        self.text_field_drag
            .filter(|&(id, _)| self.answers(tree, id))
    }

    pub fn text_field_click_gesture(&self, tree: &AppTree) -> Option<NodeId> {
        self.text_field_click_gesture
            .filter(|&id| self.answers(tree, id))
    }

    pub fn scroll_page(&self, tree: &AppTree, area: NodeId) -> Option<usize> {
        if !self.answers(tree, area) {
            return None;
        }
        self.scroll_pages
            .iter()
            .find(|&&(id, _)| id == area)
            .map(|&(_, page)| page)
    }

    pub fn focused_scroll_area(&self, tree: &AppTree) -> Option<NodeId> {
        self.focused_scroll_area
            .filter(|&id| self.answers(tree, id))
    }
}
