#![cfg(target_arch = "wasm32")]

use mikui_core::components::{Button, Form, TextField, View};
use mikui_web::{utils::document, Mikui};
use std::{cell::Cell, rc::Rc};
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;
use web_sys::{HtmlElement, HtmlInputElement};
wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn submit_obeys_browser_validation_and_fires_once() {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let app = Mikui::new().unwrap();
    host.remove_attribute("id").unwrap();
    let calls = Rc::new(Cell::new(0));
    let counter = calls.clone();
    let mount = app
        .child(
            Form::new(
                View::new()
                    .child(TextField::new("").required(true))
                    .child(Button::new("Cancel"))
                    .child(Button::new("Submit").submit()),
            )
            .on_submit(move || counter.set(counter.get() + 1)),
        )
        .mount()
        .unwrap();
    let el = |selector| mount.root().query_selector(selector).unwrap().unwrap();
    let submit = el("form button[type=submit]")
        .dyn_into::<HtmlElement>()
        .unwrap();
    let input = el("form input").dyn_into::<HtmlInputElement>().unwrap();
    submit.click();
    assert_eq!(calls.get(), 0);
    input.set_value("ok");
    el("form button[type=button]")
        .dyn_into::<HtmlElement>()
        .unwrap()
        .click();
    assert_eq!(calls.get(), 0);
    submit.click();
    assert_eq!(calls.get(), 1);
    drop(mount);
    host.remove();
}
