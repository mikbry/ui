#![cfg(target_arch = "wasm32")]

use mikui_core::theme::{ColorTheme, ThemeMode};
use mikui_web::{utils::document, utils::window, ContrastMode, WebApp};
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
fn contrast_switches_in_memory_when_browser_storage_is_denied() {
    let _blocked = BlockedStorage::install();
    let root = document().create_element("div").unwrap();
    root.set_id("contrast-without-storage");
    document().body().unwrap().append_child(&root).unwrap();
    let mut app = WebApp::new("contrast-without-storage").unwrap();
    assert_eq!(app.get_contrast_mode(), ContrastMode::Standard);
    let mut peer = WebApp::new("contrast-without-storage").unwrap();
    app.set_contrast_mode(ContrastMode::High).unwrap();
    assert_eq!(peer.get_contrast_mode(), ContrastMode::High);
    peer.mount().unwrap();
    peer.set_theme_mode(ThemeMode::Dark).unwrap();
    peer.set_color_theme(ColorTheme::Rose).unwrap();
    drop(app);
    drop(peer);
    // The preference belongs to the live document, not the lifetime of an app
    // or a successful storage write.
    let mut app = WebApp::new("contrast-without-storage").unwrap();
    assert_eq!(app.get_contrast_mode(), ContrastMode::High);
    assert!(document()
        .body()
        .unwrap()
        .class_list()
        .contains("mikui-high-contrast"));
    app.set_contrast_mode(ContrastMode::Standard).unwrap();
    assert!(!document()
        .body()
        .unwrap()
        .class_list()
        .contains("mikui-high-contrast"));
    root.remove();
}

#[wasm_bindgen_test]
fn contrast_is_opt_in_persisted_and_reversible_without_replacing_theme_choices() {
    let storage = window().local_storage().unwrap().unwrap();
    for key in [
        "mikui-contrast-mode",
        "mikui-theme-mode",
        "mikui-color-theme",
    ] {
        storage.remove_item(key).unwrap();
    }
    let root = document().create_element("div").unwrap();
    root.set_id("contrast-test");
    document().body().unwrap().append_child(&root).unwrap();
    let classes = document().body().unwrap().class_list();
    let mut app = WebApp::new("contrast-test").unwrap();
    let mut peer = WebApp::new("contrast-test").unwrap();
    assert_eq!(app.get_contrast_mode(), ContrastMode::Standard);
    assert_eq!(app.get_theme_mode(), ThemeMode::Light);
    assert!(!classes.contains("mikui-high-contrast"));
    app.set_theme_mode(ThemeMode::Dark).unwrap();
    app.set_color_theme(ColorTheme::Blue).unwrap();
    app.set_contrast_mode(ContrastMode::High).unwrap();
    assert_eq!(peer.get_contrast_mode(), ContrastMode::High);
    peer.mount().unwrap();
    assert!(classes.contains("mikui-high-contrast"));
    assert_eq!(
        storage.get_item("mikui-contrast-mode").unwrap().as_deref(),
        Some("high")
    );
    peer.set_theme_mode(ThemeMode::Dark).unwrap();
    peer.set_color_theme(ColorTheme::Blue).unwrap();
    assert_eq!(
        storage.get_item("mikui-contrast-mode").unwrap().as_deref(),
        Some("high")
    );
    assert!(classes.contains("mikui-high-contrast"));
    assert!(classes.contains("dark"));
    let mut reloaded = WebApp::new("contrast-test").unwrap();
    assert_eq!(reloaded.get_contrast_mode(), ContrastMode::High);
    assert_eq!(reloaded.get_theme_mode(), ThemeMode::Dark);
    assert_eq!(reloaded.get_color_theme(), &ColorTheme::Blue);
    reloaded.set_theme_mode(ThemeMode::Light).unwrap();
    reloaded.set_color_theme(ColorTheme::Rose).unwrap();
    assert!(classes.contains("mikui-high-contrast"));
    reloaded.set_contrast_mode(ContrastMode::Standard).unwrap();
    assert_eq!(app.get_contrast_mode(), ContrastMode::Standard);
    peer.mount().unwrap();
    assert!(!classes.contains("mikui-high-contrast"));
    let restored = WebApp::new("contrast-test").unwrap();
    assert_eq!(restored.get_contrast_mode(), ContrastMode::Standard);
    assert_eq!(restored.get_theme_mode(), ThemeMode::Light);
    assert_eq!(restored.get_color_theme(), &ColorTheme::Rose);
    // An external stale storage value cannot replace the live selection.
    // Fresh-document defaults and malformed values are covered by the Chrome
    // fixture, which performs real navigations and reloads.
    storage.set_item("mikui-contrast-mode", "high").unwrap();
    assert_eq!(
        WebApp::new("contrast-test").unwrap().get_contrast_mode(),
        ContrastMode::Standard
    );
    for key in [
        "mikui-contrast-mode",
        "mikui-theme-mode",
        "mikui-color-theme",
    ] {
        storage.remove_item(key).unwrap();
    }
    root.remove();
}
