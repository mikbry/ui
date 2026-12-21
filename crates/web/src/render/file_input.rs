//! Browser-owned selection for the file form element.

use mikui_runtime::{Node, TextFieldProps};
use wasm_bindgen::JsValue;
use web_sys::{Document, HtmlInputElement};

pub(crate) fn render(
    document: &Document,
    node: &Node,
    field: &TextFieldProps,
) -> Result<HtmlInputElement, JsValue> {
    let input: HtmlInputElement = super::create_html_element(document, "input")?;
    super::configure_text_input(&input, field);
    update(&input, node, field)?;
    Ok(input)
}

pub(crate) fn update(
    input: &HtmlInputElement,
    node: &Node,
    field: &TextFieldProps,
) -> Result<(), JsValue> {
    let class = format!("text-field {}", node.class.raw());
    if input.class_name() != class.trim_end() {
        input.set_class_name(class.trim_end());
    }
    if input.disabled() != field.disabled {
        input.set_disabled(field.disabled);
    }
    if input.required() != field.required {
        input.set_required(field.required);
    }
    set_attribute(input, "id", field.id.as_deref())?;
    set_attribute(input, "aria-disabled", field.disabled.then_some("true"))?;
    set_attribute(input, "aria-invalid", field.invalid.then_some("true"))?;
    Ok(())
}

pub(crate) fn set_attribute(
    input: &HtmlInputElement,
    name: &str,
    value: Option<&str>,
) -> Result<(), JsValue> {
    if input.get_attribute(name).as_deref() == value {
        return Ok(());
    }
    match value {
        Some(value) => input.set_attribute(name, value),
        None => input.remove_attribute(name),
    }
}
