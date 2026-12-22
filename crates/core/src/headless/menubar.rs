//! Shared interaction state for horizontal menubars with command menus.

use crate::input::Key;

use super::{MenuList, MenuListItem};

/// One top-level trigger and its command rows.
#[derive(Clone, Debug)]
pub struct MenubarMenu {
    label: String,
    disabled: bool,
    items: Vec<MenuListItem>,
}

impl MenubarMenu {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            disabled: false,
            items: Vec::new(),
        }
    }

    pub fn item(mut self, label: impl Into<String>) -> Self {
        self.items.push(MenuListItem::new(label));
        self
    }

    pub fn item_disabled(mut self, label: impl Into<String>) -> Self {
        self.items.push(MenuListItem::new(label).disabled());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    pub fn is_disabled(&self) -> bool {
        self.disabled
    }

    pub fn items(&self) -> &[MenuListItem] {
        &self.items
    }
}

/// A command's construction-order indices, including disabled slots.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenubarSelection {
    pub menu: usize,
    pub item: usize,
}

/// Focus target after opening, navigating, selecting, or dismissing a menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenubarFocus {
    Trigger(usize),
    Item(MenubarSelection),
    Popup(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenubarKeyResult {
    Ignored,
    Handled,
    /// Restore the trigger, then allow the host's normal Tab traversal.
    Tab,
    Selected(MenubarSelection),
}

/// A single roving trigger and at most one open menu. The host owns physical
/// focus and dispatches selected actions after applying the new state.
pub struct Menubar {
    menus: Vec<MenubarMenu>,
    active: Option<usize>,
    popup: Option<MenuList>,
}

impl Menubar {
    pub fn new(menus: Vec<MenubarMenu>) -> Self {
        let active = menus.iter().position(|menu| !menu.disabled);
        Self {
            menus,
            active,
            popup: None,
        }
    }

    pub fn menus(&self) -> &[MenubarMenu] {
        &self.menus
    }

    pub fn active_menu(&self) -> Option<usize> {
        self.active
    }

    pub fn open_menu(&self) -> Option<usize> {
        self.popup.as_ref().and(self.active)
    }

    pub fn focus_target(&self) -> Option<MenubarFocus> {
        let menu = self.active?;
        Some(match &self.popup {
            None => MenubarFocus::Trigger(menu),
            Some(popup) => popup
                .selected_index()
                .map(|item| MenubarFocus::Item(MenubarSelection { menu, item }))
                .unwrap_or(MenubarFocus::Popup(menu)),
        })
    }

    /// The host observed focus move to a trigger.
    pub fn focus_trigger(&mut self, menu: usize) {
        if self.enabled(menu) {
            self.close();
            self.active = Some(menu);
        }
    }

    pub fn close(&mut self) {
        self.popup = None;
    }

    pub fn press_trigger(&mut self, menu: usize) -> bool {
        if !self.enabled(menu) {
            return false;
        }
        if self.open_menu() == Some(menu) {
            self.close();
        } else {
            self.open(menu, false);
        }
        true
    }

    /// Pointer movement switches an open menu, leaving a closed bar alone.
    pub fn hover_trigger(&mut self, menu: usize) -> bool {
        if self.popup.is_none() || self.active == Some(menu) || !self.enabled(menu) {
            return false;
        }
        self.open(menu, false);
        true
    }

    pub fn focus_item(&mut self, selection: MenubarSelection) -> bool {
        if self.open_menu() != Some(selection.menu) {
            return false;
        }
        let popup = self.popup.as_mut().unwrap();
        if popup
            .items()
            .get(selection.item)
            .is_some_and(|item| !item.is_disabled())
        {
            popup.select_index(selection.item);
            return true;
        }
        false
    }

    pub fn press_item(&mut self, selection: MenubarSelection) -> Option<MenubarSelection> {
        if !self.focus_item(selection) {
            return None;
        }
        self.close();
        Some(selection)
    }

    pub fn key_down(&mut self, key: &Key) -> MenubarKeyResult {
        use MenubarKeyResult::{Handled, Ignored, Selected, Tab};

        let Some(menu) = self.active else {
            return Ignored;
        };
        match key {
            Key::Left | Key::Right => {
                let len = self.menus.len();
                let next = (1..=len)
                    .map(|step| {
                        if *key == Key::Left {
                            (menu + len - step) % len
                        } else {
                            (menu + step) % len
                        }
                    })
                    .find(|&index| self.enabled(index))
                    .unwrap_or(menu);
                if self.popup.is_some() && next != menu {
                    self.open(next, false);
                } else {
                    self.active = Some(next);
                }
            }
            Key::Home | Key::End => {
                if let Some(popup) = &mut self.popup {
                    let enabled = |item: &MenuListItem| !item.is_disabled();
                    let index = if *key == Key::Home {
                        popup.items().iter().position(enabled)
                    } else {
                        popup.items().iter().rposition(enabled)
                    };
                    if let Some(index) = index {
                        popup.select_index(index);
                    }
                } else {
                    self.active = if *key == Key::Home {
                        self.menus.iter().position(|menu| !menu.disabled)
                    } else {
                        self.menus.iter().rposition(|menu| !menu.disabled)
                    };
                }
            }
            Key::Up | Key::Down => match &mut self.popup {
                Some(popup) if *key == Key::Up => popup.move_up(),
                Some(popup) => popup.move_down(),
                None => self.open(menu, *key == Key::Up),
            },
            Key::Escape if self.popup.is_some() => self.close(),
            Key::Tab if self.popup.is_some() => {
                self.close();
                return Tab;
            }
            key if key.is_activation() => match self.focus_target() {
                Some(MenubarFocus::Trigger(_)) => self.open(menu, false),
                Some(MenubarFocus::Item(selection)) => {
                    self.close();
                    return Selected(selection);
                }
                _ => {}
            },
            _ => return Ignored,
        }
        Handled
    }

    fn enabled(&self, menu: usize) -> bool {
        self.menus.get(menu).is_some_and(|menu| !menu.disabled)
    }

    fn open(&mut self, menu: usize, last: bool) {
        let mut builder = MenuList::builder();
        for item in self.menus[menu].items() {
            builder = if item.is_disabled() {
                builder.item_disabled(item.label())
            } else {
                builder.item(item.label())
            };
        }
        let mut popup = builder.build();
        if last {
            // Moving up from the first enabled row wraps to the last.
            popup.move_up();
        }
        self.active = Some(menu);
        self.popup = Some(popup);
    }
}

/// Roving trigger index for a retained bar. Popup ownership comes from the
/// shared overlay stack, which also handles Escape, outside dismissal and clipping.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct RovingBar {
    pub active: Option<usize>,
}

impl RovingBar {
    pub fn target(self, key: &str, rtl: bool, enabled: &[bool]) -> Option<usize> {
        match key {
            "Home" => enabled.iter().position(|&enabled| enabled),
            "End" => enabled.iter().rposition(|&enabled| enabled),
            "ArrowLeft" | "ArrowRight" => {
                let active = self.active?;
                let len = enabled.len();
                let previous = (key == "ArrowLeft") != rtl;
                (1..=len)
                    .map(|step| {
                        if previous {
                            (active + len - step) % len
                        } else {
                            (active + step) % len
                        }
                    })
                    .find(|&index| enabled[index])
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model() -> Menubar {
        Menubar::new(vec![
            MenubarMenu::new("File")
                .item_disabled("Inactive")
                .item("Open")
                .item("Close"),
            MenubarMenu::new("Edit").disabled(true).item("Rename"),
            MenubarMenu::new("View").item("Zoom"),
            MenubarMenu::new("Help").item_disabled("About"),
        ])
    }

    fn item(menu: usize, item: usize) -> MenubarFocus {
        MenubarFocus::Item(MenubarSelection { menu, item })
    }

    #[test]
    fn roves_and_switches_menus_with_wrapping() {
        let mut bar = model();
        assert_eq!(bar.focus_target(), Some(MenubarFocus::Trigger(0)));
        bar.key_down(&Key::Left);
        assert_eq!(bar.focus_target(), Some(MenubarFocus::Trigger(3)));
        bar.key_down(&Key::Home);
        bar.key_down(&Key::Down);
        assert_eq!(bar.focus_target(), Some(item(0, 1)));
        bar.key_down(&Key::Right);
        assert_eq!(bar.focus_target(), Some(item(2, 0)));
        bar.key_down(&Key::Right);
        assert_eq!(bar.focus_target(), Some(MenubarFocus::Popup(3)));
        assert_eq!(bar.key_down(&Key::Enter), MenubarKeyResult::Handled);
        bar.key_down(&Key::Right);
        assert_eq!(bar.focus_target(), Some(item(0, 1)));
    }

    #[test]
    fn navigates_enabled_items_and_restores_the_trigger() {
        let mut bar = model();
        bar.key_down(&Key::Up);
        assert_eq!(bar.focus_target(), Some(item(0, 2)));
        bar.key_down(&Key::Down);
        assert_eq!(bar.focus_target(), Some(item(0, 1)));
        bar.key_down(&Key::End);
        assert_eq!(bar.focus_target(), Some(item(0, 2)));
        bar.key_down(&Key::Home);
        assert_eq!(
            bar.key_down(&Key::Space),
            MenubarKeyResult::Selected(MenubarSelection { menu: 0, item: 1 })
        );
        assert_eq!(bar.focus_target(), Some(MenubarFocus::Trigger(0)));
        assert_eq!(bar.key_down(&Key::Escape), MenubarKeyResult::Ignored);

        bar.key_down(&Key::Enter);
        assert_eq!(bar.key_down(&Key::Escape), MenubarKeyResult::Handled);
        assert_eq!(bar.focus_target(), Some(MenubarFocus::Trigger(0)));
        bar.key_down(&Key::Enter);
        assert_eq!(bar.key_down(&Key::Tab), MenubarKeyResult::Tab);
        assert_eq!(bar.focus_target(), Some(MenubarFocus::Trigger(0)));
        assert_eq!(bar.key_down(&Key::Tab), MenubarKeyResult::Ignored);
    }

    #[test]
    fn pointer_and_focus_share_the_same_selection() {
        let mut bar = model();
        assert!(!bar.hover_trigger(2));
        assert!(!bar.press_trigger(1));
        assert!(bar.press_trigger(0));
        assert!(!bar.hover_trigger(1));
        assert!(bar.hover_trigger(2));
        assert_eq!(bar.focus_target(), Some(item(2, 0)));
        assert_eq!(bar.press_item(MenubarSelection { menu: 0, item: 1 }), None);
        assert!(bar.hover_trigger(0));
        assert!(!bar.focus_item(MenubarSelection { menu: 0, item: 0 }));
        let command = MenubarSelection { menu: 0, item: 2 };
        assert_eq!(bar.press_item(command), Some(command));
        assert_eq!(bar.open_menu(), None);
        assert!(bar.press_trigger(0));
        assert!(bar.press_trigger(0));
        assert_eq!(bar.open_menu(), None);
        bar.press_trigger(0);
        bar.focus_trigger(2);
        assert_eq!(bar.focus_target(), Some(MenubarFocus::Trigger(2)));
    }

    #[test]
    fn empty_and_all_disabled_bars_have_no_tab_stop() {
        for mut bar in [
            Menubar::new(vec![]),
            Menubar::new(vec![MenubarMenu::new("File").disabled(true)]),
        ] {
            assert_eq!(bar.focus_target(), None);
            assert_eq!(bar.key_down(&Key::Right), MenubarKeyResult::Ignored);
            assert!(!bar.press_trigger(0));
        }
    }
}
