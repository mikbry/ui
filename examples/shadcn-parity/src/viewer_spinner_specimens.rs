//! The places of the Spinner, for `measured/`. It is not an example: no viewer
//! list names it.
use mikui_core::components::{
    Badge, Button, ButtonGroup, ButtonIconPosition, ButtonSize, Component, Spinner, View,
};
use mikui_core::headless::ButtonVariant;

/// The data attribute of a specimen's wrapper and its content.
// Only the DOM pane names the wrappers.
#[cfg_attr(
    not(all(target_arch = "wasm32", not(feature = "webgpu-canvas"))),
    allow(dead_code)
)]
struct Specimen {
    axis: (&'static str, &'static str),
    content: View,
}

const TEXT_SIZES: [(&str, ButtonSize); 4] = [
    ("default", ButtonSize::Default),
    ("xs", ButtonSize::Xs),
    ("sm", ButtonSize::Sm),
    ("lg", ButtonSize::Lg),
];
const ICON_SIZES: [(&str, ButtonSize); 4] = [
    ("icon-xs", ButtonSize::IconXs),
    ("icon-sm", ButtonSize::IconSm),
    ("icon", ButtonSize::Icon),
    ("icon-lg", ButtonSize::IconLg),
];

/// A block around its content, as the reference's wrapper is. The canvas has
/// flex boxes only.
fn specimen(
    name: &'static str,
    value: &'static str,
    content: impl Component + 'static,
) -> Specimen {
    let view = View::new();
    #[cfg(feature = "webgpu-canvas")]
    let view = view.class("flex items-start");
    Specimen {
        axis: (name, value),
        content: view.child(content),
    }
}

fn loading(size: ButtonSize, position: ButtonIconPosition) -> Button {
    Button::new("Button").size(size).loading(position)
}

/// The same names and order as the reference's page, without its Field: ours
/// takes a control only.
fn specimens() -> Vec<Specimen> {
    const PLACE: &str = "data-specimen-place";
    let mut list = vec![specimen(PLACE, "alone", Spinner::new())];
    for (name, size) in TEXT_SIZES {
        list.push(specimen(
            PLACE,
            name,
            loading(size, ButtonIconPosition::Start),
        ));
    }
    for (name, size) in TEXT_SIZES {
        list.push(specimen(
            "data-specimen-end",
            name,
            loading(size, ButtonIconPosition::End),
        ));
    }
    for (name, size) in ICON_SIZES {
        let button = Button::new("")
            .accessible_name("Loading")
            .size(size)
            .loading(ButtonIconPosition::Start);
        list.push(specimen(PLACE, name, button));
    }
    let badge = Badge::new("Badge")
        .nova()
        .spinner(ButtonIconPosition::Start);
    list.push(specimen(PLACE, "badge", badge));
    let group = ButtonGroup::new()
        .child(
            loading(ButtonSize::Default, ButtonIconPosition::Start).variant(ButtonVariant::Outline),
        )
        .child(Button::new("Button").variant(ButtonVariant::Outline));
    list.push(specimen(PLACE, "group", group));
    list
}

pub(super) fn examples() -> View {
    // One column, so that the canvas reports the places top to bottom.
    let mut grid = View::new().class("flex flex-col gap-8");
    for specimen in specimens() {
        grid = grid.child(specimen.content);
    }
    #[cfg(target_arch = "wasm32")]
    {
        use mikui_core::layout::Direction;
        let lang = super::viewer_button_specimens::query("lang");
        let ltr = lang.is_none_or(|lang| lang == "en");
        grid = grid.direction(if ltr { Direction::Ltr } else { Direction::Rtl });
    }
    View::new().class("p-6").child(grid)
}

/// Names each specimen's wrapper as the reference does, in the DOM pane.
#[cfg(all(target_arch = "wasm32", not(feature = "webgpu-canvas")))]
pub(super) fn mount() -> Result<(), wasm_bindgen::JsValue> {
    use wasm_bindgen::JsValue;
    let missing = || JsValue::from_str("Spinner specimen missing");
    // The first Spinner is the one alone in its wrapper.
    let grid = web_sys::window()
        .and_then(|window| window.document())
        .ok_or_else(missing)?
        .query_selector(".mikui-spinner")?
        .and_then(|spinner| spinner.parent_element())
        .and_then(|wrapper| wrapper.parent_element())
        .ok_or_else(missing)?;
    let wrappers = grid.children();
    let specimens = specimens();
    if wrappers.length() as usize != specimens.len() {
        return Err(missing());
    }
    for (index, specimen) in specimens.iter().enumerate() {
        let wrapper = wrappers.item(index as u32).ok_or_else(missing)?;
        wrapper.set_attribute(specimen.axis.0, specimen.axis.1)?;
    }
    Ok(())
}
