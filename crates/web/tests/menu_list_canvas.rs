#![cfg(all(target_arch = "wasm32", feature = "webgpu"))]

use mikui_core::components::{MenuList, Mikui};
use mikui_graphics::{WgpuRendererRegistry, WgpuTheme};
use mikui_web::canvas::mount;
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::{prelude::*, JsCast};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen(inline_js = "export function menu_pointer(canvas, type, x, y) {
    const rect = canvas.getBoundingClientRect();
    canvas.dispatchEvent(new PointerEvent(type, {bubbles:true, cancelable:true,
        pointerId:1, isPrimary:true, button:0, buttons:type==='pointerdown'?1:0,
        clientX:rect.left+x, clientY:rect.top+y}));
}")]
extern "C" {
    fn menu_pointer(canvas: &web_sys::HtmlCanvasElement, kind: &str, x: f32, y: f32);
}

/// Native keyboard scope still shares this renderer and pointer dispatcher
/// with WebGPU canvas. Exercise those paths against a real browser adapter.
#[wasm_bindgen_test(async)]
async fn menu_rows_render_and_pointer_selection_skips_disabled_on_real_webgpu() {
    let document = mikui_web::utils::document();
    let canvas: web_sys::HtmlCanvasElement = document
        .create_element("canvas")
        .unwrap()
        .dyn_into()
        .unwrap();
    canvas
        .set_attribute("style", "width:800px;height:300px;display:block")
        .unwrap();
    document.body().unwrap().append_child(&canvas).unwrap();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let seen_in = Rc::clone(&seen);
    let core = Mikui::new().child(
        MenuList::new()
            .item("Same")
            .item_disabled("Unavailable")
            .item("Same")
            .class("w-64")
            .on_select(move |index| seen_in.borrow_mut().push(index)),
    );
    let theme = WgpuTheme::default();
    let row_height = theme.body_style().line_height_px + 8.0;
    let padding = theme.panel_compact().padding;
    let _handle = mount(
        canvas.clone(),
        core,
        WgpuRendererRegistry::with_defaults(),
        theme,
        Box::new(mikui_text::BitmapTextSystem::new()),
        None,
        None,
        None,
    )
    .await
    .unwrap();
    let click = |index: usize| {
        let y = padding.top + row_height * (index as f32 + 0.5);
        menu_pointer(&canvas, "pointerdown", padding.left + 20.0, y);
        menu_pointer(&canvas, "pointerup", padding.left + 20.0, y);
    };
    click(1);
    assert!(
        seen.borrow().is_empty(),
        "disabled row must block activation"
    );
    click(2);
    click(0);
    assert_eq!(
        *seen.borrow(),
        [2, 0],
        "duplicate labels have distinct slot identity"
    );
    // A drag ending on a disabled row cancels the composite pointer press.
    menu_pointer(
        &canvas,
        "pointerdown",
        padding.left + 20.0,
        padding.top + row_height * 0.5,
    );
    menu_pointer(
        &canvas,
        "pointerup",
        padding.left + 20.0,
        padding.top + row_height * 1.5,
    );
    assert_eq!(*seen.borrow(), [2, 0]);
    canvas.remove();
}
