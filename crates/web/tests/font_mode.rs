#![cfg(target_arch = "wasm32")]

use mikui_web::{utils::document, utils::window, FontMode, Mikui, WebApp};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

struct BlockedStorage(js_sys::Function);

impl BlockedStorage {
    fn install() -> Self {
        use wasm_bindgen::JsCast;
        let restore = js_sys::Function::new_no_args(
            "const descriptor = Object.getOwnPropertyDescriptor(window, 'localStorage');
             Object.defineProperty(window, 'localStorage', { configurable: true,
               get() { throw new DOMException('Denied', 'SecurityError'); } });
             return () => Object.defineProperty(window, 'localStorage', descriptor);",
        )
        .call0(&wasm_bindgen::JsValue::NULL)
        .unwrap()
        .dyn_into()
        .unwrap();
        Self(restore)
    }
}

impl Drop for BlockedStorage {
    fn drop(&mut self) {
        self.0.call0(&wasm_bindgen::JsValue::NULL).unwrap();
    }
}

#[wasm_bindgen_test]
fn font_preference_preserves_nodes_and_is_shared_across_settings_and_mounts() {
    let root = document().create_element("div").unwrap();
    root.set_id("font-owner");
    root.set_inner_html("<button>Existing action</button><input value='Existing state'>");
    document().body().unwrap().append_child(&root).unwrap();
    let button = root.first_element_child().unwrap();
    let mut app = WebApp::new("font-owner").unwrap();
    app.set_font_mode(FontMode::Authored).unwrap();
    let peer = WebApp::new("font-owner").unwrap();
    app.set_font_mode(FontMode::Plain).unwrap();
    assert_eq!(peer.get_font_mode(), FontMode::Plain);
    peer.mount().unwrap();
    assert_eq!(root.first_element_child().unwrap(), button);
    assert!(document()
        .document_element()
        .unwrap()
        .class_list()
        .contains("mikui-plain-font"));
    let storage = window().local_storage().unwrap().unwrap();
    assert_eq!(
        storage.get_item("mikui-font-mode").unwrap().as_deref(),
        Some("plain")
    );
    // External stale storage never overrides the live document preference.
    storage.set_item("mikui-font-mode", "authored").unwrap();
    let mut peer = WebApp::new("font-owner").unwrap();
    assert_eq!(peer.get_font_mode(), FontMode::Plain);
    peer.set_theme_mode(mikui_core::theme::ThemeMode::Dark)
        .unwrap();
    peer.set_contrast_mode(mikui_web::ContrastMode::High)
        .unwrap();
    assert_eq!(app.get_font_mode(), FontMode::Plain);
    peer.set_font_mode(FontMode::Authored).unwrap();
    assert_eq!(app.get_font_mode(), FontMode::Authored);
    app.mount().unwrap();
    assert!(!document()
        .document_element()
        .unwrap()
        .class_list()
        .contains("mikui-plain-font"));
    assert_eq!(root.first_element_child().unwrap(), button);
    peer.set_contrast_mode(mikui_web::ContrastMode::Standard)
        .unwrap();
    storage.remove_item("mikui-font-mode").unwrap();
    root.remove();
}

#[wasm_bindgen_test]
fn normal_entry_point_retains_font_preference_without_storage() {
    let _blocked = BlockedStorage::install();
    let root = document().create_element("div").unwrap();
    root.set_id("app");
    document().body().unwrap().append_child(&root).unwrap();
    let ui = Mikui::new().unwrap();
    let app = ui.app();
    app.borrow_mut().set_font_mode(FontMode::Plain).unwrap();
    drop(ui);
    drop(app);
    let ui = Mikui::new().unwrap();
    assert_eq!(ui.app().borrow().get_font_mode(), FontMode::Plain);
    let mount = ui
        .child(mikui_core::components::Text::new("Mounted"))
        .mount()
        .unwrap();
    assert!(document()
        .document_element()
        .unwrap()
        .class_list()
        .contains("mikui-plain-font"));
    let mut peer = WebApp::new("app").unwrap();
    peer.set_font_mode(FontMode::Authored).unwrap();
    drop(mount);
    root.remove();
}
