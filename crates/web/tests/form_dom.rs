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

#[wasm_bindgen_test]
fn submit_can_update_the_same_mount() {
    use mikui_web::prelude::DomMount;
    use std::{cell::RefCell, rc::Weak};

    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let app = Mikui::new().unwrap();
    host.remove_attribute("id").unwrap();

    let slot = Rc::new(RefCell::new(Weak::<DomMount>::new()));
    let callback = slot.clone();
    let form = Form::new(
        View::new()
            .child(TextField::new("ok").required(true))
            .child(Button::new("Submit").submit()),
    )
    .on_submit(move || {
        let mount = callback.borrow().upgrade().unwrap();
        let id = mount
            .tree()
            .nodes()
            .find(|node| matches!(node.kind, mikui_runtime::NodeKind::TextField(_)))
            .unwrap()
            .id;
        assert!(mount
            .set_text_field_state(id, "", "Cleared", false)
            .unwrap());
    });
    let mount = Rc::new(app.child(form).mount().unwrap());
    *slot.borrow_mut() = Rc::downgrade(&mount);
    let el = |selector| mount.root().query_selector(selector).unwrap().unwrap();
    el("form button").dyn_into::<HtmlElement>().unwrap().click();
    let field = el("form input").dyn_into::<HtmlInputElement>().unwrap();
    assert_eq!(field.value(), "");
    assert_eq!(field.placeholder(), "Cleared");
    drop(mount);
    host.remove();
}

#[cfg(feature = "webgpu")]
#[wasm_bindgen_test]
async fn canvas_enter_activates_and_submits_a_valid_form_once() {
    use mikui_graphics::{WgpuRendererRegistry, WgpuTheme};
    use web_sys::{HtmlCanvasElement, KeyboardEvent, KeyboardEventInit};

    let doc = document();
    let canvas: HtmlCanvasElement = doc.create_element("canvas").unwrap().dyn_into().unwrap();
    canvas.style().set_css_text("width:360px;height:180px");
    doc.body().unwrap().append_child(&canvas).unwrap();

    let presses = Rc::new(Cell::new(0));
    let submits = Rc::new(Cell::new(0));
    let count_press = presses.clone();
    let count_submit = submits.clone();
    let form = Form::new(
        View::new()
            .child(TextField::new("valid").required(true))
            .child(
                Button::new("Submit")
                    .submit()
                    .on_press(move || count_press.set(count_press.get() + 1)),
            ),
    )
    .on_submit(move || count_submit.set(count_submit.get() + 1));
    let handle = mikui_web::canvas::mount(
        canvas.clone(),
        mikui_core::components::Mikui::new().child(form),
        WgpuRendererRegistry::with_defaults(),
        WgpuTheme::default(),
        Box::new(mikui_text::BitmapTextSystem::new()),
        None,
        None,
        None,
    )
    .await
    .unwrap();
    canvas.focus().unwrap();
    let options = KeyboardEventInit::new();
    options.set_key("Enter");
    options.set_cancelable(true);
    for kind in ["keydown", "keyup"] {
        let event = KeyboardEvent::new_with_keyboard_event_init_dict(kind, &options).unwrap();
        canvas.dispatch_event(&event).unwrap();
    }
    assert_eq!(presses.get(), 1);
    assert_eq!(submits.get(), 1);
    drop(handle);
    canvas.remove();
}
