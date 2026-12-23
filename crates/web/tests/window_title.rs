#![cfg(target_arch = "wasm32")]

use mikui_core::components::{Mikui as Core, Text};
use mikui_web::prelude::Mikui;
use mikui_web::utils::document;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn only_a_given_title_sets_the_document_title() {
    let document = document();
    let root = document.create_element("div").unwrap();
    root.set_id("app");
    document.body().unwrap().append_child(&root).unwrap();
    let before = document.title();
    document.set_title("page");
    let core = || Core::new().child(Text::new("hello"));

    let mounted = Mikui::from_core(core()).unwrap().mount().unwrap();
    assert_eq!(document.title(), "page");
    drop(mounted);

    let mounted = Mikui::from_core(core())
        .unwrap()
        .with_window_title("Hello")
        .mount()
        .unwrap();
    assert_eq!(document.title(), "Hello");
    drop(mounted);

    document.set_title(&before);
    root.remove();
}
