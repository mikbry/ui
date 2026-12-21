#![cfg(target_arch = "wasm32")]

use mikui_core::components::{Field, TextField};
use mikui_runtime::{NodeKind, TextFieldKind};
use mikui_web::utils::document;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_test::*;
use web_sys::{Element, HtmlInputElement, HtmlLabelElement};

wasm_bindgen_test_configure!(run_in_browser);

fn picture() -> Field {
    Field::new(
        "Picture",
        TextField::new("").id("picture").kind(TextFieldKind::File),
    )
    .description("Select a picture to upload.")
}

fn input(root: &Element) -> HtmlInputElement {
    root.query_selector("input[type=file]#picture")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap()
}

fn supply_file(input: &HtmlInputElement) {
    // Test equivalent of accepting the native chooser. The application never
    // writes input.value or replaces the browser's FileList.
    js_sys::Function::new_with_args(
        "input",
        "const selection = new DataTransfer();\n\
         selection.items.add(new File(['sample'], 'picture.png'));\n\
         input.files = selection.files;\n\
         input.dispatchEvent(new Event('input', {bubbles:true}));\n\
         input.dispatchEvent(new Event('change', {bubbles:true}));",
    )
    .call1(&JsValue::UNDEFINED, input)
    .unwrap();
}

fn selected_name(input: &HtmlInputElement) -> Option<String> {
    let files = js_sys::Reflect::get(input, &"files".into()).unwrap();
    let item = js_sys::Reflect::get(&files, &0.into()).unwrap();
    if item.is_undefined() {
        None
    } else {
        js_sys::Reflect::get(&item, &"name".into())
            .unwrap()
            .as_string()
    }
}

#[wasm_bindgen_test]
fn dom_keeps_file_selection_in_the_native_labelled_control() {
    let doc = document();
    let host = doc.create_element("div").unwrap();
    host.set_id("app");
    doc.body().unwrap().append_child(&host).unwrap();
    let mount = mikui_web::prelude::Mikui::new()
        .unwrap()
        .child(picture())
        .mount()
        .unwrap();
    let control = input(mount.root());
    let label: HtmlLabelElement = mount
        .root()
        .query_selector("label[for=picture]")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap();
    assert_eq!(label.control().as_ref(), Some(control.as_ref()));
    assert!(control.get_attribute("role").is_none());
    assert!(control.has_attribute("aria-describedby"));
    assert!(selected_name(&control).is_none());
    supply_file(&control);
    assert_eq!(selected_name(&control).as_deref(), Some("picture.png"));
    let (id, value) = mount
        .tree()
        .nodes()
        .find_map(|node| match &node.kind {
            NodeKind::TextField(field) if field.kind == TextFieldKind::File => {
                Some((node.id, field.value.clone()))
            }
            _ => None,
        })
        .unwrap();
    assert!(value.is_empty());
    assert!(mount
        .set_text_field_state(id, "/private/picture.png", "", false)
        .is_err());
    assert_eq!(selected_name(&control).as_deref(), Some("picture.png"));
    drop(mount);
    host.remove();
}

#[cfg(feature = "webgpu")]
#[wasm_bindgen_test]
async fn canvas_focuses_the_native_file_input_and_keeps_selection_across_redraws() {
    use mikui_core::components::{Button, Mikui};
    use mikui_graphics::{WgpuRendererRegistry, WgpuTheme};
    use web_sys::{HtmlCanvasElement, KeyboardEvent, KeyboardEventInit};

    let doc = document();
    let host = doc.create_element("div").unwrap();
    host.set_attribute("style", "position:relative").unwrap();
    doc.body().unwrap().append_child(&host).unwrap();
    let canvas: HtmlCanvasElement = doc.create_element("canvas").unwrap().dyn_into().unwrap();
    canvas.style().set_css_text("width:390px;height:220px");
    host.append_child(&canvas).unwrap();
    let core = Mikui::new()
        .child(picture())
        .child(
            TextField::new("")
                .id("disabled-file")
                .disabled(true)
                .kind(TextFieldKind::File),
        )
        .child(Button::new("After").on_press(|| {}));
    let handle = mikui_web::canvas::mount(
        canvas.clone(),
        core,
        WgpuRendererRegistry::with_defaults(),
        WgpuTheme::default(),
        Box::new(mikui_text::BitmapTextSystem::new()),
        None,
        None,
        None,
    )
    .await
    .unwrap();
    let control = input(&host);
    assert!(control.has_attribute("data-mikui-canvas-file-input"));
    assert_eq!(
        control.get_attribute("aria-label").as_deref(),
        Some("Picture")
    );
    assert_eq!(
        control.get_attribute("aria-description").as_deref(),
        Some("Select a picture to upload.")
    );
    assert!(control.get_bounding_client_rect().width() > 0.0);
    assert!(host
        .query_selector("input[type=file]#disabled-file:disabled")
        .unwrap()
        .is_some());
    canvas.focus().unwrap();
    assert_eq!(doc.active_element().as_ref(), Some(control.as_ref()));
    supply_file(&control);
    handle.set_theme(WgpuTheme::dark());
    assert_eq!(control, input(&host));
    assert_eq!(selected_name(&control).as_deref(), Some("picture.png"));
    assert_eq!(doc.active_element().as_ref(), Some(control.as_ref()));

    let options = KeyboardEventInit::new();
    options.set_key("Tab");
    options.set_cancelable(true);
    let tab = KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &options).unwrap();
    assert!(!control.dispatch_event(&tab).unwrap());
    assert_eq!(doc.active_element().as_ref(), Some(canvas.as_ref()));

    drop(handle);
    host.remove();
}
