use std::{cell::RefCell, rc::Rc};

use mikui::{HeadlessSidebar, OverlayStack, SidebarSide};
use mikui_runtime::NodeId;
use mikui_web::{dialog::WebDialogLayer, sidebar::WebSidebar};
use wasm_bindgen::{prelude::*, JsCast};
use web_sys::Document;

thread_local! {
    static SIDEBARS: RefCell<Vec<Option<WebSidebar>>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn mount() -> Result<(), JsValue> {
    let document = web_sys::window()
        .and_then(|window| window.document())
        .ok_or_else(|| JsValue::from_str("Sidebar showcase requires a document"))?;
    let Some(showcase) = document.get_element_by_id("sidebar-showcase") else {
        return Ok(());
    };
    let stack = Rc::new(RefCell::new(OverlayStack::new()));
    let mut next = 0;
    let layer = WebDialogLayer::new(&document, stack, move |_| {
        next += 1;
        NodeId::from_raw(next, 0)
    })?;
    let owners = [
        ("left", "Workspace navigation", HeadlessSidebar::new()),
        (
            "right",
            "Project navigation",
            HeadlessSidebar::new()
                .side(SidebarSide::Right)
                .default_open(false),
        ),
    ]
    .into_iter()
    .map(|(key, name, model)| mount_example(&document, &layer, key, name, model).map(Some))
    .collect::<Result<Vec<_>, _>>()?;
    SIDEBARS.with(|slot| *slot.borrow_mut() = owners);
    showcase.set_attribute("data-ready", "")?;
    Ok(())
}

fn mount_example(
    document: &Document,
    layer: &WebDialogLayer,
    key: &str,
    name: &str,
    model: HeadlessSidebar,
) -> Result<WebSidebar, JsValue> {
    let get = |part| {
        let id = format!("sidebar-{key}-{part}");
        document
            .get_element_by_id(&id)
            .ok_or_else(|| JsValue::from_str(&format!("Sidebar showcase requires {id}")))
    };
    WebSidebar::new(
        layer,
        &get("scope")?,
        get("trigger")?.dyn_into()?,
        name,
        get("content")?,
        model,
    )
}

/// Let the browser probe exercise unmounting a live owner.
#[wasm_bindgen]
pub fn unmount_sidebar(index: usize) {
    let owner = SIDEBARS.with(|slot| slot.borrow_mut().get_mut(index).and_then(Option::take));
    drop(owner);
}
