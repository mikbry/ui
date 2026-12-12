#![cfg(target_arch = "wasm32")]

use mikui_core::headless::toast::{ToastStack, ToastTarget, ToastVariant};
use mikui_web::toast::ToastAnnouncer;
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::{closure::Closure, JsCast};
use wasm_bindgen_futures::JsFuture;
use wasm_bindgen_test::*;
use web_sys::{Element, HtmlElement, MutationObserver, MutationObserverInit};

wasm_bindgen_test_configure!(run_in_browser);

struct Mount {
    root: Element,
    stack: Rc<RefCell<ToastStack>>,
    binding: Option<ToastAnnouncer>,
}

impl Mount {
    fn new() -> Self {
        let document = web_sys::window().unwrap().document().unwrap();
        let root = document.create_element("div").unwrap();
        document.body().unwrap().append_child(&root).unwrap();
        let stack = Rc::new(RefCell::new(ToastStack::new()));
        let binding = Some(ToastAnnouncer::new(&root, stack.clone()).unwrap());
        Self {
            root,
            stack,
            binding,
        }
    }

    fn sync(&mut self) {
        self.binding.as_mut().unwrap().sync().unwrap();
    }

    fn log(&self) -> Element {
        self.root.query_selector("[role=log]").unwrap().unwrap()
    }
}

impl Drop for Mount {
    fn drop(&mut self) {
        self.binding.take();
        self.root.remove();
    }
}

async fn sleep(ms: i32) {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        web_sys::window()
            .unwrap()
            .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms)
            .unwrap();
    });
    JsFuture::from(promise).await.unwrap();
}

#[wasm_bindgen_test(async)]
async fn additions_are_safe_ordered_and_silent_on_repaint_read_minimise_and_history() {
    let mut mount = Mount::new();
    let log = mount.log();
    let document = mount.root.owner_document().unwrap();
    let control = document.create_element("button").unwrap();
    mount.root.append_child(&control).unwrap();
    control.unchecked_ref::<HtmlElement>().focus().unwrap();
    // Let the browser observe the empty live region before appending messages.
    sleep(0).await;
    assert_eq!(log.child_element_count(), 0);
    assert_eq!(log.get_attribute("aria-live").unwrap(), "polite");
    assert_eq!(log.get_attribute("aria-relevant").unwrap(), "additions");
    assert_eq!(log.get_attribute("aria-atomic").unwrap(), "false");
    let first = mount
        .stack
        .borrow_mut()
        .push(ToastVariant::Success, "<img src=x onerror=alert(1)>");
    let second = mount
        .stack
        .borrow_mut()
        .push(ToastVariant::Destructive, "Failed");
    mount.sync();
    assert_eq!(log.child_element_count(), 2);
    assert!(document
        .active_element()
        .unwrap()
        .is_same_node(Some(&control)));
    assert_eq!(
        log.first_element_child().unwrap().text_content().unwrap(),
        "Success: <img src=x onerror=alert(1)>"
    );
    assert!(log.query_selector("img").unwrap().is_none());
    assert_eq!(
        log.last_element_child().unwrap().text_content().unwrap(),
        "Error: Failed"
    );

    // Observe real DOM mutations, not only final text: even replacing equal text
    // can cause assistive technology to repeat a notification.
    let callback = Closure::wrap(Box::new(|_: js_sys::Array, _: MutationObserver| {})
        as Box<dyn FnMut(js_sys::Array, MutationObserver)>);
    let observer = MutationObserver::new(callback.as_ref().unchecked_ref()).unwrap();
    let options = MutationObserverInit::new();
    options.set_child_list(true);
    options.set_character_data(true);
    options.set_subtree(true);
    observer.observe_with_options(&log, &options).unwrap();
    mount.stack.borrow_mut().apply(ToastTarget::MarkRead(first));
    mount
        .stack
        .borrow_mut()
        .apply(ToastTarget::ToggleMinimise(second));
    mount.stack.borrow_mut().set_history_visible(true);
    mount.sync();
    mount.sync();
    assert_eq!(observer.take_records().length(), 0);
    observer.disconnect();
    assert_eq!(mount.stack.borrow().unread_count(), 1);
    assert!(mount.stack.borrow().active()[1].minimised);

    mount.stack.borrow_mut().dismiss(first);
    mount.sync();
    assert_eq!(log.child_element_count(), 1);
    mount.stack.borrow_mut().dismiss(second);
    mount.sync();
    assert_eq!(log.child_element_count(), 0);
    mount.stack.borrow_mut().clear_history();
    mount.sync();
    assert_eq!(log.child_element_count(), 0);
}

#[wasm_bindgen_test(async)]
async fn host_expiry_and_stable_actions_survive_sync_and_reduced_motion() {
    let mut mount = Mount::new();
    let old = mount.stack.borrow_mut().push(ToastVariant::Info, "old");
    let new = mount.stack.borrow_mut().push(ToastVariant::Warning, "new");
    let captured = ToastTarget::ToggleMinimise(new);
    mount.sync();
    let surviving_entry = mount.log().last_element_child().unwrap();
    mikui_core::animation::set_reduced_motion(true);
    let stack = mount.stack.clone();
    let expiry = Closure::once_into_js(move || {
        stack.borrow_mut().apply(ToastTarget::Dismiss(old));
    });
    web_sys::window()
        .unwrap()
        .set_timeout_with_callback_and_timeout_and_arguments_0(expiry.unchecked_ref(), 20)
        .unwrap();
    sleep(80).await;
    assert_eq!(mount.stack.borrow().active()[0].id, new);
    assert!(mount.stack.borrow_mut().apply(captured));
    assert!(!mount.stack.borrow_mut().apply(ToastTarget::Dismiss(old)));
    mount.sync();
    assert!(mount
        .log()
        .first_element_child()
        .unwrap()
        .is_same_node(Some(&surviving_entry)));
    let style = web_sys::window()
        .unwrap()
        .get_computed_style(&mount.log())
        .unwrap()
        .unwrap();
    assert_eq!(style.get_property_value("animation-name").unwrap(), "none");
    assert_eq!(
        style.get_property_value("transition-duration").unwrap(),
        "0s"
    );
    assert!(mount.log().get_attribute("tabindex").is_none());
    mikui_core::animation::set_reduced_motion(false);
}

#[wasm_bindgen_test]
fn disconnected_sync_defers_and_initial_read_or_history_never_announces() {
    let mut mount = Mount::new();
    let read = mount.stack.borrow_mut().push(ToastVariant::Info, "read");
    mount.stack.borrow_mut().mark_read(read);
    let dismissed = mount.stack.borrow_mut().push(ToastVariant::Info, "history");
    mount.stack.borrow_mut().dismiss(dismissed);
    mount.stack.borrow_mut().set_history_visible(true);
    mount.root.remove();
    mount.stack.borrow_mut().push(ToastVariant::Info, "pending");
    mount.sync();
    assert_eq!(mount.log().child_element_count(), 0);
    web_sys::window()
        .unwrap()
        .document()
        .unwrap()
        .body()
        .unwrap()
        .append_child(&mount.root)
        .unwrap();
    mount.sync();
    assert_eq!(mount.log().text_content().unwrap(), "Information: pending");
    assert_eq!(mount.log().child_element_count(), 1);
    mount.sync();
    assert_eq!(mount.log().child_element_count(), 1);
}

#[wasm_bindgen_test(async)]
async fn drop_removes_only_owned_log_and_host_expiry_keeps_running() {
    let mut mount = Mount::new();
    let survivor = Mount::new();
    let id = mount
        .stack
        .borrow_mut()
        .push(ToastVariant::Info, "expire after drop");
    mount.sync();
    let log = mount.log();
    let stack = mount.stack.clone();
    let expiry = Closure::once_into_js(move || {
        stack.borrow_mut().apply(ToastTarget::Dismiss(id));
    });
    web_sys::window()
        .unwrap()
        .set_timeout_with_callback_and_timeout_and_arguments_0(expiry.unchecked_ref(), 20)
        .unwrap();
    mount.binding.take();
    assert!(!log.is_connected());
    assert!(mount.root.is_connected());
    assert!(survivor.log().is_connected());
    sleep(80).await;
    assert!(mount.stack.borrow().active().is_empty());
    assert_eq!(mount.stack.borrow().history()[0].id, id);
    assert!(mount.root.query_selector("[role=log]").unwrap().is_none());
}

#[wasm_bindgen_test]
fn equal_messages_have_distinct_ids_and_remount_starts_a_new_lifetime() {
    let mut mount = Mount::new();
    let first = mount.stack.borrow_mut().push(ToastVariant::Info, "same");
    let second = mount.stack.borrow_mut().push(ToastVariant::Info, "same");
    assert_ne!(first, second);
    mount.sync();
    assert_eq!(mount.log().child_element_count(), 2);
    mount.stack.borrow_mut().dismiss(first);
    mount.stack.borrow_mut().clear_history();
    let third = mount.stack.borrow_mut().push(ToastVariant::Info, "same");
    assert_ne!(third, first);
    mount.sync();
    assert_eq!(mount.log().child_element_count(), 2);
    let old_log = mount.log();
    mount.binding.take();
    assert!(!old_log.is_connected());
    mount.binding = Some(ToastAnnouncer::new(&mount.root, mount.stack.clone()).unwrap());
    assert_eq!(mount.log().child_element_count(), 0);
    mount.sync();
    assert_eq!(mount.log().child_element_count(), 2);
    assert!(!mount.stack.borrow_mut().apply(ToastTarget::Dismiss(first)));
}
