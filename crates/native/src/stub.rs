//! Non-macOS backend: every function is a documented no-op. v1 (#555) is
//! macOS-only; this exists purely so calling code builds and runs
//! unchanged on every other target instead of needing its own
//! `#[cfg(target_os = "macos")]`. A future Windows/Linux backend
//! replaces this module's contents, not its callers' code.

use std::ffi::c_void;

use crate::{MenuBar, MenuItemId, StatusItem, VibrancyMaterial, VibrancyState};

pub(crate) fn install_menu_bar(_menu_bar: &MenuBar) {}

pub(crate) struct StatusItemHandleImpl;

pub(crate) fn install_status_item(_config: &StatusItem) -> StatusItemHandleImpl {
    StatusItemHandleImpl
}

pub(crate) fn poll_actions() -> Vec<MenuItemId> {
    Vec::new()
}

#[derive(Debug)]
pub(crate) struct VibrancyHandleImpl;

pub(crate) fn install_vibrancy(
    _ns_view: *mut c_void,
    _material: VibrancyMaterial,
    _state: VibrancyState,
) -> VibrancyHandleImpl {
    VibrancyHandleImpl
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
    fn standard_commands_build_and_install() {
        let edit = Menu::new("Edit")
            .item(MenuItem::copy("Copy"))
            .item(MenuItem::select_all("Select All"));
        install_menu_bar(&MenuBar::new().menu(edit));
        assert_eq!(poll_actions(), Vec::new());
    }

    #[test]
    fn install_status_item_returns_a_handle_and_poll_actions_stays_empty() {
        let _handle = install_status_item(&StatusItem::new().title("42%"));
        assert_eq!(poll_actions(), Vec::new());
    }

    #[test]
    fn install_vibrancy_is_a_no_op_and_returns_a_handle() {
        let _handle = install_vibrancy(
            std::ptr::null_mut(),
            VibrancyMaterial::default(),
            VibrancyState::default(),
        );
    }
}
