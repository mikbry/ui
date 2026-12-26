//! Every combination of the Switch on its own, for `measured/`. It is not an
//! example: no viewer list names it.
use mikui_core::components::{Switch, SwitchSize, View};

/// A control, its id and the data attributes of its wrapper.
type Specimen = (String, [(&'static str, &'static str); 5], Switch);

/// The same names and order as the reference's page.
fn specimens() -> Vec<Specimen> {
    let flags = [("false", false), ("true", true)];
    let mut list = Vec::new();
    for (size_name, size) in [("default", SwitchSize::Default), ("sm", SwitchSize::Sm)] {
        for (checked_name, checked) in flags {
            for (disabled_name, disabled) in flags {
                for (invalid_name, invalid) in flags {
                    let id = format!(
                        "s-{size_name}-{checked_name}-{disabled_name}-{invalid_name}-false"
                    );
                    let control = Switch::new()
                        .id(id.clone())
                        .aria_label(id.clone())
                        .size(size)
                        .checked(checked)
                        .disabled(disabled)
                        .invalid(invalid);
                    let axes = [
                        ("data-specimen-size", size_name),
                        ("data-specimen-checked", checked_name),
                        ("data-specimen-disabled", disabled_name),
                        ("data-specimen-invalid", invalid_name),
                        ("data-specimen-card", "false"),
                    ];
                    list.push((id, axes, control));
                }
            }
        }
    }
    list
}

pub(super) fn examples() -> View {
    let mut grid = View::new().class("grid grid-cols-4 gap-12 p-12");
    for (_, _, control) in specimens() {
        grid = grid.child(View::new().child(control));
    }
    #[cfg(target_arch = "wasm32")]
    {
        use mikui_core::layout::Direction;
        let query = web_sys::window()
            .and_then(|window| window.location().search().ok())
            .unwrap_or_default();
        let lang = query
            .trim_start_matches('?')
            .split('&')
            .find_map(|pair| pair.strip_prefix("lang="));
        let ltr = lang.is_none_or(|lang| lang == "en");
        grid = grid.direction(if ltr { Direction::Ltr } else { Direction::Rtl });
    }
    grid
}

/// Names each control's wrapper as the reference does, in the DOM pane.
#[cfg(all(target_arch = "wasm32", not(feature = "webgpu-canvas")))]
pub(super) fn mount() -> Result<(), wasm_bindgen::JsValue> {
    let document = web_sys::window().and_then(|window| window.document());
    for (id, axes, _) in specimens() {
        let wrapper = document
            .as_ref()
            .and_then(|document| document.get_element_by_id(&id))
            .and_then(|control| control.parent_element())
            .ok_or_else(|| wasm_bindgen::JsValue::from_str(&id))?;
        for (name, value) in axes {
            wrapper.set_attribute(name, value)?;
        }
    }
    Ok(())
}
