//! Non-macOS backend: every function is a documented no-op. v1 (#555) is
//! macOS-only; this exists purely so calling code builds and runs
//! unchanged on every other target instead of needing its own
//! `#[cfg(target_os = "macos")]`. A future Windows/Linux backend
//! replaces this module's contents, not its callers' code.

use crate::{MenuBar, MenuItemId, StatusItem};

pub(crate) fn install_menu_bar(_menu_bar: &MenuBar) {}

pub(crate) struct StatusItemHandleImpl;

pub(crate) fn install_status_item(_config: &StatusItem) -> StatusItemHandleImpl {
    StatusItemHandleImpl
}

pub(crate) fn poll_actions() -> Vec<MenuItemId> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Menu, MenuItem};

    #[test]
    fn install_menu_bar_is_a_no_op() {
        let bar = MenuBar::new().menu(Menu::new("File").item(MenuItem::new(1, "Quit")));
        install_menu_bar(&bar);
    }

    #[test]
    fn install_status_item_returns_a_handle_and_poll_actions_stays_empty() {
        let _handle = install_status_item(&StatusItem::new().title("42%"));
        assert_eq!(poll_actions(), Vec::new());
    }
}
