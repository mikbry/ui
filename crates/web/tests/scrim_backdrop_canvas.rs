//! While a modal is open the canvas element carries the scrim's colour and the
//! canvas mixes through its alpha; both are put back when it closes.
#![cfg(all(target_arch = "wasm32", feature = "webgpu"))]

use mikui_core::components::{
    alert_dialog::{self, AlertDialogSize},
    AlertDialog, Mikui,
};
use mikui_graphics::{WgpuRendererRegistry, WgpuTheme};
use mikui_web::canvas::{mount_with_render_mode, CanvasHandle, CanvasRenderMode};
use wasm_bindgen::{prelude::*, JsCast};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen(inline_js = "
export function frames() {
    return new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)));
}
export function dpr() {
    return devicePixelRatio;
}
export function escape(canvas) {
    canvas.dispatchEvent(new KeyboardEvent('keydown', {key: 'Escape', bubbles: true, cancelable: true}));
}")]
extern "C" {
    fn escape(canvas: &web_sys::HtmlCanvasElement);
    fn frames() -> js_sys::Promise;
    fn dpr() -> f64;
}

/// The inline declarations a background can be set with.
fn inline_background(canvas: &web_sys::HtmlCanvasElement) -> Vec<(String, String)> {
    let style = canvas.style();
    [
        "background",
        "background-color",
        "background-image",
        "background-clip",
    ]
    .into_iter()
    .map(|name| {
        (
            style.get_property_value(name).unwrap(),
            style.get_property_priority(name),
        )
    })
    .collect()
}

async fn mounted(
    own: &str,
) -> (
    web_sys::HtmlCanvasElement,
    CanvasHandle,
    Vec<(String, String)>,
) {
    let document = mikui_web::utils::document();
    // In view: a modal covers the visible part of the canvas.
    let canvas: web_sys::HtmlCanvasElement = document
        .create_element("canvas")
        .unwrap()
        .dyn_into()
        .unwrap();
    canvas
        .set_attribute(
            "style",
            &format!("position:fixed;top:0;left:0;width:600px;height:400px;{own}"),
        )
        .unwrap();
    document.body().unwrap().append_child(&canvas).unwrap();
    let before = inline_background(&canvas);
    // Mounted with the dialog open, so the first frame has its scrim.
    let mut core = Mikui::new().child(
        // A sized dialog is the one with the blurred scrim.
        AlertDialog::new("Delete")
            .size(AlertDialogSize::Default)
            .title("Delete it?")
            .description("It cannot be undone.")
            .cancel_label("Cancel")
            .action_label("Continue"),
    );
    let ids: Vec<_> = core.tree().nodes().map(|node| node.id).collect();
    assert!(ids
        .into_iter()
        .any(|id| alert_dialog::open_alert_dialog(core.tree_mut(), id)));
    let handle = mount_with_render_mode(
        canvas.clone(),
        core,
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
    (canvas, handle, before)
}

#[wasm_bindgen_test(async)]
async fn an_open_modal_colours_the_element_and_closing_puts_its_background_back() {
    for own in [
        "",
        "background-color: rgb(1, 2, 3)",
        "background-color: rgb(1, 2, 3) !important; background-image: linear-gradient(red, blue)",
        "--under: rgb(4, 5, 6); background: var(--under) !important",
    ] {
        let (canvas, handle, before) = mounted(own).await;
        let open = |step: &str| {
            assert!(handle.debug_scrim_in_alpha(), "{own}: {step}");
            let style = canvas.style();
            assert_eq!(
                style.get_property_value("background-color").unwrap(),
                "rgb(0, 0, 0)",
                "{own}: {step}"
            );
            assert_eq!(style.get_property_priority("background-color"), "important");
            assert_eq!(
                style.get_property_value("background-image").unwrap(),
                "none"
            );
        };
        open("opened");
        // A redraw while open must not take the scrim's colour for the
        // element's own.
        handle.set_theme(WgpuTheme::dark());
        open("theme changed");

        // A resize configures the surface again, with the alpha mode kept.
        canvas.style().set_property("width", "500px").unwrap();
        for _ in 0..3 {
            wasm_bindgen_futures::JsFuture::from(frames())
                .await
                .unwrap();
        }
        assert_eq!(canvas.width(), (500.0 * dpr()).round() as u32, "{own}");
        open("resized");

        // A translucent surface draws through the direct path, an opaque one
        // through the readable attachment: the dialog stays open across both.
        let mut theme = WgpuTheme::light();
        theme.tokens.surface.a = 0.5;
        handle.set_theme(theme);
        assert_eq!(handle.active_render_mode(), CanvasRenderMode::Direct);
        open("direct");
        handle.set_theme(WgpuTheme::light());
        assert_eq!(handle.active_render_mode(), CanvasRenderMode::ReadableSrgb);
        open("readable");

        escape(&canvas);
        wasm_bindgen_futures::JsFuture::from(frames())
            .await
            .unwrap();
        assert!(!handle.debug_scrim_in_alpha(), "{own}: closed");
        assert_eq!(inline_background(&canvas), before, "{own}");
        canvas.remove();
    }
}
