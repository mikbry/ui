#![cfg(all(target_arch = "wasm32", feature = "webgpu"))]
//! A canvas Skeleton shows the pulse at the time its host sets.
use mikui_core::animation::set_reduced_motion;
use mikui_core::components::{Mikui, Skeleton};
use mikui_graphics::{types::Color, WgpuRendererRegistry, WgpuTheme};
use mikui_web::document;
use wasm_bindgen::{prelude::*, JsCast};
use wasm_bindgen_test::*;
use web_sys::HtmlCanvasElement;

wasm_bindgen_test_configure!(run_in_browser);

// Read in the task that painted, while the frame is still current.
#[wasm_bindgen(inline_js = "export function redAt(canvas, x, y) {
    const copy = document.createElement('canvas');
    copy.width = canvas.width; copy.height = canvas.height;
    const context = copy.getContext('2d');
    context.drawImage(canvas, 0, 0);
    const scale = canvas.width / canvas.clientWidth;
    return context.getImageData(x * scale, y * scale, 1, 1).data[0];
}")]
extern "C" {
    #[wasm_bindgen(js_name=redAt)]
    fn red_at(canvas: &HtmlCanvasElement, x: f64, y: f64) -> u8;
}

#[wasm_bindgen_test]
async fn opacity_follows_the_set_time_and_is_still_without_one() {
    let canvas: HtmlCanvasElement = document()
        .create_element("canvas")
        .unwrap()
        .dyn_into()
        .unwrap();
    canvas
        .style()
        .set_css_text("position:fixed;top:0;left:0;width:200px;height:100px");
    document().body().unwrap().append_child(&canvas).unwrap();
    // Black on white: the pixel is 255 times what the pulse lets through.
    let mut theme = WgpuTheme::light();
    theme.tokens.surface = Color::rgb(1., 1., 1.);
    theme.tokens.muted = Color::rgb(0., 0., 0.);
    let handle = mikui_web::canvas::mount(
        canvas.clone(),
        Mikui::new().child(Skeleton::new().width(200.).height(100.)),
        WgpuRendererRegistry::with_defaults(),
        theme,
        Box::new(mikui_text::BitmapTextSystem::new()),
        None,
        None,
        None,
    )
    .await
    .unwrap();
    let pixel = |seconds| {
        handle.set_animation_time(seconds);
        red_at(&canvas, 100., 50.)
    };
    // CSS opacity 1, 0.75, 0.5, 0.75 and 1, then an uneven time: the curve
    // at 0.3 of the first half is 0.1872, so the opacity is 0.9064.
    let expected = [
        (Some(0.), 0.),
        (Some(0.5), 63.75),
        (Some(1.), 127.5),
        (Some(1.5), 63.75),
        (Some(2.), 0.),
        (Some(0.3), 23.9),
        (Some(1.), 127.5),
        (None, 0.),
    ];
    let shown: Vec<u8> = expected.iter().map(|&(time, _)| pixel(time)).collect();
    set_reduced_motion(true);
    let reduced = pixel(Some(1.));
    set_reduced_motion(false);
    drop(handle);
    canvas.remove();
    for (&shown, (time, expected)) in shown.iter().zip(expected) {
        assert!(
            (f64::from(shown) - expected).abs() <= 2.,
            "{time:?}: {shown}, expected {expected}"
        );
    }
    assert_eq!(reduced, 0);
}
