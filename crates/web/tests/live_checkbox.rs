#![cfg(target_arch = "wasm32")]
//! #852: retained native Checkbox state and ownership in a real browser.

use mikui_runtime::{NodeId, NodeKind};
use mikui_web::prelude::*;
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::{prelude::*, JsCast};
use wasm_bindgen_test::*;
use web_sys::{Element, HtmlCanvasElement, HtmlInputElement};

wasm_bindgen_test_configure!(run_in_browser);

fn host_app() -> (Element, Mikui) {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let app = Mikui::new().unwrap();
    host.remove_attribute("id").unwrap();
    (host, app)
}

fn checkbox_id(mount: &DomMount) -> NodeId {
    mount
        .tree()
        .nodes()
        .find_map(|node| {
            matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == "checkbox")
                .then_some(node.id)
        })
        .unwrap()
}

fn props(mount: &DomMount, id: NodeId) -> Value {
    let tree = mount.tree();
    let NodeKind::Custom { props, .. } = &tree.get(id).unwrap().kind else {
        panic!("expected a Checkbox")
    };
    props.clone()
}

fn patch(
    mount: &DomMount,
    id: NodeId,
    checked: bool,
    mixed: bool,
    disabled: bool,
) -> Result<bool, DomUpdateError> {
    let mut next = props(mount, id);
    next["checked"] = json!(checked);
    next["indeterminate"] = json!(mixed);
    next["disabled"] = json!(disabled);
    mount.set_checkbox_props(id, &next)
}

fn input(mount: &DomMount) -> HtmlInputElement {
    mount
        .root()
        .query_selector("input[type=checkbox]")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap()
}

fn change(input: &HtmlInputElement) {
    input
        .dispatch_event(&web_sys::Event::new("change").unwrap())
        .unwrap();
}

#[wasm_bindgen_test]
fn host_updates_are_quiet_and_the_callback_can_reenter_or_dispose() {
    let (host, app) = host_app();
    let handle = Rc::new(RefCell::new(None::<DomMount>));
    let weak_handle = Rc::downgrade(&handle);
    let changes = Rc::new(RefCell::new(Vec::new()));
    let seen = changes.clone();
    let mount = app
        .child(Checkbox::new().disabled(true).on_change(move |checked| {
            seen.borrow_mut().push(checked);
            let handle = weak_handle.upgrade().unwrap();
            if checked {
                let slot = handle.borrow();
                let mount = slot.as_ref().unwrap();
                let id = checkbox_id(mount);
                assert_eq!(props(mount, id)["checked"], true);
                let input = input(mount);
                assert!(patch(mount, id, true, true, false).unwrap());
                input.click(); // Recursive native activation inside the callback.
            } else {
                handle.borrow_mut().take();
            }
        }))
        .mount()
        .unwrap();
    let id = checkbox_id(&mount);
    let input = input(&mount);
    let initial = props(&mount, id);
    let epoch = mount.tree().epoch();
    let revision = mount.tree().subtree_revision(id);
    assert!(matches!(
        mount.set_checkbox_props(id, &json!({"checked":true})),
        Err(DomUpdateError::UnsupportedCheckboxProps)
    ));
    let guard = mount.tree();
    assert!(matches!(
        mount.set_checkbox_props(id, &initial),
        Err(DomUpdateError::Busy)
    ));
    drop(guard);
    assert!(!mount.set_checkbox_props(id, &initial).unwrap());
    assert_eq!(mount.tree().subtree_revision(id), revision);
    assert!(patch(&mount, id, false, false, false).unwrap());
    assert!(mount.tree().subtree_revision(id) > revision);
    assert_eq!(mount.tree().epoch(), epoch);
    assert!(changes.borrow().is_empty());
    *handle.borrow_mut() = Some(mount);
    change(&input);
    assert_eq!(*changes.borrow(), [true]);
    assert!(input.checked() && input.indeterminate());
    input.click();
    assert_eq!(*changes.borrow(), [true, false]);
    assert!(handle.borrow().is_none());
    host.append_child(&input).unwrap();
    change(&input);
    assert_eq!(*changes.borrow(), [true, false]);
    host.remove();
}

#[wasm_bindgen_test]
fn rejected_native_write_preserves_checkbox_state_and_tree_revision() {
    let (host, app) = host_app();
    let mount = app.child(Checkbox::new()).mount().unwrap();
    let id = checkbox_id(&mount);
    let input = input(&mount);
    let initial = props(&mount, id);
    let revision = mount.tree().subtree_revision(id);
    let install = js_sys::Function::new_with_args(
        "input",
        "const native = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'indeterminate');
         const disabled = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'disabled');
         const checked = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'checked');
         Object.defineProperty(input, 'checked', {
           configurable: true, get: checked.get,
           set(value) {
             if (!value) throw new Error('test rollback setter');
             checked.set.call(this, value);
           }
         });
         Object.defineProperty(input, 'indeterminate', {
           configurable: true, get: native.get,
           set(value) {
             native.set.call(this, value);
             disabled.set.call(this, true);
             throw new Error('test setter');
           }
         });",
    );
    install.call1(&JsValue::UNDEFINED, &input).unwrap();
    assert!(matches!(
        patch(&mount, id, true, true, false),
        Err(DomUpdateError::Dom(_))
    ));
    assert!(!input.checked() && !input.indeterminate() && !input.disabled());
    assert_eq!(props(&mount, id), initial);
    assert_eq!(mount.tree().subtree_revision(id), revision);
    js_sys::Reflect::delete_property(input.as_ref(), &"indeterminate".into()).unwrap();
    js_sys::Reflect::delete_property(input.as_ref(), &"checked".into()).unwrap();
    assert!(patch(&mount, id, true, true, false).unwrap());
    assert!(input.checked() && input.indeterminate() && !input.disabled());
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn rejected_checkbox_postconditions_preserve_native_state_and_allow_retry() {
    let (host, app) = host_app();
    let mount = app.child(Checkbox::new()).mount().unwrap();
    let id = checkbox_id(&mount);
    let input = input(&mount);
    let initial = props(&mount, id);
    let revision = mount.tree().subtree_revision(id).unwrap();
    let install = js_sys::Function::new_with_args(
        "input, mode",
        "const prototype = HTMLInputElement.prototype;
         const mixed = Object.getOwnPropertyDescriptor(prototype, 'indeterminate');
         const checked = Object.getOwnPropertyDescriptor(prototype, 'checked');
         Object.defineProperty(input, 'indeterminate', {
           configurable: true,
           get: mode === 'masked' ? () => true : mixed.get,
           set(value) {
             if (mode === 'cross-write') {
               mixed.set.call(this, value);
               checked.set.call(this, false);
             }
           }
         });",
    );
    for (mode, rejected) in [
        ("no-op", "Checkbox indeterminate write rejected"),
        ("masked", "Checkbox indeterminate write rejected"),
        ("cross-write", "Checkbox checked write rejected"),
    ] {
        install
            .call2(&JsValue::UNDEFINED, &input, &mode.into())
            .unwrap();
        assert!(
            matches!(
                patch(&mount, id, true, true, true),
                Err(DomUpdateError::Dom(error)) if error.as_string().as_deref() == Some(rejected)
            ),
            "{mode}"
        );
        js_sys::Reflect::delete_property(input.as_ref(), &"indeterminate".into()).unwrap();
        assert!(!input.checked() && !input.indeterminate() && !input.disabled());
        assert_eq!(props(&mount, id), initial);
        assert_eq!(mount.tree().subtree_revision(id), Some(revision));
    }
    assert!(patch(&mount, id, true, true, true).unwrap());
    assert!(input.checked() && input.indeterminate() && input.disabled());
    assert_eq!(mount.tree().subtree_revision(id), Some(revision + 1));
    host.remove();
}

#[wasm_bindgen_test]
fn retained_change_syncs_native_state_through_a_shadowed_setter() {
    let (host, app) = host_app();
    let changes = Rc::new(RefCell::new(Vec::new()));
    let on_change = Rc::clone(&changes);
    let mount = app
        .child(Checkbox::new().on_change(move |checked| on_change.borrow_mut().push(checked)))
        .mount()
        .unwrap();
    let id = checkbox_id(&mount);
    let checkbox = input(&mount);
    let install = js_sys::Function::new_with_args(
        "input",
        "const { get } = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'checked');
         Object.defineProperty(input, 'checked', { get, set() {} });",
    );
    install.call1(&JsValue::UNDEFINED, &checkbox).unwrap();
    change(&checkbox);
    assert!(checkbox.checked());
    assert_eq!(props(&mount, id)["checked"], true);
    assert_eq!(*changes.borrow(), [true]);
    host.remove();
}

#[wasm_bindgen_test]
fn disabling_a_checkbox_tracks_synchronous_focus_even_if_the_write_is_rejected() {
    let (host, app) = host_app();
    let mount = app
        .child(Checkbox::new())
        .child(TextField::new("next"))
        .mount()
        .unwrap();
    let checkbox = input(&mount);
    let field: HtmlInputElement = checkbox.next_element_sibling().unwrap().dyn_into().unwrap();
    let field_id = mount
        .tree()
        .nodes()
        .find(|node| matches!(node.kind, NodeKind::TextField(_)))
        .unwrap()
        .id;
    let focus = field.clone();
    let on_blur = Closure::<dyn FnMut()>::new(move || focus.focus().unwrap());
    checkbox
        .add_event_listener_with_callback("blur", on_blur.as_ref().unchecked_ref())
        .unwrap();

    // Force blur within the setter on browsers that defer native blur.
    let install = js_sys::Function::new_with_args(
        "input, reject",
        "const native = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'disabled');
         Object.defineProperty(input, 'disabled', {
           configurable: true, get: native.get,
           set(value) {
             if (value) this.blur();
             if (!reject) native.set.call(this, value);
           }
         });",
    );
    let id = checkbox_id(&mount);
    let initial = props(&mount, id);
    let revision = mount.tree().subtree_revision(id);
    install
        .call2(&JsValue::UNDEFINED, &checkbox, &JsValue::TRUE)
        .unwrap();
    checkbox.focus().unwrap();
    assert!(matches!(
        patch(&mount, id, true, true, true),
        Err(DomUpdateError::Dom(_))
    ));
    assert!(!checkbox.checked() && !checkbox.indeterminate() && !checkbox.disabled());
    assert_eq!(props(&mount, id), initial);
    assert_eq!(mount.tree().subtree_revision(id), revision);
    assert_eq!(document().active_element().as_ref(), Some(field.as_ref()));
    assert_eq!(mount.tree().focused_text_field(), Some(field_id));

    install
        .call2(&JsValue::UNDEFINED, &checkbox, &JsValue::FALSE)
        .unwrap();
    checkbox.focus().unwrap();
    assert!(patch(&mount, id, true, true, true).unwrap());
    assert_eq!(document().active_element().as_ref(), Some(field.as_ref()));
    assert_eq!(mount.tree().focused_text_field(), Some(field_id));
    checkbox
        .remove_event_listener_with_callback("blur", on_blur.as_ref().unchecked_ref())
        .unwrap();
    host.remove();
}

#[wasm_bindgen_test]
fn stale_replaced_moved_and_foreign_bindings_reject_even_equal_props() {
    let (host, app) = host_app();
    let calls = Rc::new(Cell::new(0));
    let count = calls.clone();
    let mount = app
        .child(
            View::new().child(
                Checkbox::new()
                    .id("owned")
                    .on_change(move |_| count.set(count.get() + 1)),
            ),
        )
        .child(View::new())
        .mount()
        .unwrap();
    let (other_host, other_app) = host_app();
    let other = other_app
        .child(View::new().child(Checkbox::new().id("owned")))
        .mount()
        .unwrap();
    let foreign = input(&other);
    let id = checkbox_id(&mount);
    let input = input(&mount);
    let parent = input.parent_element().unwrap();
    let other_parent = foreign.parent_element().unwrap();
    let original = props(&mount, id);
    let revision = mount.tree().subtree_revision(id);
    let stale = || {
        assert!(matches!(
            mount.set_checkbox_props(id, &original),
            Err(DomUpdateError::StaleBinding(_))
        ))
    };
    let bad_id = NodeId::from_raw(id.index(), id.generation() + 1);
    assert!(
        matches!(mount.set_checkbox_props(bad_id, &original), Err(DomUpdateError::MissingNode(node)) if node == bad_id)
    );
    for (field, value) in [
        ("id", json!("renamed")),
        ("on_check_action", Value::Null),
        ("other", json!(0)),
        ("disabled", json!("false")),
    ] {
        let mut next = original.clone();
        next[field] = value;
        assert!(matches!(
            mount.set_checkbox_props(id, &next),
            Err(DomUpdateError::UnsupportedCheckboxProps)
        ));
    }
    input.remove();
    stale();
    change(&input);
    parent.append_child(&foreign).unwrap();
    other_parent.append_child(&input).unwrap();
    stale();
    assert!(matches!(
        patch(&other, checkbox_id(&other), true, false, false),
        Err(DomUpdateError::StaleBinding(_))
    ));
    change(&input);
    assert_eq!(calls.get(), 0);
    assert!(!foreign.checked());
    parent.append_child(&input).unwrap();
    other_parent.append_child(&foreign).unwrap();
    input.set_type("radio");
    stale();
    input.set_type("checkbox");
    let comment = document().create_text_node("foreign child");
    parent.append_child(&comment).unwrap();
    stale();
    parent.remove_child(&comment).unwrap();
    other_host.append_child(mount.root()).unwrap();
    stale();
    change(&input);
    assert_eq!(calls.get(), 0);
    host.append_child(mount.root()).unwrap();
    assert!(!mount.set_checkbox_props(id, &original).unwrap());
    assert_eq!(mount.tree().subtree_revision(id), revision);
    assert!(patch(&mount, id, true, false, false).unwrap());
    assert!(input.checked());
    assert!(!foreign.checked());
    drop((mount, other));
    host.remove();
    other_host.remove();
}

#[wasm_bindgen_test]
fn structural_policies_and_ordinary_checkbox_listeners_keep_their_contract() {
    let (host, app) = host_app();
    let calls = Rc::new(Cell::new(0));
    let count = calls.clone();
    let mount = app
        .child(View::new().child(Checkbox::new()))
        .child(Card::new().child(Checkbox::new().on_change(move |_| count.set(count.get() + 1))))
        .child(View::new())
        .mount()
        .unwrap();
    let tree = mount.tree();
    let root = tree.root();
    let levels = tree.get(root).unwrap().children.clone();
    let id = tree.get(levels[0]).unwrap().children[0];
    let unsupported = tree.get(levels[1]).unwrap().children[0];
    drop(tree);
    assert!(matches!(
        mount.insert_child(levels[2], None, Checkbox::new()),
        Err(DomUpdateError::UnsupportedInsertion)
    ));
    assert!(matches!(
        mount.remove_child(levels[0], id),
        Err(DomUpdateError::UnsupportedScope(_))
    ));
    assert!(matches!(
        patch(&mount, unsupported, true, false, false),
        Err(DomUpdateError::UnsupportedScope(_))
    ));
    let projected: HtmlInputElement = mount
        .root()
        .query_selector_all("input")
        .unwrap()
        .item(1)
        .unwrap()
        .dyn_into()
        .unwrap();
    projected.click();
    assert_eq!(calls.get(), 1);
    assert_eq!(props(&mount, unsupported)["checked"], true);
    let added = mount
        .insert_child(levels[2], None, Text::new("ordinary insertion"))
        .unwrap();
    assert!(patch(&mount, id, true, false, false).unwrap());
    mount.remove_child(levels[2], added).unwrap();
    assert!(patch(&mount, id, false, false, false).unwrap());
    drop(mount);
    host.remove();

    let (host, app) = host_app();
    let count = calls.clone();
    app.child(Checkbox::new().disabled(true).id("disabled-eager"))
        .child(Checkbox::new().on_change(move |_| count.set(count.get() + 1)))
        .run()
        .unwrap();
    let disabled: HtmlInputElement = host
        .query_selector("#disabled-eager")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap();
    assert!(disabled.onchange().is_none());
    let enabled: HtmlInputElement = host
        .query_selector("input:enabled")
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap();
    assert!(enabled.onchange().is_some());
    enabled.click();
    assert!(enabled.checked());
    assert_eq!(calls.get(), 2);
    host.remove();
}

thread_local! {
    static HANDLE: RefCell<Option<DomMount>> = const { RefCell::new(None) };
    static CHANGES: RefCell<Vec<bool>> = const { RefCell::new(Vec::new()) };
}

// Exports for the trusted keyboard and pointer WebDriver companion.
#[wasm_bindgen]
pub fn issue_852_mount(_canvas: HtmlCanvasElement, _windowed: bool) {
    let (_, app) = host_app();
    let mount = app
        .child(
            View::new()
                .child(
                    Checkbox::new()
                        .id("retained-check")
                        .disabled(true)
                        .on_change(|checked| {
                            CHANGES.with_borrow_mut(|values| values.push(checked))
                        }),
                )
                .child(Label::new("Retained checkbox").for_id("retained-check"))
                .child(Button::new("Next").on_press(|| {})),
        )
        .mount()
        .unwrap();
    HANDLE.with_borrow_mut(|slot| *slot = Some(mount));
}

#[wasm_bindgen]
pub fn issue_852_patch(checked: bool, mixed: bool, disabled: bool) -> Result<bool, JsValue> {
    HANDLE.with_borrow(|slot| {
        let mount = slot.as_ref().unwrap();
        patch(mount, checkbox_id(mount), checked, mixed, disabled).map_err(Into::into)
    })
}

#[wasm_bindgen]
pub fn issue_852_state() -> String {
    HANDLE.with_borrow(|slot| {
        let mount = slot.as_ref().unwrap();
        let id = checkbox_id(mount);
        let props = props(mount, id);
        let input = input(mount);
        json!({
            "model": [props["checked"], props["indeterminate"], props["disabled"]],
            "native": [input.checked(), input.indeterminate(), input.disabled()],
            "focus": document().active_element().as_ref() == Some(input.as_ref()),
            "changes": CHANGES.with_borrow(Clone::clone),
            "revision": mount.tree().subtree_revision(id),
        })
        .to_string()
    })
}

#[wasm_bindgen_test]
fn live_field_updates_cannot_enable_a_disabled_fieldset() {
    use mikui_core::components::{Field, FieldGroup, FieldSet};
    let (host, app) = host_app();
    let fields = FieldGroup::new()
        .child(Field::new("Name", TextField::new("")))
        .child(Field::new(
            "Send",
            Checkbox::new().on_change(|_| panic!("disabled callback")),
        ));
    let mount = app
        .child(FieldSet::new("Account", fields).disabled(true))
        .mount()
        .unwrap();
    let name = mount
        .tree()
        .nodes()
        .find(|n| matches!(n.kind, NodeKind::TextField(_)))
        .unwrap()
        .id;
    let notify = checkbox_id(&mount);
    assert!(mount.set_text_field_state(name, "Ada", "", false).unwrap());
    assert!(patch(&mount, notify, true, false, false).unwrap());
    assert!(!patch(&mount, notify, true, false, false).unwrap());
    assert_eq!(props(&mount, notify)["disabled"], true);
    for selector in ["input[type=text]", "input[type=checkbox]"] {
        let input: HtmlInputElement = mount
            .root()
            .query_selector(selector)
            .unwrap()
            .unwrap()
            .dyn_into()
            .unwrap();
        assert!(input.disabled() && input.matches(":disabled").unwrap());
        input.focus().unwrap();
        assert_ne!(document().active_element().as_ref(), Some(input.as_ref()));
        input.click();
    }
    assert_eq!(props(&mount, notify)["checked"], true);
    assert_eq!(mount.tree().focused_text_field(), None);
    host.remove();
}
