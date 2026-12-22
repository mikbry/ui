#![cfg(target_arch = "wasm32")]

use mikui_core::components::{Button, InputGroup, InputGroupAlign, Mikui, TextField, View};
use mikui_runtime::{view_geometry::ElementAttributes, NodeKind};
use mikui_web::{
    render::{render_tree, WebRendererRegistry},
    utils::document,
};
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;
use web_sys::{HtmlElement, MouseEvent, MouseEventInit};

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn status_addon_respects_nested_button_focus() {
    let (mut tree, _) = Mikui::new()
        .child(
            InputGroup::new(TextField::new(""))
                .addon(InputGroupAlign::InlineStart, "URL")
                .addon_content(
                    InputGroupAlign::InlineEnd,
                    View::new().child(Button::new("Retry").on_press(|| {})),
                ),
        )
        .into_parts();
    let status = tree
        .nodes()
        .find(|node| matches!(node.kind, NodeKind::Button(_)))
        .unwrap()
        .parent
        .unwrap();
    tree.set_presentation(status, ElementAttributes(vec![("role", "status".into())]));
    let owner = Rc::new(RefCell::new(tree));
    let doc = document();
    let root = render_tree(
        &owner.borrow(),
        &doc,
        &WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )
    .unwrap();
    doc.body().unwrap().append_child(&root).unwrap();
    let get = |selector| {
        root.query_selector(selector)
            .unwrap()
            .unwrap()
            .dyn_into::<HtmlElement>()
            .unwrap()
    };
    let button = get("[role=status] button");
    button.focus().unwrap();
    let options = MouseEventInit::new();
    options.set_cancelable(true);
    options.set_bubbles(true);
    let down = MouseEvent::new_with_mouse_event_init_dict("mousedown", &options).unwrap();
    assert!(button.dispatch_event(&down).unwrap());
    button.click();
    assert!(button.matches(":focus").unwrap());
    let message = doc
        .create_element("span")
        .unwrap()
        .dyn_into::<HtmlElement>()
        .unwrap();
    message.set_content_editable("false");
    message.set_text_content(Some("Failed"));
    get("[role=status]").append_child(&message).unwrap();
    message.click();
    assert!(get("input").matches(":focus").unwrap());
    button.focus().unwrap();
    message.set_content_editable("true");
    message.click();
    assert!(button.matches(":focus").unwrap());
    let icon = doc
        .create_element_ns(Some("http://www.w3.org/2000/svg"), "svg")
        .unwrap();
    message.append_child(&icon).unwrap();
    message.focus().unwrap();
    for attribute in [None, Some("true"), Some("false")] {
        if let Some(value) = attribute {
            icon.set_attribute("contenteditable", value).unwrap();
        }
        let click = MouseEvent::new_with_mouse_event_init_dict("click", &options).unwrap();
        icon.dispatch_event(&click).unwrap();
        assert!(message.matches(":focus").unwrap());
    }
    message.set_content_editable("false");
    let click = MouseEvent::new_with_mouse_event_init_dict("click", &options).unwrap();
    icon.dispatch_event(&click).unwrap();
    assert!(get("input").matches(":focus").unwrap());
    button.focus().unwrap();
    get("p[data-slot=input-group-addon]").click();
    assert!(get("input").matches(":focus").unwrap());
    root.remove();
}
