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
    /// Current 0-indexed page of each top-level `ScrollArea` in the tree
    /// (#345), indexed by that area's ordinal position in tree-walk order —
    /// the same order [`crate::components::ScrollStats::scroll_area_count`]
    /// already counts in. Lazily grows as new areas are discovered: an
    /// index with no entry yet behaves as page 0, the same bootstrap value
    /// #337's single global counter always started at, so a tree that has
    /// (still, the common case) only ever had one `ScrollArea` never grows
    /// this past index 0 and every pre-#345 single-area call site keeps
    /// working unchanged.
    scroll_pages: Vec<usize>,
    /// Which `scroll_pages` entry PageUp/PageDown currently targets (#345)
    /// — the console's per-area scroll focus. Defaults to `0`, matching
    /// #337's old "the one ScrollArea" assumption exactly when there is
    /// only one. [`crate::high_level::Mikui`] keeps this in sync with the
    /// unified selection cursor (moving onto a control inside a different
    /// top-level `ScrollArea` moves focus there too — see
    /// `Mikui::sync_focused_scroll_area`'s own doc) and lets Tab/Shift-Tab
    /// cycle it explicitly, for areas a selection can't reach (e.g. one
    /// with no interactive controls at all).
    focused_scroll_area: usize,
}

impl ConsoleApp {
    pub fn new() -> std::io::Result<Self> {
        let renderer = ConsoleRenderer::new();
        let last_terminal_size = renderer.size();
        Ok(Self {
            renderer,
            last_terminal_size,
            selected_index: 0,
            scroll_pages: Vec::new(),
            focused_scroll_area: 0,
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
    /// rather than always starting at 0. Not called again afterwards: a
    /// later `build_layout()` refresh (after confirming an item) must not
    /// stomp on where the user has since navigated to.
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

    /// The focused area's current page — see `focused_scroll_area`'s own
    /// doc. `0` for an area that has never advanced (no entry in
    /// `scroll_pages` yet), the same bootstrap value #337's single global
    /// counter always started at.
    pub fn scroll_page(&self) -> usize {
        self.scroll_pages
            .get(self.focused_scroll_area)
            .copied()
            .unwrap_or(0)
    }

    /// PageDown (#337, now routed per-area by #345): advance the focused
    /// area's page. Unlike `select_next`, this does not wrap — a document
    /// pager going past the last page should stay there, not jump back to
    /// the start. `clamp_all_scroll_pages` (called after every rebuild,
    /// from the real content's page counts) is what actually keeps this in
    /// range; this method just counts up.
    pub fn scroll_page_down(&mut self) {
        let area = self.focused_scroll_area;
        if self.scroll_pages.len() <= area {
            self.scroll_pages.resize(area + 1, 0);
        }
        self.scroll_pages[area] += 1;
    }

    /// PageUp (#337, now routed per-area by #345): step back the focused
    /// area's page, floored at 0. A no-op if the focused area has no
    /// entry yet (already at its own floor of 0).
    pub fn scroll_page_up(&mut self) {
        if let Some(page) = self.scroll_pages.get_mut(self.focused_scroll_area) {
            *page = page.saturating_sub(1);
        }
    }

    /// Snap the focused area's stored page back into `[0, total_pages)` —
    /// needed because `scroll_page_down` counts up unconditionally (it has
    /// no way to know the area's real content length) and because content
    /// can shrink out from under an already-advanced page. Mirrors
    /// `mikui-wgpu`'s own post-layout scroll-offset clamp. Only touches the
    /// *focused* area; see `clamp_all_scroll_pages` for clamping every
    /// tracked area at once (what `Mikui::build_layout` actually calls,
    /// since a non-focused area's page must not be able to run away either
    /// — this single-area method stays for direct `ConsoleApp`-level
    /// testing and as the #337-era single-area call shape).
    pub fn clamp_scroll_page(&mut self, total_pages: usize) {
        let max_index = total_pages.saturating_sub(1);
        if let Some(page) = self.scroll_pages.get_mut(self.focused_scroll_area) {
            if *page > max_index {
                *page = max_index;
            }
        }
    }

    /// Snap *every* tracked `ScrollArea`'s stored page back into its own
    /// `[0, totals[i])` range (#345) — `totals[i]` is top-level area `i`'s
    /// own `total_pages`, in the same ordinal order
    /// `ScrollStats::scroll_area_count` counts in. Unlike `clamp_scroll_page`
    /// (which only ever touches the focused area), this keeps a
    /// *non*-focused area's page in range too: without it, paging an area
    /// far past its own end, switching focus away, then having that area's
    /// content shrink, would leave a runaway page silently waiting to
    /// clamp the moment focus returns to it instead of right away.
    pub fn clamp_all_scroll_pages(&mut self, totals: &[usize]) {
        for (area, page) in self.scroll_pages.iter_mut().enumerate() {
            if let Some(&total_pages) = totals.get(area) {
                let max_index = total_pages.saturating_sub(1);
                if *page > max_index {
                    *page = max_index;
                }
            }
        }
    }

    /// Every tracked area's current page, in ordinal order — what
    /// `Mikui::build_layout` hands `build_layout_for_height` so each
    /// top-level `ScrollArea` renders at its own stored page rather than
    /// every one in the tree paging in lockstep off a single cursor.
    pub fn scroll_pages(&self) -> &[usize] {
        &self.scroll_pages
    }

    /// Which top-level `ScrollArea` (by ordinal index) PageUp/PageDown
    /// currently target.
    pub fn focused_scroll_area(&self) -> usize {
        self.focused_scroll_area
    }

    /// Set the focused area directly — used by
    /// `Mikui::sync_focused_scroll_area` to follow the unified selection
    /// cursor into whichever top-level `ScrollArea` (if any) the
    /// currently-selected control lives inside.
    pub fn set_focused_scroll_area(&mut self, area: usize) {
        self.focused_scroll_area = area;
    }

    /// Tab (#345): move scroll focus to the next top-level `ScrollArea`,
    /// wrapping back to the first past the last — the explicit path to an
    /// area the selection cursor can't reach (e.g. one with no interactive
    /// controls at all). A no-op if `count == 0`.
    pub fn focus_next_scroll_area(&mut self, count: usize) {
        if count == 0 {
            return;
        }
        self.focused_scroll_area = (self.focused_scroll_area + 1) % count;
    }

    /// Shift-Tab (#345): move scroll focus to the previous top-level
    /// `ScrollArea`, wrapping to the last before the first. A no-op if
    /// `count == 0`.
    pub fn focus_prev_scroll_area(&mut self, count: usize) {
        if count == 0 {
            return;
        }
        self.focused_scroll_area = if self.focused_scroll_area == 0 {
            count - 1
        } else {
            self.focused_scroll_area - 1
        };
    }

    /// Snap `focused_scroll_area` back into `[0, count)` (`0` if
    /// `count == 0`) — needed the same way `clamp_selected_index` is: a
    /// tree whose top-level `ScrollArea` count shrinks out from under an
    /// already-advanced focus index must not leave it pointing nowhere.
    pub fn clamp_focused_scroll_area(&mut self, count: usize) {
        let max_index = count.saturating_sub(1);
        if self.focused_scroll_area > max_index {
            self.focused_scroll_area = max_index;
        }
    }

    /// Snap `selected_index` back into `[0, len)` (`0` if `len == 0`) —
    /// needed once a `ScrollArea` can page (#337): paging to a page with
    /// fewer controls than the previous one shrinks `len` out from under
    /// an already-advanced cursor the same way a rebuilt tree's shorter
    /// content can shrink `clamp_scroll_page`'s own bound. Without this,
    /// an index that was valid on a longer page silently survives onto a
    /// shorter one — nothing renders as selected, and Enter/Space land on
    /// whatever stale index `self.selectables.get(...)` happens to miss.
    /// Called from `Mikui::build_layout` right after `self.selectables` is
    /// rebuilt, mirroring `clamp_scroll_page`'s own call site and shape.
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

    #[test]
    fn scroll_page_down_and_up_step_without_wrapping() {
        let mut app = ConsoleApp::new().unwrap();
        assert_eq!(app.scroll_page(), 0);

        app.scroll_page_down();
        app.scroll_page_down();
        assert_eq!(app.scroll_page(), 2);

        app.scroll_page_up();
        assert_eq!(app.scroll_page(), 1);

        // Floored at 0, not wrapped to the last page (#337: a document
        // pager going past either end should stay there).
        app.scroll_page_up();
        app.scroll_page_up();
        assert_eq!(app.scroll_page(), 0);
    }

    #[test]
    fn clamp_scroll_page_snaps_back_into_range() {
        let mut app = ConsoleApp::new().unwrap();
        app.scroll_page_down();
        app.scroll_page_down();
        app.scroll_page_down();
        assert_eq!(app.scroll_page(), 3);

        app.clamp_scroll_page(2);
        assert_eq!(
            app.scroll_page(),
            1,
            "page 3 must clamp down to the last valid index of 2 total pages"
        );

        app.clamp_scroll_page(10);
        assert_eq!(
            app.scroll_page(),
            1,
            "clamping against a larger total must not move an in-range page"
        );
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

    #[test]
    fn scroll_page_down_and_up_only_affect_the_focused_area() {
        let mut app = ConsoleApp::new().unwrap();
        app.focused_scroll_area = 1;
        app.scroll_page_down();
        app.scroll_page_down();
        assert_eq!(app.scroll_page(), 2, "area 1 advanced twice");
        assert_eq!(
            app.scroll_pages(),
            [0, 2],
            "area 0 must stay untouched while area 1 is focused"
        );

        app.focused_scroll_area = 0;
        assert_eq!(
            app.scroll_page(),
            0,
            "switching focus must read area 0's own (untouched) page"
        );
        app.scroll_page_up();
        assert_eq!(
            app.scroll_page(),
            0,
            "PageUp on an area already at its floor is a no-op, not an underflow"
        );
    }

    #[test]
    fn clamp_all_scroll_pages_clamps_every_tracked_area_independently() {
        let mut app = ConsoleApp::new().unwrap();
        app.focused_scroll_area = 0;
        app.scroll_page_down();
        app.scroll_page_down();
        app.scroll_page_down();
        app.focused_scroll_area = 1;
        app.scroll_page_down();
        assert_eq!(app.scroll_pages(), [3, 1]);

        // Area 0 shrinks to 2 pages (clamp to index 1) while area 1 still
        // has plenty of room (its own page 1 stays put) — even though
        // area 1, not area 0, is currently focused.
        app.clamp_all_scroll_pages(&[2, 5]);
        assert_eq!(
            app.scroll_pages(),
            [1, 1],
            "a non-focused area's page must still clamp against its own total"
        );
    }

    #[test]
    fn focus_next_and_prev_scroll_area_wrap() {
        let mut app = ConsoleApp::new().unwrap();
        assert_eq!(app.focused_scroll_area(), 0);

        app.focus_next_scroll_area(3);
        assert_eq!(app.focused_scroll_area(), 1);
        app.focus_next_scroll_area(3);
        assert_eq!(app.focused_scroll_area(), 2);
        app.focus_next_scroll_area(3);
        assert_eq!(app.focused_scroll_area(), 0, "wraps back to the first");

        app.focus_prev_scroll_area(3);
        assert_eq!(app.focused_scroll_area(), 2, "wraps back to the last");
        app.focus_prev_scroll_area(3);
        assert_eq!(app.focused_scroll_area(), 1);

        // A count of 0 (no ScrollArea in the tree at all) is a no-op in
        // either direction, not a divide-by-zero panic.
        app.focus_next_scroll_area(0);
        assert_eq!(app.focused_scroll_area(), 1);
        app.focus_prev_scroll_area(0);
        assert_eq!(app.focused_scroll_area(), 1);
    }

    #[test]
    fn set_focused_scroll_area_overrides_it_directly() {
        let mut app = ConsoleApp::new().unwrap();
        app.set_focused_scroll_area(2);
        assert_eq!(app.focused_scroll_area(), 2);
    }

    #[test]
    fn clamp_focused_scroll_area_snaps_back_into_range() {
        let mut app = ConsoleApp::new().unwrap();
        app.set_focused_scroll_area(5);

        app.clamp_focused_scroll_area(3);
        assert_eq!(
            app.focused_scroll_area(),
            2,
            "focus index 5 must clamp down to the last valid index of 3 areas"
        );

        app.clamp_focused_scroll_area(0);
        assert_eq!(
            app.focused_scroll_area(),
            0,
            "a tree with no ScrollArea at all must clamp focus to 0, not underflow"
        );
    }
}
