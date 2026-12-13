#![cfg(target_arch = "wasm32")]
//! Retained TextField updates through the ordinary DOM mount.

use mikui_runtime::{NodeId, NodeKind, TextFieldProps};
use mikui_web::prelude::*;
use serde_json::json;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::{prelude::*, JsCast};
use wasm_bindgen_test::*;
use web_sys::{
    Element, Event, HtmlButtonElement, HtmlCanvasElement, HtmlInputElement, ShadowRoot,
    ShadowRootInit, ShadowRootMode,
};

wasm_bindgen_test_configure!(run_in_browser);

fn host_app() -> (Element, Mikui) {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let app = Mikui::new().unwrap();
    host.remove_attribute("id").unwrap();
    (host, app)
}

fn field_id(mount: &DomMount) -> NodeId {
    mount
        .tree()
        .nodes()
        .find(|node| matches!(node.kind, NodeKind::TextField(_)))
        .unwrap()
        .id
}

fn input(mount: &DomMount) -> HtmlInputElement {
    mount
        .root()
        .query_selector("input[type=text]")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap()
}

fn props(mount: &DomMount, id: NodeId) -> TextFieldProps {
    let tree = mount.tree();
    let NodeKind::TextField(props) = &tree.get(id).unwrap().kind else {
        panic!("expected TextField");
    };
    props.clone()
}

fn dispatch_input(input: &HtmlInputElement) {
    input.dispatch_event(&Event::new("input").unwrap()).unwrap();
}

fn selection(input: &HtmlInputElement) -> (u32, u32, String) {
    (
        input.selection_start().unwrap().unwrap(),
        input.selection_end().unwrap().unwrap(),
        input.selection_direction().unwrap().unwrap(),
    )
}

fn attach_shadow(host: &Element, mode: ShadowRootMode) -> ShadowRoot {
    host.attach_shadow(&ShadowRootInit::new(mode)).unwrap()
}

#[wasm_bindgen_test]
fn retained_update_keeps_native_selection_and_never_dispatches_input() {
    let (host, app) = host_app();
    let mount = app
        .child(
            View::new()
                .child(
                    TextField::new("a🦀bc")
                        .placeholder("Before")
                        .invalid(true)
                        .id("field")
                        .class("px-4"),
                )
                .child(Label::new("Field").for_id("field")),
        )
        .mount()
        .unwrap();
    let id = field_id(&mount);
    let native = input(&mount);
    let sibling = native.next_element_sibling().unwrap();
    assert_eq!(sibling.tag_name(), "LABEL");
    assert_eq!(sibling.get_attribute("for").as_deref(), Some("field"));
    let calls = Rc::new(Cell::new(0));
    let observed = calls.clone();
    let listener = Closure::<dyn FnMut()>::new(move || observed.set(observed.get() + 1));
    native
        .add_event_listener_with_callback("input", listener.as_ref().unchecked_ref())
        .unwrap();

    native.focus().unwrap();
    native
        .set_selection_range_with_direction(1, 4, "backward")
        .unwrap();
    dispatch_input(&native);
    let epoch = mount.tree().epoch();
    let revision = mount.tree().subtree_revision(id).unwrap();
    assert!(mount
        .set_text_field_state(id, "a🦊xy\r\n", "Après", false)
        .unwrap());
    assert_eq!(native, input(&mount));
    assert_eq!(native.next_element_sibling(), Some(sibling));
    assert_eq!(document().active_element().as_ref(), Some(native.as_ref()));
    assert_eq!(selection(&native), (1, 4, "backward".to_owned()));
    assert_eq!(native.value(), "a🦊xy");
    assert_eq!(native.placeholder(), "Après");
    assert_eq!(native.id(), "field");
    assert_eq!(native.class_name(), "text-field px-4");
    assert_eq!(
        native.get_attribute("aria-invalid").as_deref(),
        Some("true")
    );
    assert!(!native.has_attribute("aria-label"));
    let state = props(&mount, id);
    assert_eq!(
        (state.value.as_str(), state.caret, state.anchor),
        ("a🦊xy", 1, Some(6))
    );
    assert_eq!(mount.tree().subtree_revision(id), Some(revision + 1));
    assert_eq!(mount.tree().epoch(), epoch);
    assert!(mount.tree().is_dirty());
    assert!(!mount
        .set_text_field_state(id, "a🦊xy", "Après", false)
        .unwrap());
    assert_eq!(mount.tree().subtree_revision(id), Some(revision + 1));
    assert_eq!(calls.get(), 1);

    // Placeholder changes leave the live selection alone. Shorter replacements
    // clamp it in the browser, and the same listener still syncs later edits.
    native
        .set_selection_range_with_direction(3, 5, "forward")
        .unwrap();
    assert!(mount.set_text_field_state(id, "a🦊xy", "", false).unwrap());
    assert_eq!(selection(&native), (3, 5, "forward".to_owned()));
    assert!(mount.set_text_field_state(id, "z", "", false).unwrap());
    assert_eq!((selection(&native).0, selection(&native).1), (1, 1));
    assert_eq!(
        (props(&mount, id).caret, props(&mount, id).anchor),
        (1, None)
    );
    native.set_value("edited");
    dispatch_input(&native);
    assert_eq!(props(&mount, id).value, "edited");
    assert_eq!(calls.get(), 2);

    native
        .remove_event_listener_with_callback("input", listener.as_ref().unchecked_ref())
        .unwrap();
    host.remove();
}

#[wasm_bindgen_test]
fn replacement_aligns_native_and_runtime_selection_at_surrogate_boundaries() {
    let (host, app) = host_app();
    let mount = app.child(TextField::new("abcd")).mount().unwrap();
    let id = field_id(&mount);
    let native = input(&mount);
    native.focus().unwrap();
    native
        .set_selection_range_with_direction(1, 3, "backward")
        .unwrap();
    dispatch_input(&native);

    assert!(mount.set_text_field_state(id, "🦀🦊x", "", false).unwrap());
    assert_eq!(native, input(&mount));
    assert_eq!(native.value(), "🦀🦊x");
    assert_eq!(selection(&native), (2, 4, "backward".to_owned()));
    let state = props(&mount, id);
    assert_eq!(
        (state.value.as_str(), state.caret, state.anchor),
        ("🦀🦊x", 4, Some(8))
    );
    assert_eq!(document().active_element().as_ref(), Some(native.as_ref()));
    host.remove();
}

fn install_value_override(input: &HtmlInputElement, on_prototype: bool) -> js_sys::Function {
    js_sys::Function::new_with_args(
        "input, onPrototype",
        "const accessor = {
           get() { throw new Error('injected getter'); },
           set() {
             this.focus();
             throw new Error('injected setter');
           }
         };
         const original = Object.getPrototypeOf(input);
         if (onPrototype) {
           const prototype = Object.create(original, { value: accessor });
           Object.setPrototypeOf(input, prototype);
         } else {
           Object.defineProperty(input, 'value', { ...accessor, configurable: true });
         }
         return () => {
           if (onPrototype) Object.setPrototypeOf(input, original);
           else delete input.value;
         };",
    )
    .call2(&JsValue::UNDEFINED, input, &on_prototype.into())
    .unwrap()
    .unchecked_into::<js_sys::Function>()
}

#[wasm_bindgen_test]
fn retained_value_does_not_invoke_overrides_with_direct_div_focus() {
    for on_prototype in [false, true] {
        let (host, app) = host_app();
        let mount = app.child(TextField::new("a🦀bc")).mount().unwrap();
        let id = field_id(&mount);
        let native = input(&mount);
        native
            .set_selection_range_with_direction(1, 4, "backward")
            .unwrap();
        let prior: web_sys::HtmlElement =
            document().create_element("div").unwrap().unchecked_into();
        prior.set_tab_index(0);
        host.append_child(&prior).unwrap();
        prior.focus().unwrap();
        assert_eq!(document().active_element().as_ref(), Some(prior.as_ref()));

        let cleanup = install_value_override(&native, on_prototype);
        let result = mount.set_text_field_state(id, "a🦊xy", "After", false);
        cleanup.call0(&JsValue::UNDEFINED).unwrap();

        assert!(result.unwrap());
        assert_eq!(document().active_element().as_ref(), Some(prior.as_ref()));
        assert_eq!(input(&mount), native);
        assert_eq!(native.value(), "a🦊xy");
        assert_eq!(native.placeholder(), "After");
        assert_eq!(selection(&native), (1, 4, "backward".to_owned()));
        assert_eq!(props(&mount, id).value, "a🦊xy");
        assert_eq!(mount.tree().focused_text_field(), None);
        host.remove();
    }
}

#[wasm_bindgen_test]
fn native_events_ignore_shadowed_value_and_selection_getters() {
    let (host, app) = host_app();
    let mount = app.child(TextField::new("abcd")).mount().unwrap();
    let id = field_id(&mount);
    let native = input(&mount);
    native.focus().unwrap();

    let update_native = js_sys::Function::new_with_args(
        "input",
        "const prototype = HTMLInputElement.prototype;
         const { set } = Object.getOwnPropertyDescriptor(prototype, 'value');
         Object.defineProperties(input, {
           value: { get: () => 'stale' },
           selectionStart: { get: () => 0 },
           selectionEnd: { get: () => 0 },
           selectionDirection: { get: () => 'forward' },
         });
         return (value, start) => {
           set.call(input, value);
           prototype.setSelectionRange.call(input, start, 3, 'backward');
         };",
    )
    .call1(&JsValue::UNDEFINED, &native)
    .unwrap()
    .unchecked_into::<js_sys::Function>();
    let edit = |value: &str, start: u32| {
        update_native
            .call2(&JsValue::UNDEFINED, &value.into(), &start.into())
            .unwrap();
    };
    let dispatch = |name| native.dispatch_event(&Event::new(name).unwrap()).unwrap();
    let check = |value: &str, caret| {
        let state = props(&mount, id);
        assert_eq!(
            (state.value.as_str(), state.caret, state.anchor),
            (value, caret, Some(5))
        );
    };

    assert!(mount.set_text_field_state(id, "a🦀b", "", false).unwrap());
    dispatch("compositionstart");
    edit("a🦊b", 1);
    dispatch("input");
    check("a🦊b", 1);
    edit("a🦀c", 1);
    dispatch("compositionend");
    check("a🦀c", 1);
    edit("a🦀d", 0);
    dispatch("selectionchange");
    check("a🦀d", 0);
    edit("a🦀e", 1);
    native.blur().unwrap();
    check("a🦀e", 1);
    assert_eq!(native.value(), "stale");
    host.remove();
}

#[wasm_bindgen_test]
fn rejected_selection_write_restores_native_range_and_allows_retry() {
    let (host, app) = host_app();
    let mount = app
        .child(TextField::new("a🦀bc").placeholder("Before"))
        .mount()
        .unwrap();
    let id = field_id(&mount);
    let native = input(&mount);
    native.focus().unwrap();
    native
        .set_selection_range_with_direction(1, 4, "backward")
        .unwrap();
    dispatch_input(&native);
    let before = props(&mount, id);
    let revision = mount.tree().subtree_revision(id);

    let cleanup = js_sys::Function::new_with_args(
        "input",
        "input.setRangeText = () => { throw new Error('injected range text override'); };
         input.setSelectionRange = function () {
           HTMLInputElement.prototype.setSelectionRange.call(this, 0, 0, 'forward');
           this.dispatchEvent(new Event('input'));
           throw new Error('injected selection failure');
         };
         return () => {
           delete input.setSelectionRange;
           delete input.setRangeText;
         };",
    )
    .call1(&JsValue::UNDEFINED, &native)
    .unwrap()
    .unchecked_into::<js_sys::Function>();
    let result = mount.set_text_field_state(id, "a🦊xy", "After", false);

    assert!(matches!(result, Err(DomUpdateError::Dom(error))
        if error.unchecked_ref::<js_sys::Error>().message() == "injected selection failure"));
    assert_eq!(native.value(), before.value);
    assert_eq!(native.placeholder(), before.placeholder);
    assert_eq!(selection(&native), (1, 4, "backward".to_owned()));
    assert_eq!(props(&mount, id), before);
    assert_eq!(mount.tree().subtree_revision(id), revision);
    cleanup.call0(&JsValue::UNDEFINED).unwrap();
    assert!(mount
        .set_text_field_state(id, "a🦊xy", "After", false)
        .unwrap());
    assert_eq!(input(&mount), native);
    assert_eq!(native.value(), "a🦊xy");
    assert_eq!(selection(&native), (1, 4, "backward".to_owned()));
    host.remove();
}

#[wasm_bindgen_test]
fn failed_native_value_setter_leaves_the_mount_retryable() {
    let (host, app) = host_app();
    let mount = app.child(TextField::new("before")).mount().unwrap();
    let id = field_id(&mount);
    let native = input(&mount);
    let before = props(&mount, id);
    let revision = mount.tree().subtree_revision(id);

    // Invoke a real browser setter with an incompatible receiver.
    let restore: js_sys::Function = js_sys::Function::new_no_args(
        "const prototype = HTMLInputElement.prototype;
         const value = Object.getOwnPropertyDescriptor(prototype, 'value');
         const { set } = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value');
         Object.defineProperty(prototype, 'value', { ...value, set });
         return () => Object.defineProperty(prototype, 'value', value);",
    )
    .call0(&JsValue::UNDEFINED)
    .unwrap()
    .unchecked_into();
    let result = mount.set_text_field_state(id, "after", "Ready", false);
    restore.call0(&JsValue::UNDEFINED).unwrap();

    assert!(
        matches!(result, Err(DomUpdateError::Dom(error)) if error.is_instance_of::<js_sys::TypeError>())
    );
    assert_eq!(native.value(), before.value);
    assert_eq!(native.placeholder(), before.placeholder);
    assert_eq!(props(&mount, id), before);
    assert_eq!(mount.tree().subtree_revision(id), revision);
    assert!(mount
        .set_text_field_state(id, "after", "Ready", false)
        .unwrap());
    assert_eq!(input(&mount), native);
    assert_eq!(native.value(), "after");
    host.remove();
}

#[wasm_bindgen_test]
fn rejected_attribute_write_restores_value_attributes_and_prior_focus() {
    for focus_sibling in [false, true] {
        let (host, app) = host_app();
        let mount = app
            .child(TextField::new("a🦀bc").placeholder("Before"))
            .child(TextField::new("sibling").id("sibling"))
            .mount()
            .unwrap();
        let (root, id, sibling_id) = {
            let tree = mount.tree();
            let children = &tree.get(tree.root()).unwrap().children;
            (tree.root(), children[0], children[1])
        };
        let native = input(&mount);
        let sibling: HtmlInputElement = native.next_element_sibling().unwrap().unchecked_into();
        native
            .set_selection_range_with_direction(1, 4, "backward")
            .unwrap();
        dispatch_input(&native);
        if focus_sibling {
            sibling.focus().unwrap();
            sibling.set_selection_range(2, 4).unwrap();
            dispatch_input(&sibling);
        }
        let active = document().active_element();
        assert_ne!(active.as_ref(), Some(native.as_ref()));
        let before = props(&mount, id);
        let sibling_before = props(&mount, sibling_id);
        let sibling_selection = selection(&sibling);
        let revision = mount.tree().subtree_revision(root);

        let install_failure = js_sys::Function::new_with_args(
            "input, focusSibling",
            "let observed;
             input.setAttribute = function(name, value) {
               Element.prototype.setAttribute.call(this, name, value);
               this.setAttributeNS(null, 'aria-disabled', 'true');
               this.tabIndex = -1;
               this.setSelectionRange(0, 0);
               this.dispatchEvent(new Event('input'));
               this.focus();
               observed = [this.value, document.activeElement === this];
               if (focusSibling) this.disabled = true;
               throw new Error('injected attribute failure');
             };
             return () => JSON.stringify(observed);",
        );
        let observed: js_sys::Function = install_failure
            .call2(
                &JsValue::UNDEFINED,
                native.as_ref(),
                &JsValue::from_bool(focus_sibling),
            )
            .unwrap()
            .unchecked_into();

        assert!(matches!(
            mount.set_text_field_state(id, "new", "After", false),
            Err(DomUpdateError::Dom(_))
        ));
        assert_eq!(
            observed
                .call0(&JsValue::UNDEFINED)
                .unwrap()
                .as_string()
                .as_deref(),
            Some(r#"["new",true]"#)
        );
        assert_eq!(input(&mount), native);
        assert_eq!(native.value(), before.value);
        assert_eq!(native.placeholder(), before.placeholder);
        assert!(!native.disabled());
        assert!(!native.has_attribute("aria-disabled"));
        assert_eq!(native.tab_index(), 0);
        assert_eq!(selection(&native), (1, 4, "backward".to_owned()));
        assert_eq!(document().active_element(), active);
        assert_eq!(selection(&sibling), sibling_selection);
        assert_eq!(props(&mount, id), before);
        assert_eq!(props(&mount, sibling_id), sibling_before);
        assert_eq!(
            mount.tree().focused_text_field(),
            focus_sibling.then_some(sibling_id)
        );
        assert_eq!(mount.tree().subtree_revision(root), revision);

        assert!(js_sys::Reflect::delete_property(native.as_ref(), &"setAttribute".into()).unwrap());
        assert!(mount
            .set_text_field_state(id, "new", "After", false)
            .unwrap());
        assert_eq!(input(&mount), native);
        native.focus().unwrap();
        native.set_value("edited");
        dispatch_input(&native);
        assert_eq!(props(&mount, id).value, "edited");
        assert_eq!(mount.tree().focused_text_field(), Some(id));
        host.remove();
    }
}

#[wasm_bindgen_test]
fn rejected_retained_write_restores_focus_inside_shadow_ancestry() {
    use ShadowRootMode::{Closed, Open};

    for (mode, nested) in [(Open, None), (Closed, None), (Closed, Some(Open))] {
        let (surface, app) = host_app();
        let outer_host = document().create_element("div").unwrap();
        document()
            .body()
            .unwrap()
            .append_child(&outer_host)
            .unwrap();
        let outer = attach_shadow(&outer_host, mode);
        let root = if let Some(mode) = nested {
            let inner_host = document().create_element("div").unwrap();
            outer.append_child(&inner_host).unwrap();
            attach_shadow(&inner_host, mode)
        } else {
            outer
        };
        root.append_child(&surface).unwrap();
        let outside: HtmlInputElement =
            document().create_element("input").unwrap().unchecked_into();
        root.append_child(&outside).unwrap();
        outside.set_value("outside");
        outside.set_selection_range(2, 5).unwrap();

        let mount = app
            .child(TextField::new("a🦀bc").placeholder("Before"))
            .mount()
            .unwrap();
        let id = field_id(&mount);
        let native = input(&mount);
        native
            .set_selection_range_with_direction(1, 4, "backward")
            .unwrap();
        dispatch_input(&native);

        // Both directions report the same document active element across the
        // throw. The other input is outside the retained mount.
        for (prior, destination) in [(&native, &outside), (&outside, &native)] {
            prior.focus().unwrap();
            assert_eq!(document().active_element().as_ref(), Some(&outer_host));
            assert_eq!(root.active_element().as_ref(), Some(prior.as_ref()));
            let before = props(&mount, id);
            let revision = mount.tree().subtree_revision(id);
            let focused = mount.tree().focused_text_field();
            let fail = js_sys::Function::new_with_args(
                "input, destination",
                "const documentFocus = document.activeElement;
                 let observed;
                 input.setAttribute = function(name, value) {
                   Element.prototype.setAttribute.call(this, name, value);
                   this.setAttributeNS(null, 'aria-disabled', 'true');
                   this.tabIndex = -1;
                   this.setSelectionRange(0, 0);
                   this.dispatchEvent(new Event('input'));
                   destination.focus();
                   observed = this.getRootNode().activeElement === destination &&
                     document.activeElement === documentFocus;
                   if (destination !== this) this.disabled = true;
                   throw new Error('injected shadow attribute failure');
                 };
                 return () => observed;",
            );
            let observed: js_sys::Function = fail
                .call2(&JsValue::UNDEFINED, native.as_ref(), destination.as_ref())
                .unwrap()
                .unchecked_into();
            assert!(matches!(
                mount.set_text_field_state(id, "new", "After", false),
                Err(DomUpdateError::Dom(_))
            ));
            assert_eq!(observed.call0(&JsValue::UNDEFINED).unwrap(), JsValue::TRUE);
            assert_eq!(document().active_element().as_ref(), Some(&outer_host));
            assert_eq!(root.active_element().as_ref(), Some(prior.as_ref()));
            assert_eq!(input(&mount), native);
            assert_eq!(native.value(), before.value);
            assert_eq!(native.placeholder(), before.placeholder);
            assert!(!native.disabled());
            assert!(!native.has_attribute("aria-disabled"));
            assert_eq!(native.tab_index(), 0);
            assert_eq!(selection(&native), (1, 4, "backward".to_owned()));
            assert_eq!((selection(&outside).0, selection(&outside).1), (2, 5));
            assert_eq!(props(&mount, id), before);
            assert_eq!(mount.tree().subtree_revision(id), revision);
            assert_eq!(mount.tree().focused_text_field(), focused);
            assert!(
                js_sys::Reflect::delete_property(native.as_ref(), &"setAttribute".into()).unwrap()
            );
        }

        assert!(mount
            .set_text_field_state(id, "a🦊xy", "After", false)
            .unwrap());
        assert_eq!(root.active_element().as_ref(), Some(outside.as_ref()));
        native.focus().unwrap();
        assert_eq!(mount.tree().focused_text_field(), Some(id));
        assert!(mount
            .set_text_field_state(id, "a🦀bc", "After", false)
            .unwrap());
        assert_eq!(root.active_element().as_ref(), Some(native.as_ref()));
        assert_eq!(selection(&native), (1, 4, "backward".to_owned()));
        assert!(mount
            .set_text_field_state(id, "a🦀bc", "After", true)
            .unwrap());
        assert_ne!(root.active_element().as_ref(), Some(native.as_ref()));
        assert_eq!(mount.tree().focused_text_field(), None);
        outer_host.remove();
    }
}

#[wasm_bindgen_test]
fn rejected_retained_write_respects_focus_in_an_unrelated_shadow_root() {
    let (surface, app) = host_app();
    let mount = app.child(TextField::new("before")).mount().unwrap();
    let id = field_id(&mount);
    let native = input(&mount);
    let fail = js_sys::Function::new_with_args(
        "name, value",
        "Element.prototype.setAttribute.call(this, name, value);
         this.focus();
         throw new Error('injected attribute failure');",
    );

    use ShadowRootMode::{Closed, Open};
    for (mode, delegates_focus, placeholder) in [
        (Open, false, "Open"),
        (Closed, false, "Closed"),
        (Closed, true, "Delegated"),
    ] {
        let host = document().create_element("div").unwrap();
        document().body().unwrap().append_child(&host).unwrap();
        host.set_attribute("tabindex", "0").unwrap();
        let init = ShadowRootInit::new(mode);
        js_sys::Reflect::set(&init, &"delegatesFocus".into(), &delegates_focus.into()).unwrap();
        let root = host.attach_shadow(&init).unwrap();
        let first = document().create_element("input").unwrap();
        let prior: HtmlInputElement = document().create_element("input").unwrap().unchecked_into();
        root.append_child(&first).unwrap();
        root.append_child(&prior).unwrap();
        prior.focus().unwrap();
        assert_eq!(document().active_element().as_ref(), Some(&host));
        assert_eq!(root.active_element().as_ref(), Some(prior.as_ref()));
        assert!(mount
            .set_text_field_state(id, "before", placeholder, false)
            .unwrap());
        assert_eq!(root.active_element().as_ref(), Some(prior.as_ref()));

        let cleanup = install_value_override(&native, false);
        let result = mount.set_text_field_state(id, "new", placeholder, false);
        cleanup.call0(&JsValue::UNDEFINED).unwrap();
        assert!(result.unwrap());
        assert_eq!(root.active_element().as_ref(), Some(prior.as_ref()));
        assert_eq!(document().active_element().as_ref(), Some(&host));

        js_sys::Reflect::set(&native, &"setAttribute".into(), fail.as_ref()).unwrap();
        assert!(matches!(
            mount.set_text_field_state(id, "rejected", "Rejected", false),
            Err(DomUpdateError::Dom(_))
        ));
        let expected = (mode == Open).then_some(prior.as_ref());
        assert_eq!(
            root.active_element().as_ref(),
            expected,
            "{mode:?} delegates_focus={delegates_focus}"
        );
        if mode == Closed {
            assert_ne!(document().active_element().as_ref(), Some(&host));
        }
        assert_ne!(document().active_element().as_ref(), Some(native.as_ref()));
        assert_eq!(native.value(), "new");
        assert_eq!(native.placeholder(), placeholder);
        assert_eq!(mount.tree().focused_text_field(), None);
        assert!(js_sys::Reflect::delete_property(native.as_ref(), &"setAttribute".into()).unwrap());
        assert!(mount
            .set_text_field_state(id, "before", placeholder, false)
            .unwrap());
        host.remove();
    }

    assert!(mount
        .set_text_field_state(id, "after", "Ready", false)
        .unwrap());
    assert_eq!(input(&mount), native);
    surface.remove();
}

#[wasm_bindgen_test]
fn native_selection_normalization_waits_for_composition_to_end() {
    let (host, app) = host_app();
    let mount = app.child(TextField::new("")).mount().unwrap();
    let id = field_id(&mount);
    let native = input(&mount);
    native.focus().unwrap();
    native
        .dispatch_event(&Event::new("compositionstart").unwrap())
        .unwrap();
    native.set_value("a🦀bc");
    native
        .set_selection_range_with_direction(2, 4, "forward")
        .unwrap();
    dispatch_input(&native);
    native
        .dispatch_event(&Event::new("selectionchange").unwrap())
        .unwrap();
    assert_eq!(selection(&native), (2, 4, "forward".to_owned()));
    native
        .dispatch_event(&Event::new("compositionend").unwrap())
        .unwrap();
    assert_eq!(selection(&native), (3, 4, "forward".to_owned()));
    let state = props(&mount, id);
    assert_eq!(
        (state.value.as_str(), state.caret, state.anchor),
        ("a🦀bc", 6, Some(5))
    );
    assert!(!mount.set_text_field_state(id, "a🦀bc", "", false).unwrap());
    assert_eq!(selection(&native), (3, 4, "forward".to_owned()));
    host.remove();
}

#[wasm_bindgen_test]
fn disabled_field_reenables_in_place_through_the_original_mount_owner() {
    let (host, app) = host_app();
    let mount = app
        .child(TextField::new("one").disabled(true))
        .mount()
        .unwrap();
    let (other_host, other_app) = host_app();
    let other = other_app.child(TextField::new("two")).mount().unwrap();
    let id = field_id(&mount);
    assert_eq!(id, field_id(&other));
    let native = input(&mount);
    assert_eq!(native.tab_index(), -1);
    native.focus().unwrap();
    dispatch_input(&native);
    assert_eq!(mount.tree().focused_text_field(), None);

    assert!(mount.set_text_field_state(id, "one", "", false).unwrap());
    assert_eq!(input(&mount), native);
    assert_eq!(native.tab_index(), 0);
    assert!(!native.has_attribute("aria-disabled"));
    native.focus().unwrap();
    assert_eq!(mount.tree().focused_text_field(), Some(id));
    native.set_value("changed");
    dispatch_input(&native);
    assert_eq!(props(&mount, id).value, "changed");
    assert_eq!(props(&other, id).value, "two");

    assert!(mount.set_text_field_state(id, "done", "", true).unwrap());
    assert_eq!(input(&mount), native);
    assert_eq!(
        native.get_attribute("aria-disabled").as_deref(),
        Some("true")
    );
    assert_eq!(native.tab_index(), -1);
    assert_ne!(document().active_element().as_ref(), Some(native.as_ref()));
    assert_eq!(mount.tree().focused_text_field(), None);
    assert_eq!(props(&mount, id).value, "done");
    assert_eq!(other.tree().focused_text_field(), None);
    host.remove();
    other_host.remove();
}

#[wasm_bindgen_test]
fn rejected_text_field_updates_leave_state_intact_and_allow_retry() {
    let (host, app) = host_app();
    let mount = app
        .child(TextField::new("a🦀bc").placeholder("Before"))
        .child(Text::new("Wrong kind"))
        .mount()
        .unwrap();
    let id = field_id(&mount);
    let native = input(&mount);
    let before = props(&mount, id);
    let revision = mount.tree().subtree_revision(id);
    let tree = mount.tree();
    let sibling = tree.get(tree.root()).unwrap().children[1];
    assert!(matches!(
        mount.set_text_field_state(id, "new", "", false),
        Err(DomUpdateError::Busy)
    ));
    drop(tree);
    assert!(matches!(
        mount.set_text_field_state(sibling, "new", "", false),
        Err(DomUpdateError::UnsupportedScope(_))
    ));

    native.remove();
    // A replacement with the same tag/content or an equal update request
    // still has to validate the original creation-time binding.
    let replacement = native.clone_node().unwrap();
    mount
        .root()
        .insert_before(&replacement, mount.root().first_child().as_ref())
        .unwrap();
    assert!(matches!(
        mount.set_text_field_state(id, "a🦀bc", "Before", false),
        Err(DomUpdateError::StaleBinding(_))
    ));
    mount.root().replace_child(&native, &replacement).unwrap();

    native.focus().unwrap();
    native
        .set_selection_range_with_direction(1, 4, "backward")
        .unwrap();
    dispatch_input(&native);
    let before_fail = props(&mount, id);
    let before_failure_revision = mount.tree().subtree_revision(id);
    let fail = js_sys::Function::new_with_args(
        "name, value",
        "if (name === 'disabled') this.blur();
         Element.prototype.setAttribute.call(this, name, value);
         if (name === 'disabled') Element.prototype.setAttribute.call(this, 'invalid name', '');",
    );
    js_sys::Reflect::set(&native, &"setAttribute".into(), fail.as_ref()).unwrap();
    let Err(DomUpdateError::Dom(error)) = mount.set_text_field_state(id, "new", "After", true)
    else {
        panic!("expected the browser's attribute error");
    };
    assert_eq!(
        js_sys::Reflect::get(&error, &"name".into()).unwrap(),
        JsValue::from_str("InvalidCharacterError")
    );
    js_sys::Reflect::delete_property(native.as_ref(), &"setAttribute".into()).unwrap();
    assert_eq!(props(&mount, id), before_fail);
    assert_eq!(mount.tree().subtree_revision(id), before_failure_revision);
    assert_ne!(before_failure_revision, revision);
    assert_eq!(native.value(), before.value);
    assert_eq!(native.placeholder(), before.placeholder);
    assert!(!native.disabled());
    assert!(!native.has_attribute("aria-disabled"));
    assert_eq!(native.tab_index(), 0);
    assert_eq!(document().active_element().as_ref(), Some(native.as_ref()));
    assert_eq!(selection(&native), (1, 4, "backward".to_owned()));
    assert!(mount
        .set_text_field_state(id, "new", "After", true)
        .unwrap());
    host.remove();
}

#[wasm_bindgen_test]
fn keyed_text_field_removal_disposes_old_listeners_and_allows_new_bindings() {
    let (host, app) = host_app();
    let mount = app.mount().unwrap();
    let root = mount.tree().root();
    let mut keys = mount.keyed_children::<&str>(root, &[]).unwrap();
    let old = keys
        .insert("old", None, TextField::new("old").disabled(true))
        .unwrap();
    let removed = input(&mount);
    assert!(mount
        .set_text_field_state(old, "old", "Old", false)
        .unwrap());
    keys.remove(&"old").unwrap();
    assert!(matches!(
        keys.insert("old", None, TextField::new("reused key")),
        Err(DomUpdateError::InvalidKeys)
    ));
    let new = keys
        .insert("new", None, TextField::new("new").disabled(true))
        .unwrap();
    assert_eq!(old.index(), new.index());
    assert_ne!(old, new);
    assert!(
        matches!(mount.set_text_field_state(old, "stale", "", false), Err(DomUpdateError::MissingNode(id)) if id == old)
    );
    removed.set_value("detached");
    dispatch_input(&removed);
    assert!(mount
        .set_text_field_state(new, "fresh", "New", false)
        .unwrap());
    let current = input(&mount);
    current.focus().unwrap();
    current.set_value("live");
    dispatch_input(&current);
    assert_eq!(props(&mount, new).value, "live");
    assert_eq!(mount.tree().focused_text_field(), Some(new));
    host.remove();
}

#[wasm_bindgen_test]
fn component_owned_context_rejects_text_field_patches() {
    let (host, app) = host_app();
    let mount = app
        .child(
            View::new()
                .child(Toggle::new())
                .child(TextField::new("keep")),
        )
        .mount()
        .unwrap();
    let id = field_id(&mount);
    assert!(matches!(
        mount.set_text_field_state(id, "change", "", true),
        Err(DomUpdateError::UnsupportedScope(_))
    ));
    assert_eq!(input(&mount).value(), "keep");
    host.remove();
}

thread_local! {
    static HANDLE: RefCell<Option<DomMount>> = const { RefCell::new(None) };
    static CALLS: Cell<u32> = const { Cell::new(0) };
}

#[wasm_bindgen]
pub fn issue_296_text_field_mount(_canvas: HtmlCanvasElement, _windowed: bool) {
    let (_, app) = host_app();
    let mount = app
        .child(
            View::new()
                .child(TextField::new("a🦀bc").disabled(true))
                .child(Button::new("Next").on_press(|| CALLS.set(CALLS.get() + 1))),
        )
        .mount()
        .unwrap();
    HANDLE.with_borrow_mut(|slot| *slot = Some(mount));
}

#[wasm_bindgen]
pub fn issue_296_text_field_patch(
    value: &str,
    placeholder: &str,
    disabled: bool,
) -> Result<bool, JsValue> {
    HANDLE.with_borrow(|slot| {
        let mount = slot.as_ref().unwrap();
        mount
            .set_text_field_state(field_id(mount), value, placeholder, disabled)
            .map_err(Into::into)
    })
}

#[wasm_bindgen]
pub fn issue_296_text_field_state() -> String {
    HANDLE.with_borrow(|slot| {
        let mount = slot.as_ref().unwrap();
        let id = field_id(mount);
        let state = props(mount, id);
        let native = input(mount);
        let next: HtmlButtonElement = native.next_element_sibling().unwrap().dyn_into().unwrap();
        let focused = document().active_element();
        let value = js_sys::Function::new_with_args(
            "input",
            "return Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').get.call(input);",
        )
        .call1(&JsValue::UNDEFINED, &native)
        .unwrap()
        .as_string()
        .unwrap();
        json!({
            "model": [state.value, state.placeholder, state.disabled],
            "native": [value, native.placeholder(), native.disabled()],
            "edit": [state.caret, state.anchor],
            "selection": selection(&native),
            "fieldFocused": focused.as_ref() == Some(native.as_ref()),
            "modelFocused": mount.tree().focused_text_field() == Some(id),
            "nextFocused": focused.as_ref() == Some(next.as_ref()),
            "calls": CALLS.get(),
            "revision": mount.tree().subtree_revision(id),
        })
        .to_string()
    })
}
