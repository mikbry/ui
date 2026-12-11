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
pub fn pagination_items(
    current_page: usize,
    total_pages: usize,
    sibling_count: usize,
) -> Vec<PaginationItem> {
    if total_pages == 0 {
        return Vec::new();
    }
    let current_page = current_page.clamp(1, total_pages);

    // #582: 5 pinned/visible slots (first, last, current, one sibling
    // each side) is the smallest range where ellipsis ever makes sense;
    // below that, just list every page.
    let total_visible = sibling_count * 2 + 5;
    if total_pages <= total_visible {
        return (1..=total_pages).map(PaginationItem::Page).collect();
    }

    let left_sibling = current_page.saturating_sub(sibling_count).max(1);
    let right_sibling = (current_page + sibling_count).min(total_pages);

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
        for page in (right_sibling + 1)..total_pages {
            items.push(PaginationItem::Page(page));
        }
    }
    items.push(PaginationItem::Page(total_pages));
    items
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
}
