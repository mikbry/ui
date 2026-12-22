//! Context menus on focusable surfaces, using the owned dropdown projection.
use std::{cell::RefCell, rc::Rc};

use mikui_runtime::{AppTree, NodeId};

use crate::dropdown::{WebDropdown, WebDropdownLayer};
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{Document, Element, HtmlElement};

pub(super) fn render(
    document: &Document,
    props: &serde_json::Value,
    rtl: bool,
    owner: &Rc<RefCell<AppTree>>,
    id: NodeId,
) -> Result<Element, JsValue> {
    let trigger: HtmlElement = document.create_element("button")?.dyn_into()?;
    trigger.set_class_name("mikui-context-menu-surface");
    trigger.set_attribute("aria-label", props["label"].as_str().unwrap_or_default())?;
    if props["disabled"] == true {
        trigger.set_attribute("disabled", "")?;
    }
    let width = props["width"].as_u64().unwrap_or(304);
    let height = props["height"].as_u64().unwrap_or(171);
    trigger
        .style()
        .set_property("--mikui-context-surface-width", &format!("{width}px"))?;
    trigger
        .style()
        .set_property("--mikui-context-surface-height", &format!("{height}px"))?;
    for (name, field) in [("mouse", "label"), ("touch", "touch_label")] {
        let label = document.create_element("span")?;
        label.set_attribute("data-context-device", name)?;
        label.set_text_content(props[field].as_str());
        trigger.append_child(&label)?;
    }
    let layer = WebDropdownLayer::new(document)?;
    let weak = Rc::downgrade(owner);
    let menu = WebDropdown::for_context(&layer, trigger, props, rtl, move |index| {
        if let Some(owner) = weak.upgrade() {
            let action =
                mikui_core::components::context_menu::rich_action(&owner.borrow(), id, index);
            if let Some(action) = action {
                super::fire_action(&owner, action.index(), action.generation());
            }
        }
    })?;
    let element = menu.element();
    super::windowed::keep_listener(menu);
    Ok(element.into())
}
