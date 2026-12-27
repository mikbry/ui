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

#[wasm_bindgen_test]
fn live_text_field_update_keeps_a_disabled_input_group_locked() {
    use mikui_core::components::InputGroup;

    let (_host, app) = host_app();
    let mount = app
        .child(InputGroup::new(TextField::new("Before")).disabled(true))
        .mount()
        .unwrap();
    let editor = input(&mount);
    let id = field_id(&mount);
    assert!(editor.disabled());
    assert!(mount
        .set_text_field_state(id, "After", "Updated", false)
        .unwrap());
    assert_eq!(editor.value(), "After");
    assert_eq!(editor.placeholder(), "Updated");
    assert!(editor.disabled());
    assert!(props(&mount, id).disabled);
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

// Arm a fault in an operation the renderer actually captured. Restore the
// prototype before arming so normal browser calls use the original method.
fn mount_with_fault(
    app: Mikui,
    class: &str,
    member: &str,
    slot: &str,
) -> (DomMount, js_sys::Function) {
    let capture = js_sys::Function::new_with_args(
        "className, member, slot",
        "const prototype = window[className].prototype;
         const descriptor = Object.getOwnPropertyDescriptor(prototype, member);
         let fault, attribute, persistent;
         Object.defineProperty(prototype, member, { ...descriptor, [slot]: function (...args) {
           if (!fault || (attribute && args[0] !== attribute)) {
             return descriptor[slot].apply(this, args);
           }
           const armed = fault;
           if (!persistent) fault = undefined;
           return armed.call(this, descriptor[slot], ...args);
         } });
         return () => {
           Object.defineProperty(prototype, member, descriptor);
           return (callback, name, keepArmed) => {
             fault = callback;
             attribute = name;
             persistent = keepArmed;
           };
         };",
    )
    .call3(
        &JsValue::UNDEFINED,
        &class.into(),
        &member.into(),
        &slot.into(),
    )
    .unwrap()
    .unchecked_into::<js_sys::Function>();
    let mount = app.mount();
    let arm = capture.call0(&JsValue::UNDEFINED).unwrap().unchecked_into();
    (mount.unwrap(), arm)
}

fn arm_fault(arm: &js_sys::Function, args: &str, body: &str) {
    arm.call1(
        &JsValue::UNDEFINED,
        &js_sys::Function::new_with_args(args, body),
    )
    .unwrap();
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
fn replacement_collapses_backward_native_selection() {
    let (host, app) = host_app();
    let mount = app
        .child(TextField::new("a🦀bc").disabled(true))
        .mount()
        .unwrap();
    let id = field_id(&mount);
    let native = input(&mount);
    assert!(mount.set_text_field_state(id, "a🦀bc", "", false).unwrap());
    native.focus().unwrap();
    native
        .set_selection_range_with_direction(4, 5, "backward")
        .unwrap();
    assert_eq!(selection(&native), (4, 5, "backward".to_owned()));

    let revision = mount.tree().subtree_revision(id).unwrap();
    assert!(mount.set_text_field_state(id, "", "", false).unwrap());
    assert!(!mount.set_text_field_state(id, "", "", false).unwrap());
    assert_eq!(mount.tree().subtree_revision(id), Some(revision + 1));
    assert_eq!(native, input(&mount));
    assert_eq!(document().active_element().as_ref(), Some(native.as_ref()));
    assert_eq!(native.value(), "");
    let (start, end, _) = selection(&native);
    assert_eq!((start, end), (0, 0));
    let state = props(&mount, id);
    assert_eq!(
        (state.value.as_str(), state.caret, state.anchor),
        ("", 0, None)
    );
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
    let (mount, arm) = mount_with_fault(
        app.child(TextField::new("a🦀bc").placeholder("Before")),
        "HTMLInputElement",
        "setSelectionRange",
        "value",
    );
    let id = field_id(&mount);
    let native = input(&mount);
    native.focus().unwrap();
    native
        .set_selection_range_with_direction(1, 4, "backward")
        .unwrap();
    dispatch_input(&native);
    let before = props(&mount, id);
    let revision = mount.tree().subtree_revision(id);

    for fault in [
        "original.call(this, 0, 0, 'forward');
         this.dispatchEvent(new Event('input'));
         throw new Error('injected selection failure');",
        "",
    ] {
        arm.call3(
            &JsValue::UNDEFINED,
            &js_sys::Function::new_with_args("original", fault),
            &JsValue::UNDEFINED,
            &JsValue::TRUE,
        )
        .unwrap();
        let cleanup = js_sys::Function::new_no_args(
            "const p = HTMLInputElement.prototype;
             const {setSelectionRange, setRangeText} = p;
             p.setSelectionRange = p.setRangeText = () => { throw new Error('prototype override'); };
             return () => Object.assign(p, {setSelectionRange, setRangeText});",
        )
        .call0(&JsValue::UNDEFINED)
        .unwrap()
        .unchecked_into::<js_sys::Function>();
        let result = mount.set_text_field_state(id, "a🦊xy", "After", false);
        cleanup.call0(&JsValue::UNDEFINED).unwrap();

        let Err(DomUpdateError::Dom(error)) = result else {
            panic!("expected selection rejection");
        };
        if fault.is_empty() {
            assert_eq!(
                error.as_string().as_deref(),
                Some("TextField selection write rejected")
            );
        } else {
            assert_eq!(
                error.unchecked_ref::<js_sys::Error>().message(),
                "injected selection failure"
            );
        }
        assert_eq!(native.value(), before.value);
        assert_eq!(native.placeholder(), before.placeholder);
        assert_eq!(selection(&native), (1, 4, "backward".to_owned()));
        assert_eq!(props(&mount, id), before);
        assert_eq!(mount.tree().subtree_revision(id), revision);
        assert_eq!(document().active_element().as_ref(), Some(native.as_ref()));
    }
    arm.call1(&JsValue::UNDEFINED, &JsValue::UNDEFINED).unwrap();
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
    let (mount, arm) = mount_with_fault(
        app.child(TextField::new("before")),
        "HTMLInputElement",
        "value",
        "set",
    );
    let id = field_id(&mount);
    let native = input(&mount);
    let before = props(&mount, id);
    let revision = mount.tree().subtree_revision(id);
    arm_fault(
        &arm,
        "original, value",
        "original.call(this, value);
         throw new TypeError('injected value failure');",
    );
    let result = mount.set_text_field_state(id, "after", "Ready", false);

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
        let (mount, arm) = mount_with_fault(
            app.child(TextField::new("a🦀bc").placeholder("Before"))
                .child(TextField::new("sibling").id("sibling")),
            "Element",
            "setAttribute",
            "value",
        );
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
            "focusSibling",
            "let observed;
             return [function(original, name, value) {
               original.call(this, name, value);
               this.setAttributeNS(null, 'aria-disabled', 'true');
               this.tabIndex = -1;
               this.setSelectionRange(0, 0);
               this.dispatchEvent(new Event('input'));
               this.focus();
               observed = [this.value, document.activeElement === this];
               if (focusSibling) this.disabled = true;
               throw new Error('injected attribute failure');
             }, () => JSON.stringify(observed)];",
        );
        let fault = js_sys::Array::from(
            &install_failure
                .call1(&JsValue::UNDEFINED, &focus_sibling.into())
                .unwrap(),
        );
        arm.call1(&JsValue::UNDEFINED, &fault.get(0)).unwrap();
        let observed = fault.get(1).unchecked_into::<js_sys::Function>();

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
fn rejected_disable_retries_focus_and_commits_only_the_final_focus_change() {
    let install = js_sys::Function::new_with_args(
        "input, sibling, outside, outcome",
        "let focusAttempts = 0;
         input.addEventListener('blur', () => {
           input.removeAttribute('disabled');
           sibling.focus();
           const previous = sibling.value;
           sibling.value = 'transient edit';
           sibling.dispatchEvent(new Event('input'));
           sibling.value = previous;
         }, { once: true });
         input.addEventListener('focus', event => {
           if (event.isTrusted) focusAttempts++;
           if (outcome === 'sibling') sibling.focus();
           else if (outcome === 'outside') outside.focus();
           else {
             input.disabled = true;
             input.blur();
           }
         }, { once: outcome !== 'blurred' });
         return () => focusAttempts;",
    );
    for (outcome, attempts, touches) in [
        ("restored", 1, 0),
        ("blurred", 2, 1),
        ("sibling", 1, 2),
        ("outside", 1, 1),
    ] {
        let (host, app) = host_app();
        let mount = app
            .child(TextField::new("a🦀bc").placeholder("Before"))
            .child(TextField::new("sibling"))
            .mount()
            .unwrap();
        let id = field_id(&mount);
        let root = mount.tree().root();
        let sibling_id = mount.tree().get(root).unwrap().children[1];
        let input = input(&mount);
        let sibling = input.next_element_sibling().unwrap();
        let outside_host = document().create_element("div").unwrap();
        host.append_child(&outside_host).unwrap();
        let outside_root = attach_shadow(&outside_host, ShadowRootMode::Closed);
        let outside = document().create_element("input").unwrap();
        outside_root.append_child(&outside).unwrap();
        input.focus().unwrap();
        input
            .set_selection_range_with_direction(1, 4, "backward")
            .unwrap();
        dispatch_input(&input);
        let before = props(&mount, id);
        let sibling_before = props(&mount, sibling_id);
        let revision = mount.tree().subtree_revision(root).unwrap();
        let count: js_sys::Function = install
            .call4(
                &JsValue::UNDEFINED,
                &input,
                &sibling,
                &outside,
                &outcome.into(),
            )
            .unwrap()
            .unchecked_into();

        assert!(
            matches!(
                mount.set_text_field_state(id, "replacement", "After", true),
                Err(DomUpdateError::Dom(error))
                    if error.as_string().as_deref() == Some("TextField disabled write rejected")
            ),
            "{outcome}"
        );
        assert_eq!(
            count.call0(&JsValue::UNDEFINED).unwrap(),
            JsValue::from(attempts),
            "{outcome}"
        );
        let active = document().active_element();
        assert_eq!(
            active.as_ref() == Some(input.as_ref()),
            outcome == "restored"
        );
        assert_eq!(active.as_ref() == Some(&sibling), outcome == "sibling");
        assert_eq!(
            outside_root.active_element().as_ref() == Some(&outside),
            outcome == "outside"
        );
        assert_eq!(
            mount.tree().focused_text_field(),
            match outcome {
                "restored" => Some(id),
                "sibling" => Some(sibling_id),
                _ => None,
            },
            "{outcome}"
        );
        assert_eq!(props(&mount, id), before);
        assert_eq!(props(&mount, sibling_id), sibling_before);
        assert_eq!(
            mount.tree().subtree_revision(root),
            Some(revision + touches),
            "{outcome}"
        );
        assert_eq!(input.value(), before.value);
        assert_eq!(input.placeholder(), before.placeholder);
        assert!(!input.disabled());
        assert!(!input.has_attribute("aria-disabled"));
        assert_eq!(input.tab_index(), 0);
        assert_eq!(selection(&input), (1, 4, "backward".to_owned()));
        assert!(mount
            .set_text_field_state(id, "replacement", "After", true)
            .unwrap());
        host.remove();
    }
}

#[wasm_bindgen_test]
fn dropped_attribute_writes_reject_without_revising_the_tree() {
    for name in ["placeholder", "aria-disabled", "tabindex", "disabled"] {
        let (host, app) = host_app();
        let (mount, arm) = mount_with_fault(
            app.child(TextField::new("before").placeholder("Before")),
            "Element",
            "setAttribute",
            "value",
        );
        let prior = document().create_element("div").unwrap();
        prior.set_attribute("tabindex", "0").unwrap();
        host.append_child(&prior).unwrap();
        prior
            .unchecked_ref::<web_sys::HtmlElement>()
            .focus()
            .unwrap();
        let id = field_id(&mount);
        let native = input(&mount);
        let before = props(&mount, id);
        let revision = mount.tree().subtree_revision(id);

        arm.call2(
            &JsValue::UNDEFINED,
            &js_sys::Function::new_no_args(""),
            &name.into(),
        )
        .unwrap();
        let result = mount.set_text_field_state(id, "after", "After", true);
        assert!(matches!(result, Err(DomUpdateError::Dom(error))
            if error.as_string() == Some(format!("TextField {name} write rejected"))));
        assert_eq!(props(&mount, id), before);
        assert_eq!(mount.tree().subtree_revision(id), revision);
        assert_eq!(native.value(), before.value);
        assert_eq!(native.placeholder(), before.placeholder);
        assert!(!native.disabled());
        assert_eq!(native.get_attribute("aria-disabled"), None);
        assert_eq!(native.tab_index(), 0);
        assert_eq!(document().active_element().as_ref(), Some(&prior));
        assert!(mount
            .set_text_field_state(id, "after", "After", true)
            .unwrap());
        assert_eq!(input(&mount), native);
        assert_eq!(native.value(), "after");
        assert_eq!(native.placeholder(), "After");
        assert!(native.disabled());
        assert_eq!(
            native.get_attribute("aria-disabled").as_deref(),
            Some("true")
        );
        assert_eq!(native.tab_index(), -1);
        host.remove();
    }
}

#[wasm_bindgen_test]
fn mounted_operations_ignore_prototype_getters_and_mutators() {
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

    let install = js_sys::Function::new_with_args(
        "input",
        "const restore = [];
         let called = 0;
         function override(object, name, slot, replacement) {
           const descriptor = Object.getOwnPropertyDescriptor(object, name);
           Object.defineProperty(object, name, { ...descriptor, [slot]: replacement });
           restore.push(() => Object.defineProperty(object, name, descriptor));
         }
         const p = HTMLInputElement.prototype;
         const value = Object.getOwnPropertyDescriptor(p, 'value');
         const select = p.setSelectionRange;
         for (const [name, stale] of Object.entries({
           value: 'stale', selectionStart: 0, selectionEnd: 0, selectionDirection: 'forward',
           disabled: true, placeholder: 'stale', type: 'number',
         })) {
           override(p, name, 'get', () => { called++; return stale; });
         }
         override(p, 'value', 'set', () => { called++; throw new Error('injected setter'); });
         for (const name of ['setSelectionRange', 'setRangeText']) {
           override(p, name, 'value', () => { called++; throw new Error(name); });
         }
         for (const name of ['getAttribute', 'setAttribute', 'removeAttribute',
                              'setAttributeNS', 'removeAttributeNS']) {
           override(Element.prototype, name, 'value', () => { called++; });
         }
         for (const name of ['focus', 'blur']) {
           override(HTMLElement.prototype, name, 'value', () => { called++; throw new Error(name); });
         }
         return [
           () => {
             value.set.call(input, 'a🦊xy');
             select.call(input, 2, 4, 'backward');
             input.dispatchEvent(new Event('input'));
           },
           () => {
             restore.reverse().forEach(fn => fn());
             return called;
           },
         ];",
    );
    let handles = js_sys::Array::from(&install.call1(&JsValue::UNDEFINED, &native).unwrap());
    let edit = handles.get(0).unchecked_into::<js_sys::Function>();
    let cleanup = handles.get(1).unchecked_into::<js_sys::Function>();
    edit.call0(&JsValue::UNDEFINED).unwrap();
    let edited = props(&mount, id);
    let disabled = mount.set_text_field_state(id, "a🦀xy", "Paused", true);
    let enabled = mount.set_text_field_state(id, "a🦀xy", "Ready", false);
    assert_eq!(
        cleanup.call0(&JsValue::UNDEFINED).unwrap().as_f64(),
        Some(0.0)
    );

    assert_eq!(
        (edited.value.as_str(), edited.caret, edited.anchor),
        ("a🦊xy", 5, Some(6))
    );
    assert!(disabled.unwrap());
    assert!(enabled.unwrap());
    assert_eq!(input(&mount), native);
    assert_eq!(native.value(), "a🦀xy");
    assert_eq!(native.placeholder(), "Ready");
    assert!(!native.disabled());
    assert_eq!(native.get_attribute("aria-disabled"), None);
    assert_eq!(native.tab_index(), 0);
    assert_eq!(selection(&native), (3, 4, "backward".to_owned()));
    assert_eq!(mount.tree().focused_text_field(), None);
    assert_ne!(document().active_element().as_ref(), Some(native.as_ref()));
    host.remove();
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

        let (mount, arm) = mount_with_fault(
            app.child(TextField::new("a🦀bc").placeholder("Before")),
            "Element",
            "setAttribute",
            "value",
        );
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
                "destination",
                "const documentFocus = document.activeElement;
                 let observed;
                 return [function(original, name, value) {
                   original.call(this, name, value);
                   this.setAttributeNS(null, 'aria-disabled', 'true');
                   this.tabIndex = -1;
                   this.setSelectionRange(0, 0);
                   this.dispatchEvent(new Event('input'));
                   destination.focus();
                   observed = this.getRootNode().activeElement === destination &&
                     document.activeElement === documentFocus;
                   if (destination !== this) this.disabled = true;
                   throw new Error('injected shadow attribute failure');
                 }, () => observed];",
            );
            let fault = js_sys::Array::from(&fail.call1(&JsValue::UNDEFINED, destination).unwrap());
            arm.call1(&JsValue::UNDEFINED, &fault.get(0)).unwrap();
            let observed = fault.get(1).unchecked_into::<js_sys::Function>();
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
    let (mount, arm) = mount_with_fault(
        app.child(TextField::new("before")),
        "Element",
        "setAttribute",
        "value",
    );
    let id = field_id(&mount);
    let native = input(&mount);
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

        arm_fault(&arm, "", "");
        assert!(matches!(
            mount.set_text_field_state(id, "rejected", "Rejected", false),
            Err(DomUpdateError::Dom(_))
        ));
        assert_eq!(root.active_element().as_ref(), Some(prior.as_ref()));
        assert_eq!(document().active_element().as_ref(), Some(&host));
        assert_ne!(document().active_element().as_ref(), Some(native.as_ref()));
        assert_eq!(native.value(), "new");
        assert_eq!(native.placeholder(), placeholder);
        assert_eq!(mount.tree().focused_text_field(), None);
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
    let (mount, arm) = mount_with_fault(
        app.child(TextField::new("a🦀bc").placeholder("Before"))
            .child(Text::new("Wrong kind")),
        "Element",
        "setAttribute",
        "value",
    );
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

    let stale = js_sys::Function::new_with_args(
        "input",
        "Object.defineProperty(input, 'placeholder', { configurable: true, get: () => 'Before' });
         input.setAttribute('placeholder', 'Externally changed');
         return () => {
           delete input.placeholder;
           input.setAttribute('placeholder', 'Before');
         };",
    )
    .call1(&JsValue::UNDEFINED, &native)
    .unwrap()
    .unchecked_into::<js_sys::Function>();
    let result = mount.set_text_field_state(id, "a🦀bc", "Before", false);
    stale.call0(&JsValue::UNDEFINED).unwrap();
    assert!(matches!(result, Err(DomUpdateError::StaleBinding(_))));
    assert_eq!(mount.tree().subtree_revision(id), revision);

    native.focus().unwrap();
    native
        .set_selection_range_with_direction(1, 4, "backward")
        .unwrap();
    dispatch_input(&native);
    let before_fail = props(&mount, id);
    let before_failure_revision = mount.tree().subtree_revision(id);
    let fail = js_sys::Function::new_with_args(
        "original, name, value",
        "this.blur();
         original.call(this, name, value);
         original.call(this, 'invalid name', '');",
    );
    arm.call2(&JsValue::UNDEFINED, &fail, &"disabled".into())
        .unwrap();
    let Err(DomUpdateError::Dom(error)) = mount.set_text_field_state(id, "new", "After", true)
    else {
        panic!("expected the browser's attribute error");
    };
    assert_eq!(
        js_sys::Reflect::get(&error, &"name".into()).unwrap(),
        JsValue::from_str("InvalidCharacterError")
    );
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

#[wasm_bindgen_test]
fn a_composing_field_takes_only_its_placeholder_and_disabled_state_at_once() {
    let (host, app) = host_app();
    let mount = app.child(TextField::new("ab")).mount().unwrap();
    let editor = input(&mount);
    let id = field_id(&mount);
    editor.focus().unwrap();
    editor
        .dispatch_event(&Event::new("compositionstart").unwrap())
        .unwrap();
    editor.set_value("abに");
    dispatch_input(&editor);
    editor.set_selection_range(1, 1).unwrap();

    // Only held: nothing on screen changes.
    assert!(!mount.set_text_field_state(id, "host", "", false).unwrap());
    assert!(mount
        .set_text_field_state(id, "host", "Hint", false)
        .unwrap());
    assert_eq!(editor.value(), "abに");
    assert_eq!(editor.selection_start().unwrap(), Some(1));
    assert_eq!(editor.placeholder(), "Hint");
    assert_eq!(props(&mount, id).value, "abに");
    assert!(mount.tree().is_composing(id));
    host.remove();
}
