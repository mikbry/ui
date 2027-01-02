//! What this host does when the tree it shows is replaced.

use super::*;

impl WgpuApp {
    /// Tie the interaction state to the tree in place now. Call it before
    /// anything reads per-tree state: in the rebuild and at each input entry.
    pub(super) fn bind_interaction(&mut self) {
        let Some(core) = &self.core else { return };
        let replaced = self.interaction.bind(core.borrow().tree());
        if replaced {
            self.tree_replaced();
        }
    }

    /// Drop what the host holds for the previous tree outside the store. The
    /// new tree can use the same ids, so nothing here may act on one. What the
    /// mouse and keyboard are doing now is not the tree's, and stays.
    pub(super) fn tree_replaced(&mut self) {
        // A held press loses its target; its release must do nothing else.
        if self.navigation_pointer_press
            || self.comboboxes.press.is_some()
            || self.resizable_input.press.is_some()
        {
            self.left_press = LeftPress::Active;
        }
        if self.left_press == LeftPress::Active {
            self.left_press = LeftPress::Cancelled;
        }
        self.pointer.cancel();
        #[cfg(native_shell)]
        self.refuse_tap();
        #[cfg(native_shell)]
        {
            self.brief_look = None;
        }
        self.armed_node = None;
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.member_press = None;
            self.tab_place = None;
        }
        self.key_pressed_button = None;
        self.scroll_drag = None;
        self.slider_drag = None;
        self.last_press = None;
        self.text_gesture = None;
        if self.ime_target.is_some() || self.pending_ime_target.is_some() || self.preedit.is_some()
        {
            self.reset_native_text_field_ime(None);
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.end_orphaned_compositions();
        self.focus_ring_fade_anchor = None;
        #[cfg(all(target_os = "macos", feature = "appkit-host"))]
        self.appkit_key_owner.clear();

        // Popups and mounts keyed by node id.
        self.comboboxes = Default::default();
        let escape_held = self.menubars.escape_held;
        self.menubars = Default::default();
        self.menubars.escape_held = escape_held;
        self.context_popup = None;
        self.rich_menus = Default::default();
        self.popovers = Default::default();
        self.hover_cards = Default::default();
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.previews = Default::default();
        }
        self.navigation_menus.clear();
        self.navigation_pointer_press = false;
        self.sidebar = None;
        self.resizable_input.tree_replaced();
        if let Some(registry) = &self.registry {
            registry.resizable.clear();
        }

        // Results of the previous tree's last layout.
        self.hit_tests.clear();
        self.row_areas.clear();
        self.hovered_rows.clear();
        self.layouts.clear();
        self.scroll_areas.clear();
        self.scroll_content_lens.clear();
        #[cfg(not(target_arch = "wasm32"))]
        self.scroll_content_widths.clear();
        self.scroll_viewports.clear();
        #[cfg(feature = "opentype-shaping")]
        self.shaped_view_labels.clear();

        // Ids and revisions can match, so the cache cannot tell on its own.
        self.walk_cache.flush();
        self.tree_repaint = true;
        self.redraw_requested = true;
    }
}

// Test-only: the in-crate tests read and write `app.focused_node` and the other
// fields directly. Production code names `self.interaction`.
#[cfg(test)]
impl std::ops::Deref for WgpuApp {
    type Target = InteractionState;

    fn deref(&self) -> &InteractionState {
        &self.interaction
    }
}

#[cfg(test)]
impl std::ops::DerefMut for WgpuApp {
    fn deref_mut(&mut self) -> &mut InteractionState {
        &mut self.interaction
    }
}
