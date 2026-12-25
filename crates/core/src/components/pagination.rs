use mikui_runtime::{AppTree, ButtonVariant, ClassParseError, NodeId, StyleClass};

use super::{Button, Component, LowerToTree, LoweringRegistry, Text};
use crate::headless::{pagination_items, PaginationItem};

mod links;
mod page_size;
pub use links::{PaginationLink, PaginationLinks};

/// Cross-platform `Pagination` (#582).
///
/// Pure composition over [`super::View`]/[`Button`]/[`super::Text`] — same
/// zero-new-backend-code shape [`super::Avatar`]/[`super::Collapsible`]
/// use, for the same `NodeKind::Custom`-is-a-layout-leaf reason
/// documented on [`super::Collapsible`]. Every numbered page is a real
/// [`Button`] (reusing its already-3-backend-wired `on_press`, Pattern
/// B — one fixed, zero-arg action per clickable item, same shape
/// [`super::MenuList`]'s per-item actions use); the current page's
/// `Button` is simply marked [`Button::disabled`] rather than wired with
/// an action, so clicking it is a no-op instead of re-selecting the page
/// already shown. An ellipsis is a plain, non-interactive [`Text`]. The
/// page-range-with-ellipsis computation itself is
/// [`crate::headless::pagination_items`].
pub struct Pagination {
    current_page: usize,
    total_pages: usize,
    sibling_count: usize,
    class: String,
    retired: mikui_runtime::tree::Retired,
    on_select: Option<std::rc::Rc<dyn Fn(usize)>>,
    origin: crate::origin::Origin,
}

impl Pagination {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(current_page: usize, total_pages: usize) -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            current_page,
            total_pages,
            sibling_count: 1,
            class: String::new(),
            retired: Default::default(),
            on_select: None,
        }
    }

    pub fn sibling_count(mut self, sibling_count: usize) -> Self {
        self.sibling_count = sibling_count;
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    /// Fires with the clicked page number (1-indexed) — covers numbered
    /// pages and Previous/Next, which select `current_page - 1`/`+ 1`.
    pub fn on_select<F>(mut self, handler: F) -> Self
    where
        F: Fn(usize) + 'static,
    {
        self.on_select = Some(std::rc::Rc::new(handler));
        self
    }
}

impl Component for Pagination {}

impl LowerToTree for Pagination {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let tree = &mut *self.retired.scope(tree);
        let class = std::mem::take(&mut self.class);
        let on_select = super::take_handler(tree, &mut self.on_select);
        let style = StyleClass::from_str(format!("flex items-center gap-2 {class}"));
        let _ = style.parse()?;
        let wrapper_id = tree.push_view_unchecked(parent, style);

        let page_button = |label: String, target: usize, disabled: bool| {
            let mut button = Button::new(label)
                .variant(ButtonVariant::Outline)
                .disabled(disabled);
            if !disabled {
                if let Some(on_select) = on_select.clone() {
                    button = button.on_press(move || on_select(target));
                }
            }
            button
        };

        let previous = page_button(
            "< Previous".to_string(),
            self.current_page.saturating_sub(1),
            self.current_page <= 1,
        );
        registry.lower_boxed(Box::new(previous), tree, wrapper_id)?;

        for item in pagination_items(self.current_page, self.total_pages, self.sibling_count) {
            match item {
                PaginationItem::Page(page) => {
                    let button = page_button(page.to_string(), page, page == self.current_page);
                    registry.lower_boxed(Box::new(button), tree, wrapper_id)?;
                }
                PaginationItem::Ellipsis => {
                    registry.lower_boxed(
                        Box::new(Text::new("...").class("pagination-ellipsis")),
                        tree,
                        wrapper_id,
                    )?;
                }
            }
        }

        let next = page_button(
            "Next >".to_string(),
            // Review (#672 round 4): `current_page + 1` panicked at
            // `current_page == usize::MAX` through this exact public
            // builder, even though Next is `disabled` (the line right
            // below) in that case — the target is still computed eagerly
            // either way, so the overflow happens before `disabled` ever
            // gets a chance to make it moot. `pagination_items` already
            // saturates its own, separate `current_page + sibling_count`
            // arithmetic (see that module's own doc); this one-off
            // target computation needs the same treatment.
            self.current_page
                .saturating_add(1)
                .min(self.total_pages.max(1)),
            self.current_page >= self.total_pages,
        );
        registry.lower_boxed(Box::new(next), tree, wrapper_id)?;

        Ok(wrapper_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Mikui;
    use mikui_runtime::NodeKind;

    #[test]
    fn renders_previous_pages_current_next() {
        let app = Mikui::new().child(Pagination::new(1, 3));
        let root = app.tree().get(app.tree().root()).unwrap();
        let wrapper = app.tree().get(root.children[0]).unwrap();
        // Previous + 3 pages + Next = 5.
        assert_eq!(wrapper.children.len(), 5);

        let get_label = |id: NodeId| match &app.tree().get(id).unwrap().kind {
            NodeKind::Button(b) => b.label.clone(),
            _ => panic!("expected a Button"),
        };
        assert_eq!(get_label(wrapper.children[0]), "< Previous");
        assert_eq!(get_label(wrapper.children[1]), "1");
        assert_eq!(get_label(wrapper.children[4]), "Next >");
    }

    #[test]
    fn previous_is_disabled_on_the_first_page_and_next_on_the_last() {
        let app = Mikui::new().child(Pagination::new(1, 3));
        let root = app.tree().get(app.tree().root()).unwrap();
        let wrapper = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Button(previous) = &app.tree().get(wrapper.children[0]).unwrap().kind else {
            panic!("expected a Button")
        };
        assert!(previous.disabled);

        let app = Mikui::new().child(Pagination::new(3, 3));
        let root = app.tree().get(app.tree().root()).unwrap();
        let wrapper = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Button(next) = &app
            .tree()
            .get(*wrapper.children.last().unwrap())
            .unwrap()
            .kind
        else {
            panic!("expected a Button")
        };
        assert!(next.disabled);
    }

    #[test]
    fn the_current_page_button_is_disabled() {
        let app = Mikui::new().child(Pagination::new(2, 3));
        let root = app.tree().get(app.tree().root()).unwrap();
        let wrapper = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Button(current) = &app.tree().get(wrapper.children[2]).unwrap().kind else {
            panic!("expected a Button")
        };
        assert_eq!(current.label, "2");
        assert!(current.disabled);
    }

    #[test]
    fn on_select_fires_with_the_clicked_page_number() {
        use std::cell::Cell;
        use std::rc::Rc;

        let selected = Rc::new(Cell::new(0usize));
        let selected_in = Rc::clone(&selected);
        let app =
            Mikui::new().child(Pagination::new(1, 3).on_select(move |page| selected_in.set(page)));

        let root = app.tree().get(app.tree().root()).unwrap();
        let wrapper = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Button(page_two) = &app.tree().get(wrapper.children[2]).unwrap().kind else {
            panic!("expected a Button")
        };
        app.tree().actions().fire(page_two.on_press.unwrap());
        assert_eq!(selected.get(), 2);
    }

    #[test]
    fn an_ellipsis_renders_as_non_interactive_text() {
        let app = Mikui::new().child(Pagination::new(5, 20));
        let root = app.tree().get(app.tree().root()).unwrap();
        let wrapper = app.tree().get(root.children[0]).unwrap();
        let has_ellipsis = wrapper.children.iter().any(|&id| {
            matches!(&app.tree().get(id).unwrap().kind, NodeKind::Text(t) if t.content == "...")
        });
        assert!(has_ellipsis, "20 pages must produce an ellipsis gap");
    }

    /// Review (#672 round 4): `Pagination::new(usize::MAX, usize::MAX)`
    /// panicked through this exact public builder — `current_page + 1`
    /// overflows even though Next ends up `disabled` right after, since
    /// the target is still computed eagerly either way. Covered through
    /// the component itself, not just `pagination_items` directly (that
    /// headless function's own extreme-input tests already existed
    /// before this review; this component-level wrapper had its own,
    /// separate unchecked arithmetic they never exercised).
    #[test]
    fn extreme_current_page_and_total_pages_do_not_panic() {
        let app = Mikui::new().child(Pagination::new(usize::MAX, usize::MAX));
        let root = app.tree().get(app.tree().root()).unwrap();
        let wrapper = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Button(next) = &app
            .tree()
            .get(*wrapper.children.last().unwrap())
            .unwrap()
            .kind
        else {
            panic!("expected a Button")
        };
        assert!(next.disabled, "the last page's own Next must be disabled");
    }

    /// Review round 4 (adversarial self-review, same class): an extreme
    /// `sibling_count` *combined with* an extreme `total_pages` used to
    /// hang rather than panic — `total_visible` saturated to
    /// `usize::MAX`, making "list every page" look correct for any
    /// `total_pages`, which then tried to `collect()` an astronomically
    /// large range. `pagination_items`'s own `MAX_SIBLING_COUNT` clamp
    /// fixes it; this exercises the exact combination through the public
    /// component, not just that headless function directly.
    #[test]
    fn extreme_sibling_count_with_extreme_total_pages_does_not_hang() {
        let app =
            Mikui::new().child(Pagination::new(usize::MAX, usize::MAX).sibling_count(usize::MAX));
        let root = app.tree().get(app.tree().root()).unwrap();
        let wrapper = app.tree().get(root.children[0]).unwrap();
        // Previous + Next + a bounded handful of numbered pages/ellipses
        // either side of `current_page` — nowhere close to `usize::MAX`
        // children, which is the whole point of the assertion: this test
        // completing at all (in bounded time, with a bounded tree) is
        // the regression coverage, not any particular exact count.
        assert!(wrapper.children.len() < 10_000);
    }
}
