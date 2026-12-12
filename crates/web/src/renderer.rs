use crate::utils::document;
use wasm_bindgen::prelude::*;
use web_sys::Element;

pub(crate) fn connect_reduced_motion() {
    #[cfg(target_arch = "wasm32")]
    mikui_runtime::animation::observe_reduced_motion(|enabled| {
        let Some(root) = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.document_element())
        else {
            return;
        };
        let _ = root.toggle_attribute_with_force("data-mikui-reduced-motion", enabled);
    });
}

pub struct WebRenderer {
    root: Element,
}

impl WebRenderer {
    pub fn new(root_id: &str) -> Result<Self, JsValue> {
        let document = document();
        let root = document.get_element_by_id(root_id).ok_or_else(|| {
            JsValue::from_str(&format!("Element with id '{}' not found", root_id))
        })?;

        connect_reduced_motion();
        Ok(Self { root })
    }

    pub fn root(&self) -> &Element {
        &self.root
    }

    pub fn clear(&self) {
        self.root.set_inner_html("");
    }

    pub fn append_child(&self, child: &Element) -> Result<(), JsValue> {
        self.root.append_child(child)?;
        Ok(())
    }
}
