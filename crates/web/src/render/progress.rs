use mikui_runtime::{access_semantics, Node};
use wasm_bindgen::JsValue;
use web_sys::{Document, Element};

pub(super) fn render(
    node: &Node,
    props: &serde_json::Value,
    document: &Document,
) -> Result<Element, JsValue> {
    let state = mikui_core::components::progress::model(props);
    let semantics = access_semantics(node);
    let el = document.create_element("progress")?;
    el.set_class_name(format!("mikui-progress {}", node.class.raw()).trim_end());
    el.set_attribute(
        "aria-label",
        mikui_core::headless::progress_name(semantics.name.as_deref()),
    )?;
    if semantics.disabled {
        el.set_attribute("aria-disabled", "true")?;
    }
    el.set_attribute("max", &state.max().to_string())?;
    // The absence of value gives the native element its indeterminate
    // semantics and :indeterminate styling, including when max is set.
    if let Some(value) = state.value() {
        el.set_attribute("value", &value.to_string())?;
    }
    Ok(el)
}
