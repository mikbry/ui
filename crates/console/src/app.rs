//! Backend app object for the console renderer.
//!
//! [`ConsoleApp`] owns the long-lived terminal state — last observed
//! terminal size, selected control index — that survives between frames.
//! It is the console counterpart of `mikui_web::app::WebApp` and
//! `mikui_wgpu::app::WgpuApp`.
//!
//! The high-level [`crate::high_level::Mikui`] composes [`ConsoleApp`] with a
//! [`crate::renderer::ConsoleRenderer`] and the [`crate::components`]
//! module's flatteners to turn a [`mikui_core::components`] tree into terminal
//! output without duplicating bookkeeping fields.

use std::collections::HashMap;

use mikui_runtime::NodeId;

use crate::components::ScrollAreaPage;
use crate::renderer::ConsoleRenderer;

/// Persistent state for an interactive console session.
///
/// Holds the selection cursor and the last terminal size seen by the render
/// loop so resize handling can compare against it. Anything that needs to
/// survive across redraws lives here rather than in [`crate::Mikui`], which
/// is the per-build surface users hand a component tree to.
///
/// The cursor is an index into whatever flat `Vec` of interactive controls
/// the caller is navigating this frame — originally just buttons, now any
/// `crate::components::Selectable` (`Button` or `MenuList` item, #189 round
/// 3). `ConsoleApp` itself doesn't know or care which: it only knows "a
/// position in a list of length `len`."
pub struct ConsoleApp {
    renderer: ConsoleRenderer,
    last_terminal_size: (u16, u16),
    selected_index: usize,
    /// Each top-level `ScrollArea`'s own page cursor (#337, per-area since
    /// #345), keyed by its `NodeId` so siblings page independently of each
    /// other — mirrors `mikui-wgpu`'s own `HashMap<NodeId, f32>` scroll-
    /// offset map (see `crate::components::ScrollWindow`'s doc comment).
    /// Written back wholesale after every rebuild by [`Self::
    /// sync_scroll_areas`], from the walk's own already-clamped pages —
    /// the same "drop any id no longer in the tree" rule `mikui-wgpu`'s
    /// `scroll_offsets` follows.
    scroll_pages: HashMap<NodeId, usize>,
    /// Which top-level `ScrollArea` PageUp/PageDown currently targets
    /// (#345) — `None` once the tree has none at all. Defaults to the
    /// first area in walk order and follows the keyboard selection cursor
    /// into whichever area it lands in (`high_level::Mikui::
    /// sync_focus_from_selection`) — the "which `ScrollArea` the keyboard
    /// cursor is currently inside" half of the focus model. `Tab`/
    /// `BackTab` move it explicitly, the other half, needed to reach an
    /// area with no interactive content of its own for the cursor to land
    /// on.
    focused_scroll_area: Option<NodeId>,
}

impl ConsoleApp {
    pub fn new() -> std::io::Result<Self> {
        let renderer = ConsoleRenderer::new();
        let last_terminal_size = renderer.size();
        Ok(Self {
            renderer,
            last_terminal_size,
            selected_index: 0,
            scroll_pages: HashMap::new(),
            focused_scroll_area: None,
        })
    }

    pub fn renderer(&self) -> &ConsoleRenderer {
        &self.renderer
    }

    pub fn last_terminal_size(&self) -> (u16, u16) {
        self.last_terminal_size
    }

    pub fn set_last_terminal_size(&mut self, size: (u16, u16)) {
        self.last_terminal_size = size;
    }

    pub fn selected_index(&self) -> usize {
        self.selected_index
    }

    /// Set the cursor directly — used once, before the first render, to
    /// seed it from a `MenuList`'s construction-time `selected_index`
    /// rather than always starting at 0, and again by every later
    /// `build_layout()` refresh that finds the same control (by
    /// `crate::components::Selectable::key`, #345) at a new flat index —
    /// e.g. after a sibling `ScrollArea` pages and shifts how many
    /// controls it contributes. Both cases restore/seed the cursor onto a
    /// specific known control; never call this to jump to an arbitrary
    /// unrelated position mid-navigation.
    pub fn set_selected_index(&mut self, index: usize) {
        self.selected_index = index;
    }

    /// Move the selection cursor forward, wrapping back to 0 once it passes
    /// `len - 1`. Calling this with `len == 0` is a no-op.
    pub fn select_next(&mut self, len: usize) {
        if len == 0 {
            return;
        }
        if self.selected_index + 1 < len {
            self.selected_index += 1;
        } else {
            self.selected_index = 0;
        }
    }

    /// Move the selection cursor backward, wrapping to `len - 1` at the
    /// start of the list. Calling this with `len == 0` is a no-op.
    pub fn select_prev(&mut self, len: usize) {
        if len == 0 {
            return;
        }
        if self.selected_index > 0 {
            self.selected_index -= 1;
        } else {
            self.selected_index = len - 1;
        }
    }

    /// `area`'s own current page, `0` if it has none yet (a brand-new
    /// `ScrollArea` `scroll_pages` has never seen before).
    pub fn scroll_page(&self, area: NodeId) -> usize {
        self.scroll_pages.get(&area).copied().unwrap_or(0)
    }

    /// Every top-level `ScrollArea`'s current requested page, keyed by its
    /// `NodeId` — what `crate::components::walk_tree` windows each area
    /// against on the next rebuild.
    pub fn scroll_pages(&self) -> &HashMap<NodeId, usize> {
        &self.scroll_pages
    }

    pub fn focused_scroll_area(&self) -> Option<NodeId> {
        self.focused_scroll_area
    }

    pub fn set_focused_scroll_area(&mut self, area: NodeId) {
        self.focused_scroll_area = Some(area);
    }

    /// PageDown (#337), routed to only the focused area (#345): advance
    /// its page. Unlike `select_next`, this does not wrap — a document
    /// pager going past the last page should stay there, not jump back to
    /// the start. A no-op if no area is focused (the tree has none).
    /// `sync_scroll_areas` (called after every rebuild, from the real
    /// content's own page count) is what actually keeps this in range;
    /// this method just counts up.
    pub fn scroll_page_down(&mut self) {
        if let Some(area) = self.focused_scroll_area {
            *self.scroll_pages.entry(area).or_insert(0) += 1;
        }
    }

    /// PageUp (#337, routed to only the focused area per #345): step its
    /// page back, floored at 0. A no-op if no area is focused.
    pub fn scroll_page_up(&mut self) {
        if let Some(area) = self.focused_scroll_area {
            if let Some(page) = self.scroll_pages.get_mut(&area) {
                *page = page.saturating_sub(1);
            }
        }
    }

    /// Move the scroll focus to the next top-level `ScrollArea` in
    /// `areas` (Tab, #345), wrapping past the end. `areas` is the current
    /// frame's walk order (`high_level::Mikui`'s own `scroll_areas`
    /// field) — the only ordering `ConsoleApp` itself has no way to know,
    /// since it never walks the tree. Clears focus if `areas` is empty.
    pub fn focus_next_scroll_area(&mut self, areas: &[NodeId]) {
        self.step_focused_scroll_area(areas, 1);
    }

    /// `BackTab`'s mirror image of [`Self::focus_next_scroll_area`]: move
    /// focus to the previous area, wrapping.
    pub fn focus_prev_scroll_area(&mut self, areas: &[NodeId]) {
        self.step_focused_scroll_area(areas, -1);
    }

    fn step_focused_scroll_area(&mut self, areas: &[NodeId], delta: isize) {
        if areas.is_empty() {
            self.focused_scroll_area = None;
            return;
        }
        let len = areas.len() as isize;
        let current = self
            .focused_scroll_area
            .and_then(|cur| areas.iter().position(|&a| a == cur));
        let next = match current {
            Some(i) => (i as isize + delta).rem_euclid(len) as usize,
            None => 0,
        };
        self.focused_scroll_area = Some(areas[next]);
    }

    /// Reconcile per-area page state against a fresh walk's own results
    /// (#345): write back each area's own already-clamped page wholesale
    /// — dropping any `NodeId` no longer in the tree, the same rule
    /// `mikui-wgpu`'s own `scroll_offsets` write-back follows — and keep
    /// `focused_scroll_area` valid: defaulting to the first area in walk
    /// order if the previously focused one is gone (including "there was
    /// never one yet," the common single-`ScrollArea` case's own default
    /// focus), or clearing it once the tree has none at all.
    pub fn sync_scroll_areas(&mut self, areas: &[ScrollAreaPage]) {
        self.scroll_pages = areas.iter().map(|a| (a.node, a.page)).collect();
        let still_valid = self
            .focused_scroll_area
            .is_some_and(|cur| areas.iter().any(|a| a.node == cur));
        if !still_valid {
            self.focused_scroll_area = areas.first().map(|a| a.node);
        }
    }

    /// Snap `selected_index` back into `[0, len)` (`0` if `len == 0`) —
    /// needed once a `ScrollArea` can page (#337): paging to a page with
    /// fewer controls than the previous one shrinks `len` out from under
    /// an already-advanced cursor the same way a rebuilt tree's shorter
    /// content can shrink. Without this, an index that was valid on a
    /// longer page silently survives onto a shorter one — nothing renders
    /// as selected, and Enter/Space land on whatever stale index
    /// `self.selectables.get(...)` happens to miss. `Mikui::build_layout`
    /// (#345) only falls back to this when it can't instead find the
    /// previously-selected control by its stable key at a new index —
    /// see that method's own doc.
    pub fn clamp_selected_index(&mut self, len: usize) {
        let max_index = len.saturating_sub(1);
        if self.selected_index > max_index {
            self.selected_index = max_index;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn select_next_wraps_to_zero() {
        let mut app = ConsoleApp::new().unwrap();
        // Manually drive past the end.
        app.selected_index = 2;
        app.select_next(3);
        assert_eq!(app.selected_index(), 0);
    }

    #[test]
    fn select_prev_wraps_to_last() {
        let mut app = ConsoleApp::new().unwrap();
        app.selected_index = 0;
        app.select_prev(4);
        assert_eq!(app.selected_index(), 3);
    }

    #[test]
    fn selection_helpers_handle_empty_lists() {
        let mut app = ConsoleApp::new().unwrap();
        app.select_next(0);
        app.select_prev(0);
        assert_eq!(app.selected_index(), 0);
    }

    #[test]
    fn set_selected_index_seeds_the_cursor_directly() {
        let mut app = ConsoleApp::new().unwrap();
        app.set_selected_index(2);
        assert_eq!(app.selected_index(), 2);
    }

    fn node(index: u32) -> NodeId {
        NodeId::from_raw(index, 0)
    }

    #[test]
    fn scroll_page_down_and_up_step_without_wrapping() {
        let area = node(1);
        let mut app = ConsoleApp::new().unwrap();
        app.set_focused_scroll_area(area);
        assert_eq!(app.scroll_page(area), 0);

        app.scroll_page_down();
        app.scroll_page_down();
        assert_eq!(app.scroll_page(area), 2);

        app.scroll_page_up();
        assert_eq!(app.scroll_page(area), 1);

        // Floored at 0, not wrapped to the last page (#337: a document
        // pager going past either end should stay there).
        app.scroll_page_up();
        app.scroll_page_up();
        assert_eq!(app.scroll_page(area), 0);
    }

    /// #345: PageDown/PageUp only ever touch the *focused* area's own
    /// page — a sibling area's page must not move.
    #[test]
    fn scroll_page_down_only_moves_the_focused_area() {
        let area_a = node(1);
        let area_b = node(2);
        let mut app = ConsoleApp::new().unwrap();
        app.sync_scroll_areas(&[
            ScrollAreaPage {
                node: area_a,
                page: 0,
                total_pages: 5,
            },
            ScrollAreaPage {
                node: area_b,
                page: 0,
                total_pages: 5,
            },
        ]);
        app.set_focused_scroll_area(area_a);

        app.scroll_page_down();
        app.scroll_page_down();

        assert_eq!(app.scroll_page(area_a), 2, "the focused area must advance");
        assert_eq!(
            app.scroll_page(area_b),
            0,
            "an unfocused sibling area's page must not move"
        );
    }

    #[test]
    fn sync_scroll_areas_clamps_each_areas_page_independently() {
        let area_a = node(1);
        let area_b = node(2);
        let mut app = ConsoleApp::new().unwrap();

        // A runaway page (as `scroll_page_down` can produce — see its own
        // doc) on area A only; area B never moved from 0.
        app.sync_scroll_areas(&[
            ScrollAreaPage {
                node: area_a,
                page: 1, // already clamped by the walk itself
                total_pages: 2,
            },
            ScrollAreaPage {
                node: area_b,
                page: 0,
                total_pages: 5,
            },
        ]);

        assert_eq!(app.scroll_page(area_a), 1);
        assert_eq!(app.scroll_page(area_b), 0);
    }

    #[test]
    fn sync_scroll_areas_drops_pages_for_areas_no_longer_in_the_tree() {
        let area_a = node(1);
        let area_b = node(2);
        let mut app = ConsoleApp::new().unwrap();
        app.sync_scroll_areas(&[ScrollAreaPage {
            node: area_a,
            page: 3,
            total_pages: 5,
        }]);
        assert_eq!(app.scroll_page(area_a), 3);

        // A later rebuild's tree no longer has area A at all, only area B.
        app.sync_scroll_areas(&[ScrollAreaPage {
            node: area_b,
            page: 0,
            total_pages: 1,
        }]);

        assert_eq!(
            app.scroll_page(area_a),
            0,
            "a NodeId no longer in the tree must not linger in scroll_pages"
        );
    }

    #[test]
    fn sync_scroll_areas_defaults_focus_to_the_first_area_in_walk_order() {
        let area_a = node(1);
        let area_b = node(2);
        let mut app = ConsoleApp::new().unwrap();
        assert_eq!(app.focused_scroll_area(), None);

        app.sync_scroll_areas(&[
            ScrollAreaPage {
                node: area_a,
                page: 0,
                total_pages: 1,
            },
            ScrollAreaPage {
                node: area_b,
                page: 0,
                total_pages: 1,
            },
        ]);
        assert_eq!(
            app.focused_scroll_area(),
            Some(area_a),
            "the single root-spanning ScrollArea case (or any first rebuild) \
             must default focus to the first area, with no Tab needed"
        );

        // Area A disappears from a later rebuild — focus must fall back
        // to whatever IS still there, not linger on a stale id.
        app.sync_scroll_areas(&[ScrollAreaPage {
            node: area_b,
            page: 0,
            total_pages: 1,
        }]);
        assert_eq!(app.focused_scroll_area(), Some(area_b));

        // No ScrollArea at all — focus clears.
        app.sync_scroll_areas(&[]);
        assert_eq!(app.focused_scroll_area(), None);
    }

    #[test]
    fn focus_next_and_prev_scroll_area_cycle_and_wrap() {
        let area_a = node(1);
        let area_b = node(2);
        let area_c = node(3);
        let areas = [area_a, area_b, area_c];
        let mut app = ConsoleApp::new().unwrap();
        app.set_focused_scroll_area(area_a);

        app.focus_next_scroll_area(&areas);
        assert_eq!(app.focused_scroll_area(), Some(area_b));
        app.focus_next_scroll_area(&areas);
        assert_eq!(app.focused_scroll_area(), Some(area_c));
        app.focus_next_scroll_area(&areas);
        assert_eq!(
            app.focused_scroll_area(),
            Some(area_a),
            "Tab from the last area must wrap back to the first"
        );

        app.focus_prev_scroll_area(&areas);
        assert_eq!(
            app.focused_scroll_area(),
            Some(area_c),
            "BackTab from the first area must wrap to the last"
        );
    }

    #[test]
    fn focus_next_scroll_area_with_no_areas_clears_focus() {
        let mut app = ConsoleApp::new().unwrap();
        app.set_focused_scroll_area(node(1));
        app.focus_next_scroll_area(&[]);
        assert_eq!(app.focused_scroll_area(), None);
    }

    #[test]
    fn clamp_selected_index_snaps_back_into_range() {
        let mut app = ConsoleApp::new().unwrap();
        app.set_selected_index(19);

        app.clamp_selected_index(5);
        assert_eq!(
            app.selected_index(),
            4,
            "index 19 must clamp down to the last valid index of 5 selectables"
        );

        app.clamp_selected_index(10);
        assert_eq!(
            app.selected_index(),
            4,
            "clamping against a larger len must not move an in-range index"
        );

        app.clamp_selected_index(0);
        assert_eq!(
            app.selected_index(),
            0,
            "an empty selectables list must clamp to 0, not underflow"
        );
    }
}
