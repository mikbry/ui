#![cfg(target_arch = "wasm32")]
//! Delayed updates reconcile ordinary element semantics in a real browser.
use mikui_core::components::Progress;
use mikui_web::{document, Mikui};
use std::time::Duration;
use wasm_bindgen_futures::JsFuture;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
async fn timed_update_expires_only_the_owned_range_value() {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let mount = Mikui::new()
        .unwrap()
        .child(
            Progress::new("Export")
                .value(12.)
                .show_value(true)
                .value_after(Duration::from_millis(20), None),
        )
        .mount()
        .unwrap();
    let bar = mount
        .root()
        .query_selector("[role=progressbar]")
        .unwrap()
        .unwrap();
    assert_eq!(bar.get_attribute("aria-valuenow").as_deref(), Some("12"));
    bar.set_attribute("data-host", "keep").unwrap();
    JsFuture::from(js_sys::Promise::new(&mut |resolve, _| {
        web_sys::window()
            .unwrap()
            .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, 70)
            .unwrap();
    }))
    .await
    .unwrap();
    assert!(!bar.has_attribute("aria-valuenow"));
    assert_eq!(bar.get_attribute("data-host").as_deref(), Some("keep"));
    assert_eq!(
        bar.get_attribute("aria-valuetext").as_deref(),
        Some("In progress")
    );
    assert_eq!(
        bar.query_selector("[data-slot=progress-value]")
            .unwrap()
            .unwrap()
            .text_content()
            .as_deref(),
        Some("In progress")
    );
    host.remove();
}
