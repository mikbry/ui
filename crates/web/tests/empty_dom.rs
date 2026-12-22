#![cfg(target_arch = "wasm32")]

use mikui_core::components::Empty;
use mikui_web::prelude::*;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn explicit_width_utility_survives_the_default_empty_geometry() {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    host.set_attribute("style", "width: 480px").unwrap();
    document().body().unwrap().append_child(&host).unwrap();
    let style = document().create_element("style").unwrap();
    style.set_text_content(Some(".w-64 { width: 256px; }"));
    document().body().unwrap().append_child(&style).unwrap();
    let mount = Mikui::new()
        .unwrap()
        .child(Empty::new("No files").class("w-64"))
        .mount()
        .unwrap();
    let root = mount
        .root()
        .query_selector("[data-slot=empty]")
        .unwrap()
        .unwrap();
    assert_eq!(root.get_bounding_client_rect().width(), 256.);
    drop(mount);
    style.remove();
    host.remove();
}

#[wasm_bindgen_test]
fn breakpoint_width_keeps_stretch_until_the_rule_applies() {
    use mikui_core::components::View;
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    host.set_attribute("style", "width: 480px").unwrap();
    document().body().unwrap().append_child(&host).unwrap();
    let style = document().create_element("style").unwrap();
    style.set_text_content(Some(
        ".w-full{width:100%}.items-center{display:flex;flex-direction:column;align-items:center}",
    ));
    document().body().unwrap().append_child(&style).unwrap();
    let mount = Mikui::new()
        .unwrap()
        .child(
            View::new()
                .class("flex flex-col items-center")
                .child(Empty::new("No files").class("sm:w-64")),
        )
        .mount()
        .unwrap();
    let root = mount
        .root()
        .query_selector("[data-slot=empty]")
        .unwrap()
        .unwrap();
    assert_eq!(root.get_bounding_client_rect().width(), 480.);
    style.set_text_content(Some(r".w-full{width:100%}.sm\:w-64{width:256px}"));
    assert_eq!(root.get_bounding_client_rect().width(), 256.);
    drop(mount);
    style.remove();
    host.remove();
}
