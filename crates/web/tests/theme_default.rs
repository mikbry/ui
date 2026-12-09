#![cfg(target_arch = "wasm32")]
//! Browser regression test for issue #550 (review follow-up).
//!
//! `WebApp::new()` used to initialize `theme_mode` to `ThemeMode::System`.
//! With no saved preference yet, `System` resolves purely from the
//! browser's `(prefers-color-scheme: dark)` media query — so a brand-new
//! app on a dark-OS machine added the `.dark` body class unconditionally,
//! regardless of #550's other half (aligning `styles.css`'s fallback
//! literals to `mikui-style`'s *light* catalog): those fallbacks only ever
//! resolve once `.dark` ISN'T applied, so the actual shipped default was
//! still dark on exactly the machines where it mattered most. The fix
//! initializes `theme_mode` to `ThemeMode::Light` instead — this test
//! mocks `window.matchMedia` to report a dark system preference and
//! confirms a fresh `WebApp` (no saved preference) still starts light.
//!
//! Runs against the DOM, so it needs a real browser:
//! `wasm-pack test --headless --chrome crates/web` (or `--firefox`).

use js_sys::{Function, Reflect};
use mikui_core::theme::ThemeMode;
use mikui_web::app::WebApp;
use mikui_web::utils::{document, window};
use wasm_bindgen::JsValue;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

/// Overrides `window.matchMedia` so every query reports a match — crude,
/// but `WebApp::is_system_dark_mode` only ever queries
/// `(prefers-color-scheme: dark)`, so this is a sufficient dark-system
/// simulation without depending on the real test runner's OS/browser
/// preference. Restores the original on drop so this doesn't leak into
/// whatever other `#[wasm_bindgen_test]` shares this page's `window`.
struct DarkSystemPreference {
    original: JsValue,
}

impl DarkSystemPreference {
    fn install() -> Self {
        let window = window();
        let key = JsValue::from_str("matchMedia");
        let original = Reflect::get(&window, &key).expect("window.matchMedia is a real property");
        let mock = Function::new_no_args("return { matches: true };");
        Reflect::set(&window, &key, &mock).expect("override window.matchMedia");
        Self { original }
    }
}

impl Drop for DarkSystemPreference {
    fn drop(&mut self) {
        let window = window();
        let _ = Reflect::set(&window, &JsValue::from_str("matchMedia"), &self.original);
    }
}

/// Removes any saved theme preference — the precondition this test is
/// actually about (a user who has never picked a theme on this device).
fn clear_saved_theme_preferences() {
    if let Ok(Some(storage)) = window().local_storage() {
        let _ = storage.remove_item("mikui-theme-mode");
        let _ = storage.remove_item("mikui-color-theme");
    }
}

/// Appends a fresh, empty `<div id="{id}">` to `<body>` — `WebApp::new`
/// requires its root element to already exist in the document.
fn mount_root(id: &str) {
    let doc = document();
    let root = doc.create_element("div").expect("create div");
    root.set_id(id);
    doc.body()
        .expect("document body")
        .append_child(&root)
        .expect("append root");
}

#[wasm_bindgen_test]
fn new_app_defaults_to_light_under_a_dark_system_preference_with_no_saved_choice() {
    clear_saved_theme_preferences();
    let _dark_system = DarkSystemPreference::install();

    let root_id = "theme-default-light-root";
    mount_root(root_id);

    let app = WebApp::new(root_id).expect("WebApp::new");
    assert_eq!(
        app.get_theme_mode(),
        ThemeMode::Light,
        "a brand-new WebApp with no saved preference must default to \
         Light, not System — System would resolve dark here, since the \
         (mocked) system preference reports dark"
    );

    let body_classes = document().body().expect("document body").class_list();
    assert!(
        !body_classes.contains("dark"),
        "WebApp::new must not add the `dark` class to <body> when no \
         preference has been saved, even though the system preference \
         reports dark — the `.dark` class is what makes styles.css's \
         light-palette fallback literals moot (#550's other half only \
         resolves once `.dark` ISN'T applied)"
    );
}

#[wasm_bindgen_test]
fn new_app_still_resolves_dark_under_a_dark_system_preference_once_system_is_saved() {
    // The Light default above must not break the opposite, explicitly-
    // chosen case: a user who picked "system" (or whose saved preference
    // simply wasn't touched after an earlier `set_theme_mode(System)`)
    // still gets a real system-driven app once that preference exists.
    if let Ok(Some(storage)) = window().local_storage() {
        storage
            .set_item("mikui-theme-mode", "system")
            .expect("set saved theme mode");
    }
    let _dark_system = DarkSystemPreference::install();

    let root_id = "theme-default-respects-saved-system-root";
    mount_root(root_id);

    let app = WebApp::new(root_id).expect("WebApp::new");
    assert_eq!(
        app.get_theme_mode(),
        ThemeMode::System,
        "an explicitly-saved \"system\" preference must still be honored"
    );

    let body_classes = document().body().expect("document body").class_list();
    assert!(
        body_classes.contains("dark"),
        "a saved System preference under a dark system media query must \
         still add the `dark` class"
    );

    clear_saved_theme_preferences();
}
