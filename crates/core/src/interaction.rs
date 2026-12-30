//! Interaction state of one window: focus, hover, scroll, text gestures and
//! the text selection.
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

use mikui_runtime::{AppTree, NodeId, NodeKind};

use crate::text_selection::TextSelection;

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
    /// Horizontal offset of each scroll area that has one, in logical pixels
    /// from the inline start. Never negative.
    pub scroll_offsets_x: HashMap<NodeId, f32>,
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
    /// The selected text of the window; see [`crate::text_selection`].
    pub text_selection: Option<TextSelection>,
    /// The width the window is laid out at. Text hidden at this width is not
    /// selected or copied. With `None`, what a node's classes hide without a
    /// width breakpoint is left out.
    pub viewport_width: Option<f32>,
    /// The panels of the popovers that are open. The text of the panel of any
    /// other popover is not selected or copied.
    pub open_popovers: Vec<NodeId>,
    /// Whether the last input that can move the focus was a pointer. The
    /// default, no input yet, shows the focus ring.
    focus_from_pointer: bool,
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
        self.scroll_offsets_x.retain(|&id, _| live(id));
        self.text_offsets.retain(|&id, _| live(id));
        self.text_field_drag = self.text_field_drag.filter(|&(id, _)| live(id));
        self.text_field_click_gesture = self.text_field_click_gesture.filter(|&id| live(id));
        self.scroll_pages.retain(|&(id, _)| live(id));
        self.focused_scroll_area = self.focused_scroll_area.filter(|&id| live(id));
        self.prune_text_selection(tree);
    }

    /// Whether `tree` is the bound tree, or none is bound yet.
    pub(crate) fn reads(&self, tree: &AppTree) -> bool {
        self.tree
            .as_ref()
            .is_none_or(|bound| bound.ptr_eq(&tree.identity()))
    }

    /// Whether `id` can be answered for: a live node of the bound tree.
    pub(crate) fn answers(&self, tree: &AppTree, id: NodeId) -> bool {
        self.reads(tree) && tree.get(id).is_some()
    }

    pub fn focused(&self, tree: &AppTree) -> Option<NodeId> {
        self.focused_node.filter(|&id| self.answers(tree, id))
    }

    /// Record a pointer press on `target`, before it moves the focus. Focus
    /// that the press moves, or that the application moves next, shows no
    /// ring. A press on the node that already shows its ring, or on nothing,
    /// changes nothing, as in a browser.
    pub fn pointer_input(&mut self, target: Option<NodeId>) {
        let ringed = !self.focus_from_pointer && self.focused_node.is_some();
        if ringed && (target.is_none() || target == self.focused_node) {
            return;
        }
        self.focus_from_pointer = true;
    }

    /// Record a key press: Tab, or any key that acts on the focused control or
    /// moves the focus. Not Escape, which only dismisses, and not a modifier.
    pub fn keyboard_input(&mut self) {
        self.focus_from_pointer = false;
    }

    /// The node to paint the focus ring on: the focused node when the focus
    /// came from the keyboard, as CSS `:focus-visible` has it. A focus the
    /// application moves follows the last input. A text editor shows its
    /// focus always.
    ///
    /// Only paint follows this. [`Self::focused`] is the focus for keys and
    /// accessibility.
    pub fn ring_focus(&self, tree: &AppTree) -> Option<NodeId> {
        self.focused(tree)
            .filter(|&id| !self.focus_from_pointer || is_text_editor(tree, id))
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

fn is_text_editor(tree: &AppTree, id: NodeId) -> bool {
    tree.get(id).is_some_and(|node| match &node.kind {
        NodeKind::TextField(_) => true,
        NodeKind::Custom { type_name, .. } => {
            matches!(
                type_name.as_str(),
                "input_otp" | "textarea" | "command_query"
            )
        }
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{Button, Mikui, TextField};

    fn first(tree: &AppTree, editor: bool) -> NodeId {
        tree.nodes()
            .find(|node| match &node.kind {
                NodeKind::TextField(_) => editor,
                NodeKind::Button(_) => !editor,
                _ => false,
            })
            .expect("node")
            .id
    }

    #[test]
    fn prune_drops_the_horizontal_offset_of_a_removed_node() {
        let mut core = Mikui::new()
            .child(Button::new("Save"))
            .child(TextField::new("Name"));
        let (kept, gone) = (first(core.tree(), false), first(core.tree(), true));
        let mut state = InteractionState::default();
        state.bind(core.tree());
        state.scroll_offsets_x = HashMap::from([(kept, 4.0), (gone, 8.0)]);
        core.tree_mut().remove_node(gone);
        state.prune(core.tree());
        assert_eq!(state.scroll_offsets_x, HashMap::from([(kept, 4.0)]));
    }

    #[test]
    fn a_ring_follows_the_keyboard_and_a_text_editor_shows_it_always() {
        let core = Mikui::new()
            .child(Button::new("Save"))
            .child(TextField::new("Name"));
        let tree = core.tree();
        let (button, editor) = (first(tree, false), first(tree, true));
        let mut state = InteractionState {
            focused_node: Some(button),
            ..InteractionState::default()
        };
        // Focus the application moved before any input.
        assert_eq!(state.ring_focus(tree), Some(button));
        // A press on the ringed node, or on nothing, leaves the ring.
        state.pointer_input(Some(button));
        state.pointer_input(None);
        assert_eq!(state.ring_focus(tree), Some(button));
        // A press that moves the focus takes it.
        state.pointer_input(Some(editor));
        assert_eq!(state.ring_focus(tree), None);
        assert_eq!(state.focused(tree), Some(button), "only paint changes");
        // Focus the application moves follows the last input.
        state.focused_node = Some(editor);
        assert_eq!(state.ring_focus(tree), Some(editor), "a text editor");
        state.focused_node = Some(button);
        assert_eq!(state.ring_focus(tree), None);
        state.keyboard_input();
        assert_eq!(state.ring_focus(tree), Some(button));
    }
}
