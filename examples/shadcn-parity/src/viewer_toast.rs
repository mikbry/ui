//! Host the production toast viewport for examples that send notifications.
#[cfg(target_arch = "wasm32")]
use mikui_web::{
    toast::{ToastPlacement, ToastVariant, ToastViewport, WebToastViewport},
    DomMount, Mikui,
};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::{JsCast, JsValue};

#[cfg(target_arch = "wasm32")]
thread_local! {
    static TOASTS: std::cell::OnceCell<(DomMount, WebToastViewport)> = const { std::cell::OnceCell::new() };
}

#[cfg(target_arch = "wasm32")]
pub(super) fn mount() -> Result<(), JsValue> {
    let doc = mikui_web::document();
    let host = doc.create_element("div")?;
    host.set_id("notifications");
    let body = doc
        .body()
        .ok_or_else(|| JsValue::from_str("Missing body"))?;
    body.append_child(&host)?;
    let owner = Mikui::new_in("notifications")?
        .child(ToastViewport::new(ToastPlacement::BottomRight))
        .mount()?;
    let id = {
        let tree = owner.tree();
        let mut nodes = tree.nodes();
        nodes
            .find(|node| ToastViewport::placement(&tree, node.id).is_some())
            .ok_or_else(|| JsValue::from_str("Missing toast viewport"))?
            .id
    };
    let focus = doc
        .query_selector("canvas,button")?
        .ok_or_else(|| JsValue::from_str("No toast focus target"))?
        .dyn_into()?;
    let viewport = owner.bind_toast_viewport(id, focus)?;
    TOASTS
        .with(|toasts| toasts.set((owner, viewport)))
        .map_err(|_| JsValue::from_str("Toast viewport already mounted"))
}

#[cfg(target_arch = "wasm32")]
pub(super) fn notify(title: &str, success: bool) {
    let variant = if success {
        ToastVariant::Success
    } else {
        ToastVariant::Info
    };
    TOASTS.with(|toasts| {
        let (_, viewport) = toasts.get().expect("mounted notification host");
        if let Err(error) = viewport.push(variant, title, Some(std::time::Duration::from_secs(4))) {
            web_sys::console::error_1(&error);
        }
    });
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn notify(_: &str, _: bool) {
    // Native tests only construct the tree. Browser checks exercise the host.
}
