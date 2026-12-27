//! An `AlertDialog` whose trigger sits in a `ScrollArea` opens on its link
//! without scrolling that area: the panel does not move with it.
#![cfg(all(target_arch = "wasm32", feature = "webgpu"))]

use mikui_core::components::{alert_dialog::AlertDialogSize, AlertDialog, Mikui, ScrollArea, Text};
use mikui_graphics::{WgpuRendererRegistry, WgpuTheme};
use mikui_web::canvas::{mount_with_render_mode, CanvasRenderMode};
use wasm_bindgen::{prelude::*, JsCast};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen(inline_js = "
export function frames() {
    return new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)));
}
export function press(canvas, key) {
    for (const type of ['keydown', 'keyup'])
        canvas.dispatchEvent(new KeyboardEvent(type, {key, code: key, bubbles: true, cancelable: true}));
}")]
extern "C" {
    fn frames() -> js_sys::Promise;
    fn press(canvas: &web_sys::HtmlCanvasElement, key: &str);
}

#[wasm_bindgen_test(async)]
async fn opening_on_the_link_leaves_the_area_of_the_trigger_where_it_is() {
    let document = mikui_web::utils::document();
    let canvas: web_sys::HtmlCanvasElement = document
        .create_element("canvas")
        .unwrap()
        .dyn_into()
        .unwrap();
    canvas
        .set_attribute(
            "style",
            "position:fixed;top:0;left:0;width:600px;height:400px",
        )
        .unwrap();
    document.body().unwrap().append_child(&canvas).unwrap();
    // The panel is centred in the canvas, so its link is below this area.
    let mut area = ScrollArea::new().class("h-16").child(
        AlertDialog::new("Delete")
            .size(AlertDialogSize::Default)
            .title("Delete it?")
            .description_link("Review ", "Settings", "#settings", " first."),
    );
    for row in 0..60 {
        area = area.child(Text::new(format!("Row {row}")));
    }
    let handle = mount_with_render_mode(
        canvas.clone(),
        Mikui::new().child(area),
        WgpuRendererRegistry::with_defaults(),
        WgpuTheme::light(),
        Box::new(mikui_text::BitmapTextSystem::new()),
        None,
        None,
        None,
        CanvasRenderMode::ReadableSrgb,
    )
    .await
    .unwrap();
    wasm_bindgen_futures::JsFuture::from(frames())
        .await
        .unwrap();

    canvas.focus().unwrap();
    // The scroll area is a stop before the trigger.
    for _ in 0..2 {
        if handle.debug_focused_control() != "Alert Dialog: Delete" {
            press(&canvas, "Tab");
        }
    }
    assert_eq!(handle.debug_focused_control(), "Alert Dialog: Delete");
    press(&canvas, "Enter");

    let dialog = || -> serde_json::Value {
        serde_json::from_str::<serde_json::Value>(&handle.debug_alert_dialogs()).unwrap()[0].clone()
    };
    let opened = dialog();
    assert_eq!(opened["open"], true, "{opened}");
    assert_eq!(opened["focus"], "link", "{opened}");
    assert!(opened["link"]["y"].as_f64().unwrap() > 64., "{opened}");
    let on_link = |step: &str| {
        assert_eq!(handle.debug_scroll_offset_sum(), 0., "{step}");
        let active = document.active_element().unwrap();
        assert_eq!(
            active.get_attribute("href").as_deref(),
            Some("#settings"),
            "{step}"
        );
    };
    // In the event itself, and after the frame that focuses once more.
    on_link("opened");
    wasm_bindgen_futures::JsFuture::from(frames())
        .await
        .unwrap();
    on_link("a frame later");
    canvas.remove();
}
