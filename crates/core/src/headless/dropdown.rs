use super::menu_list::{MenuList, MenuListBuilder, MenuListItem};
use super::traits::{Focusable, KeyboardInteractable};
use crate::overlay::{OverlayMenu, PopoverState};

/// Headless state for a dropdown menu (#271): a trigger opens an overlay
/// of one-shot actions, and picking one runs it and closes the overlay in
/// the same step.
///
/// `Dropdown` has no navigation or disabled-item logic of its own — it
/// embeds a [`MenuList`] (the same headless list #189 already built for a
/// pause menu) for that, and [`crate::overlay::PopoverState`] for whether
/// it's open. The only thing `Dropdown` itself adds on top of `MenuList`
/// is closing on confirm, because a dropdown's options are actions, not a
/// persisted value — [`super::select::Select`] is the headless shape for
/// that instead.
///
/// `Dropdown` does not implement [`super::traits::HeadlessComponent`]:
/// nothing in this codebase dispatches a headless component generically
/// through that trait outside a component's own tests, so there is no
/// caller needing `Dropdown::new()`'s no-argument constructor or a stored
/// `state()` — `MenuList` itself is only reachable this way because it
/// predates this decision. [`Focusable`]/[`KeyboardInteractable`] are
/// still implemented, by delegating to the inner `MenuList`, since those
/// traits need no stored state and real callers (an `InputRouter`
/// integration, a conformance-fixture runner) do want to hold a `Dropdown`
/// by trait object for those two.
pub struct Dropdown {
    popover: PopoverState,
    menu: MenuList,
}

impl Dropdown {
    pub fn builder() -> DropdownBuilder {
        DropdownBuilder::new()
    }

    pub fn is_open(&self) -> bool {
        self.popover.is_open()
    }

    pub fn open(&mut self) {
        self.popover.open();
    }

    pub fn close(&mut self) {
        self.popover.close();
    }

    pub fn toggle(&mut self) {
        self.popover.toggle();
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

    pub fn selected_index(&self) -> Option<usize> {
        self.menu.selected_index()
    }

    pub fn is_selected(&self, index: usize) -> bool {
        self.menu.is_selected(index)
    }

    pub fn is_item_disabled(&self, index: usize) -> bool {
        self.menu.is_item_disabled(index)
    }

    /// Highlight an enabled action, without confirming it. Pointer projections
    /// use this same selection as keyboard navigation. Invalid/disabled rows
    /// leave the highlight unchanged.
    pub fn select_index(&mut self, index: usize) {
        if index < self.len() && !self.is_item_disabled(index) {
            self.menu.select_index(index);
        }
    }

    pub fn move_up(&mut self) {
        self.menu.move_up();
    }

    pub fn move_down(&mut self) {
        self.menu.move_down();
    }

    /// Runs the highlighted item's `on_select` and closes the dropdown —
    /// see the struct doc for why. A no-op in every sense (neither fires
    /// nor closes) when nothing is selected or the selection is disabled,
    /// matching [`super::select::Select::confirm`]'s guard: one shared
    /// conformance script exercises Dropdown and Select the same way, so
    /// a disabled item's `confirm` can't behave differently between them.
    pub fn confirm(&mut self) {
        match self.menu.selected_index() {
            Some(index) if !self.menu.is_item_disabled(index) => {}
            _ => return,
        }
        self.menu.confirm();
        self.popover.close();
    }
}

impl Focusable for Dropdown {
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

impl KeyboardInteractable for Dropdown {
    fn handle_key_down(&mut self, key: &str) {
        if key == "Enter" || key == " " {
            // Not a plain forward to `self.menu.handle_key_down` — that
            // would call `MenuList::confirm` without closing.
            self.confirm();
            return;
        }
        self.menu.handle_key_down(key);
    }

    fn handle_key_up(&mut self, key: &str) {
        self.menu.handle_key_up(key);
    }
}

/// Lets [`crate::overlay::OverlayBinding`] drive a `Dropdown` generically,
/// alongside any other composed menu — see that trait's own doc.
impl OverlayMenu for Dropdown {
    fn is_open(&self) -> bool {
        Dropdown::is_open(self)
    }

    fn selected_index(&self) -> Option<usize> {
        Dropdown::selected_index(self)
    }

    fn handle_key_down(&mut self, key: &str) {
        KeyboardInteractable::handle_key_down(self, key)
    }

    fn open(&mut self) {
        Dropdown::open(self)
    }

    fn close(&mut self) {
        Dropdown::close(self)
    }
}

/// Builder for [`Dropdown`].
pub struct DropdownBuilder {
    menu: MenuListBuilder,
}

impl DropdownBuilder {
    pub fn new() -> Self {
        Self {
            menu: MenuList::builder(),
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

    pub fn build(self) -> Dropdown {
        Dropdown {
            popover: PopoverState::new(),
            menu: self.menu.build(),
        }
    }
}

impl Default for DropdownBuilder {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[test]
    fn pointer_selection_guards_disabled_and_invalid_rows_and_confirms_once() {
        let fired = Rc::new(RefCell::new(Vec::new()));
        let observed = fired.clone();
        let mut menu = Dropdown::builder()
            .item("One")
            .item_disabled("Two")
            .item("Three")
            .on_select(move |i| observed.borrow_mut().push(i))
            .build();
        menu.open();
        menu.select_index(2);
        menu.select_index(1);
        menu.select_index(99);
        assert_eq!(menu.selected_index(), Some(2));
        assert!(fired.borrow().is_empty());
        menu.confirm();
        assert_eq!(*fired.borrow(), vec![2]);
        assert!(!menu.is_open());
    }

    #[test]
    fn starts_closed_with_the_first_enabled_item_preselected() {
        let dropdown = Dropdown::builder()
            .item_disabled("Rename")
            .item("Duplicate")
            .item("Delete")
            .build();
        assert!(!dropdown.is_open());
        assert_eq!(dropdown.selected_index(), Some(1));
    }

    #[test]
    fn open_close_toggle_round_trip() {
        let mut dropdown = Dropdown::builder().item("Delete").build();
        dropdown.open();
        assert!(dropdown.is_open());
        dropdown.close();
        assert!(!dropdown.is_open());
        dropdown.toggle();
        assert!(dropdown.is_open());
        dropdown.toggle();
        assert!(!dropdown.is_open());
    }

    #[test]
    fn confirm_runs_on_select_and_closes() {
        let fired = Rc::new(RefCell::new(None));
        let fired_in = Rc::clone(&fired);
        let mut dropdown = Dropdown::builder()
            .item("Duplicate")
            .item("Delete")
            .on_select(move |index| *fired_in.borrow_mut() = Some(index))
            .build();
        dropdown.open();
        dropdown.move_down();
        dropdown.confirm();
        assert_eq!(*fired.borrow(), Some(1));
        assert!(
            !dropdown.is_open(),
            "confirming an action closes the dropdown"
        );
    }

    #[test]
    fn confirm_on_a_disabled_item_neither_fires_nor_closes() {
        let fired = Rc::new(RefCell::new(false));
        let fired_in = Rc::clone(&fired);
        let mut dropdown = Dropdown::builder()
            .item_disabled("Rename")
            .on_select(move |_| *fired_in.borrow_mut() = true)
            .build();
        dropdown.open();
        assert_eq!(dropdown.selected_index(), None, "every item is disabled");
        dropdown.confirm();
        assert!(!*fired.borrow());
        assert!(
            dropdown.is_open(),
            "a guarded confirm must not close either, matching Select::confirm"
        );
    }

    #[test]
    fn enter_key_confirms_and_closes_without_double_firing() {
        let fired = Rc::new(RefCell::new(0));
        let fired_in = Rc::clone(&fired);
        let mut dropdown = Dropdown::builder()
            .item("Delete")
            .on_select(move |_| *fired_in.borrow_mut() += 1)
            .build();
        dropdown.open();
        KeyboardInteractable::handle_key_down(&mut dropdown, "Enter");
        assert_eq!(*fired.borrow(), 1);
        assert!(!dropdown.is_open());
    }

    #[test]
    fn arrow_keys_navigate_without_closing() {
        let mut dropdown = Dropdown::builder().item("A").item("B").build();
        dropdown.open();
        KeyboardInteractable::handle_key_down(&mut dropdown, "ArrowDown");
        assert_eq!(dropdown.selected_index(), Some(1));
        assert!(dropdown.is_open());
    }

    #[test]
    fn focus_delegates_to_the_inner_menu_list() {
        let mut dropdown = Dropdown::builder().item("Delete").build();
        assert!(!dropdown.is_focused());
        dropdown.focus();
        assert!(dropdown.is_focused());
        dropdown.blur();
        assert!(!dropdown.is_focused());
    }
}
