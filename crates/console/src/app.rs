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
    /// Current 0-indexed page every `ScrollArea` in the tree pages through
    /// in lockstep (#337) — see [`crate::components::ScrollWindow`]'s own
    /// doc for why a single global cursor, rather than per-area state, is
    /// the minimum viable default here.
    scroll_page: usize,
}

impl ConsoleApp {
    pub fn new() -> std::io::Result<Self> {
        let renderer = ConsoleRenderer::new();
        let last_terminal_size = renderer.size();
        Ok(Self {
            renderer,
            last_terminal_size,
            selected_index: 0,
            scroll_page: 0,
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

    pub fn scroll_page(&self) -> usize {
        self.scroll_page
    }

    /// PageDown (#337): advance to the next page. Unlike `select_next`,
    /// this does not wrap — a document pager going past the last page
    /// should stay there, not jump back to the start. `clamp_scroll_page`
    /// (called after every rebuild, from the real content's page count)
    /// is what actually keeps this in range; this method just counts up.
    pub fn scroll_page_down(&mut self) {
        self.scroll_page += 1;
    }

    /// PageUp (#337): step back a page, floored at 0.
    pub fn scroll_page_up(&mut self) {
        self.scroll_page = self.scroll_page.saturating_sub(1);
    }

    /// Snap the stored page back into `[0, total_pages)` — needed because
    /// `scroll_page_down` counts up unconditionally (it has no way to know
    /// any `ScrollArea`'s real content length) and because content can
    /// shrink out from under an already-advanced page. Mirrors
    /// `mikui-wgpu`'s own post-layout scroll-offset clamp.
    pub fn clamp_scroll_page(&mut self, total_pages: usize) {
        let max_index = total_pages.saturating_sub(1);
        if self.scroll_page > max_index {
            self.scroll_page = max_index;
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
}
