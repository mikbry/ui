#![cfg(target_arch = "wasm32")]
//! The public Custom component, default DOM dispatch and retained host together.

use std::time::Duration;

use mikui_runtime::NodeId;
use mikui_web::{
    document,
    toast::{ToastPlacement, ToastTarget, ToastVariant, ToastViewport, WebToastViewport},
    Button, DomMount, Mikui, Text, View,
};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use wasm_bindgen_test::*;
use web_sys::{Element, HtmlElement};

wasm_bindgen_test_configure!(run_in_browser);

struct Host {
    surface: Element,
    button: HtmlElement,
}

impl Host {
    fn new() -> Self {
        let doc = document();
        let body = doc.body().unwrap();
        let surface = doc.create_element("div").unwrap();
        let button: HtmlElement = doc.create_element("button").unwrap().dyn_into().unwrap();
        body.append_child(&surface).unwrap();
        body.append_child(&button).unwrap();
        Self { surface, button }
    }

    fn mount(&self, placement: ToastPlacement) -> (DomMount, NodeId, WebToastViewport) {
        self.surface.set_id("toast-surface");
        let mount = Mikui::new_in("toast-surface")
            .unwrap()
            .child(
                View::new()
                    .child(Text::new("Status"))
                    .child(Button::new("Refresh"))
                    .child(ToastViewport::new(placement)),
            )
            .mount()
            .unwrap();
        self.surface.remove_attribute("id").unwrap();
        let id = {
            let tree = mount.tree();
            let mut nodes = tree.nodes();
            nodes
                .find(|node| ToastViewport::placement(&tree, node.id) == Some(placement))
                .map(|node| node.id)
                .unwrap()
        };
        let viewport = mount.bind_toast_viewport(id, self.button.clone()).unwrap();
        (mount, id, viewport)
    }

    fn find(&self, selector: &str) -> Element {
        self.surface.query_selector(selector).unwrap().unwrap()
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.button.remove();
        self.surface.remove();
    }
}

#[wasm_bindgen_test]
fn normal_mount_binds_once_and_preserves_survivors_and_live_entries() {
    let host = Host::new();
    let (mount, id, viewport) = host.mount(ToastPlacement::TopRight);
    assert!(mount.bind_toast_viewport(id, host.button.clone()).is_err());
    assert!(mount
        .bind_toast_viewport(mount.tree().root(), host.button.clone())
        .is_err());
    let log = host.find("[role=log]");
    assert_eq!(log.child_element_count(), 0);
    host.button.focus().unwrap();
    let first = viewport
        .push(ToastVariant::Success, "<b>Saved</b>", None)
        .unwrap();
    let row = host.find("li");
    let entry = log.first_element_child().unwrap();
    assert_eq!(entry.text_content().unwrap(), "Success: <b>Saved</b>");
    assert!(row.query_selector("b").unwrap().is_none());
    let next = viewport.push(ToastVariant::Warning, "Later", None).unwrap();
    assert_eq!(document().active_element().unwrap(), *host.button);
    assert_eq!(row, host.find("li:last-child"));
    assert!(viewport.apply(ToastTarget::ToggleMinimise(first)).unwrap());
    assert!(viewport.apply(ToastTarget::MarkRead(first)).unwrap());
    assert!(!viewport.apply(ToastTarget::MarkRead(first)).unwrap());
    assert_eq!(viewport.stack().unwrap().unread_count(), 1);
    let parent = mount.tree().get(id).unwrap().parent.unwrap();
    let siblings = mount.tree().get(parent).unwrap().children.clone();
    assert!(mount.set_text(siblings[0], "Updated").unwrap());
    assert!(mount
        .set_button_state(siblings[1], "Reload", false)
        .unwrap());
    assert_eq!(log.child_element_count(), 2);
    assert_eq!(log.first_element_child().unwrap(), entry);
    assert_eq!(row, host.find("li:last-child"));
    assert!(viewport.apply(ToastTarget::Dismiss(first)).unwrap());
    assert!(!viewport.apply(ToastTarget::Dismiss(first)).unwrap());
    let stack = viewport.stack().unwrap();
    assert_eq!(stack.active()[0].id, next);
    assert!(stack.history()[0].read && !stack.history()[0].minimised);
    assert_eq!(log.child_element_count(), 1);
}

#[wasm_bindgen_test]
fn bounded_overflow_reveals_older_rows_without_reannouncing() {
    let host = Host::new();
    let (_mount, _, viewport) = host.mount(ToastPlacement::BottomRight);
    let ids: Vec<_> = (0..9)
        .map(|i| {
            viewport
                .push(ToastVariant::Info, format!("Row {i}"), None)
                .unwrap()
        })
        .collect();
    let stack = viewport.stack().unwrap();
    assert_eq!(stack.active().len(), 8);
    assert_eq!(stack.history()[0].id, ids[0]);
    assert!(!viewport.apply(ToastTarget::Dismiss(ids[0])).unwrap());
    let list = host.find("ol");
    let log = host.find("[role=log]");
    assert_eq!(list.child_element_count(), 3);
    assert_eq!(log.child_element_count(), 8);
    let entry = log.children().item(4).unwrap();
    assert_eq!(entry.text_content().unwrap(), "Information: Row 5");
    let survivor = host.find("li:nth-child(2)");
    assert!(viewport.apply(ToastTarget::Dismiss(ids[8])).unwrap());
    assert_eq!(host.find("li"), survivor);
    assert_eq!(
        host.find("li:last-child p").text_content().unwrap(),
        "Row 5"
    );
    assert_eq!(log.child_element_count(), 7);
    assert_eq!(log.children().item(4).unwrap(), entry);
}

#[wasm_bindgen_test]
fn same_ids_are_isolated_across_mounts_and_replacement_disposes_old_handles() {
    let a = Host::new();
    let b = Host::new();
    let (old, id, first) = a.mount(ToastPlacement::TopRight);
    let (_other, other_id, second) = b.mount(ToastPlacement::BottomRight);
    assert_eq!(id, other_id);
    let saved = first
        .push(ToastVariant::Info, "Old", Some(Duration::from_secs(60)))
        .unwrap();
    let list = a.find("ol");
    let log = a.find("[role=log]");
    let dismiss: HtmlElement = a.find("li button:last-child").unchecked_into();
    dismiss.focus().unwrap();
    let (replacement, _, fresh) = a.mount(ToastPlacement::TopRight);
    assert_eq!(document().active_element().unwrap(), *a.button);
    assert!(!list.is_connected() && !log.is_connected());
    assert_eq!(saved, fresh.push(ToastVariant::Info, "New", None).unwrap());
    assert!(first.apply(ToastTarget::Dismiss(saved)).is_err());
    assert!(old.bind_toast_viewport(id, a.button.clone()).is_err());
    drop(old);
    a.surface.append_child(&list).unwrap();
    dismiss.click();
    assert_eq!(list.child_element_count(), 1);
    assert_eq!(fresh.stack().unwrap().unread_count(), 1);
    assert_eq!(second.stack().unwrap().unread_count(), 0);
    drop(replacement);
    assert!(fresh.push(ToastVariant::Info, "Late", None).is_err());
    assert!(second.push(ToastVariant::Info, "Other", None).is_ok());
}

async fn wait(ms: i32) {
    JsFuture::from(js_sys::Promise::new(&mut |resolve, _| {
        web_sys::window()
            .unwrap()
            .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms)
            .unwrap();
    }))
    .await
    .unwrap();
}

#[wasm_bindgen_test]
async fn timed_rows_expire_by_id_and_recover_focus_without_polling() -> Result<(), JsValue> {
    let host = Host::new();
    let (_mount, _, viewport) = host.mount(ToastPlacement::TopRight);
    let long = viewport.push(ToastVariant::Info, "Long", Some(Duration::from_secs(60)))?;
    let short = viewport.push(ToastVariant::Info, "Short", Some(Duration::from_millis(50)))?;
    viewport.apply(ToastTarget::ToggleMinimise(short))?;
    host.find("li button:last-child")
        .unchecked_into::<HtmlElement>()
        .focus()?;
    wait(150).await;
    assert_eq!(
        document().active_element().unwrap(),
        host.find("li button:last-child")
    );
    let stack = viewport.stack()?;
    assert_eq!(stack.history()[0].id, short);
    assert!(stack.history()[0].read && !stack.history()[0].minimised);
    assert_eq!(stack.active()[0].id, long);
    host.find("li button:last-child")
        .unchecked_into::<HtmlElement>()
        .click();
    assert_eq!(document().active_element().unwrap(), *host.button);
    assert!(viewport.stack()?.active().is_empty());
    assert_eq!(host.find("[role=log]").child_element_count(), 0);
    Ok(())
}

#[wasm_bindgen_test]
fn two_viewports_in_one_mount_use_exact_nodes_and_independent_clocks() -> Result<(), JsValue> {
    let host = Host::new();
    host.surface.set_id("toast-surface");
    let mount = Mikui::new_in("toast-surface")?
        .child(ToastViewport::default())
        .child(ToastViewport::new(ToastPlacement::BottomRight))
        .mount()?;
    let ids = {
        let tree = mount.tree();
        tree.get(tree.root()).unwrap().children.clone()
    };
    let detached = document().create_element("button")?.dyn_into()?;
    assert!(mount.bind_toast_viewport(ids[0], detached).is_err());
    let top = mount.bind_toast_viewport(ids[0], host.button.clone())?;
    let bottom = mount.bind_toast_viewport(ids[1], host.button.clone())?;
    let saved = bottom.push(ToastVariant::Success, "Saved", None)?;
    let due = top.push(ToastVariant::Info, "Due", Some(Duration::ZERO))?;
    assert_eq!(saved, due);
    // No browser wake has run yet. The host checks expiry before routing.
    assert!(!top.apply(ToastTarget::ToggleMinimise(due))?);
    assert_eq!(top.stack()?.history()[0].id, due);
    assert!(bottom.apply(ToastTarget::ToggleMinimise(saved))?);
    assert!(bottom.stack()?.active()[0].minimised);
    assert_eq!(
        host.find(".mikui-toast-viewport:first-child ol")
            .child_element_count(),
        0
    );
    assert_eq!(
        host.find(".mikui-toast-viewport:last-child ol")
            .child_element_count(),
        1
    );
    host.surface.remove();
    assert!(bottom.apply(ToastTarget::Dismiss(saved)).is_err());
    Ok(())
}
