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
    use mikui_core::components::{Button, InputGroup, InputGroupAlign, Mikui};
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
        .child(
            Field::new(
                "Picture",
                InputGroup::new(TextField::new("").id("picture").kind(TextFieldKind::File))
                    .class("w-64")
                    .addon(InputGroupAlign::BlockStart, "Browse for a picture"),
            )
            .description("Select a picture to upload."),
        )
        .child(
            TextField::new("")
                .id("disabled-file")
                .disabled(true)
                .kind(TextFieldKind::File),
        )
        .child(TextField::new("").accessible_name("Search"))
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

    control.blur().unwrap();
    assert_ne!(doc.active_element().as_ref(), Some(control.as_ref()));
    let addon = handle.inspect(|tree, layouts| {
        layouts
            .iter()
            .find(|layout| {
                matches!(
                    &tree.get(layout.node).unwrap().kind,
                    NodeKind::Text(text) if text.content == "Browse for a picture"
                )
            })
            .unwrap()
            .rect
    });
    click_canvas(&canvas, addon);
    assert_eq!(doc.active_element().as_ref(), Some(control.as_ref()));
    assert_eq!(selected_name(&control).as_deref(), Some("picture.png"));

    let observed = std::rc::Rc::new(std::cell::RefCell::new(None));
    let focus_event = wasm_bindgen::closure::Closure::once({
        let observed = observed.clone();
        let canvas = canvas.clone();
        move |_: web_sys::FocusEvent| {
            *observed.borrow_mut() = Some((
                canvas.get_attribute("role"),
                canvas.get_attribute("aria-label"),
            ));
        }
    });
    canvas
        .add_event_listener_with_callback("focus", focus_event.as_ref().unchecked_ref())
        .unwrap();
    let options = KeyboardEventInit::new();
    options.set_key("Tab");
    options.set_cancelable(true);
    let tab = KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &options).unwrap();
    assert!(!control.dispatch_event(&tab).unwrap());
    assert_eq!(doc.active_element().as_ref(), Some(canvas.as_ref()));
    assert_eq!(
        *observed.borrow(),
        Some((Some("textbox".into()), Some("Search".into())))
    );
    canvas
        .remove_event_listener_with_callback("focus", focus_event.as_ref().unchecked_ref())
        .unwrap();

    drop(handle);
    host.remove();
}

#[cfg(feature = "webgpu")]
#[wasm_bindgen_test]
async fn canvas_forms_validate_clipped_file_inputs_without_losing_their_selection() {
    use mikui_core::components::{Button, Form, Mikui, ScrollArea, View};
    use mikui_graphics::{WgpuRendererRegistry, WgpuTheme};
    use std::{cell::Cell, rc::Rc};
    use web_sys::HtmlCanvasElement;

    let doc = document();
    let host = doc.create_element("div").unwrap();
    host.set_attribute("style", "position:relative").unwrap();
    doc.body().unwrap().append_child(&host).unwrap();
    let canvas: HtmlCanvasElement = doc.create_element("canvas").unwrap().dyn_into().unwrap();
    canvas.style().set_css_text("width:390px;height:340px");
    host.append_child(&canvas).unwrap();
    let submitted = Rc::new(Cell::new(0));
    let core = Mikui::new().child(
        Form::new(
            View::new()
                .class("flex flex-col gap-2")
                .child(
                    ScrollArea::new()
                        .class("w-64 h-36")
                        .child(
                            TextField::new("")
                                .id("picture")
                                .kind(TextFieldKind::File)
                                .required(true),
                        )
                        .child(TextField::new("").id("optional").kind(TextFieldKind::File))
                        .child(View::new().class("h-64")),
                )
                .child(TextField::new("").class("hidden").kind(TextFieldKind::File))
                .child(Button::new("Submit").submit()),
        )
        .on_submit({
            let submitted = submitted.clone();
            move || submitted.set(submitted.get() + 1)
        }),
    );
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
    let required = input(&host);
    let optional: HtmlInputElement = host
        .query_selector("#optional")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap();
    let (scroll, submit) = handle.inspect(|tree, layouts| {
        let rect = |kind: fn(&NodeKind) -> bool| {
            layouts
                .iter()
                .find(|layout| kind(&tree.get(layout.node).unwrap().kind))
                .unwrap()
                .rect
        };
        (
            rect(|kind| matches!(kind, NodeKind::ScrollArea(_))),
            rect(|kind| matches!(kind, NodeKind::Button(_))),
        )
    });
    let clip = || {
        js_sys::Function::new_with_args(
            "canvas,x,y",
            "canvas.dispatchEvent(new WheelEvent('wheel', {clientX: x, clientY: y, deltaY: 240, cancelable: true}));",
        )
        .call3(
            &JsValue::UNDEFINED,
            &canvas,
            &(canvas.get_bounding_client_rect().left() + f64::from(scroll.origin.x + 12.0)).into(),
            &(canvas.get_bounding_client_rect().top() + f64::from(scroll.origin.y + 12.0)).into(),
        )
        .unwrap();
        assert!(required.hidden());
        assert!(optional.hidden());
    };
    let submit = || click_canvas(&canvas, submit);
    clip();
    submit();
    assert_eq!(submitted.get(), 0);
    assert!(!required.hidden());
    assert_eq!(doc.active_element().as_ref(), Some(required.as_ref()));

    supply_file(&required);
    clip();
    assert_eq!(selected_name(&required).as_deref(), Some("picture.png"));
    assert!(selected_name(&optional).is_none());
    submit();
    assert_eq!(submitted.get(), 1);
    assert!(required.hidden());
    assert_eq!(selected_name(&required).as_deref(), Some("picture.png"));

    drop(handle);
    host.remove();
}

#[cfg(feature = "webgpu")]
fn click_canvas(canvas: &web_sys::HtmlCanvasElement, rect: mikui_graphics::Rect) {
    let bounds = canvas.get_bounding_client_rect();
    js_sys::Function::new_with_args(
        "canvas,x,y",
        "for (const type of ['pointerdown', 'pointerup']) {
            canvas.dispatchEvent(new PointerEvent(type, {clientX: x, clientY: y,
                pointerId: 1, pointerType: 'mouse', isPrimary: true, button: 0}));
         }",
    )
    .call3(
        &JsValue::UNDEFINED,
        canvas,
        &(bounds.left() + f64::from(rect.origin.x + rect.size.width / 2.0)).into(),
        &(bounds.top() + f64::from(rect.origin.y + rect.size.height / 2.0)).into(),
    )
    .unwrap();
}
