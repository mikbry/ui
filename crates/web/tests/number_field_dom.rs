#![cfg(target_arch = "wasm32")]
//! A number field on a real `<input type="number">`.

use mikui_core::components::TextFieldKind;
use mikui_runtime::{NodeId, NodeKind};
use mikui_web::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;
use web_sys::{Element, Event, HtmlInputElement};

wasm_bindgen_test_configure!(run_in_browser);

type Seen = Rc<RefCell<Vec<String>>>;

fn mount(start: &str, seen: &Seen) -> (Element, DomMount, HtmlInputElement, NodeId) {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let app = Mikui::new().unwrap();
    host.remove_attribute("id").unwrap();
    let seen = seen.clone();
    let mount = app
        .child(
            TextField::new(start)
                .kind(TextFieldKind::Number)
                .on_change(move |text| seen.borrow_mut().push(text)),
        )
        .mount()
        .unwrap();
    let input: HtmlInputElement = mount
        .root()
        .query_selector("input")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap();
    let id = mount
        .tree()
        .nodes()
        .find(|node| matches!(node.kind, NodeKind::TextField(_)))
        .unwrap()
        .id;
    (host, mount, input, id)
}

fn value(mount: &DomMount, id: NodeId) -> String {
    match &mount.tree().get(id).unwrap().kind {
        NodeKind::TextField(props) => props.value.clone(),
        other => panic!("not a TextField: {other:?}"),
    }
}

/// An edit as the user makes it: only such an edit leaves a text that is no
/// number in the input.
fn command(name: &str, text: &str) {
    js_sys::Function::new_with_args("name, text", "document.execCommand(name, false, text)")
        .call2(&wasm_bindgen::JsValue::NULL, &name.into(), &text.into())
        .unwrap();
}

fn dispatch(input: &HtmlInputElement, name: &str) {
    input.dispatch_event(&Event::new(name).unwrap()).unwrap();
}

#[wasm_bindgen_test]
fn a_text_that_is_no_number_leaves_the_applications_value() {
    let seen = Seen::default();
    let (host, mount, input, id) = mount("", &seen);
    assert_eq!(input.type_(), "number");
    input.focus().unwrap();
    command("insertText", "1");
    assert_eq!(*seen.borrow(), ["1"]);
    command("insertText", "-");
    assert!(input.validity().bad_input());
    for name in ["selectionchange", "keyup", "mouseup"] {
        dispatch(&input, name);
    }
    dispatch(&input, "compositionstart");
    dispatch(&input, "compositionend");
    input.blur().unwrap();
    assert_eq!(*seen.borrow(), ["1"]);
    assert_eq!(value(&mount, id), "1");
    // The input still shows what was typed.
    assert!(input.validity().bad_input());

    input.focus().unwrap();
    input.select();
    command("insertText", "5");
    input.select();
    command("delete", "");
    assert_eq!(*seen.borrow(), ["1", "5", ""]);
    host.remove();
}

#[wasm_bindgen_test]
fn an_input_that_cannot_show_the_applications_value_does_not_erase_it() {
    let seen = Seen::default();
    let (host, mount, input, id) = mount("n/a", &seen);
    assert_eq!(input.value(), "");
    input.focus().unwrap();
    for name in ["selectionchange", "keyup", "mouseup"] {
        dispatch(&input, name);
    }
    input.blur().unwrap();
    assert!(seen.borrow().is_empty());
    assert_eq!(value(&mount, id), "n/a");
    host.remove();
}
