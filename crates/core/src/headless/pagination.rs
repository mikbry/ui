//! Headless pagination (#582) — the page-range-plus-ellipsis algorithm
//! shadcn's own `pagination.tsx` usage examples hand-roll per app. Unlike
//! [`super::Accordion`] this is a pure computation with no event-driven
//! state of its own (nothing to focus, nothing to toggle) — a plain
//! function is the right amount of ceremony, the same way `mikui_layout`'s
//! own helpers (`explicit_width_px` and friends) are plain functions
//! rather than a trait impl.

/// One rendered slot in a pagination control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaginationItem {
    Page(usize),
    Ellipsis,
}

/// The page numbers (1-indexed) and ellipsis gaps to render for a control
/// with `total_pages` pages, currently on `current_page`, showing
/// `sibling_count` pages on each side of the current one plus the first
/// and last page always pinned — shadcn/Radix's own default shape.
///
/// `current_page` and `sibling_count` are clamped into range rather than
/// panicking: a caller-supplied `current_page` of `0` or `> total_pages`,
/// or a `sibling_count` that would overlap the pinned first/last pages,
/// degrades gracefully instead of producing a nonsensical range.
/// Review (#672 round 4): with no cap at all, a caller-supplied
/// `sibling_count` near `usize::MAX` saturates `total_visible` below to
/// `usize::MAX` too, which makes `total_pages <= total_visible` true for
/// *any* `total_pages` — the "list every page" branch then tries to
/// `collect()` a range of `total_pages` entries, hanging/OOMing rather
/// than panicking once `total_pages` is itself astronomically large.
/// Worse, even the ellipsis branch's own middle `left_sibling..=
/// right_sibling` loop (sized `~2 * sibling_count`) becomes unbounded the
/// same way once both `current_page`/`total_pages` and `sibling_count`
/// are extreme together. A UI control's own "page buttons to show each
/// side of the current one" has no legitimate reason to exceed a few
/// dozen; clamping it here (not just `current_page`/`total_pages`) bounds
/// every loop and allocation in this function to this constant,
/// regardless of how extreme the other two inputs are.
const MAX_SIBLING_COUNT: usize = 1_000;

pub fn pagination_items(
    current_page: usize,
    total_pages: usize,
    sibling_count: usize,
) -> Vec<PaginationItem> {
    if total_pages == 0 {
        return Vec::new();
    }
    let current_page = current_page.clamp(1, total_pages);
    let sibling_count = sibling_count.min(MAX_SIBLING_COUNT);

    // #582: 5 pinned/visible slots (first, last, current, one sibling
    // each side) is the smallest range where ellipsis ever makes sense;
    // below that, just list every page. Saturating: a caller-supplied
    // `sibling_count` near `usize::MAX` must degrade (to "show every
    // page", via the `total_pages <= total_visible` check below) rather
    // than overflow-panic on the multiply/add.
    let total_visible = sibling_count.saturating_mul(2).saturating_add(5);
    if total_pages <= total_visible {
        return (1..=total_pages).map(PaginationItem::Page).collect();
    }

    let left_sibling = current_page.saturating_sub(sibling_count).max(1);
    // Saturating: `current_page`/`sibling_count` can each be up to
    // `total_pages` (itself up to `usize::MAX`), so their sum can
    // overflow before `.min(total_pages)` ever gets a chance to clamp
    // it back down.
    let right_sibling = current_page.saturating_add(sibling_count).min(total_pages);

    let show_left_ellipsis = left_sibling > 2;
    let show_right_ellipsis = right_sibling < total_pages.saturating_sub(1);

    let mut items = vec![PaginationItem::Page(1)];
    if show_left_ellipsis {
        items.push(PaginationItem::Ellipsis);
    } else {
        for page in 2..left_sibling {
            items.push(PaginationItem::Page(page));
        }
    }
    for page in left_sibling.max(2)..=right_sibling.min(total_pages - 1) {
        items.push(PaginationItem::Page(page));
    }
    if show_right_ellipsis {
        items.push(PaginationItem::Ellipsis);
    } else {
        // Saturating: `right_sibling` can equal `total_pages` itself
        // (clamped above), so `+ 1` here can overflow too; saturating
        // just yields the empty range that case already means.
        for page in (right_sibling.saturating_add(1))..total_pages {
            items.push(PaginationItem::Page(page));
        }
    }
    items.push(PaginationItem::Page(total_pages));
    items
}

/// Intent of an authored pagination destination, independent of its label.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum LinkKind {
    Page,
    Previous,
    Next,
}

impl LinkKind {
    pub(crate) fn direction(self) -> Option<&'static str> {
        match self {
            Self::Page => None,
            Self::Previous => Some("previous"),
            Self::Next => Some("next"),
        }
    }
}

pub(crate) struct Destination {
    pub(crate) kind: LinkKind,
    pub(crate) label: String,
    pub(crate) href: String,
    pub(crate) accessible_name: Option<String>,
    pub(crate) current: bool,
    pub(crate) disabled: bool,
    pub(crate) new_tab: bool,
}

impl Destination {
    pub(crate) fn name(&self) -> &str {
        self.accessible_name.as_deref().unwrap_or(match self.kind {
            LinkKind::Page => &self.label,
            LinkKind::Previous => "Go to previous page",
            LinkKind::Next => "Go to next page",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use PaginationItem::{Ellipsis, Page};

    #[test]
    fn short_ranges_list_every_page_with_no_ellipsis() {
        assert_eq!(
            pagination_items(1, 5, 1),
            vec![Page(1), Page(2), Page(3), Page(4), Page(5)]
        );
    }

    #[test]
    fn current_page_in_the_middle_shows_both_ellipses() {
        assert_eq!(
            pagination_items(5, 10, 1),
            vec![
                Page(1),
                Ellipsis,
                Page(4),
                Page(5),
                Page(6),
                Ellipsis,
                Page(10)
            ]
        );
    }

    #[test]
    fn current_page_near_the_start_only_shows_the_right_ellipsis() {
        assert_eq!(
            pagination_items(1, 10, 1),
            vec![Page(1), Page(2), Ellipsis, Page(10)]
        );
    }

    #[test]
    fn current_page_near_the_end_only_shows_the_left_ellipsis() {
        assert_eq!(
            pagination_items(10, 10, 1),
            vec![Page(1), Ellipsis, Page(9), Page(10)]
        );
    }

    #[test]
    fn out_of_range_current_page_clamps_instead_of_panicking() {
        assert_eq!(pagination_items(0, 10, 1), pagination_items(1, 10, 1));
        assert_eq!(pagination_items(999, 10, 1), pagination_items(10, 10, 1));
    }

    #[test]
    fn zero_total_pages_is_empty() {
        assert_eq!(pagination_items(1, 0, 1), Vec::new());
    }

    #[test]
    fn a_larger_sibling_count_widens_the_always_visible_window() {
        assert_eq!(
            pagination_items(5, 10, 2),
            vec![
                Page(1),
                Ellipsis,
                Page(3),
                Page(4),
                Page(5),
                Page(6),
                Page(7),
                Ellipsis,
                Page(10)
            ]
        );
    }

    // Review (#672): `current_page + sibling_count`, `sibling_count * 2 +
    // 5`, and `right_sibling + 1` all overflow-panicked on inputs this
    // large, well before `.min(total_pages)`/the ellipsis checks ever got
    // a chance to clamp them back into range. Every arithmetic op in
    // `pagination_items` must saturate instead.
    #[test]
    fn extreme_current_page_and_total_pages_do_not_overflow() {
        assert_eq!(
            pagination_items(usize::MAX, usize::MAX, 1),
            vec![Page(1), Ellipsis, Page(usize::MAX - 1), Page(usize::MAX)]
        );
    }

    #[test]
    fn extreme_sibling_count_does_not_overflow() {
        // `sibling_count` alone near `usize::MAX` degrades to "show
        // every page" for this small a `total_pages` either way — before
        // `MAX_SIBLING_COUNT` existed, via `total_visible` itself
        // saturating to `usize::MAX`; after, via `MAX_SIBLING_COUNT`'s
        // own clamp still leaving `total_visible` (2005) comfortably
        // above `total_pages` (5). Same outcome, same test, different
        // reason — see `extreme_sibling_count_with_extreme_total_pages_
        // does_not_hang` just below for the combination this clamp
        // actually exists to fix.
        assert_eq!(
            pagination_items(3, 5, usize::MAX),
            vec![Page(1), Page(2), Page(3), Page(4), Page(5)]
        );
    }

    /// Review round 4 (adversarial self-review, same class as the
    /// finding above): before `MAX_SIBLING_COUNT`, an extreme
    /// `sibling_count` *combined with* an extreme `total_pages` didn't
    /// panic — it hung. `total_visible` saturated to `usize::MAX`,
    /// which makes `total_pages <= total_visible` true for *any*
    /// `total_pages`, so the "list every page" branch tried to
    /// `collect()` a `usize::MAX`-length range. This test completing at
    /// all, with a bounded result, is the regression coverage.
    #[test]
    fn extreme_sibling_count_with_extreme_total_pages_does_not_hang() {
        let items = pagination_items(usize::MAX, usize::MAX, usize::MAX);
        assert!(!items.is_empty());
        assert!(items.len() < 10_000);
        assert_eq!(*items.last().unwrap(), Page(usize::MAX));
    }
}
