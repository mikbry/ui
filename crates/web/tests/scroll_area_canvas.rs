#![cfg(all(target_arch = "wasm32", feature = "webgpu"))]
//! The wheel over a canvas `ScrollArea`, on both axes.
use mikui_core::components::{Mikui, ScrollArea, View};
use mikui_graphics::{WgpuRendererRegistry, WgpuTheme};
use mikui_runtime::NodeKind;
use mikui_web::document;
use wasm_bindgen::{prelude::*, JsCast};
use wasm_bindgen_test::*;
use web_sys::HtmlCanvasElement;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen(
    inline_js = "export function wheel(canvas, deltaX, deltaY) { canvas.dispatchEvent(new WheelEvent('wheel', {clientX:32,clientY:24,deltaX,deltaY,bubbles:true,cancelable:true})) }"
)]
extern "C" {
    fn wheel(canvas: &HtmlCanvasElement, delta_x: f64, delta_y: f64);
}

#[wasm_bindgen_test]
async fn delta_x_moves_the_horizontal_offset_and_delta_y_does_not() {
    let canvas: HtmlCanvasElement = document()
        .create_element("canvas")
        .unwrap()
        .dyn_into()
        .unwrap();
    canvas
        .style()
        .set_css_text("position:fixed;top:0;left:0;width:400px;height:240px");
    document().body().unwrap().append_child(&canvas).unwrap();
    let area = ScrollArea::new()
        .class("w-96 h-40")
        .child(View::new().class("w-225 h-150 shrink-0"));
    let handle = mikui_web::canvas::mount(
        canvas.clone(),
        Mikui::new().child(area),
        WgpuRendererRegistry::with_defaults(),
        WgpuTheme::default(),
        Box::new(mikui_text::BitmapTextSystem::new()),
        None,
        None,
        None,
    )
    .await
    .unwrap();
    let id = handle.inspect(|tree, _| {
        tree.nodes()
            .find(|node| matches!(node.kind, NodeKind::ScrollArea(_)))
            .unwrap()
            .id
    });
    let offsets = || {
        (
            handle.debug_scroll_offset_x(id),
            handle.debug_scroll_offset(id),
        )
    };
    wheel(&canvas, 100., 0.);
    assert_eq!(offsets(), (100., 0.));
    wheel(&canvas, 0., 50.);
    assert_eq!(offsets(), (100., 50.));
    wheel(&canvas, -500., 0.);
    assert_eq!(offsets(), (0., 50.));
    drop(handle);
    canvas.remove();
}
