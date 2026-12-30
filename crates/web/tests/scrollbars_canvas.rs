#![cfg(all(target_arch = "wasm32", feature = "webgpu"))]
//! The scrollbars that a canvas states are those of its last walk.
use mikui_core::components::{Mikui, ScrollArea, View};
use mikui_graphics::{components::painted_scroll_areas, WgpuRendererRegistry, WgpuTheme};
use mikui_web::document;
use wasm_bindgen::{prelude::*, JsCast};
use wasm_bindgen_test::*;
use web_sys::HtmlCanvasElement;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen(
    inline_js = "export function scrollBy(canvas, deltaY) { canvas.dispatchEvent(new WheelEvent('wheel', {clientX:32,clientY:24,deltaY,bubbles:true,cancelable:true})) }"
)]
extern "C" {
    #[wasm_bindgen(js_name = scrollBy)]
    fn scroll_by(canvas: &HtmlCanvasElement, delta: f64);
}

#[wasm_bindgen_test]
async fn a_walk_that_another_follows_leaves_no_scrollbar() {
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
        .class("w-full h-24")
        .child(View::new().class("h-96 w-full"));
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
    // Each wheel event lays the canvas out and walks it again.
    let first = painted_scroll_areas(|| scroll_by(&canvas, 40.));
    let both = painted_scroll_areas(|| {
        scroll_by(&canvas, 40.);
        scroll_by(&canvas, 40.);
    });
    let stated: serde_json::Value = serde_json::from_str(&handle.debug_scrollbars()).unwrap();
    drop(handle);
    canvas.remove();
    assert_eq!((first.len(), both.len()), (1, 1), "{both:?}");
    assert!(both[0].thumb_rect.origin.y > first[0].thumb_rect.origin.y);
    let stated = stated.as_array().unwrap();
    assert_eq!(stated.len(), 1, "{stated:?}");
    let y = stated[0]["thumb"]["y"].as_f64().unwrap();
    assert!((y - f64::from(both[0].thumb_rect.origin.y)).abs() < 0.01);
}
