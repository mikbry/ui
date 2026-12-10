//! #565: `use mikui_web::*;` must resolve to the same names as
//! `use mikui_web::prelude::*;` — the crate root re-exports the same
//! contract instead of requiring the `prelude` module.
//!
//! Deliberately avoids `use mikui_web::prelude::*;` (see `web_smoke.rs` for
//! the prelude-import equivalent) so a regression that stops re-exporting a
//! name at the crate root — while leaving `prelude` untouched — still fails
//! here.

use mikui_web::*;

#[test]
fn root_glob_exposes_the_same_contract_types_as_prelude() {
    fn assert_send_or_anything<T>() {}
    assert_send_or_anything::<Button>();
    assert_send_or_anything::<View>();
    assert_send_or_anything::<Text>();
    assert_send_or_anything::<ButtonVariant>();
    assert_send_or_anything::<TextVariant>();
    assert_send_or_anything::<MikuiError>();
}

#[test]
fn root_glob_exposes_the_web_backend_entry_point() {
    let core = mikui_core::components::Mikui::new().child(Text::new("hello"));
    assert_eq!(core.tree().nodes().count(), 2);

    let registry = WebRendererRegistry::with_defaults();
    assert!(!registry.has_fallback());

    // `Mikui::new` only exists on the web backend's own high-level entry
    // point — `mikui_core::components::Mikui` (the component type the core
    // prelude also exports as `Mikui`) has no such constructor. Naming the
    // fn pointer's type pins which `Mikui` the glob actually resolved to.
    let _ctor: fn() -> Result<Mikui, wasm_bindgen::JsValue> = Mikui::new;
    let _app_ctor: fn(&str) -> Result<WebApp, wasm_bindgen::JsValue> = WebApp::new;

    fn assert_send_or_anything<T>() {}
    assert_send_or_anything::<WebRenderer>();
}
