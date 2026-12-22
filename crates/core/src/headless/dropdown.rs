use super::menu_list::{MenuList, MenuListBuilder, MenuListItem};
use super::traits::{Focusable, KeyboardInteractable};
use crate::overlay::{OverlayMenu, PopoverState};
use std::collections::BTreeMap;

/// Headless state for a dropdown menu (#271): a trigger opens an overlay
/// of one-shot actions, and picking one runs it and closes the overlay in
/// the same step.
///
/// `Dropdown` has no navigation or disabled-item logic of its own — it
/// embeds a [`MenuList`] (the same headless list #189 already built for a
/// pause menu) for that, and [`crate::overlay::PopoverState`] for whether
/// it's open. Each submenu is another `MenuList` keyed by its parent row.
/// At most one submenu is open. Activating a branch opens its submenu.
/// Activating a leaf calls the owning list's callback with its local index
/// and closes the entire dropdown.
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
    submenus: BTreeMap<usize, MenuList>,
    active_submenu: Option<usize>,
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
        self.close_submenu();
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

    /// The selected root row, which remains the owner while its submenu is open.
    pub fn selected_index(&self) -> Option<usize> {
        self.menu.selected_index()
    }

    pub fn is_selected(&self, index: usize) -> bool {
        self.menu.is_selected(index)
    }

    pub fn is_item_disabled(&self, index: usize) -> bool {
        self.menu.is_item_disabled(index)
    }

    /// Highlight an enabled root row without activating it. Selecting a
    /// different row closes the current child. Invalid and disabled rows
    /// leave the current path untouched.
    pub fn select_index(&mut self, index: usize) {
        if index < self.len() && !self.is_item_disabled(index) {
            if self.active_submenu != Some(index) {
                self.close_submenu();
            }
            self.menu.select_index(index);
        }
    }

    /// The child list owned by a root row, whether open or closed.
    pub fn submenu(&self, owner: usize) -> Option<&MenuList> {
        self.submenus.get(&owner)
    }

    /// The root row that owns the open child list.
    pub fn active_submenu(&self) -> Option<usize> {
        self.active_submenu
    }

    /// Highlight a child row only when it belongs to the currently open list.
    pub fn select_submenu_index(&mut self, owner: usize, index: usize) -> bool {
        if self.active_submenu != Some(owner) {
            return false;
        }
        let menu = self.submenus.get_mut(&owner).unwrap();
        if index >= menu.len() || menu.is_item_disabled(index) {
            return false;
        }
        menu.select_index(index);
        true
    }

    fn open_submenu(&mut self) {
        if !self.is_open() || self.active_submenu.is_some() {
            return;
        }
        let Some(owner) = self.selected_index() else {
            return;
        };
        if self.is_item_disabled(owner) {
            return;
        }
        if let Some(menu) = self.submenus.get_mut(&owner) {
            menu.select_first_enabled();
            self.active_submenu = Some(owner);
        }
    }

    /// Close the child level, leaving its owner selected in the root.
    pub fn close_submenu(&mut self) {
        self.active_submenu = None;
    }

    fn active_menu_mut(&mut self) -> &mut MenuList {
        match self.active_submenu {
            Some(owner) => self.submenus.get_mut(&owner).unwrap(),
            None => &mut self.menu,
        }
    }

    pub fn move_up(&mut self) {
        self.active_menu_mut().move_up();
    }

    pub fn move_down(&mut self) {
        self.active_menu_mut().move_down();
    }

    /// Open the selected branch or confirm a leaf in the active list.
    /// An absent or disabled selection leaves the dropdown open.
    pub fn confirm(&mut self) {
        if self.active_submenu.is_none()
            && self
                .selected_index()
                .is_some_and(|i| self.submenu(i).is_some())
        {
            self.open_submenu();
            return;
        }
        let menu = self.active_menu_mut();
        if menu.selected_item().is_some_and(|item| !item.is_disabled()) {
            menu.confirm();
            self.close();
        }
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
        match key {
            "Enter" | " " if !self.is_open() => {}
            "Enter" | " " => self.confirm(),
            "ArrowRight" => self.open_submenu(),
            "ArrowLeft" | "Escape" => self.close_submenu(),
            _ => self.active_menu_mut().handle_key_down(key),
        }
    }

    fn handle_key_up(&mut self, key: &str) {
        self.active_menu_mut().handle_key_up(key);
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
    submenus: BTreeMap<usize, MenuList>,
}

impl DropdownBuilder {
    pub fn new() -> Self {
        Self {
            menu: MenuList::builder(),
            submenus: BTreeMap::new(),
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

    /// Add a root row that opens a child list with its own action callback.
    pub fn submenu(mut self, label: impl Into<String>, menu: MenuList) -> Self {
        self.submenus.insert(self.menu.len(), menu);
        self.item(label)
    }

    /// Add a branch that is visible but cannot be opened.
    pub fn submenu_disabled(mut self, label: impl Into<String>, menu: MenuList) -> Self {
        self.submenus.insert(self.menu.len(), menu);
        self.item_disabled(label)
    }

    pub fn items<I, S>(mut self, labels: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.menu = self.menu.items(labels);
        self
    }

    /// Handle root leaf actions by their row index, including any branch rows
    /// in the index numbering.
    pub fn on_select<F: Fn(usize) + 'static>(mut self, f: F) -> Self {
        self.menu = self.menu.on_select(f);
        self
    }

    pub fn build(self) -> Dropdown {
        Dropdown {
            popover: PopoverState::new(),
            menu: self.menu.build(),
            submenus: self.submenus,
            active_submenu: None,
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
    fn nested_keyboard_routes_selection_and_activation_to_the_owning_list() {
        let actions = Rc::new(RefCell::new(Vec::new()));
        let child_actions = actions.clone();
        let root_actions = actions.clone();
        let mut child = MenuList::builder()
            .item_disabled("Unavailable")
            .items(["Copy", "Save"])
            .on_select(move |i| child_actions.borrow_mut().push(("child", i)))
            .build();
        child.select_index(0);
        let mut menu = Dropdown::builder()
            .items(["Open", "Print"])
            .submenu("Export", child)
            .item("Quit")
            .on_select(move |i| root_actions.borrow_mut().push(("root", i)))
            .build();
        menu.open();
        KeyboardInteractable::handle_key_down(&mut menu, "ArrowRight");
        assert_eq!(menu.active_submenu(), None);
        menu.select_index(2);
        KeyboardInteractable::handle_key_down(&mut menu, "ArrowRight");
        assert_eq!(menu.active_submenu(), Some(2));
        assert_eq!(menu.submenu(2).unwrap().selected_index(), Some(1));
        KeyboardInteractable::handle_key_down(&mut menu, "ArrowUp");
        assert_eq!(menu.submenu(2).unwrap().selected_index(), Some(2));
        assert_eq!(menu.selected_index(), Some(2));
        assert!(actions.borrow().is_empty());
        KeyboardInteractable::handle_key_down(&mut menu, "Enter");
        assert_eq!(*actions.borrow(), [("child", 2)]);
        assert!(!menu.is_open());
        assert_eq!(menu.active_submenu(), None);

        menu.open();
        menu.select_index(3);
        menu.confirm();
        assert_eq!(*actions.borrow(), [("child", 2), ("root", 3)]);
    }

    #[test]
    fn closing_a_child_restores_its_parent_and_reopening_resets_selection() {
        let mut menu = Dropdown::builder()
            .submenu(
                "Export",
                MenuList::builder().items(["Copy", "Save"]).build(),
            )
            .submenu("More", MenuList::builder().item("Print").build())
            .build();
        menu.open();
        menu.confirm();
        assert!(menu.select_submenu_index(0, 1));
        assert!(!menu.select_submenu_index(1, 0), "inactive owner");
        assert!(!menu.select_submenu_index(0, 2), "invalid index");
        for key in ["ArrowLeft", "Escape"] {
            KeyboardInteractable::handle_key_down(&mut menu, key);
            assert!(menu.is_open());
            assert_eq!(menu.active_submenu(), None);
            assert_eq!(menu.selected_index(), Some(0));
            KeyboardInteractable::handle_key_down(&mut menu, " ");
            assert_eq!(menu.active_submenu(), Some(0));
            assert_eq!(menu.submenu(0).unwrap().selected_index(), Some(0));
        }
        menu.select_index(1);
        assert_eq!(menu.active_submenu(), None);
        menu.confirm();
        assert_eq!(menu.active_submenu(), Some(1));
        menu.toggle();
        assert!(!menu.is_open());
        assert_eq!(menu.active_submenu(), None);
    }

    #[test]
    fn disabled_branches_and_unavailable_child_actions_cannot_confirm() {
        let actions = Rc::new(RefCell::new(Vec::new()));
        let child_actions = actions.clone();
        let mut unavailable = MenuList::builder()
            .item_disabled("Leaf")
            .on_select(move |i| child_actions.borrow_mut().push(i))
            .build();
        unavailable.select_index(0);
        assert_eq!(unavailable.selected_index(), Some(0));
        let mut menu = Dropdown::builder()
            .submenu_disabled("Disabled", MenuList::builder().item("Leaf").build())
            .submenu("Unavailable", unavailable)
            .submenu("Empty", MenuList::builder().build())
            .build();
        KeyboardInteractable::handle_key_down(&mut menu, "ArrowRight");
        assert_eq!(menu.active_submenu(), None, "closed root");
        menu.open();
        menu.select_index(0);
        assert_eq!(menu.selected_index(), Some(1));
        for owner in [1, 2] {
            menu.select_index(owner);
            menu.confirm();
            assert_eq!(menu.active_submenu(), Some(owner));
            assert_eq!(menu.submenu(owner).unwrap().selected_index(), None);
            assert!(!menu.select_submenu_index(owner, 0));
            KeyboardInteractable::handle_key_down(&mut menu, "ArrowDown");
            menu.confirm();
            assert_eq!(menu.submenu(owner).unwrap().selected_index(), None);
            assert_eq!(menu.active_submenu(), Some(owner));
            assert!(menu.is_open());
        }
        menu.close();
        assert_eq!(menu.active_submenu(), None);
        assert!(actions.borrow().is_empty());
    }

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
