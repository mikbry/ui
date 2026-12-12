use super::menu_list::{MenuList, MenuListBuilder, MenuListItem};
use super::traits::{Focusable, KeyboardInteractable};
use crate::overlay::{OverlayMenu, PopoverState};

/// Headless state for a single-value select (#271) — the same overlay
/// shape as [`super::dropdown::Dropdown`], but its options are a
/// persisted value rather than one-shot actions: `Select` remembers which
/// item was last confirmed ([`Select::value`]), re-highlights it every
/// time it reopens instead of always restarting at the first item, and
/// gives a renderer [`Select::is_value`] to mark that committed choice
/// separately from [`Select::is_selected`]'s keyboard-highlight (a
/// dropdown-style widget commonly shows both at once — a checkmark on the
/// value, a hover/focus ring on whichever row the arrow keys are on).
///
/// Same layering/dismissal/navigation delegation as `Dropdown` — see its
/// doc for why this does not implement
/// [`super::traits::HeadlessComponent`].
pub struct Select {
    popover: PopoverState,
    menu: MenuList,
    value: Option<usize>,
}

impl Select {
    pub fn builder() -> SelectBuilder {
        SelectBuilder::new()
    }

    pub fn is_open(&self) -> bool {
        self.popover.is_open()
    }

    /// Opens the select, re-highlighting the current value (if any) so
    /// reopening doesn't lose context the way always restarting at the
    /// first item would.
    pub fn open(&mut self) {
        if let Some(value) = self.value {
            self.menu.select_index(value);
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

    /// The committed value, if one has ever been confirmed.
    pub fn value(&self) -> Option<usize> {
        self.value
    }

    pub fn selected_item(&self) -> Option<&MenuListItem> {
        self.value.and_then(|index| self.items().get(index))
    }

    /// Whether `index` is the keyboard-highlighted row (not necessarily
    /// the committed [`Select::value`] — see the struct doc).
    pub fn is_selected(&self, index: usize) -> bool {
        self.menu.is_selected(index)
    }

    /// Whether `index` is the committed value.
    pub fn is_value(&self, index: usize) -> bool {
        self.value == Some(index)
    }

    pub fn is_item_disabled(&self, index: usize) -> bool {
        self.menu.is_item_disabled(index)
    }

    pub fn move_up(&mut self) {
        self.menu.move_up();
    }

    pub fn move_down(&mut self) {
        self.menu.move_down();
    }

    /// Commits the highlighted item as the new value and closes. A no-op
    /// (neither commits nor closes) when the highlight is on a disabled
    /// item or nothing is highlighted, same guard as
    /// [`MenuList::confirm`].
    pub fn confirm(&mut self) {
        if let Some(index) = self.menu.selected_index() {
            if self.menu.is_item_disabled(index) {
                return;
            }
        } else {
            return;
        }
        self.menu.confirm();
        self.value = self.menu.selected_index();
        self.popover.close();
    }
}

impl Focusable for Select {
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

impl KeyboardInteractable for Select {
    fn handle_key_down(&mut self, key: &str) {
        if key == "Enter" || key == " " {
            self.confirm();
            return;
        }
        self.menu.handle_key_down(key);
    }

    fn handle_key_up(&mut self, key: &str) {
        self.menu.handle_key_up(key);
    }
}

/// Lets [`crate::overlay::OverlayBinding`] drive a `Select` generically,
/// alongside any other composed menu — see that trait's own doc.
impl OverlayMenu for Select {
    fn is_open(&self) -> bool {
        Select::is_open(self)
    }

    fn selected_index(&self) -> Option<usize> {
        // The keyboard-highlight concept (`menu_list`'s own
        // `selected_index`), matching `Dropdown`'s "highlighted" meaning
        // — not the committed `value()`, which `is_selected`/`is_value`
        // already keep independent of each other.
        self.items()
            .iter()
            .enumerate()
            .find(|(i, _)| self.is_selected(*i))
            .map(|(i, _)| i)
    }

    fn handle_key_down(&mut self, key: &str) {
        KeyboardInteractable::handle_key_down(self, key)
    }

    fn open(&mut self) {
        Select::open(self)
    }

    fn close(&mut self) {
        Select::close(self)
    }
}

/// Builder for [`Select`].
pub struct SelectBuilder {
    menu: MenuListBuilder,
    initial_value: Option<usize>,
}

impl SelectBuilder {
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

    /// Pre-commits `index` as the initial value, as if a host had
    /// already confirmed it earlier. Ignored (leaves the value unset) if
    /// `index` is out of range or disabled — a disabled item can never
    /// become the value, confirmed or not.
    pub fn value(mut self, index: usize) -> Self {
        self.initial_value = Some(index);
        self
    }

    pub fn build(self) -> Select {
        let menu = self.menu.build();
        let value = self
            .initial_value
            .filter(|&index| index < menu.len() && !menu.is_item_disabled(index));
        Select {
            popover: PopoverState::new(),
            menu,
            value,
        }
    }
}

impl Default for SelectBuilder {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_closed_with_no_value() {
        let select = Select::builder().item("Small").item("Large").build();
        assert!(!select.is_open());
        assert_eq!(select.value(), None);
    }

    #[test]
    fn confirm_commits_the_highlighted_item_as_the_value_and_closes() {
        let mut select = Select::builder().item("Small").item("Large").build();
        select.open();
        select.move_down();
        select.confirm();
        assert_eq!(select.value(), Some(1));
        assert!(!select.is_open());
    }

    #[test]
    fn reopening_re_highlights_the_current_value_not_the_first_item() {
        let mut select = Select::builder()
            .item("Small")
            .item("Medium")
            .item("Large")
            .build();
        select.open();
        select.move_down();
        select.move_down();
        select.confirm();
        assert_eq!(select.value(), Some(2));

        select.open();
        assert!(
            select.is_selected(2),
            "reopening must highlight the committed value, not index 0"
        );
    }

    #[test]
    fn is_value_and_is_selected_are_independent_while_open() {
        let mut select = Select::builder().item("Small").item("Large").build();
        select.open();
        select.confirm(); // value = Some(0)
        select.open();
        select.move_down(); // highlight moves to 1, value stays 0
        assert!(select.is_value(0));
        assert!(!select.is_value(1));
        assert!(select.is_selected(1));
        assert!(!select.is_selected(0));
    }

    #[test]
    fn confirm_on_a_disabled_item_neither_commits_nor_closes() {
        let mut select = Select::builder().item_disabled("Small").build();
        select.open();
        assert_eq!(select.value(), None);
        select.confirm();
        assert_eq!(select.value(), None);
        assert!(select.is_open(), "a guarded confirm must not close either");
    }

    #[test]
    fn builder_value_is_ignored_when_the_index_is_disabled() {
        let select = Select::builder()
            .item_disabled("Small")
            .item("Large")
            .value(0)
            .build();
        assert_eq!(select.value(), None);
    }

    #[test]
    fn builder_value_is_ignored_when_out_of_range() {
        let select = Select::builder().item("Small").value(5).build();
        assert_eq!(select.value(), None);
    }

    #[test]
    fn enter_key_confirms_the_highlighted_item() {
        let mut select = Select::builder().item("Small").item("Large").build();
        select.open();
        KeyboardInteractable::handle_key_down(&mut select, "ArrowDown");
        KeyboardInteractable::handle_key_down(&mut select, "Enter");
        assert_eq!(select.value(), Some(1));
        assert!(!select.is_open());
    }
}
