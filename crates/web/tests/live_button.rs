#![cfg(target_arch = "wasm32")]
//! Retained Button state through the owned DOM mount.

use mikui_runtime::{ButtonProps, NodeId, NodeKind};
use mikui_web::prelude::*;
use serde_json::json;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::{prelude::*, JsCast};
use wasm_bindgen_test::*;
use web_sys::{Element, HtmlButtonElement, HtmlCanvasElement};

wasm_bindgen_test_configure!(run_in_browser);

fn host_app() -> (Element, Mikui) {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let app = Mikui::new().unwrap();
    host.remove_attribute("id").unwrap();
    (host, app)
}

fn button_id(mount: &DomMount) -> NodeId {
    mount
        .tree()
        .nodes()
        .find(|node| matches!(node.kind, NodeKind::Button(_)))
        .unwrap()
        .id
}

fn button(mount: &DomMount) -> HtmlButtonElement {
    mount
        .root()
        .query_selector("button")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap()
}

fn props(mount: &DomMount, id: NodeId) -> ButtonProps {
    let tree = mount.tree();
    let NodeKind::Button(props) = &tree.get(id).unwrap().kind else {
        panic!("expected Button");
    };
    props.clone()
}

fn dispatch_click(button: &HtmlButtonElement) {
    button
        .dispatch_event(&web_sys::MouseEvent::new("click").unwrap())
        .unwrap();
}

#[wasm_bindgen_test]
fn label_updates_preserve_focus_identity_and_action_ownership() {
    let (host, app) = host_app();
    let calls = Rc::new(Cell::new(0));
    let count = calls.clone();
    let mount = app
        .child(
            View::new()
                .child(
                    Button::new("Run")
                        .class("px-4")
                        .variant(ButtonVariant::Outline)
                        .on_press(move || count.set(count.get() + 1)),
                )
                .child(Text::new("Sibling")),
        )
        .mount()
        .unwrap();
    let id = button_id(&mount);
    let native = button(&mount);
    let sibling = native.next_element_sibling().unwrap();
    let (other_host, other_app) = host_app();
    let other_calls = Rc::new(Cell::new(0));
    let count = other_calls.clone();
    let other = other_app
        .child(Button::new("Run").on_press(move || count.set(count.get() + 1)))
        .mount()
        .unwrap();
    let original = props(&mount, id);
    assert_eq!(original.on_press, props(&other, button_id(&other)).on_press);

    native.focus().unwrap();
    let epoch = mount.tree().epoch();
    let class = native.class_name();
    assert!(mount.set_button_state(id, "<Run ▶>", false).unwrap());
    assert_eq!(button(&mount), native);
    assert_eq!(document().active_element().as_ref(), Some(native.as_ref()));
    assert_eq!(native.text_content().as_deref(), Some("<Run ▶>"));
    assert_eq!(native.children().length(), 0);
    assert_eq!(native.class_name(), class);
    assert_eq!(native.next_element_sibling().unwrap(), sibling);
    let updated = props(&mount, id);
    assert_eq!(updated.label, "<Run ▶>");
    assert_eq!(updated.variant, original.variant);
    assert_eq!(updated.on_press, original.on_press);

    let payload = native.first_child().unwrap();
    let revision = mount.tree().subtree_revision(id);
    let dirty = mount.tree().is_dirty();
    assert!(!mount.set_button_state(id, "<Run ▶>", false).unwrap());
    assert_eq!(native.first_child().unwrap(), payload);
    assert_eq!(mount.tree().subtree_revision(id), revision);
    assert_eq!(mount.tree().epoch(), epoch);
    assert_eq!(mount.tree().is_dirty(), dirty);
    assert_eq!(calls.get(), 0);

    native.click();
    assert_eq!(calls.get(), 1);
    assert_eq!(other_calls.get(), 0);
    button(&other).click();
    assert_eq!(other_calls.get(), 1);
    drop(mount);
    host.append_child(&native).unwrap();
    native.click();
    assert_eq!(calls.get(), 1);
    drop(other);
    host.remove();
    other_host.remove();
}

#[wasm_bindgen_test]
fn inserted_button_can_enable_and_disable_from_its_callback() {
    let (host, app) = host_app();
    let mount = Rc::new(app.mount().unwrap());
    let root = mount.tree().root();
    let weak = Rc::downgrade(&mount);
    let id = mount
        .insert_child(
            root,
            None,
            Button::new("Pending").disabled(true).on_press(move || {
                let mount = weak.upgrade().unwrap();
                assert!(mount.set_button_state(button_id(&mount), "", true).unwrap());
            }),
        )
        .unwrap();
    let native = button(&mount);
    dispatch_click(&native);
    assert_eq!(props(&mount, id).label, "Pending");
    assert!(mount.set_button_state(id, "Ready", false).unwrap());
    native.click();
    assert!(native.disabled());
    assert_eq!(native.first_child(), None);
    assert!(props(&mount, id).disabled);
    dispatch_click(&native);
    assert!(!mount.set_button_state(id, "", true).unwrap());
    mount.remove_child(root, id).unwrap();
    host.append_child(&native).unwrap();
    native.set_disabled(false);
    native.click();
    assert!(matches!(
        mount.set_button_state(id, "", false),
        Err(DomUpdateError::MissingNode(_))
    ));
    host.remove();
}

#[wasm_bindgen_test]
fn preflight_rejects_stale_bindings_and_recovers_without_writes() {
    let (host, app) = host_app();
    let mount = app
        .child(View::new().child(Button::new("Run")))
        .mount()
        .unwrap();
    let id = button_id(&mount);
    let native = button(&mount);
    let parent = native.parent_element().unwrap();
    let revision = mount.tree().subtree_revision(id);
    let check = || {
        assert!(matches!(
            mount.set_button_state(id, "Run", false),
            Err(DomUpdateError::StaleBinding(_))
        ));
        assert_eq!(mount.tree().subtree_revision(id), revision);
        assert_eq!(props(&mount, id).label, "Run");
    };

    let guard = mount.tree();
    assert!(matches!(
        mount.set_button_state(id, "Run", false),
        Err(DomUpdateError::Busy)
    ));
    let root = guard.root();
    drop(guard);
    assert!(matches!(
        mount.set_button_state(root, "", false),
        Err(DomUpdateError::UnsupportedScope(node)) if node == root
    ));

    let clone = native.clone_node_with_deep(true).unwrap();
    parent.replace_child(&clone, &native).unwrap();
    check();
    parent.replace_child(&native, &clone).unwrap();
    let extra = document().create_text_node("");
    parent.append_child(&extra).unwrap();
    check();
    parent.remove_child(&extra).unwrap();
    native.append_child(&extra).unwrap();
    check();
    native.remove_child(&extra).unwrap();
    native.set_disabled(true);
    check();
    native.set_disabled(false);
    native.set_type("submit");
    check();
    native.set_type("button");
    let other_surface = document().create_element("div").unwrap();
    host.append_child(&other_surface).unwrap();
    other_surface.append_child(mount.root()).unwrap();
    check();
    host.append_child(mount.root()).unwrap();

    let attributes = ["aria-label", "aria-disabled", "tabindex", "disabled"];
    let original = attributes.map(|name| native.get_attribute(name));
    let fail = js_sys::Function::new_with_args(
        "name, value",
        "if (name === 'disabled') this.blur();
         Element.prototype.setAttribute.call(this, name, value);
         if (name === 'disabled') throw new Error('test failure after native write');",
    );
    native.focus().unwrap();
    js_sys::Reflect::set(&native, &"setAttribute".into(), fail.as_ref()).unwrap();
    assert!(matches!(
        mount.set_button_state(id, "Changed", true),
        Err(DomUpdateError::Dom(_))
    ));
    assert_eq!(mount.tree().subtree_revision(id), revision);
    assert_eq!(props(&mount, id).label, "Run");
    assert!(!props(&mount, id).disabled);
    assert_eq!(native.text_content().as_deref(), Some("Run"));
    assert_eq!(attributes.map(|name| native.get_attribute(name)), original);
    assert!(!native.disabled());
    assert_eq!(document().active_element().as_ref(), Some(native.as_ref()));
    js_sys::Reflect::delete_property(native.as_ref(), &"setAttribute".into()).unwrap();
    assert!(mount.set_button_state(id, "Changed", true).unwrap());
    assert!(native.disabled());
    assert_eq!(native.text_content().as_deref(), Some("Changed"));
    host.remove();
}

#[wasm_bindgen_test]
fn synchronous_blur_dispatch_respects_each_mounts_borrow() {
    let (host, app) = host_app();
    let nested_calls = Rc::new(Cell::new(0));
    let count = nested_calls.clone();
    let mount = app
        .child(Button::new("Disable").on_press(|| {}))
        .child(
            ScrollArea::new()
                .child(Button::new("Nested").on_press(move || count.set(count.get() + 1))),
        )
        .mount()
        .unwrap();
    let native = button(&mount);
    let nested: HtmlButtonElement = mount
        .root()
        .query_selector("button[aria-label='Nested']")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap();
    assert_eq!(nested.text_content().as_deref(), Some("Nested"));

    let (other_host, other_app) = host_app();
    let other_calls = Rc::new(Cell::new(0));
    let count = other_calls.clone();
    let other = other_app
        .child(Button::new("Independent").on_press(move || count.set(count.get() + 1)))
        .mount()
        .unwrap();
    let independent = button(&other);
    let blurs = Rc::new(Cell::new(0));
    let count = blurs.clone();
    let nested_target = nested.clone();
    let on_blur = Closure::<dyn FnMut()>::new(move || {
        count.set(count.get() + 1);
        nested_target.click();
        independent.click();
    });
    native
        .add_event_listener_with_callback("blur", on_blur.as_ref().unchecked_ref())
        .unwrap();
    native.focus().unwrap();
    assert_eq!(document().active_element().as_ref(), Some(native.as_ref()));
    // Force the focus transition inside the mutation even on browsers that
    // defer the native blur until after setAttribute returns.
    let blur_on_disable = js_sys::Function::new_with_args(
        "name, value",
        "if (name === 'disabled') this.blur();
         Element.prototype.setAttribute.call(this, name, value);",
    );
    js_sys::Reflect::set(&native, &"setAttribute".into(), blur_on_disable.as_ref()).unwrap();
    assert!(mount
        .set_button_state(button_id(&mount), "Disable", true)
        .unwrap());
    js_sys::Reflect::delete_property(native.as_ref(), &"setAttribute".into()).unwrap();
    assert_eq!(blurs.get(), 1);
    assert_eq!(nested_calls.get(), 0);
    assert_eq!(other_calls.get(), 1);
    nested.click();
    assert_eq!(nested_calls.get(), 1);
    native
        .remove_event_listener_with_callback("blur", on_blur.as_ref().unchecked_ref())
        .unwrap();
    host.remove();
    other_host.remove();
}

#[wasm_bindgen_test]
fn callback_can_disable_its_focused_button_during_recursive_click_dispatch() {
    let (host, app) = host_app();
    let mount = Rc::new(app.mount().unwrap());
    let root = mount.tree().root();
    let calls = Rc::new(Cell::new(0));
    let count = calls.clone();
    let weak = Rc::downgrade(&mount);
    let id = mount
        .insert_child(
            root,
            None,
            Button::new("Disable").on_press(move || {
                count.set(count.get() + 1);
                if count.get() == 1 {
                    let mount = weak.upgrade().unwrap();
                    let native = button(&mount);
                    // The button is still enabled, but its action is already running.
                    dispatch_click(&native);
                    let sibling: HtmlButtonElement =
                        native.next_element_sibling().unwrap().dyn_into().unwrap();
                    sibling.click();
                    assert!(mount
                        .set_button_state(button_id(&mount), "Disabled", true)
                        .unwrap());
                }
            }),
        )
        .unwrap();
    let sibling_calls = Rc::new(Cell::new(0));
    let count = sibling_calls.clone();
    mount
        .insert_child(
            root,
            None,
            Button::new("Sibling").on_press(move || count.set(count.get() + 1)),
        )
        .unwrap();
    let native = button(&mount);
    let (other_host, other_app) = host_app();
    let other_calls = Rc::new(Cell::new(0));
    let count = other_calls.clone();
    let other = other_app
        .child(Button::new("Independent").on_press(move || count.set(count.get() + 1)))
        .mount()
        .unwrap();
    assert_eq!(
        props(&mount, id).on_press,
        props(&other, button_id(&other)).on_press
    );
    let independent = button(&other);
    let blurs = Rc::new(Cell::new(0));
    let count = blurs.clone();
    let target = native.clone();
    let on_blur = Closure::<dyn FnMut()>::new(move || {
        count.set(count.get() + 1);
        // A fresh MouseEvent reaches the same listener while the first is active.
        dispatch_click(&target);
        independent.click();
    });
    native
        .add_event_listener_with_callback("blur", on_blur.as_ref().unchecked_ref())
        .unwrap();
    let window = web_sys::window().unwrap();
    let errors = Rc::new(RefCell::new(Vec::new()));
    let captured = errors.clone();
    let on_error = Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
        captured
            .borrow_mut()
            .push(js_sys::Reflect::get(&event, &"message".into()));
        event.prevent_default();
    });
    window
        .add_event_listener_with_callback("error", on_error.as_ref().unchecked_ref())
        .unwrap();

    native.focus().unwrap();
    assert_eq!(document().active_element().as_ref(), Some(native.as_ref()));
    // Force a real blur inside the write even if native disabling defers it.
    let blur_on_disable = js_sys::Function::new_with_args(
        "name, value",
        "if (name === 'disabled') this.blur();
         Element.prototype.setAttribute.call(this, name, value);",
    );
    js_sys::Reflect::set(&native, &"setAttribute".into(), blur_on_disable.as_ref()).unwrap();
    native.click();
    js_sys::Reflect::delete_property(native.as_ref(), &"setAttribute".into()).unwrap();
    window
        .remove_event_listener_with_callback("error", on_error.as_ref().unchecked_ref())
        .unwrap();
    native
        .remove_event_listener_with_callback("blur", on_blur.as_ref().unchecked_ref())
        .unwrap();

    assert!(errors.borrow().is_empty(), "{:?}", errors.borrow());
    assert_eq!(blurs.get(), 1);
    assert_ne!(document().active_element().as_ref(), Some(native.as_ref()));
    assert_eq!(calls.get(), 1);
    assert_eq!(sibling_calls.get(), 1);
    assert_eq!(other_calls.get(), 1);
    assert_eq!(button(&mount), native);
    assert!(native.disabled());
    assert!(props(&mount, id).disabled);
    assert_eq!(native.text_content().as_deref(), Some("Disabled"));
    assert!(mount.set_button_state(id, "Ready", false).unwrap());
    native.click();
    assert_eq!(calls.get(), 2);
    host.remove();
    other_host.remove();
}

#[wasm_bindgen_test]
fn custom_projection_scope_and_generic_disabled_rendering_stay_unchanged() {
    let (host, app) = host_app();
    let mount = app
        .child(View::new().child(Toggle::new()).child(Button::new("Run")))
        .mount()
        .unwrap();
    let id = button_id(&mount);
    assert!(matches!(
        mount.set_button_state(id, "Changed", true),
        Err(DomUpdateError::UnsupportedScope(_))
    ));
    assert_eq!(props(&mount, id).label, "Run");
    drop(mount);
    host.remove();

    let (host, app) = host_app();
    let calls = Rc::new(Cell::new(0));
    let count = calls.clone();
    app.child(
        Button::new("Disabled")
            .disabled(true)
            .on_press(move || count.set(count.get() + 1)),
    )
    .run()
    .unwrap();
    let native: HtmlButtonElement = host
        .query_selector("button")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap();
    native.set_disabled(false);
    native.click();
    assert_eq!(calls.get(), 0);
    host.remove();
}

thread_local! {
    static HANDLE: RefCell<Option<DomMount>> = const { RefCell::new(None) };
    static CALLS: Cell<u32> = const { Cell::new(0) };
}

#[wasm_bindgen]
pub fn issue_296_mount(_canvas: HtmlCanvasElement, _windowed: bool) {
    let (_, app) = host_app();
    let mount = app
        .child(
            View::new()
                .child(
                    Button::new("Retained")
                        .disabled(true)
                        .on_press(|| CALLS.set(CALLS.get() + 1)),
                )
                .child(Button::new("Next").on_press(|| {})),
        )
        .mount()
        .unwrap();
    HANDLE.with_borrow_mut(|slot| *slot = Some(mount));
}

#[wasm_bindgen]
pub fn issue_296_patch(label: &str, disabled: bool) -> Result<bool, JsValue> {
    HANDLE.with_borrow(|slot| {
        let mount = slot.as_ref().unwrap();
        mount
            .set_button_state(button_id(mount), label, disabled)
            .map_err(Into::into)
    })
}

#[wasm_bindgen]
pub fn issue_296_state() -> String {
    HANDLE.with_borrow(|slot| {
        let mount = slot.as_ref().unwrap();
        let id = button_id(mount);
        let props = props(mount, id);
        let native = button(mount);
        json!({
            "model": [props.label, props.disabled],
            "native": [native.text_content(), native.disabled()],
            "focus": document().active_element().as_ref() == Some(native.as_ref()),
            "calls": CALLS.get(),
            "revision": mount.tree().subtree_revision(id),
        })
        .to_string()
    })
}
