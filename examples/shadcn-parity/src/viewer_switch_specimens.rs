//! Every combination of the Switch, on its own and in a choice card, for
//! `measured/`. It is not an example: no viewer list names it.
use mikui_core::components::{Field, Switch, SwitchSize, View};

/// A specimen's id, the data attributes of its wrapper and whether it is a card.
type Specimen = (String, [(&'static str, &'static str); 5], bool, Switch);

/// The same names and order as the reference's page.
fn specimens() -> Vec<Specimen> {
    let flags = [("false", false), ("true", true)];
    let mut list = Vec::new();
    for (size_name, size) in [("default", SwitchSize::Default), ("sm", SwitchSize::Sm)] {
        for (checked_name, checked) in flags {
            for (disabled_name, disabled) in flags {
                for (invalid_name, invalid) in flags {
                    for (card_name, card) in flags {
                        let id = format!(
                            "s-{size_name}-{checked_name}-{disabled_name}-{invalid_name}-{card_name}"
                        );
                        let mut control = Switch::new()
                            .id(id.clone())
                            .size(size)
                            .checked(checked)
                            .disabled(disabled)
                            .invalid(invalid);
                        // A card's title names its Switch.
                        if !card {
                            control = control.aria_label(id.clone());
                        }
                        let axes = [
                            ("data-specimen-size", size_name),
                            ("data-specimen-checked", checked_name),
                            ("data-specimen-disabled", disabled_name),
                            ("data-specimen-invalid", invalid_name),
                            ("data-specimen-card", card_name),
                        ];
                        list.push((id, axes, card, control));
                    }
                }
            }
        }
    }
    list
}

pub(super) fn examples() -> View {
    // One column, 72 px in from each side, as the reference lays them out.
    let mut grid = View::new().class("flex flex-col gap-12 p-12");
    for (_, axes, card, control) in specimens() {
        let [_, _, (_, disabled), (_, invalid), _] = axes;
        grid = grid.child(if card {
            View::new().child(
                Field::new("Title", control)
                    .description("Description")
                    .disabled(disabled == "true")
                    .invalid(invalid == "true")
                    .choice_card(),
            )
        } else {
            // A whole-pixel height, so that what follows stays on the grid.
            View::new().class("h-6").child(control)
        });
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
    View::new().class("p-6").child(grid)
}

/// Names each control's wrapper as the reference does, in the DOM pane.
#[cfg(all(target_arch = "wasm32", not(feature = "webgpu-canvas")))]
pub(super) fn mount() -> Result<(), wasm_bindgen::JsValue> {
    let document = web_sys::window().and_then(|window| window.document());
    for (id, axes, card, _) in specimens() {
        let wrapper = document
            .as_ref()
            .and_then(|document| document.get_element_by_id(&id))
            .and_then(|control| control.parent_element())
            // A card puts its label between the two.
            .and_then(|parent| {
                if card {
                    parent.parent_element()
                } else {
                    Some(parent)
                }
            })
            .ok_or_else(|| wasm_bindgen::JsValue::from_str(&id))?;
        for (name, value) in axes {
            wrapper.set_attribute(name, value)?;
        }
    }
    Ok(())
}
