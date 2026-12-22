#![cfg(target_arch = "wasm32")]

use mikui_core::components::{Button, InputGroup, InputGroupAlign, TextField, Textarea};
use mikui_web::utils::document;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;
use web_sys::{Event, HtmlTextAreaElement};

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn native_group_textarea_grows_with_text_and_shrinks_when_cleared() {
    let doc = document();
    let host = doc.create_element("div").unwrap();
    host.set_id("app");
    doc.body().unwrap().append_child(&host).unwrap();
    let mount = mikui_web::prelude::Mikui::new()
        .unwrap()
        .child(
            InputGroup::textarea(Textarea::new("").autosize(true).accessible_name("Message"))
                .class("w-64")
                .action(InputGroupAlign::BlockEnd, Button::new("Send")),
        )
        .child(
            TextField::new("")
                .id("server")
                .accessible_name("Server URL"),
        )
        .mount()
        .unwrap();
    let area: HtmlTextAreaElement = mount
        .root()
        .query_selector("textarea")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap();
    let footer = mount.root().query_selector("button").unwrap().unwrap();
    assert_eq!(area.get_attribute("aria-label").as_deref(), Some("Message"));
    let input = mount.root().query_selector("#server").unwrap().unwrap();
    assert_eq!(
        input.get_attribute("aria-label").as_deref(),
        Some("Server URL")
    );
    let initial = area.get_bounding_client_rect().height();
    let initial_footer = footer.get_bounding_client_rect().top();
    assert_eq!(
        area.style().get_property_value("field-sizing").unwrap(),
        "content"
    );
    assert_eq!(initial, 64.0);
    area.set_value("One\nTwo\nThree\nFour\nFive\nSix");
    area.dispatch_event(&Event::new("input").unwrap()).unwrap();
    assert!(area.get_bounding_client_rect().height() > initial + 30.0);
    assert!(footer.get_bounding_client_rect().top() > initial_footer + 30.0);
    area.set_value("");
    area.dispatch_event(&Event::new("input").unwrap()).unwrap();
    assert_eq!(area.get_bounding_client_rect().height(), initial);
    assert_eq!(footer.get_bounding_client_rect().top(), initial_footer);
    drop(mount);
    host.remove();
}

#[cfg(feature = "webgpu")]
#[wasm_bindgen_test]
async fn canvas_projects_the_focused_editor_name_and_restores_the_original_label() {
    use mikui_core::components::Mikui;
    use mikui_graphics::{WgpuRendererRegistry, WgpuTheme};
    use web_sys::{HtmlCanvasElement, KeyboardEvent, KeyboardEventInit};

    let doc = document();
    let canvas: HtmlCanvasElement = doc.create_element("canvas").unwrap().dyn_into().unwrap();
    canvas.style().set_css_text("width:390px;height:220px");
    canvas
        .set_attribute("aria-label", "Editor preview")
        .unwrap();
    doc.body().unwrap().append_child(&canvas).unwrap();
    let app = Mikui::new()
        .child(TextField::new("").accessible_name("Server URL"))
        .child(Textarea::new("").accessible_name("Message"))
        .child(Button::new("After").on_press(|| {}));
    let handle = mikui_web::canvas::mount(
        canvas.clone(),
        app,
        WgpuRendererRegistry::with_defaults(),
        WgpuTheme::default(),
        Box::new(mikui_text::BitmapTextSystem::new()),
        None,
        None,
        None,
    )
    .await
    .unwrap();
    let tab = || {
        let options = KeyboardEventInit::new();
        options.set_key("Tab");
        options.set_cancelable(true);
        let event = KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &options).unwrap();
        assert!(!canvas.dispatch_event(&event).unwrap());
    };
    canvas.focus().unwrap();
    assert_eq!(
        canvas.get_attribute("aria-label").as_deref(),
        Some("Server URL")
    );
    assert_eq!(canvas.get_attribute("role").as_deref(), Some("textbox"));
    assert!(!canvas.has_attribute("aria-multiline"));
    tab();
    assert_eq!(
        canvas.get_attribute("aria-label").as_deref(),
        Some("Message")
    );
    assert_eq!(
        canvas.get_attribute("aria-multiline").as_deref(),
        Some("true")
    );
    tab();
    assert_eq!(
        canvas.get_attribute("aria-label").as_deref(),
        Some("Editor preview")
    );
    assert!(!canvas.has_attribute("role"));
    assert!(!canvas.has_attribute("aria-multiline"));
    drop(handle);
    canvas.remove();
}
