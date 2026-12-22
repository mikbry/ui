#![cfg(all(target_arch = "wasm32", feature = "webgpu"))]

use mikui_core::components::{Button, HoverCard, Mikui};
use mikui_graphics::{WgpuRendererRegistry, WgpuTheme};
use mikui_web::utils::document;
use std::time::Duration;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use wasm_bindgen_test::*;
use web_sys::{Element, HtmlCanvasElement, PointerEvent};

wasm_bindgen_test_configure!(run_in_browser);

fn proxy(href: &str) -> Option<Element> {
    document()
        .query_selector(&format!("a[data-mikui-canvas-link][href='{href}']"))
        .unwrap()
        .filter(|link| link.get_bounding_client_rect().width() > 0.)
}

fn boundary(link: &Element, kind: &str) {
    link.dispatch_event(&PointerEvent::new(kind).unwrap())
        .unwrap();
}

async fn settle() {
    JsFuture::from(js_sys::Promise::new(&mut |resolve, _| {
        web_sys::window()
            .unwrap()
            .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, 120)
            .unwrap();
    }))
    .await
    .unwrap();
}

#[wasm_bindgen_test]
async fn link_proxies_open_and_hold_nested_timed_panels_without_a_canvas_cursor() {
    let canvas: HtmlCanvasElement = document()
        .create_element("canvas")
        .unwrap()
        .dyn_into()
        .unwrap();
    canvas.style().set_css_text("width:800px;height:520px");
    document().body().unwrap().append_child(&canvas).unwrap();
    let preview = |name, href| {
        HoverCard::with_trigger(Button::new(name).link(href))
            .open_delay(Duration::from_millis(5))
            .close_delay(Duration::from_millis(40))
    };
    let core = Mikui::new().child(
        preview("Profile", "/profile")
            .child(preview("More", "/more").child(Button::new("Details").link("/details"))),
    );
    let handle = mikui_web::canvas::mount(
        canvas.clone(),
        core,
        WgpuRendererRegistry::with_defaults(),
        WgpuTheme::default(),
        Box::new(mikui_text::BitmapTextSystem::new()),
        None,
        None,
        None,
    )
    .await
    .unwrap();
    let profile = proxy("/profile").expect("visible trigger");
    assert!(proxy("/more").is_none());
    boundary(&profile, "pointerenter");
    settle().await;
    let more = proxy("/more").expect("open outer panel");
    boundary(&profile, "pointerleave");
    boundary(&more, "pointerenter");
    settle().await;
    let details = proxy("/details").expect("open nested panel");
    boundary(&more, "pointerleave");
    boundary(&details, "pointerenter");
    settle().await;
    assert!(proxy("/details").is_some());
    boundary(&details, "pointerleave");
    settle().await;
    assert!(proxy("/more").is_none());
    assert!(proxy("/details").is_none());
    drop(handle);
    canvas.remove();
}
