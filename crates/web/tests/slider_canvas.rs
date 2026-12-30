#![cfg(all(target_arch = "wasm32", feature = "webgpu"))]
//! The canvas's range input over a painted thumb, which assistive technology
//! reads and changes.
use mikui_core::components::{slider, Button, Mikui, Slider};
use mikui_graphics::{WgpuRendererRegistry, WgpuTheme};
use mikui_web::document;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;
use web_sys::{HtmlCanvasElement, HtmlInputElement};

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
async fn a_thumbs_input_holds_the_value_and_a_small_change_moves_one_step() {
    let canvas: HtmlCanvasElement = document()
        .create_element("canvas")
        .unwrap()
        .dyn_into()
        .unwrap();
    canvas
        .style()
        .set_css_text("position:fixed;top:0;left:0;width:400px;height:240px");
    document().body().unwrap().append_child(&canvas).unwrap();
    // The end is off the step grid.
    let view = Slider::new().max(10.0).step(3.0).value(10.0);
    let handle = mikui_web::canvas::mount(
        canvas.clone(),
        Mikui::new().child(view),
        WgpuRendererRegistry::with_defaults(),
        WgpuTheme::default(),
        Box::new(mikui_text::BitmapTextSystem::new()),
        None,
        None,
        None,
    )
    .await
    .unwrap();
    let input: HtmlInputElement = document()
        .query_selector("input[data-mikui-canvas-slider]")
        .unwrap()
        .expect("the thumb's input")
        .dyn_into()
        .unwrap();
    let values = || {
        handle.inspect(|tree, _| {
            tree.nodes()
                .find_map(|node| slider::read(tree, node.id))
                .unwrap()
                .values
        })
    };
    assert_eq!(input.value(), "10");
    for (given, shown) in [("9.9", 9.0), ("9.1", 10.0)] {
        input.set_value(given);
        input
            .dispatch_event(&web_sys::Event::new("input").unwrap())
            .unwrap();
        assert_eq!(values(), [shown], "{given}");
        assert_eq!(input.value(), shown.to_string(), "{given}");
    }
    drop(handle);
    canvas.remove();
}

/// The keys and a screen reader follow the browser's focus, so it does not stay
/// on a thumb's input once the canvas has moved its own focus on.
#[wasm_bindgen_test]
async fn a_thumbs_input_gives_the_browsers_focus_back_when_the_canvas_moves_on() {
    let canvas: HtmlCanvasElement = document()
        .create_element("canvas")
        .unwrap()
        .dyn_into()
        .unwrap();
    canvas
        .style()
        .set_css_text("position:fixed;top:0;left:0;width:400px;height:240px");
    canvas.set_tab_index(0);
    document().body().unwrap().append_child(&canvas).unwrap();
    let handle = mikui_web::canvas::mount(
        canvas.clone(),
        Mikui::new()
            .child(Slider::new().max(10.0).value(4.0))
            .child(Button::new("Next").on_press(|| {})),
        WgpuRendererRegistry::with_defaults(),
        WgpuTheme::default(),
        Box::new(mikui_text::BitmapTextSystem::new()),
        None,
        None,
        None,
    )
    .await
    .unwrap();
    canvas.focus().unwrap();
    let active = document().active_element().unwrap();
    assert!(
        active.has_attribute("data-mikui-canvas-slider"),
        "the first stop is the thumb, through its input"
    );
    let init = web_sys::KeyboardEventInit::new();
    init.set_key("Tab");
    init.set_code("Tab");
    init.set_bubbles(true);
    init.set_cancelable(true);
    canvas
        .dispatch_event(
            &web_sys::KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &init).unwrap(),
        )
        .unwrap();
    assert_eq!(handle.debug_focused_control(), "Button: Next");
    assert_eq!(
        document().active_element().as_ref(),
        Some(canvas.as_ref()),
        "the thumb's input still has the browser's focus"
    );
    drop(handle);
    canvas.remove();
}
