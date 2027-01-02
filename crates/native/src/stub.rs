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

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
pub(crate) mod system_text {
    use crate::system_text::{FaceId, PathCommand, Picture, ShapeRequest, Shaped};

    pub(crate) fn shape(_request: &ShapeRequest<'_>) -> Shaped {
        Shaped::default()
    }

    pub(crate) fn shape_in(_request: &ShapeRequest<'_>, _face: FaceId) -> Option<Shaped> {
        None
    }

    pub(crate) fn outline(_face: FaceId, _glyph: u32) -> Option<Vec<PathCommand>> {
        None
    }

    pub(crate) fn picture(_face: FaceId, _glyph: u32, _size_px: u32) -> Option<Picture> {
        None
    }

    pub(crate) fn language() -> Option<String> {
        None
    }

    pub(crate) fn line_breaks(_text: &str, _language: Option<&str>) -> Option<Vec<usize>> {
        None
    }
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
        assert_eq!(poll_actions(), Vec::<MenuItemId>::new());
    }

    #[test]
    fn install_status_item_returns_a_handle_and_poll_actions_stays_empty() {
        let _handle = install_status_item(&StatusItem::new().title("42%"));
        assert_eq!(poll_actions(), Vec::<MenuItemId>::new());
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    #[test]
    fn system_text_covers_nothing() {
        let request = crate::system_text::ShapeRequest {
            text: "a",
            weight: 400,
            italic: false,
            language: None,
            rtl: false,
        };
        assert!(system_text::shape(&request).runs.is_empty());
        assert_eq!(system_text::line_breaks("a", None), None);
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
