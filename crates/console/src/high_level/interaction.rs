//! The window's interaction state against the tree the console shows.

use super::*;
use crate::components::SelectableId;

impl Mikui {
    /// Tie the interaction state to the tree in place now.
    pub(super) fn bind_interaction(&mut self) -> bool {
        let replaced = self.app.interaction.bind(self.core.tree());
        if replaced {
            self.tree_replaced();
        }
        replaced
    }

    /// Bind at an input entry. `true` means the input was aimed at rows of a
    /// tree that is gone: drop it, the new tree is laid out instead.
    pub(super) fn input_is_stale(&mut self) -> bool {
        let stale = self.bind_interaction();
        if stale {
            self.build_layout();
        }
        stale
    }

    /// Drop what the console holds for the previous tree outside the store.
    fn tree_replaced(&mut self) {
        // Rows, the edit session and the cursor belong to the old tree.
        self.selectables.clear();
        self.layout.clear();
        self.editing = false;
        self.app.set_selected_index(0);
        self.has_scroll_area = false;
        self.has_resizable = false;
        self.scroll_area_count = 0;
        self.scroll_area_ids.clear();
        // The row cache compares nodes, not what the tree holds beside them.
        if self.retained_layout.is_some() {
            self.retained_layout = Some(RetainedLayout::default());
        }
        self.combobox = Default::default();
        self.menubars = Default::default();
        self.popovers = Default::default();
        self.context = Default::default();
        self.toast.mount(self.core.tree(), None);
    }

    /// Publish the selected row's node as the focused node.
    pub(super) fn publish_focus(&mut self) {
        let node = self
            .selectables
            .get(self.app.selected_index())
            .and_then(|row| match row.id() {
                SelectableId::Node(node) => Some(node),
                // A menu item has no node; the id names its whole list.
                SelectableId::MenuItem(..) => None,
            });
        self.app.interaction.focused_node = node;
    }
}
