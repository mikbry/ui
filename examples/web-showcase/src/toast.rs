use std::{cell::RefCell, time::Duration};

use mikui_web::{
    document,
    toast::{ToastPlacement, ToastVariant, ToastViewport, WebToastViewport},
    DomMount, Mikui,
};
use wasm_bindgen::prelude::*;

thread_local! {
    static PREVIEW: RefCell<Option<(DomMount, WebToastViewport)>> = const { RefCell::new(None) };
}

/// Closing the group or changing corners disposes the previous preview.
#[wasm_bindgen]
pub fn set_toast_preview(visible: bool, bottom: bool) -> Result<(), JsValue> {
    drop(PREVIEW.take());
    if !visible {
        return Ok(());
    }
    let placement = if bottom {
        ToastPlacement::BottomRight
    } else {
        ToastPlacement::TopRight
    };
    let mount = Mikui::new_in("toast-example")?
        .child(ToastViewport::new(placement))
        .mount()?;
    let id = {
        let tree = mount.tree();
        tree.get(tree.root()).unwrap().children[0]
    };
    let button = document()
        .get_element_by_id("toast-show")
        .ok_or_else(|| JsValue::from_str("Missing Toast trigger"))?;
    let viewport = mount.bind_toast_viewport(id, button.dyn_into()?)?;
    PREVIEW.set(Some((mount, viewport)));
    Ok(())
}

#[wasm_bindgen]
pub fn show_toast(timed: bool) -> Result<(), JsValue> {
    let Some(viewport) = PREVIEW.with_borrow(|preview| preview.as_ref().map(|(_, v)| v.clone()))
    else {
        return Ok(());
    };
    if timed {
        viewport.push(
            ToastVariant::Success,
            "Draft saved",
            Some(Duration::from_secs(3)),
        )?;
    } else {
        viewport.push(
            ToastVariant::Info,
            "A new comment is ready for review.",
            None,
        )?;
    }
    Ok(())
}
