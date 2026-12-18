//! Opt-in trusted-touch fixture; built to WASM and driven by check-canvas-touch.mjs.
#![cfg(all(target_arch = "wasm32", feature = "webgpu"))]

use mikui_core::components::{Mikui, Slider, View};
use mikui_graphics::{
    WgpuRenderCtx, WgpuRenderOutcome, WgpuRenderable, WgpuRendererRegistry, WgpuTheme,
};
use mikui_runtime::Node;
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::prelude::*;

thread_local! {
    static DOM_TREE: RefCell<Option<Rc<RefCell<mikui_runtime::AppTree>>>> = const { RefCell::new(None) };
}

fn slider() -> Slider {
    Slider::new()
        .min(0.0)
        .max(100.0)
        .step(1.0)
        .value(50.0)
        .class("w-64 h-12")
}

#[wasm_bindgen]
pub fn dom_slider_value() -> f64 {
    DOM_TREE.with(|slot| {
        let slot = slot.borrow();
        let tree = slot.as_ref().unwrap().borrow();
        let id = tree.get(tree.root()).unwrap().children[0];
        let mikui_runtime::NodeKind::Custom { props, .. } = &tree.get(id).unwrap().kind else {
            unreachable!()
        };
        props["value"].as_f64().unwrap()
    })
}

// Observe the production renderer's output without replacing its drawing,
// hit testing or input logic. No JS code writes the slider's value.
struct ObservedSlider;

impl WgpuRenderable for ObservedSlider {
    fn type_name(&self) -> &str {
        "slider"
    }

    fn render(
        &self,
        node: &Node,
        props: &serde_json::Value,
        ctx: &mut WgpuRenderCtx<'_>,
    ) -> Result<WgpuRenderOutcome, mikui_core::error::MikuiError> {
        let outcome = mikui_graphics::bridge::builtins::SliderRenderer.render(node, props, ctx)?;
        let document = web_sys::window().unwrap().document().unwrap();
        let output = document.get_element_by_id("state").unwrap();
        output.set_text_content(Some(&props["value"].to_string()));
        if let Some(hit) = ctx.hits.last() {
            let rect = hit.rect;
            output
                .set_attribute(
                    "data-rect",
                    &serde_json::json!({"x": rect.origin.x, "y": rect.origin.y,
                        "width": rect.size.width, "height": rect.size.height})
                    .to_string(),
                )
                .unwrap();
        }
        Ok(outcome)
    }
}

#[wasm_bindgen]
pub async fn mount_touch_slider(canvas: web_sys::HtmlCanvasElement) -> Result<(), JsValue> {
    let document = web_sys::window().unwrap().document().unwrap();
    let (tree, _) = Mikui::new().child(slider()).into_parts();
    let owner = Rc::new(RefCell::new(tree));
    let dom = mikui_web::render::render_tree(
        &owner.borrow(),
        &document,
        &mikui_web::WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )?;
    document
        .get_element_by_id("app")
        .unwrap()
        .append_child(&dom)?;
    DOM_TREE.with(|slot| *slot.borrow_mut() = Some(owner));
    let core = Mikui::new().child(View::new().class("p-3").child(slider()));
    let mut registry = WgpuRendererRegistry::with_defaults();
    registry.register(ObservedSlider);
    let mut theme = WgpuTheme::default();
    theme.tokens.spacing.slider_hit_padding = 20.0;
    mikui_web::canvas::mount(
        canvas,
        core,
        registry,
        theme,
        Box::new(mikui_text::BitmapTextSystem::new()),
        None,
        None,
        None,
    )
    .await?;
    Ok(())
}
