use std::cell::RefCell;

use mikui_web::resizable::WebResizable;
use mikui_web::{document, HeadlessResizable, PanelLimits, ResizableOrientation};
use wasm_bindgen::prelude::*;
use web_sys::{Document, Element};

thread_local! {
    static SPLITS: RefCell<Option<[WebResizable; 2]>> = const { RefCell::new(None) };
}

/// Mount the examples while the Resizable section is expanded.
#[wasm_bindgen]
pub fn set_resizable_preview_visible(visible: bool) -> Result<(), JsValue> {
    SPLITS.with_borrow_mut(|splits| {
        if !visible {
            *splits = None;
        } else if splits.is_none() {
            let document = document();
            let mount = document
                .get_element_by_id("resizable-examples")
                .ok_or_else(|| JsValue::from_str("missing Resizable showcase mount"))?;
            let horizontal = preview(
                &document,
                ResizableOrientation::Horizontal,
                "Notes",
                "Reference",
            )?;
            let vertical = preview(&document, ResizableOrientation::Vertical, "Draft", "Review")?;
            mount.append_child(&horizontal.element())?;
            mount.append_child(&vertical.element())?;
            *splits = Some([horizontal, vertical]);
        }
        Ok(())
    })
}

fn preview(
    document: &Document,
    orientation: ResizableOrientation,
    primary: &str,
    secondary: &str,
) -> Result<WebResizable, JsValue> {
    let model = HeadlessResizable::new(
        orientation,
        50.0,
        PanelLimits {
            min: 20.0,
            max: 85.0,
        },
        PanelLimits {
            min: 25.0,
            max: 70.0,
        },
    )
    .map_err(|error| JsValue::from_str(&error.to_string()))?;
    let field: Element = document.create_element("label")?;
    field.set_class_name("split-content");
    field.set_text_content(Some(primary));
    let input = document.create_element("input")?;
    input.set_attribute("type", "text")?;
    field.append_child(&input)?;
    let other = document.create_element("p")?;
    other.set_class_name("split-content");
    other.set_text_content(Some(secondary));
    WebResizable::new(document, primary, model, [field, other])
}
