//! Every combination of the Slider for `measured/`, and one Slider that the
//! positions and behaviour scripts size and drive. It is not an example: no
//! viewer list names it.
use mikui_core::components::{Slider, SliderOrientation, View};
use mikui_core::layout::Direction;

/// The same names and order as the reference's page.
const SPECIMENS: [(&str, &str); 4] = [
    ("horizontal", "false"),
    ("horizontal", "true"),
    ("vertical", "false"),
    ("vertical", "true"),
];

#[cfg(target_arch = "wasm32")]
fn query(name: &str) -> Option<String> {
    let search = web_sys::window()?.location().search().ok()?;
    search.trim_start_matches('?').split('&').find_map(|pair| {
        let (key, value) = pair.split_once('=')?;
        (key == name).then(|| value.to_owned())
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn query(_: &str) -> Option<String> {
    None
}

fn directed(view: View) -> View {
    let right_to_left = query("lang").is_some_and(|lang| lang != "en");
    view.direction(if right_to_left {
        Direction::Rtl
    } else {
        Direction::Ltr
    })
}

fn orientation(name: &str) -> SliderOrientation {
    if name == "vertical" {
        SliderOrientation::Vertical
    } else {
        SliderOrientation::Horizontal
    }
}

/// Tailwind's spacing step, in px.
#[cfg(feature = "webgpu-canvas")]
const STEP: f32 = 4.0;

pub(super) fn examples() -> View {
    let grid = SPECIMENS
        .iter()
        .fold(View::new(), |grid, &(name, disabled)| {
            grid.child(
                wrapper(240.0, 240.0, true).child(
                    Slider::new()
                        .max(100.0)
                        .step(1.0)
                        .value(50.0)
                        .orientation(orientation(name))
                        .disabled(disabled == "true")
                        .label(format!("{name} {disabled}")),
                ),
            )
        });
    #[cfg(feature = "webgpu-canvas")]
    let grid = grid.class("flex flex-wrap gap-24 p-24");
    directed(grid)
}

/// What `mount` writes on a specimen's wrapper in the DOM pane, as classes for
/// the canvas.
fn wrapper(width: f32, height: f32, centred: bool) -> View {
    #[cfg(feature = "webgpu-canvas")]
    {
        let justify = if centred { " justify-center" } else { "" };
        View::new().class(format!(
            "flex items-center{justify} w-{} h-{}",
            width / STEP,
            height / STEP
        ))
    }
    #[cfg(not(feature = "webgpu-canvas"))]
    {
        let _ = (width, height, centred);
        View::new()
    }
}

pub(super) fn placed_example() -> View {
    let number = |name: &str, otherwise: f32| {
        query(name)
            .and_then(|value| value.parse().ok())
            .unwrap_or(otherwise)
    };
    let values: Vec<f32> = query("values")
        .unwrap_or_else(|| "50".into())
        .replace("%2C", ",")
        .split(',')
        .filter_map(|value| value.parse().ok())
        .collect();
    let slider = Slider::new()
        .min(number("min", 0.0))
        .max(number("max", 100.0))
        .step(number("step", 1.0))
        // The reference's, whatever the step.
        .large_step(10.0)
        .values(values)
        .disabled(query("disabled").as_deref() == Some("true"))
        .orientation(orientation(&query("orientation").unwrap_or_default()));
    let placed = wrapper(number("width", 320.0), number("height", 240.0), false);
    let around = View::new().child(placed.child(slider));
    // Clear of the page's edges, where the DOM pane's fixed box is.
    #[cfg(feature = "webgpu-canvas")]
    let around = around.class("p-50");
    directed(around)
}

/// Lays the specimens out as the reference's page does, and names their
/// wrappers, or sizes the placed one.
#[cfg(all(target_arch = "wasm32", not(feature = "webgpu-canvas")))]
pub(super) fn mount(placed: bool) -> Result<(), wasm_bindgen::JsValue> {
    use wasm_bindgen::JsValue;
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return Ok(());
    };
    let missing = || JsValue::from_str("Slider specimen missing");
    let wrapper = |root: &web_sys::Element| root.parent_element().ok_or_else(missing);
    if placed {
        let root = document
            .query_selector(".slider-root")?
            .ok_or_else(missing)?;
        let size = |name, otherwise: &str| query(name).unwrap_or_else(|| otherwise.to_owned());
        let wrapper = wrapper(&root)?;
        wrapper.set_attribute("data-placed", "")?;
        return wrapper.set_attribute(
            "style",
            &format!(
                "position:fixed;top:200px;left:400px;display:flex;align-items:center;width:{}px;height:{}px",
                size("width", "320"),
                size("height", "240"),
            ),
        );
    }
    let mut grid = None;
    for (orientation, disabled) in SPECIMENS {
        let selector = format!(".slider-root[aria-label=\"{orientation} {disabled}\"]");
        let root = document.query_selector(&selector)?.ok_or_else(missing)?;
        let wrapper = wrapper(&root)?;
        wrapper.set_attribute(
            "style",
            "display:flex;align-items:center;justify-content:center;width:240px;height:240px",
        )?;
        wrapper.set_attribute("data-specimen-orientation", orientation)?;
        wrapper.set_attribute("data-specimen-disabled", disabled)?;
        grid = wrapper.parent_element();
    }
    grid.ok_or_else(missing)?
        .set_attribute("style", "display:flex;flex-wrap:wrap;gap:96px;padding:96px")
}
