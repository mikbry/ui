#![cfg(target_arch = "wasm32")]
//! `TextField::on_change` through a real `<input>`.

use mikui_core::components::View;
use mikui_runtime::{NodeId, NodeKind};
use mikui_web::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;
use web_sys::{Element, Event, HtmlInputElement};

wasm_bindgen_test_configure!(run_in_browser);

type Seen = Rc<RefCell<Vec<String>>>;

fn host_app() -> (Element, Mikui) {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let app = Mikui::new().unwrap();
    host.remove_attribute("id").unwrap();
    (host, app)
}

fn field(seen: &Seen) -> TextField {
    let seen = seen.clone();
    TextField::new("").on_change(move |text| seen.borrow_mut().push(text))
}

fn field_id(mount: &DomMount) -> NodeId {
    mount
        .tree()
        .nodes()
        .find(|node| matches!(node.kind, NodeKind::TextField(_)))
        .unwrap()
        .id
}

fn value(mount: &DomMount, id: NodeId) -> String {
    match &mount.tree().get(id).unwrap().kind {
        NodeKind::TextField(props) => props.value.clone(),
        other => panic!("not a TextField: {other:?}"),
    }
}

fn input(mount: &DomMount) -> HtmlInputElement {
    mount
        .root()
        .query_selector("input")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap()
}

fn dispatch(input: &HtmlInputElement, name: &str) {
    input.dispatch_event(&Event::new(name).unwrap()).unwrap();
}

fn type_text(input: &HtmlInputElement, text: &str) {
    input.set_value(text);
    dispatch(input, "input");
}

#[wasm_bindgen_test]
fn an_input_event_reports_once() {
    let seen = Seen::default();
    let (host, app) = host_app();
    let mount = app.child(field(&seen)).mount().unwrap();
    let editor = input(&mount);
    editor.focus().unwrap();
    type_text(&editor, "a");
    assert_eq!(*seen.borrow(), ["a"]);
    editor.set_selection_range(0, 0).unwrap();
    for name in ["selectionchange", "keyup", "mouseup", "input"] {
        dispatch(&editor, name);
    }
    editor.blur().unwrap();
    assert_eq!(*seen.borrow(), ["a"]);
    host.remove();
}

/// Compose "にほ" over "a", up to the point where the browser ends it.
fn compose(editor: &HtmlInputElement, seen: &Seen) {
    editor.focus().unwrap();
    type_text(editor, "a");
    seen.borrow_mut().clear();
    dispatch(editor, "compositionstart");
    // A caret inside a surrogate pair, which is moved outside a composition.
    type_text(editor, "a😀");
    editor.set_selection_range(2, 2).unwrap();
    for name in ["selectionchange", "keyup"] {
        dispatch(editor, name);
    }
    assert_eq!(editor.value(), "a😀");
    assert_eq!(editor.selection_start().unwrap(), Some(2));
    assert_eq!(editor.selection_end().unwrap(), Some(2));
    type_text(editor, "aに");
    assert!(seen.borrow().is_empty());
}

#[wasm_bindgen_test]
fn a_composition_reports_once_in_either_event_order() {
    for input_first in [true, false] {
        let seen = Seen::default();
        let (host, app) = host_app();
        let mount = app.child(field(&seen)).mount().unwrap();
        let editor = input(&mount);
        compose(&editor, &seen);
        editor.set_value("aにほ");
        let order = if input_first {
            ["input", "compositionend"]
        } else {
            ["compositionend", "input"]
        };
        for name in order {
            dispatch(&editor, name);
        }
        assert_eq!(*seen.borrow(), ["aにほ"], "input first: {input_first}");
        type_text(&editor, "aにほ!");
        assert_eq!(*seen.borrow(), ["aにほ", "aにほ!"]);
        host.remove();
    }
}

#[wasm_bindgen_test]
fn a_blur_ends_a_composition_that_got_no_compositionend() {
    let seen = Seen::default();
    let (host, app) = host_app();
    let mount = app.child(field(&seen)).mount().unwrap();
    let editor = input(&mount);
    compose(&editor, &seen);
    editor.blur().unwrap();
    assert_eq!(*seen.borrow(), ["aに"]);
    // A late end has nothing left to report.
    dispatch(&editor, "compositionend");
    assert_eq!(*seen.borrow(), ["aに"]);
    host.remove();
}

#[wasm_bindgen_test]
fn a_cancelled_composition_reports_nothing() {
    let seen = Seen::default();
    let (host, app) = host_app();
    let mount = app.child(field(&seen)).mount().unwrap();
    let editor = input(&mount);
    compose(&editor, &seen);
    type_text(&editor, "a");
    dispatch(&editor, "compositionend");
    assert!(seen.borrow().is_empty());
    host.remove();
}

#[wasm_bindgen_test]
fn a_program_write_through_the_mount_reports_nothing() {
    let seen = Seen::default();
    let (host, app) = host_app();
    let mount = app.child(field(&seen)).mount().unwrap();
    let id = field_id(&mount);
    let editor = input(&mount);
    editor.focus().unwrap();
    assert!(mount.set_text_field_state(id, "host", "", false).unwrap());
    dispatch(&editor, "input");
    assert!(seen.borrow().is_empty());
    host.remove();
}

/// A handler that reads the tree and updates the mount.
fn borrowing_field(holder: &Rc<RefCell<Option<Rc<DomMount>>>>, seen: &Seen) -> TextField {
    let (holder, seen) = (holder.clone(), seen.clone());
    TextField::new("").on_change(move |text| {
        let mount = holder.borrow().clone().unwrap();
        let echo = mount
            .tree()
            .nodes()
            .find(|node| matches!(node.kind, NodeKind::Text(_)))
            .unwrap()
            .id;
        mount.set_text(echo, &text).unwrap();
        seen.borrow_mut().push(text);
    })
}

#[wasm_bindgen_test]
fn a_handler_can_borrow_the_tree_and_update_the_mount() {
    let holder: Rc<RefCell<Option<Rc<DomMount>>>> = Default::default();
    let seen = Seen::default();
    let (host, app) = host_app();
    let mount = Rc::new(
        app.child(
            View::new()
                .child(borrowing_field(&holder, &seen))
                .child(Text::new("echo")),
        )
        .mount()
        .unwrap(),
    );
    *holder.borrow_mut() = Some(mount.clone());
    let editor = input(&mount);
    editor.focus().unwrap();
    type_text(&editor, "typed");
    assert_eq!(*seen.borrow(), ["typed"]);
    assert!(mount.root().text_content().unwrap().contains("typed"));

    // A retained update that blurs a composing field reports after it.
    dispatch(&editor, "compositionstart");
    type_text(&editor, "typed!");
    let id = field_id(&mount);
    assert!(mount.set_text_field_state(id, "typed!", "", true).unwrap());
    assert_eq!(*seen.borrow(), ["typed", "typed!"]);
    assert_eq!(value(&mount, id), "typed!");
    holder.borrow_mut().take();
    host.remove();
}

#[wasm_bindgen_test]
fn an_inserted_field_keeps_its_handler() {
    let seen = Seen::default();
    let (host, app) = host_app();
    let mount = app.child(View::new()).mount().unwrap();
    let parent = {
        let tree = mount.tree();
        tree.get(tree.root()).unwrap().children[0]
    };
    let id = mount.insert_child(parent, None, field(&seen)).unwrap();
    let editor = input(&mount);
    type_text(&editor, "new");
    assert_eq!(*seen.borrow(), ["new"]);
    let action = mount.tree().text_change_action(id).unwrap();
    mount.remove_child(parent, id).unwrap();
    assert!(!mount.tree().actions().contains(action));
    host.remove();
}
