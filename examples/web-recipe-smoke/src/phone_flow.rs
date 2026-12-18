//! #180 consumer-owned navigation and state; no shared renderer changes.
use mikui_core::components::{Button, Mikui, Slider, TextField};
use mikui_runtime::{AppTree, NodeKind};
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::{prelude::*, JsCast};

thread_local! {
    static INTERACTION: RefCell<Option<Rc<RefCell<AppTree>>>> = const { RefCell::new(None) };
    static POWER: RefCell<f64> = const { RefCell::new(50.0) };
}

fn document() -> web_sys::Document {
    web_sys::window().unwrap().document().unwrap()
}

fn element(id: &str) -> web_sys::Element {
    document().get_element_by_id(id).unwrap()
}

fn show(screen: &str) {
    for id in ["menu", "interaction", "result"] {
        if id == screen {
            element(id).remove_attribute("hidden").unwrap();
        } else {
            element(id).set_attribute("hidden", "").unwrap();
        }
    }
    element("phone-flow")
        .set_attribute("data-screen", screen)
        .unwrap();
    element(&format!("{screen}-title"))
        .unchecked_into::<web_sys::HtmlElement>()
        .focus()
        .unwrap();
}

fn slider() -> Slider {
    Slider::new()
        .min(0.0)
        .max(100.0)
        .step(1.0)
        .value(50.0)
        .class("w-48 h-12")
}

fn mount(id: &str, core: Mikui) -> Result<Rc<RefCell<AppTree>>, JsValue> {
    let (tree, _) = core.into_parts();
    let owner = Rc::new(RefCell::new(tree));
    let dom = mikui_web::render::render_tree(
        &owner.borrow(),
        &document(),
        &mikui_web::WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )?;
    element(id).append_child(&dom)?;
    Ok(owner)
}

fn state() -> (String, f64) {
    INTERACTION.with(|slot| {
        let slot = slot.borrow();
        let tree = slot.as_ref().unwrap().borrow();
        let name = tree
            .nodes()
            .find_map(|node| match &node.kind {
                NodeKind::TextField(field) => Some(field.value.clone()),
                _ => None,
            })
            .unwrap();
        let power = tree
            .nodes()
            .find_map(|node| match &node.kind {
                NodeKind::Custom { type_name, props } if type_name == "slider" => {
                    props["value"].as_f64()
                }
                _ => None,
            })
            .unwrap_or_else(|| POWER.with(|value| *value.borrow()));
        (name, power)
    })
}

fn finish() {
    let (name, power) = state();
    element("summary").set_text_content(Some(&format!(
        "Flight saved for {} at power {power:.0}.",
        if name.trim().is_empty() {
            "Guest"
        } else {
            name.trim()
        }
    )));
    element("summary")
        .set_attribute("data-power", &power.to_string())
        .unwrap();
    show("result");
}

pub fn run() -> Result<(), JsValue> {
    let style = document().create_element("style")?;
    style.set_text_content(Some(mikui_web::DEFAULT_COMPONENT_CSS));
    // Consumer rules in the fixture deliberately follow the default recipe.
    document()
        .head()
        .unwrap()
        .insert_before(&style, document().head().unwrap().first_child().as_ref())?;
    let webgpu = web_sys::window()
        .unwrap()
        .location()
        .search()?
        .trim_start_matches('?')
        .split('&')
        .any(|part| part == "backend=webgpu");
    element("phone-flow").set_attribute("data-backend", if webgpu { "webgpu" } else { "dom" })?;
    let mut core = Mikui::new().child(TextField::new("").id("pilot").placeholder("Your name"));
    if !webgpu {
        core = core.child(slider());
    }
    INTERACTION
        .with(|slot| mount("controls", core).map(|owner| *slot.borrow_mut() = Some(owner)))?;
    element("pilot").set_attribute("aria-label", "Pilot name")?;
    if let Some(range) = element("controls").query_selector("input[type=range]")? {
        range.set_attribute("aria-label", "Flight power")?;
        range
            .parent_node()
            .unwrap()
            .insert_before(&element("power-label"), Some(&range))?;
        let oninput = Closure::<dyn FnMut()>::new(|| {
            let (_, power) = state();
            element("power-value").set_text_content(Some(&format!("{power:.0}")));
        });
        range.add_event_listener_with_callback("input", oninput.as_ref().unchecked_ref())?;
        // One mount for the page lifetime, like the production DOM listeners.
        oninput.forget();
    }
    mount(
        "start",
        Mikui::new().child(Button::new("Start flight").on_press(|| show("interaction"))),
    )?;
    mount(
        "finish",
        Mikui::new().child(Button::new("Save flight").on_press(finish)),
    )?;
    mount(
        "back",
        Mikui::new().child(Button::new("Back to menu").on_press(|| show("menu"))),
    )?;
    mount(
        "again",
        Mikui::new().child(Button::new("Return to menu").on_press(|| show("menu"))),
    )?;
    show("menu");
    if webgpu {
        element("start")
            .query_selector("button")?
            .unwrap()
            .set_attribute("disabled", "")?;
        #[cfg(all(target_arch = "wasm32", feature = "phone-webgpu"))]
        {
            wasm_bindgen_futures::spawn_local(async {
                if let Err(error) = mount_canvas().await {
                    element("status").set_text_content(Some(&format!("WebGPU failed: {error:?}")));
                    document()
                        .document_element()
                        .unwrap()
                        .set_attribute("data-smoke", "fail")
                        .unwrap();
                }
            });
            return Ok(());
        }
        #[cfg(not(all(target_arch = "wasm32", feature = "phone-webgpu")))]
        return Err(JsValue::from_str(
            "Rebuild with --features phone-webgpu to opt in",
        ));
    }
    element("canvas-slot").set_attribute("hidden", "")?;
    document()
        .document_element()
        .unwrap()
        .set_attribute("data-smoke", "ready")
}

/// Observe the production slider's value and actual hit rectangle; drawing,
/// hit testing, drag dispatch and state mutation stay in the real renderer.
#[cfg(all(target_arch = "wasm32", feature = "phone-webgpu"))]
struct ObservedSlider;

#[cfg(all(target_arch = "wasm32", feature = "phone-webgpu"))]
impl mikui_graphics::WgpuRenderable for ObservedSlider {
    fn type_name(&self) -> &str {
        "slider"
    }
    fn render(
        &self,
        node: &mikui_runtime::Node,
        props: &serde_json::Value,
        ctx: &mut mikui_graphics::WgpuRenderCtx<'_>,
    ) -> Result<mikui_graphics::WgpuRenderOutcome, mikui_core::error::MikuiError> {
        let outcome = mikui_graphics::WgpuRenderable::render(
            &mikui_graphics::bridge::builtins::SliderRenderer,
            node,
            props,
            ctx,
        )?;
        POWER.with(|value| *value.borrow_mut() = props["value"].as_f64().unwrap());
        element("power-value")
            .set_text_content(Some(&format!("{:.0}", props["value"].as_f64().unwrap())));
        if let Some(hit) = ctx.hits.last() {
            let rect = hit.rect;
            element("flight-canvas").set_attribute("data-hit", &serde_json::json!({
                "x":rect.origin.x, "y":rect.origin.y, "width":rect.size.width, "height":rect.size.height,
            }).to_string()).unwrap();
        }
        element("flight-canvas")
            .set_attribute("data-power", &props["value"].to_string())
            .unwrap();
        Ok(outcome)
    }
}

#[cfg(all(target_arch = "wasm32", feature = "phone-webgpu"))]
async fn mount_canvas() -> Result<(), JsValue> {
    // Mount while measurable, then hide with the rest of the interaction.
    // visibility:hidden preserves layout and avoids a zero-size surface.
    element("interaction").remove_attribute("hidden")?;
    element("interaction").set_attribute("style", "visibility:hidden")?;
    let mut registry = mikui_graphics::WgpuRendererRegistry::with_defaults();
    registry.register(ObservedSlider);
    let mut theme = mikui_graphics::WgpuTheme::default();
    theme.tokens.spacing.slider_hit_padding = 20.0;
    mikui_web::canvas::mount(
        element("flight-canvas").unchecked_into(),
        Mikui::new().child(
            mikui_core::components::View::new()
                .class("p-3")
                .child(slider()),
        ),
        registry,
        theme,
        Box::new(mikui_text::BitmapTextSystem::new()),
        None,
        None,
        None,
    )
    .await?;
    element("interaction").remove_attribute("style")?;
    element("start")
        .query_selector("button")?
        .unwrap()
        .remove_attribute("disabled")?;
    show("menu");
    document()
        .document_element()
        .unwrap()
        .set_attribute("data-smoke", "ready")
}

#[wasm_bindgen]
pub fn phone_flow_state() -> String {
    let (name, power) = state();
    serde_json::json!({"name":name,"power":power}).to_string()
}
