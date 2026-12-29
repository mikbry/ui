#![cfg(target_arch = "wasm32")]

use mikui_core::components::{
    Button, ButtonSize, InputGroup, InputGroupAlign, Mikui, TextField, View,
};
use mikui_runtime::{view_geometry::ElementAttributes, ButtonVariant, NodeKind};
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

#[wasm_bindgen_test]
fn nova_group_is_lower_and_sets_its_icon_button_nearer_the_edge() {
    let doc = document();
    let style = doc.create_element("style").unwrap();
    style.set_text_content(Some(mikui_web::DEFAULT_COMPONENT_CSS));
    doc.head().unwrap().append_child(&style).unwrap();

    // (nova, group height, button inset, editor padding at the edge and beside the button)
    for (nova, height, inset, edge, beside) in [
        (false, 36.0, 5.8, "12px", "8px"),
        (true, 32.0, 4.2, "10px", "6px"),
    ] {
        for (direction, align) in [
            ("ltr", InputGroupAlign::InlineEnd),
            ("rtl", InputGroupAlign::InlineEnd),
            ("ltr", InputGroupAlign::InlineStart),
        ] {
            let group = InputGroup::new(TextField::new("")).action(
                align,
                Button::new("")
                    .accessible_name("Select date")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::IconXs)
                    .on_press(|| {}),
            );
            let group = if nova { group.nova() } else { group };
            let (tree, _) = Mikui::new().child(group).into_parts();
            let owner = Rc::new(RefCell::new(tree));
            let root = render_tree(
                &owner.borrow(),
                &doc,
                &WebRendererRegistry::with_defaults(),
                "",
                &owner,
            )
            .unwrap();
            let host: HtmlElement = doc.create_element("div").unwrap().dyn_into().unwrap();
            host.set_attribute("dir", direction).unwrap();
            host.style().set_css_text("width:192px");
            host.append_child(&root).unwrap();
            doc.body().unwrap().append_child(&host).unwrap();
            let get = |selector| host.query_selector(selector).unwrap().unwrap();
            let group = get(".input-group").get_bounding_client_rect();
            let button = get("button");
            let input = get("input");
            let at_left = (direction == "rtl") == (align == InputGroupAlign::InlineEnd);
            let case = format!("nova={nova} {direction} {align:?}");
            let check = |when: &str| {
                let rect = button.get_bounding_client_rect();
                let x = if at_left {
                    rect.left() - group.left()
                } else {
                    group.right() - rect.right()
                };
                assert_eq!(group.height(), height, "{case} {when}");
                assert_eq!((rect.width(), rect.height()), (24.0, 24.0), "{case} {when}");
                assert!((x - inset).abs() < 0.05, "{case} {when}: inset {x}");
                assert!(
                    (rect.top() - group.top() - (height - 24.0) / 2.0).abs() < 0.05,
                    "{case} {when}"
                );
            };
            check("plain");
            let computed = web_sys::window()
                .unwrap()
                .get_computed_style(&input)
                .unwrap()
                .unwrap();
            let padding = |side| computed.get_property_value(side).unwrap();
            let (start, end) = if align == InputGroupAlign::InlineEnd {
                (edge, beside)
            } else {
                (beside, edge)
            };
            assert_eq!(padding("padding-inline-start"), start, "{case}");
            assert_eq!(padding("padding-inline-end"), end, "{case}");
            // A Date Picker that takes the button over stands around it.
            if align == InputGroupAlign::InlineEnd {
                let picker = doc.create_element("div").unwrap();
                picker.set_class_name("mikui-date-picker");
                button
                    .parent_element()
                    .unwrap()
                    .insert_before(&picker, Some(&button))
                    .unwrap();
                picker.append_child(&button).unwrap();
                check("in a picker");
            }
            host.remove();
        }
    }
    style.remove();
}
