use super::menu_list::{MenuList, MenuListBuilder, MenuListItem};
use super::traits::{Focusable, KeyboardInteractable};
use crate::overlay::{OverlayMenu, PopoverState};
use unicode_segmentation::UnicodeSegmentation;

/// Headless state for a searchable combobox (#271) — a [`super::select::Select`]
/// plus a typed filter query. Reuses the same [`MenuList`] (navigation,
/// disabled-item skipping) and [`PopoverState`] (open/closed) as
/// `Dropdown`/`Select`; the only genuinely new logic here is the filter
/// itself, since `MenuList` has no notion of a subset of its items being
/// hidden.
///
/// Filtering narrows two independent things:
/// - [`Combobox::is_item_visible`] — whether a renderer draws the row at
///   all (a case-insensitive substring match against the query).
/// - the set [`Combobox::move_up`]/[`Combobox::move_down`] cycle through —
///   visible *and* enabled, so arrowing through a filtered combobox can
///   never land the highlight on a hidden or disabled row, matching
///   `MenuList::move_up`/`move_down`'s own "skip disabled" guarantee one
///   level up.
///
/// Same `HeadlessComponent`-trait omission and `Focusable`/
/// `KeyboardInteractable`-by-delegation as `Dropdown`/`Select` — see
/// [`super::dropdown::Dropdown`]'s doc for why.
pub struct Combobox {
    popover: PopoverState,
    menu: MenuList,
    query: String,
    value: Option<usize>,
}

impl Combobox {
    pub fn builder() -> ComboboxBuilder {
        ComboboxBuilder::new()
    }

    pub fn is_open(&self) -> bool {
        self.popover.is_open()
    }

    /// Opens the combobox, re-highlighting the current value (if any) —
    /// same reasoning as [`super::select::Select::open`], but filter-aware
    /// unlike it: the query isn't reset on close (so a reopen can see the
    /// same filter still applied), and the committed value can be hidden
    /// under it (filter to something else, dismiss, reopen) — selecting
    /// it unconditionally would highlight an invisible row `confirm` then
    /// refuses to act on, i.e. an open combobox with nothing visibly
    /// highlighted at all. Falls back to the first still-
    /// navigable item instead, same as [`Self::set_query`]'s own fallback
    /// when the query itself changes; leaves the highlight wherever it
    /// already was when nothing is navigable either way.
    pub fn open(&mut self) {
        if let Some(value) = self.value {
            if self.is_item_visible(value) && !self.is_item_disabled(value) {
                self.menu.select_index(value);
            } else if let Some(index) = self.navigable_indices().into_iter().next() {
                self.menu.select_index(index);
            }
        }
        self.popover.open();
    }

    pub fn close(&mut self) {
        self.popover.close();
    }

    pub fn toggle(&mut self) {
        if self.is_open() {
            self.close();
        } else {
            self.open();
        }
    }

    pub fn items(&self) -> &[MenuListItem] {
        self.menu.items()
    }

    pub fn len(&self) -> usize {
        self.menu.len()
    }

    pub fn is_empty(&self) -> bool {
        self.menu.is_empty()
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    /// Replaces the filter text and re-settles the highlight onto the
    /// first still-navigable item (visible and enabled) — same reasoning
    /// as [`super::menu_list::MenuListBuilder::build`]'s own pre-selection:
    /// a filter that moves the highlight onto a hidden row must never
    /// leave [`Combobox::confirm`] silently targeting it. Leaves the
    /// highlight exactly where it was when nothing is navigable under the
    /// new query (`confirm` already guards against acting on it either
    /// way).
    pub fn set_query(&mut self, query: impl Into<String>) {
        self.query = query.into();
        if let Some(index) = self.navigable_indices().into_iter().next() {
            self.menu.select_index(index);
        }
    }

    /// Whether `index` matches the current filter — what a renderer uses
    /// to decide whether to draw the row at all. `true` for every item
    /// when the query is empty.
    pub fn is_item_visible(&self, index: usize) -> bool {
        self.items()
            .get(index)
            .is_some_and(|item| Self::matches(item.label(), &self.query))
    }

    fn matches(label: &str, query: &str) -> bool {
        query.is_empty() || label.to_lowercase().contains(&query.to_lowercase())
    }

    fn navigable_indices(&self) -> Vec<usize> {
        (0..self.len())
            .filter(|&index| self.is_item_visible(index) && !self.is_item_disabled(index))
            .collect()
    }

    pub fn selected_index(&self) -> Option<usize> {
        self.menu.selected_index()
    }

    pub fn is_selected(&self, index: usize) -> bool {
        self.menu.is_selected(index)
    }

    pub fn is_item_disabled(&self, index: usize) -> bool {
        self.menu.is_item_disabled(index)
    }

    /// Highlights a visible, enabled row by its original item index.
    pub fn highlight(&mut self, index: usize) -> bool {
        if !self.is_item_visible(index) || self.is_item_disabled(index) {
            return false;
        }
        self.menu.select_index(index);
        true
    }

    /// Remove the active highlight while retaining the visible filter.
    pub(crate) fn clear_highlight(&mut self) {
        self.menu.clear_selection();
    }

    pub(crate) fn clear_value(&mut self) {
        self.value = None;
    }

    pub fn value(&self) -> Option<usize> {
        self.value
    }

    pub fn is_value(&self, index: usize) -> bool {
        self.value == Some(index)
    }

    /// Moves the highlight to the previous navigable item, wrapping
    /// among only the currently visible-and-enabled set. No-op when
    /// nothing is navigable under the current filter.
    pub fn move_up(&mut self) {
        self.move_navigable(-1);
    }

    pub fn move_down(&mut self) {
        self.move_navigable(1);
    }

    fn move_navigable(&mut self, direction: isize) {
        let navigable = self.navigable_indices();
        if navigable.is_empty() {
            return;
        }
        let len = navigable.len();
        let current = self
            .menu
            .selected_index()
            .and_then(|index| navigable.iter().position(|&candidate| candidate == index));
        let next = match current {
            None => {
                if direction < 0 {
                    len - 1
                } else {
                    0
                }
            }
            Some(position) if direction < 0 => {
                if position == 0 {
                    len - 1
                } else {
                    position - 1
                }
            }
            Some(position) => {
                if position + 1 == len {
                    0
                } else {
                    position + 1
                }
            }
        };
        self.menu.select_index(navigable[next]);
    }

    /// Commits the highlighted item as the value and closes. A no-op
    /// (neither commits nor closes) unless the highlight is on a row
    /// that's both visible under the current filter and enabled.
    pub fn confirm(&mut self) {
        match self.menu.selected_index() {
            Some(index) if self.is_item_visible(index) && !self.is_item_disabled(index) => {}
            _ => return,
        }
        self.menu.confirm();
        self.value = self.menu.selected_index();
        self.popover.close();
    }
}

/// Lets [`crate::overlay::OverlayBinding`] drive a `Combobox` generically,
/// alongside any other composed menu — see that trait's own doc.
impl OverlayMenu for Combobox {
    fn is_open(&self) -> bool {
        Combobox::is_open(self)
    }

    fn selected_index(&self) -> Option<usize> {
        Combobox::selected_index(self)
    }

    fn handle_key_down(&mut self, key: &str) {
        KeyboardInteractable::handle_key_down(self, key)
    }

    fn open(&mut self) {
        Combobox::open(self)
    }

    fn close(&mut self) {
        Combobox::close(self)
    }
}

impl Focusable for Combobox {
    fn focus(&mut self) {
        self.menu.focus();
    }

    fn blur(&mut self) {
        self.menu.blur();
    }

    fn is_focused(&self) -> bool {
        self.menu.is_focused()
    }
}

impl KeyboardInteractable for Combobox {
    /// `ArrowUp`/`ArrowDown` navigate, `Enter` confirms while open, `Backspace`
    /// trims the query by one grapheme cluster, and any other single, non-control
    /// character is appended to it — the same typed-character convention
    /// [`super::text_edit::TextEditState::handle_key_down`] already uses,
    /// reused here rather than inventing a second one.
    fn handle_key_down(&mut self, key: &str) {
        match key {
            "ArrowUp" => self.move_up(),
            "ArrowDown" => self.move_down(),
            "Enter" if !self.is_open() => {}
            "Enter" => self.confirm(),
            "Backspace" => {
                let mut query = self.query.clone();
                let last = query.grapheme_indices(true).next_back();
                query.truncate(last.map_or(0, |(start, _)| start));
                self.set_query(query);
            }
            _ => {
                let mut chars = key.chars();
                if let (Some(c), None) = (chars.next(), chars.next()) {
                    if !c.is_control() {
                        let mut query = self.query.clone();
                        query.push(c);
                        self.set_query(query);
                    }
                }
            }
        }
    }

    fn handle_key_up(&mut self, _key: &str) {
        // Navigation, confirm, and query edits all act on key-down.
    }
}

/// Builder for [`Combobox`].
pub struct ComboboxBuilder {
    menu: MenuListBuilder,
    initial_value: Option<usize>,
}

impl ComboboxBuilder {
    pub fn new() -> Self {
        Self {
            menu: MenuList::builder(),
            initial_value: None,
        }
    }

    pub fn item(mut self, label: impl Into<String>) -> Self {
        self.menu = self.menu.item(label);
        self
    }

    pub fn item_disabled(mut self, label: impl Into<String>) -> Self {
        self.menu = self.menu.item_disabled(label);
        self
    }

    pub fn items<I, S>(mut self, labels: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.menu = self.menu.items(labels);
        self
    }

    pub fn on_select<F: Fn(usize) + 'static>(mut self, f: F) -> Self {
        self.menu = self.menu.on_select(f);
        self
    }

    /// Pre-commits `index` as the initial value — see
    /// [`super::select::SelectBuilder::value`], same out-of-range/disabled
    /// guard.
    pub fn value(mut self, index: usize) -> Self {
        self.initial_value = Some(index);
        self
    }

    pub fn build(self) -> Combobox {
        let menu = self.menu.build();
        let value = self
            .initial_value
            .filter(|&index| index < menu.len() && !menu.is_item_disabled(index));
        Combobox {
            popover: PopoverState::new(),
            menu,
            query: String::new(),
            value,
        }
    }
}

impl Default for ComboboxBuilder {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fruit_combobox() -> Combobox {
        Combobox::builder()
            .item("Apple")
            .item("Apricot")
            .item("Banana")
            .build()
    }

    #[test]
    fn starts_closed_with_an_empty_query_and_every_item_visible() {
        let combobox = fruit_combobox();
        assert!(!combobox.is_open());
        assert_eq!(combobox.query(), "");
        assert!(combobox.is_item_visible(0));
        assert!(combobox.is_item_visible(1));
        assert!(combobox.is_item_visible(2));
    }

    #[test]
    fn reopening_after_a_commit_and_a_new_filter_does_not_highlight_a_hidden_row() {
        // Regression guard: commit Apple, reopen (fine, still visible),
        // filter to "an" (only Banana matches), dismiss, reopen again —
        // `open()` used to unconditionally re-select the committed
        // Apple's index regardless of the query, landing the highlight on
        // a row the filter hides. No visible row ends up highlighted and
        // `confirm` (which already refuses to act on a hidden selection)
        // becomes a permanent no-op until the user navigates manually.
        let mut combobox = fruit_combobox();
        combobox.open();
        combobox.confirm(); // commits Apple (index 0)
        assert_eq!(combobox.selected_index(), Some(0));

        combobox.open();
        combobox.set_query("an"); // only Banana (index 2) matches "an"
        combobox.close();

        combobox.open();
        assert_eq!(
            combobox.selected_index(),
            Some(2),
            "must fall back to the only still-navigable row (Banana), \
             not re-highlight the now-hidden committed Apple"
        );
        assert!(combobox.is_item_visible(combobox.selected_index().unwrap()));
    }

    #[test]
    fn reopening_leaves_the_highlight_alone_when_nothing_is_navigable_under_the_filter() {
        // Same setup, but the filter now matches nothing at all — same
        // "leave it where it was" fallback `set_query` itself already
        // documents for this case.
        let mut combobox = fruit_combobox();
        combobox.open();
        combobox.confirm(); // commits Apple (index 0)

        combobox.open();
        combobox.set_query("zzz"); // matches nothing
        combobox.close();

        combobox.open();
        assert_eq!(
            combobox.selected_index(),
            Some(0),
            "nothing navigable under the filter — highlight stays put"
        );
    }

    #[test]
    fn set_query_filters_by_case_insensitive_substring() {
        let mut combobox = fruit_combobox();
        combobox.set_query("ap");
        assert!(combobox.is_item_visible(0)); // Apple
        assert!(combobox.is_item_visible(1)); // Apricot
        assert!(!combobox.is_item_visible(2)); // Banana
    }

    #[test]
    fn set_query_re_settles_the_highlight_onto_the_first_navigable_match() {
        let mut combobox = fruit_combobox();
        combobox.move_down();
        combobox.move_down();
        assert_eq!(combobox.selected_index(), Some(2)); // Banana

        combobox.set_query("ap");
        assert_eq!(
            combobox.selected_index(),
            Some(0),
            "the highlight must move off the now-hidden Banana row"
        );
    }

    #[test]
    fn move_down_skips_items_hidden_by_the_filter() {
        let mut combobox = fruit_combobox();
        combobox.set_query("a"); // every item still matches "a"
        combobox.set_query("an"); // only Banana matches "an"
        assert_eq!(combobox.selected_index(), Some(2));
        combobox.move_down();
        assert_eq!(
            combobox.selected_index(),
            Some(2),
            "wraps to itself: Banana is the only navigable row"
        );
    }

    #[test]
    fn move_down_also_skips_disabled_items_within_the_visible_set() {
        let mut combobox = Combobox::builder()
            .item("Apple")
            .item_disabled("Apricot")
            .item("Avocado")
            .build();
        assert_eq!(combobox.selected_index(), Some(0));
        combobox.move_down();
        assert_eq!(
            combobox.selected_index(),
            Some(2),
            "skips the disabled Apricot"
        );
    }

    #[test]
    fn confirm_is_a_no_op_when_the_highlight_is_hidden_by_the_filter() {
        let mut combobox = fruit_combobox();
        combobox.open();
        combobox.move_down();
        combobox.move_down(); // highlight: Banana
                              // Force a query that would hide the highlighted row without
                              // going through `set_query`'s own re-settle, to prove `confirm`
                              // guards independently rather than relying on it.
        combobox.query = "ap".to_string();
        combobox.confirm();
        assert_eq!(combobox.value(), None);
        assert!(combobox.is_open());
    }

    #[test]
    fn confirm_commits_the_value_and_closes() {
        let mut combobox = fruit_combobox();
        combobox.set_query("ban");
        combobox.confirm();
        assert_eq!(combobox.value(), Some(2));
        assert!(!combobox.is_open());
    }

    #[test]
    fn typing_characters_appends_to_the_query_and_backspace_trims_it() {
        let mut combobox = fruit_combobox();
        KeyboardInteractable::handle_key_down(&mut combobox, "a");
        KeyboardInteractable::handle_key_down(&mut combobox, "p");
        assert_eq!(combobox.query(), "ap");
        KeyboardInteractable::handle_key_down(&mut combobox, "Backspace");
        assert_eq!(combobox.query(), "a");
    }

    #[test]
    fn reopening_re_highlights_the_current_value() {
        let mut combobox = fruit_combobox();
        combobox.set_query("ban");
        combobox.confirm();
        combobox.close();

        combobox.open();
        assert!(combobox.is_selected(2));
    }
}
