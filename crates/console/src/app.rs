//! Backend app object for the console renderer.
//!
//! [`ConsoleApp`] owns the long-lived terminal state — last observed
//! terminal size, selected control index — that survives between frames.
//! It is the console counterpart of `mikui_web::app::WebApp` and
//! `mikui_graphics::app::WgpuApp`.
//!
//! The high-level [`crate::high_level::Mikui`] composes [`ConsoleApp`] with a
//! [`crate::renderer::ConsoleRenderer`] and the [`crate::components`]
//! module's flatteners to turn a [`mikui_core::components`] tree into terminal
//! output without duplicating bookkeeping fields.

use crate::renderer::ConsoleRenderer;
use mikui_runtime::NodeId;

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
    /// (#345), keyed by that area's own runtime tree `NodeId`. Review
    /// follow-up: an earlier cut keyed this by ordinal tree-walk position
    /// instead, which broke the moment a *sibling* area was added or
    /// removed — every area after it shifted position, so this map
    /// silently started answering for the wrong area (e.g. a later
    /// area's own stored page got read back as if it were an earlier
    /// one's, or vice versa). A `NodeId` never changes just because a
    /// sibling did. An area with no entry yet behaves as page 0, the
    /// same bootstrap value #337's single global counter always started
    /// at, so a tree that has (still, the common case) only ever had one
    /// `ScrollArea` never grows this past one entry and every pre-#345
    /// single-area call site keeps working unchanged. `clamp_all_scroll_
    /// pages` (called after every rebuild) also prunes an entry whose
    /// area no longer exists in the tree, so this never grows without
    /// bound across a long session of areas coming and going.
    scroll_pages: Vec<(NodeId, usize)>,
    /// Which `scroll_pages` entry PageUp/PageDown currently targets (#345)
    /// — the console's per-area scroll focus, by that area's own
    /// `NodeId` (same review follow-up as `scroll_pages`'s own doc: an
    /// ordinal index silently handed focus to a different area the
    /// moment a sibling area was added or removed; a `NodeId` can't).
    /// `None` until a tree has at least one `ScrollArea` to focus —
    /// `clamp_focused_scroll_area` is what seeds it the first time,
    /// matching #337's old "the one ScrollArea" assumption exactly when
    /// there is only one. [`crate::high_level::Mikui`] keeps this in
    /// sync with the unified selection cursor (moving onto a control
    /// inside a different top-level `ScrollArea` moves focus there too —
    /// see `Mikui::sync_focused_scroll_area`'s own doc) and lets
    /// Tab/Shift-Tab cycle it explicitly, for areas a selection can't
    /// reach (e.g. one with no interactive controls at all).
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
            scroll_pages: Vec::new(),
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
    /// `scroll_pages` yet) or when nothing is focused at all, the same
    /// bootstrap value #337's single global counter always started at.
    pub fn scroll_page(&self) -> usize {
        self.focused_scroll_area
            .and_then(|area| self.page_for(area))
            .unwrap_or(0)
    }

    fn page_for(&self, area: NodeId) -> Option<usize> {
        self.scroll_pages
            .iter()
            .find(|(id, _)| *id == area)
            .map(|(_, page)| *page)
    }

    pub(crate) fn set_scroll_page(&mut self, area: NodeId, page: usize) {
        if let Some(current) = self.page_for_mut(area) {
            *current = page;
        } else {
            self.scroll_pages.push((area, page));
        }
    }

    fn page_for_mut(&mut self, area: NodeId) -> Option<&mut usize> {
        self.scroll_pages
            .iter_mut()
            .find(|(id, _)| *id == area)
            .map(|(_, page)| page)
    }

    /// PageDown (#337, now routed per-area by #345): advance the focused
    /// area's page. Unlike `select_next`, this does not wrap — a document
    /// pager going past the last page should stay there, not jump back to
    /// the start. `clamp_all_scroll_pages` (called after every rebuild,
    /// from the real content's page counts) is what actually keeps this in
    /// range; this method just counts up. A no-op with nothing focused
    /// (no `ScrollArea` in the tree at all).
    pub fn scroll_page_down(&mut self) {
        let Some(area) = self.focused_scroll_area else {
            return;
        };
        match self.page_for_mut(area) {
            Some(page) => *page += 1,
            None => self.scroll_pages.push((area, 1)),
        }
    }

    /// PageUp (#337, now routed per-area by #345): step back the focused
    /// area's page, floored at 0. A no-op if the focused area has no
    /// entry yet (already at its own floor of 0) or nothing is focused.
    pub fn scroll_page_up(&mut self) {
        let Some(area) = self.focused_scroll_area else {
            return;
        };
        if let Some(page) = self.page_for_mut(area) {
            *page = page.saturating_sub(1);
        }
    }

    /// Snap the focused area's stored page back into `[0, total_pages)` —
    /// needed because `scroll_page_down` counts up unconditionally (it has
    /// no way to know the area's real content length) and because content
    /// can shrink out from under an already-advanced page. Mirrors
    /// `mikui-graphics`'s own post-layout scroll-offset clamp. Only touches the
    /// *focused* area; see `clamp_all_scroll_pages` for clamping every
    /// tracked area at once (what `Mikui::build_layout` actually calls,
    /// since a non-focused area's page must not be able to run away either
    /// — this single-area method stays for direct `ConsoleApp`-level
    /// testing and as the #337-era single-area call shape).
    pub fn clamp_scroll_page(&mut self, total_pages: usize) {
        let Some(area) = self.focused_scroll_area else {
            return;
        };
        let max_index = total_pages.saturating_sub(1);
        if let Some(page) = self.page_for_mut(area) {
            if *page > max_index {
                *page = max_index;
            }
        }
    }

    /// Snap *every* tracked `ScrollArea`'s stored page back into its own
    /// `[0, total_pages)` range (#345), keyed by each area's own
    /// `NodeId` — unlike `clamp_scroll_page` (which only ever touches the
    /// focused area), this keeps a *non*-focused area's page in range
    /// too: without it, paging an area far past its own end, switching
    /// focus away, then having that area's content shrink, would leave a
    /// runaway page silently waiting to clamp the moment focus returns
    /// to it instead of right away. Also drops any tracked entry whose
    /// area isn't in `totals` at all — it no longer exists in the tree,
    /// so there's nothing to clamp it against, and keeping it around
    /// would otherwise accumulate forever across a long session of areas
    /// coming and going. Review follow-up: an earlier cut clamped by
    /// ordinal position instead (`totals[i]` for tracked area `i`),
    /// which silently clamped a *different* area's page against a total
    /// that was never its own the moment a sibling area was added or
    /// removed.
    pub fn clamp_all_scroll_pages(&mut self, totals: &[(NodeId, usize)]) {
        self.scroll_pages
            .retain(|(id, _)| totals.iter().any(|(total_id, _)| total_id == id));
        for (id, total_pages) in totals {
            let max_index = total_pages.saturating_sub(1);
            if let Some(page) = self.page_for_mut(*id) {
                if *page > max_index {
                    *page = max_index;
                }
            }
        }
    }

    /// Every tracked area's current page, keyed by its own `NodeId` —
    /// what `Mikui::build_layout` hands `build_layout_for_height` so each
    /// top-level `ScrollArea` renders at its own stored page rather than
    /// every one in the tree paging in lockstep off a single cursor.
    pub fn scroll_pages(&self) -> &[(NodeId, usize)] {
        &self.scroll_pages
    }

    /// Which top-level `ScrollArea` (by its own `NodeId`) PageUp/PageDown
    /// currently target — `None` if nothing is focused yet (before the
    /// first `build_layout`/`clamp_focused_scroll_area` call, or a tree
    /// with no `ScrollArea` at all).
    pub fn focused_scroll_area(&self) -> Option<NodeId> {
        self.focused_scroll_area
    }

    /// Set the focused area directly — used by
    /// `Mikui::sync_focused_scroll_area` to follow the unified selection
    /// cursor into whichever top-level `ScrollArea` (if any) the
    /// currently-selected control lives inside.
    pub fn set_focused_scroll_area(&mut self, area: NodeId) {
        self.focused_scroll_area = Some(area);
    }

    /// Tab (#345): move scroll focus to the next top-level `ScrollArea`
    /// in `areas_in_order` (tree-walk order), wrapping back to the first
    /// past the last — the explicit path to an area the selection cursor
    /// can't reach (e.g. one with no interactive controls at all). A
    /// no-op if `areas_in_order` is empty. If nothing is currently
    /// focused, or the focused area isn't in `areas_in_order` at all
    /// (removed from the tree since), lands on the first area rather
    /// than wrapping from some stale position.
    pub fn focus_next_scroll_area(&mut self, areas_in_order: &[NodeId]) {
        if areas_in_order.is_empty() {
            return;
        }
        let current = self
            .focused_scroll_area
            .and_then(|area| areas_in_order.iter().position(|&a| a == area));
        let next = match current {
            Some(pos) => (pos + 1) % areas_in_order.len(),
            None => 0,
        };
        self.focused_scroll_area = Some(areas_in_order[next]);
    }

    /// Shift-Tab (#345): move scroll focus to the previous top-level
    /// `ScrollArea` in `areas_in_order`, wrapping to the last before the
    /// first. A no-op if `areas_in_order` is empty; see
    /// `focus_next_scroll_area`'s own doc for the same "nothing/stale
    /// focus lands somewhere sensible" handling.
    pub fn focus_prev_scroll_area(&mut self, areas_in_order: &[NodeId]) {
        if areas_in_order.is_empty() {
            return;
        }
        let current = self
            .focused_scroll_area
            .and_then(|area| areas_in_order.iter().position(|&a| a == area));
        let prev = match current {
            Some(0) | None => areas_in_order.len() - 1,
            Some(pos) => pos - 1,
        };
        self.focused_scroll_area = Some(areas_in_order[prev]);
    }

    /// Keep `focused_scroll_area` pointed at the same area if it still
    /// exists in `areas_in_order`; otherwise fall back to the first area
    /// there (`None` if `areas_in_order` is empty, i.e. no `ScrollArea`
    /// in the tree at all). Needed the same way `clamp_selected_index`
    /// is: a tree whose `ScrollArea`s come and go must not leave focus
    /// pointing nowhere — but *unlike* `clamp_selected_index`'s plain
    /// index clamp, identity comes first: review follow-up, an earlier
    /// cut just snapped an ordinal focus index back into `[0, count)`,
    /// with no notion of *which* area that index actually meant — adding
    /// or removing an unrelated sibling area could silently hand focus
    /// to a completely different area that happened to land on the same
    /// ordinal slot, even though the originally-focused area was still
    /// right there in the tree.
    pub fn clamp_focused_scroll_area(&mut self, areas_in_order: &[NodeId]) {
        if areas_in_order.is_empty() {
            self.focused_scroll_area = None;
            return;
        }
        if let Some(area) = self.focused_scroll_area {
            if areas_in_order.contains(&area) {
                return;
            }
        }
        self.focused_scroll_area = Some(areas_in_order[0]);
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

    /// A distinct dummy `NodeId` for each test — `index` alone is enough
    /// to tell them apart; `generation` is irrelevant here since nothing
    /// in `ConsoleApp` ever removes/recycles a real tree slot.
    fn area(index: u32) -> NodeId {
        NodeId::from_raw(index, 0)
    }

    #[test]
    fn scroll_page_down_and_up_step_without_wrapping() {
        let mut app = ConsoleApp::new().unwrap();
        app.focused_scroll_area = Some(area(0));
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
    fn scroll_page_down_and_up_are_no_ops_with_nothing_focused() {
        let mut app = ConsoleApp::new().unwrap();
        app.scroll_page_down();
        app.scroll_page_up();
        assert_eq!(
            app.scroll_page(),
            0,
            "PageDown/PageUp with no focused area must not panic or create an entry"
        );
        assert!(app.scroll_pages().is_empty());
    }

    #[test]
    fn clamp_scroll_page_snaps_back_into_range() {
        let mut app = ConsoleApp::new().unwrap();
        app.focused_scroll_area = Some(area(0));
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
        app.focused_scroll_area = Some(area(1));
        app.scroll_page_down();
        app.scroll_page_down();
        assert_eq!(app.scroll_page(), 2, "area 1 advanced twice");
        assert_eq!(
            app.scroll_pages(),
            [(area(1), 2)],
            "area 0 was never touched, so it has no entry at all"
        );

        app.focused_scroll_area = Some(area(0));
        assert_eq!(
            app.scroll_page(),
            0,
            "switching focus must read area 0's own (untouched, entry-less) page"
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
        app.focused_scroll_area = Some(area(0));
        app.scroll_page_down();
        app.scroll_page_down();
        app.scroll_page_down();
        app.focused_scroll_area = Some(area(1));
        app.scroll_page_down();
        assert_eq!(app.scroll_pages(), [(area(0), 3), (area(1), 1)]);

        // Area 0 shrinks to 2 pages (clamp to index 1) while area 1 still
        // has plenty of room (its own page 1 stays put) — even though
        // area 1, not area 0, is currently focused.
        app.clamp_all_scroll_pages(&[(area(0), 2), (area(1), 5)]);
        assert_eq!(
            app.scroll_pages(),
            [(area(0), 1), (area(1), 1)],
            "a non-focused area's page must still clamp against its own total"
        );
    }

    /// Review follow-up to #345: the old ordinal-indexed clamp just
    /// snapped every `scroll_pages` *slot* against `totals[i]` — a
    /// sibling area being removed left a stale slot that would get
    /// clamped against (or worse, silently answer for) whichever area
    /// now occupied that ordinal position instead. Keying by `NodeId`
    /// means an area that's genuinely gone is dropped outright rather
    /// than clamped against a total that was never its own.
    #[test]
    fn clamp_all_scroll_pages_prunes_an_area_no_longer_in_the_tree() {
        let mut app = ConsoleApp::new().unwrap();
        app.focused_scroll_area = Some(area(0));
        app.scroll_page_down();
        app.focused_scroll_area = Some(area(1));
        app.scroll_page_down();
        app.scroll_page_down();
        assert_eq!(app.scroll_pages(), [(area(0), 1), (area(1), 2)]);

        // Area 0 was removed from the tree entirely — only area 1 is
        // still reported.
        app.clamp_all_scroll_pages(&[(area(1), 5)]);
        assert_eq!(
            app.scroll_pages(),
            [(area(1), 2)],
            "a removed area's entry must be dropped, not clamped against a \
             total that belongs to a different area now reusing its old \
             ordinal slot"
        );
    }

    #[test]
    fn focus_next_and_prev_scroll_area_wrap() {
        let mut app = ConsoleApp::new().unwrap();
        let areas = [area(0), area(1), area(2)];
        assert_eq!(app.focused_scroll_area(), None);

        app.focus_next_scroll_area(&areas);
        assert_eq!(
            app.focused_scroll_area(),
            Some(area(0)),
            "the first Tab with nothing focused lands on the first area"
        );
        app.focus_next_scroll_area(&areas);
        assert_eq!(app.focused_scroll_area(), Some(area(1)));
        app.focus_next_scroll_area(&areas);
        assert_eq!(app.focused_scroll_area(), Some(area(2)));
        app.focus_next_scroll_area(&areas);
        assert_eq!(
            app.focused_scroll_area(),
            Some(area(0)),
            "wraps back to the first"
        );

        app.focus_prev_scroll_area(&areas);
        assert_eq!(
            app.focused_scroll_area(),
            Some(area(2)),
            "wraps back to the last"
        );
        app.focus_prev_scroll_area(&areas);
        assert_eq!(app.focused_scroll_area(), Some(area(1)));

        // An empty order (no ScrollArea in the tree at all) is a no-op
        // in either direction, not a divide-by-zero panic.
        app.focus_next_scroll_area(&[]);
        assert_eq!(app.focused_scroll_area(), Some(area(1)));
        app.focus_prev_scroll_area(&[]);
        assert_eq!(app.focused_scroll_area(), Some(area(1)));
    }

    #[test]
    fn focus_next_scroll_area_restarts_from_the_first_once_the_focused_area_is_gone() {
        let mut app = ConsoleApp::new().unwrap();
        app.focused_scroll_area = Some(area(99)); // stale — not in the current order
        app.focus_next_scroll_area(&[area(0), area(1)]);
        assert_eq!(
            app.focused_scroll_area(),
            Some(area(0)),
            "a focus pointing at an area that's gone must restart from the \
             first rather than silently staying stuck on a missing id"
        );
    }

    #[test]
    fn set_focused_scroll_area_overrides_it_directly() {
        let mut app = ConsoleApp::new().unwrap();
        app.set_focused_scroll_area(area(2));
        assert_eq!(app.focused_scroll_area(), Some(area(2)));
    }

    /// Review follow-up to #345: the old ordinal-indexed clamp had no
    /// notion of *which* area a stored focus index actually meant — it
    /// just snapped the number back into `[0, count)`. Keying by
    /// `NodeId` instead means the focused area stays focused for as
    /// long as it still exists, no matter how many *other* areas come
    /// or go around it (the exact bug report this fixes: focusing area
    /// B, then removing an unrelated earlier sibling, used to silently
    /// hand focus to whichever area now occupied B's old ordinal slot).
    #[test]
    fn clamp_focused_scroll_area_keeps_the_focused_area_if_it_still_exists() {
        let mut app = ConsoleApp::new().unwrap();
        app.set_focused_scroll_area(area(1));

        app.clamp_focused_scroll_area(&[area(0), area(1), area(2)]);
        assert_eq!(app.focused_scroll_area(), Some(area(1)));

        app.clamp_focused_scroll_area(&[area(1)]);
        assert_eq!(
            app.focused_scroll_area(),
            Some(area(1)),
            "area 1 is still present even though its siblings are gone"
        );
    }

    #[test]
    fn clamp_focused_scroll_area_falls_back_to_the_first_area_once_the_focused_one_is_gone() {
        let mut app = ConsoleApp::new().unwrap();
        app.set_focused_scroll_area(area(5));

        app.clamp_focused_scroll_area(&[area(0), area(1), area(2)]);
        assert_eq!(
            app.focused_scroll_area(),
            Some(area(0)),
            "a focused area that no longer exists must fall back to the \
             first area still in the tree"
        );

        app.clamp_focused_scroll_area(&[]);
        assert_eq!(
            app.focused_scroll_area(),
            None,
            "a tree with no ScrollArea at all must clear focus, not point at nothing"
        );
    }
}
