#![cfg(all(target_arch = "wasm32", feature = "webgpu"))]
//! A windowed row can introduce the first timer after canvas startup.
use mikui_core::components::{Mikui, Progress, ScrollArea, View};
use mikui_graphics::{WgpuRendererRegistry, WgpuTheme};
use mikui_runtime::view_geometry::ElementAttributes;
use mikui_web::document;
use std::{num::NonZeroU32, time::Duration};
use wasm_bindgen::{prelude::*, JsCast};
use wasm_bindgen_futures::JsFuture;
use wasm_bindgen_test::*;
use web_sys::HtmlCanvasElement;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen(
    inline_js = "export function scrollRows(canvas) { canvas.dispatchEvent(new WheelEvent('wheel', {clientX:32,clientY:24,deltaY:960,bubbles:true,cancelable:true})) }"
)]
extern "C" {
    #[wasm_bindgen(js_name=scrollRows)]
    fn scroll_rows(canvas: &HtmlCanvasElement);
}

#[wasm_bindgen_test]
async fn newly_visible_row_starts_a_single_progress_update() {
    let canvas: HtmlCanvasElement = document()
        .create_element("canvas")
        .unwrap()
        .dyn_into()
        .unwrap();
    canvas
        .style()
        .set_css_text("position:fixed;top:0;left:0;width:400px;height:240px");
    document().body().unwrap().append_child(&canvas).unwrap();
    let rows = ScrollArea::windowed(80, NonZeroU32::new(32).unwrap(), |row| {
        let slot = View::new().class("h-8 w-full");
        if row >= 10 {
            slot.child(
                Progress::new("Export")
                    .value(12.)
                    .value_after(Duration::from_millis(30), 66.),
            )
        } else {
            slot
        }
    })
    .class("w-full h-24");
    let handle = mikui_web::canvas::mount(
        canvas.clone(),
        Mikui::new().child(rows),
        WgpuRendererRegistry::with_defaults(),
        WgpuTheme::default(),
        Box::new(mikui_text::BitmapTextSystem::new()),
        None,
        None,
        None,
    )
    .await
    .unwrap();
    let values = || {
        handle.inspect(|tree, _| {
            tree.nodes()
                .filter_map(|n| {
                    tree.presentation::<ElementAttributes>(n.id)?
                        .0
                        .iter()
                        .find(|(key, _)| *key == "aria-valuenow")
                        .map(|(_, value)| value.clone())
                })
                .collect::<Vec<_>>()
        })
    };
    assert!(values().is_empty());
    scroll_rows(&canvas);
    assert!(handle.debug_scroll_offset_sum() > 320.);
    let initial = values();
    assert!(!initial.is_empty() && initial.iter().all(|v| v == "12"));
    JsFuture::from(js_sys::Promise::new(&mut |resolve, _| {
        web_sys::window()
            .unwrap()
            .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, 200)
            .unwrap();
    }))
    .await
    .unwrap();
    let updated = values();
    drop(handle);
    canvas.remove();
    assert_eq!(updated, vec!["66"; initial.len()]);
}
