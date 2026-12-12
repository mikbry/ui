#![cfg(target_arch = "wasm32")]

use std::{cell::RefCell, rc::Rc};

use mikui_core::headless::toast::{ToastStack, ToastTarget, ToastVariant};
use mikui_web::toast::WebToastStack;
use wasm_bindgen::{closure::Closure, JsCast};
use wasm_bindgen_futures::JsFuture;
use wasm_bindgen_test::*;
use web_sys::{
    Element, HtmlButtonElement, HtmlElement, KeyboardEvent, KeyboardEventInit, MouseEvent,
    MouseEventInit,
};

wasm_bindgen_test_configure!(run_in_browser);

struct Mount {
    root: Element,
    return_to: HtmlElement,
    stack: Rc<RefCell<ToastStack>>,
    owner: Option<WebToastStack>,
}

impl Mount {
    fn new() -> Self {
        let document = web_sys::window().unwrap().document().unwrap();
        let root = document.create_element("div").unwrap();
        document.body().unwrap().append_child(&root).unwrap();
        let return_to = document
            .create_element("button")
            .unwrap()
            .dyn_into::<HtmlElement>()
            .unwrap();
        return_to.set_text_content(Some("Host control"));
        root.append_child(&return_to).unwrap();
        let stack = Rc::new(RefCell::new(ToastStack::new()));
        let owner = Some(WebToastStack::new(&root, stack.clone(), return_to.clone()).unwrap());
        Self {
            root,
            return_to,
            stack,
            owner,
        }
    }

    fn sync(&self) {
        self.owner.as_ref().unwrap().sync().unwrap();
    }
    fn list(&self) -> Element {
        self.owner.as_ref().unwrap().element()
    }
    fn row(&self, index: u32) -> Element {
        self.list().children().item(index).unwrap()
    }
    fn log(&self) -> Element {
        self.root.query_selector("[role=log]").unwrap().unwrap()
    }
    fn button(&self, row: u32, index: u32) -> HtmlButtonElement {
        self.row(row)
            .query_selector_all("button")
            .unwrap()
            .item(index)
            .unwrap()
            .dyn_into()
            .unwrap()
    }
    fn focused(&self) -> Element {
        self.root
            .owner_document()
            .unwrap()
            .active_element()
            .unwrap()
    }
}

impl Drop for Mount {
    fn drop(&mut self) {
        self.owner.take();
        self.root.remove();
    }
}

fn click(button: &HtmlButtonElement) {
    let init = MouseEventInit::new();
    init.set_bubbles(true);
    init.set_cancelable(true);
    button
        .dispatch_event(&MouseEvent::new_with_mouse_event_init_dict("click", &init).unwrap())
        .unwrap();
}

fn key(target: &Element, name: &str, modified: bool) -> KeyboardEvent {
    let init = KeyboardEventInit::new();
    init.set_key(name);
    init.set_bubbles(true);
    init.set_cancelable(true);
    init.set_ctrl_key(modified);
    let event = KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &init).unwrap();
    target.dispatch_event(&event).unwrap();
    event
}

#[wasm_bindgen_test]
fn push_and_host_sync_preserve_focus_text_safety_and_surviving_identity() {
    let m = Mount::new();
    m.return_to.focus().unwrap();
    let old = m
        .stack
        .borrow_mut()
        .push(ToastVariant::Success, "<img src=x onerror=alert(1)>");
    m.sync();
    assert_eq!(m.focused(), m.return_to.clone().into());
    assert!(m.row(0).query_selector("img").unwrap().is_none());
    assert!(m.row(0).text_content().unwrap().contains("<img"));
    assert_eq!(m.list().tag_name(), "OL");
    assert!(m.list().get_attribute("aria-live").is_none());
    let old_row = m.row(0);
    let old_dismiss = m.button(0, 2);
    old_dismiss.focus().unwrap();
    let new = m.stack.borrow_mut().push(ToastVariant::Warning, "New");
    m.sync();
    assert_eq!(m.row(1), old_row);
    assert_eq!(m.focused(), old_dismiss.clone().into());
    assert!(m
        .row(0)
        .get_attribute("aria-label")
        .unwrap()
        .contains("New"));
    let new_row = m.row(0);
    let new_minimise = m.button(0, 1);
    m.stack.borrow_mut().apply(ToastTarget::Dismiss(old));
    m.sync();
    assert_eq!(m.row(0), new_row);
    assert_eq!(m.focused(), m.button(0, 2).into());
    click(&new_minimise);
    assert_eq!(m.stack.borrow().active()[0].id, new);
    assert!(m.stack.borrow().active()[0].minimised);
    // Neither saved controls nor a stale host expiry can retarget the new row.
    click(&old_dismiss);
    assert!(!m.stack.borrow_mut().apply(ToastTarget::Dismiss(old)));
    assert_eq!(m.stack.borrow().active().len(), 1);
}

#[wasm_bindgen_test]
fn batched_expiry_uses_the_nearest_surviving_id_without_moving_outside_focus() {
    let m = Mount::new();
    let ids: Vec<_> = (0..5)
        .map(|i| m.stack.borrow_mut().push(ToastVariant::Info, i.to_string()))
        .collect();
    m.sync();
    let nearest = m.button(3, 2);
    m.button(2, 1).focus().unwrap();
    for id in ids[2..].iter().rev() {
        m.stack.borrow_mut().dismiss(*id);
    }
    m.sync();
    assert_eq!(m.focused(), nearest.into());
    m.return_to.focus().unwrap();
    m.stack.borrow_mut().dismiss(ids[1]);
    m.sync();
    assert_eq!(m.focused(), m.return_to.clone().into());
    assert_eq!(m.stack.borrow().active()[0].id, ids[0]);
}

#[wasm_bindgen_test]
fn row_controls_apply_core_transitions_without_reannouncing_or_stealing_focus() {
    let m = Mount::new();
    m.stack.borrow_mut().push(ToastVariant::Info, "Saved");
    m.sync();
    let entry = m.log().first_element_child().unwrap();
    let minimise = m.button(0, 1);
    minimise.focus().unwrap();
    click(&minimise);
    assert!(m
        .row(0)
        .query_selector("p")
        .unwrap()
        .unwrap()
        .has_attribute("hidden"));
    assert_eq!(minimise.text_content().unwrap(), "Restore");
    assert_eq!(
        minimise.get_attribute("aria-expanded").as_deref(),
        Some("false")
    );
    assert_eq!(m.focused(), minimise.clone().into());
    assert_eq!(m.stack.borrow().unread_count(), 1);
    click(&minimise);
    assert!(!m.stack.borrow().active()[0].minimised);
    let read = m.button(0, 0);
    read.focus().unwrap();
    click(&read);
    assert!(read.disabled());
    assert_eq!(m.focused(), m.button(0, 2).into());
    assert_eq!(m.stack.borrow().unread_count(), 0);
    click(&read); // Synthetic activation of a disabled button is blocked too.
    m.stack.borrow_mut().set_history_visible(true);
    m.sync();
    assert_eq!(m.log().first_element_child().unwrap(), entry);
    assert_eq!(m.log().child_element_count(), 1);
    click(&m.button(0, 2));
    assert!(m.stack.borrow().active().is_empty());
    assert_eq!(m.stack.borrow().history().len(), 1);
    assert_eq!(m.log().child_element_count(), 0);
    assert_eq!(m.list().child_element_count(), 0);
    assert_eq!(m.focused(), m.return_to.clone().into());
}

#[wasm_bindgen_test]
fn escape_is_local_disabled_and_native_keys_are_preserved() {
    let m = Mount::new();
    m.stack.borrow_mut().push(ToastVariant::Info, "Older");
    let newest = m.stack.borrow_mut().push(ToastVariant::Info, "Newer");
    m.sync();
    m.return_to.focus().unwrap();
    assert!(!key(&m.return_to, "Escape", false).default_prevented());
    let dismiss = m.button(0, 2);
    dismiss.focus().unwrap();
    for (name, modified) in [
        ("Tab", false),
        ("Enter", false),
        (" ", false),
        ("Escape", true),
    ] {
        assert!(!key(&dismiss, name, modified).default_prevented());
    }
    assert_eq!(m.stack.borrow().active().len(), 2);
    m.owner.as_ref().unwrap().set_disabled(true).unwrap();
    assert_eq!(m.focused(), m.return_to.clone().into());
    for index in 0..3 {
        assert!(m.button(0, index).disabled());
        click(&m.button(0, index));
    }
    assert!(!key(&dismiss, "Escape", false).default_prevented());
    assert_eq!(m.stack.borrow().active().len(), 2);
    // Host expiry continues while input is disabled.
    m.stack.borrow_mut().dismiss(newest);
    m.sync();
    assert_eq!(m.list().child_element_count(), 1);
    m.owner.as_ref().unwrap().set_disabled(false).unwrap();
    let dismiss = m.button(0, 2);
    dismiss.focus().unwrap();
    assert!(key(&dismiss, "Escape", false).default_prevented());
    assert!(m.stack.borrow().active().is_empty());
    assert_eq!(m.focused(), m.return_to.clone().into());
}

#[wasm_bindgen_test]
fn drop_releases_actions_and_stack_and_isolates_other_mounts() {
    let mut m = Mount::new();
    let other = Mount::new();
    m.stack.borrow_mut().push(ToastVariant::Info, "Same ID");
    other.stack.borrow_mut().push(ToastVariant::Info, "Same ID");
    m.sync();
    other.sync();
    let root = m.list();
    let read = m.button(0, 0);
    let dismiss = m.button(0, 2);
    dismiss.focus().unwrap();
    m.owner.take();
    assert!(!root.is_connected());
    assert_eq!(m.focused(), m.return_to.clone().into());
    assert_eq!(Rc::strong_count(&m.stack), 1, "no listener or owner cycle");
    assert!(m.root.query_selector("[role=log]").unwrap().is_none());
    // Reattach saved DOM to prove listeners were actually removed.
    m.root.append_child(&root).unwrap();
    click(&read);
    click(&dismiss);
    dismiss.focus().unwrap();
    assert!(!key(&dismiss, "Escape", false).default_prevented());
    assert_eq!(m.stack.borrow().unread_count(), 1);
    assert_eq!(other.stack.borrow().unread_count(), 1);
    click(&other.button(0, 2));
    assert!(other.stack.borrow().active().is_empty());
    assert_eq!(m.stack.borrow().active().len(), 1);
    m.owner = Some(WebToastStack::new(&m.root, m.stack.clone(), m.return_to.clone()).unwrap());
    m.sync();
    click(&dismiss); // Old mount controls cannot affect a replacement owner.
    assert_eq!(m.stack.borrow().active().len(), 1);
    click(&m.button(0, 2));
    assert!(m.stack.borrow().active().is_empty());
}

#[wasm_bindgen_test(async)]
async fn disconnected_input_is_inert_and_host_expiry_survives_drop_without_motion() {
    let mut m = Mount::new();
    let id = m.stack.borrow_mut().push(ToastVariant::Info, "Expires");
    m.sync();
    let dismiss = m.button(0, 2);
    m.root.remove();
    click(&dismiss);
    assert_eq!(m.stack.borrow().active().len(), 1);
    m.root
        .owner_document()
        .unwrap()
        .body()
        .unwrap()
        .append_child(&m.root)
        .unwrap();
    m.sync();
    let style = web_sys::window()
        .unwrap()
        .get_computed_style(&m.row(0))
        .unwrap()
        .unwrap();
    assert_eq!(style.get_property_value("animation-name").unwrap(), "none");
    assert_eq!(
        style.get_property_value("transition-duration").unwrap(),
        "0s"
    );
    let stack = m.stack.clone();
    mikui_core::animation::set_reduced_motion(true);
    let expiry = Closure::once_into_js(move || {
        stack.borrow_mut().apply(ToastTarget::Dismiss(id));
    });
    web_sys::window()
        .unwrap()
        .set_timeout_with_callback_and_timeout_and_arguments_0(expiry.unchecked_ref(), 20)
        .unwrap();
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        web_sys::window()
            .unwrap()
            .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, 80)
            .unwrap();
    });
    m.owner.take();
    JsFuture::from(promise).await.unwrap();
    assert!(m.stack.borrow().active().is_empty());
    assert_eq!(m.stack.borrow().history()[0].id, id);
    assert!(m.root.is_connected());
    mikui_core::animation::set_reduced_motion(false);
}
