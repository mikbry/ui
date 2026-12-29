#![cfg(all(target_arch = "wasm32", feature = "webgpu"))]
//! The canvas says which script has no font, once.

use mikui_core::components::{Mikui, Text, View};
use mikui_graphics::{WgpuRendererRegistry, WgpuTheme};
use mikui_web::utils::document;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;
use web_sys::HtmlCanvasElement;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
async fn two_japanese_texts_give_one_warning() {
    let warnings = js_sys::Function::new_no_args(
        "const seen = []; const warn = console.warn; \
         console.warn = (...args) => { seen.push(args.join(' ')); warn(...args); }; \
         return seen;",
    )
    .call0(&wasm_bindgen::JsValue::UNDEFINED)
    .unwrap()
    .unchecked_into::<js_sys::Array>();

    let canvas: HtmlCanvasElement = document()
        .create_element("canvas")
        .unwrap()
        .unchecked_into();
    canvas.style().set_css_text("width:400px;height:200px");
    document().body().unwrap().append_child(&canvas).unwrap();
    let core = Mikui::new().child(
        View::new()
            .child(Text::new("こんにちは"))
            .child(Text::new("さようなら")),
    );
    let fonts = mikui_graphics::default_fonts();
    let _handle = mikui_web::canvas::mount(
        canvas.clone(),
        core,
        WgpuRendererRegistry::with_defaults(),
        WgpuTheme::default(),
        Box::new(fonts.text_system),
        Some(fonts.regular),
        Some(fonts.bold),
        Some(fonts.medium),
    )
    .await
    .expect("a canvas without a font for the text is still mounted");

    let ours: Vec<String> = warnings
        .iter()
        .filter_map(|warning| warning.as_string())
        .filter(|warning| warning.contains("no font for"))
        .collect();
    canvas.remove();
    assert_eq!(ours.len(), 1, "{ours:?}");
    assert!(ours[0].contains("Japanese kana"), "{ours:?}");
    assert!(ours[0].contains("register_sfnt_face"), "{ours:?}");
}
