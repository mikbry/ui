#![cfg(target_arch = "wasm32")]

use mikui_core::components::{MessageScroller, RangeSlider, View};
use mikui_runtime::Direction;
use mikui_web::utils::document;
use wasm_bindgen::{prelude::*, JsCast};
use wasm_bindgen_test::*;
use web_sys::{Element, HtmlElement, KeyboardEvent, KeyboardEventInit};

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen(inline_js = "export function range_pointer(element, type, x, y) {
    element.dispatchEvent(new PointerEvent(type, {bubbles:true, cancelable:true,
        pointerId:1, pointerType:'mouse', isPrimary:true, button:0,
        buttons:type==='pointerup'?0:1, clientX:x, clientY:y}));
}")]
extern "C" {
    fn range_pointer(element: &Element, kind: &str, x: f32, y: f32);
}

fn rtl_range() -> View {
    View::new()
        .class("w-80")
        .direction(Direction::Rtl)
        .child(RangeSlider::new("Price", [0., 0.]))
}

fn key(target: &Element, key: &str) {
    let init = KeyboardEventInit::new();
    init.set_key(key);
    init.set_bubbles(true);
    init.set_cancelable(true);
    target
        .dispatch_event(
            &KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &init).unwrap(),
        )
        .unwrap();
}

fn center(element: &Element) -> [f32; 2] {
    let rect = element.get_bounding_client_rect();
    [
        (rect.x() + rect.width() * 0.5) as f32,
        (rect.y() + rect.height() * 0.5) as f32,
    ]
}

/// The thumb around an input.
fn parent(input: &Element) -> Element {
    input.parent_element().unwrap()
}

fn drag_left(element: &Element, handle: &Element, [x, y]: [f32; 2]) {
    range_pointer(handle, "pointerdown", x, y);
    range_pointer(element, "pointermove", x - 100., y);
    range_pointer(element, "pointerup", x - 100., y);
}

#[wasm_bindgen_test]
fn dom_range_uses_inherited_rtl_for_pointer_and_keyboard() {
    let doc = document();
    let host = doc.create_element("div").unwrap();
    host.set_id("app");
    host.set_class_name("range-rtl-fixture");
    host.set_attribute("style", "width:320px").unwrap();
    doc.body().unwrap().append_child(&host).unwrap();
    // The test host loads no Tailwind bundle. Supply the layout utilities
    // used by the RangeSlider recipe so pointer coordinates match its paint.
    let style = doc.create_element("style").unwrap();
    style.set_text_content(Some(concat!(
        ".range-rtl-fixture .flex{display:flex}",
        ".range-rtl-fixture .flex-col{flex-direction:column}",
        ".range-rtl-fixture .items-center{align-items:center}",
        ".range-rtl-fixture .w-full{width:100%}",
    )));
    // The parts have their sizes from the bundled stylesheet.
    let bundled = doc.create_element("style").unwrap();
    bundled.set_text_content(Some(include_str!("../styles.css")));
    doc.head().unwrap().append_child(&bundled).unwrap();
    doc.head().unwrap().append_child(&style).unwrap();
    let app = mikui_web::prelude::Mikui::new().unwrap();
    host.remove_attribute("id").unwrap();
    let mount = app.child(rtl_range()).mount().unwrap();
    let control = mount
        .root()
        .query_selector(".slider-control")
        .unwrap()
        .unwrap();
    // The thumbs' inputs, beside the track.
    let thumb = |label| -> HtmlElement {
        control
            .query_selector(&format!("[aria-label='Price {label}']"))
            .unwrap()
            .unwrap()
            .dyn_into()
            .unwrap()
    };
    let minimum = thumb("minimum");
    let maximum = thumb("maximum");
    let values = || {
        [&minimum, &maximum].map(|thumb| {
            thumb
                .get_attribute("aria-valuenow")
                .unwrap()
                .parse::<i32>()
                .unwrap()
        })
    };
    let start = center(&parent(&minimum));
    // Both at the minimum, so one over the other at the right end.
    assert_eq!(start, center(&parent(&maximum)));
    assert!(start[0] > center(&control)[0]);
    // The upper one leaves; the lower one stays.
    drag_left(&control, &parent(&maximum), start);
    let [lower, upper] = values();
    assert_eq!(lower, 0);
    assert!((20..50).contains(&upper));
    assert_eq!(
        doc.active_element().unwrap(),
        Element::from(maximum.clone())
    );
    maximum.focus().unwrap();
    key(&maximum, "End");
    assert_eq!(values(), [0, 100]);
    drag_left(&control, &parent(&minimum), center(&parent(&minimum)));
    let [lower, upper] = values();
    assert!((20..50).contains(&lower));
    assert_eq!(upper, 100);
    key(&minimum, "ArrowLeft");
    assert_eq!(values(), [lower + 1, 100]);
    key(&minimum, "ArrowRight");
    assert_eq!(values(), [lower, 100]);
    key(&minimum, "ArrowUp");
    assert_eq!(values(), [lower + 1, 100]);
    drop(mount);
    bundled.remove();
    style.remove();
    host.remove();
}

#[wasm_bindgen_test]
fn dom_range_retains_fractional_track_width() {
    let doc = document();
    let host = doc.create_element("div").unwrap();
    host.set_id("app");
    host.set_attribute("style", "position:absolute;left:0;width:320px")
        .unwrap();
    doc.body().unwrap().append_child(&host).unwrap();
    let app = mikui_web::prelude::Mikui::new().unwrap();
    host.remove_attribute("id").unwrap();
    let mount = app
        .child(RangeSlider::new("Price", [0., 10000.]).max(10000.))
        .mount()
        .unwrap();
    let control = mount
        .root()
        .query_selector(".slider-control")
        .unwrap()
        .unwrap();
    let style = doc.create_element("style").unwrap();
    style.set_text_content(Some(concat!(
        ".slider-control{width:80.25px!important;height:24px;position:relative}",
        ".slider-thumb{width:12px;height:12px}",
    )));
    host.append_child(&style).unwrap();
    let rect = control.get_bounding_client_rect();
    assert_eq!(rect.width(), 80.25);
    let x = (rect.left() + 35.) as f32;
    let y = (rect.top() + 12.) as f32;
    range_pointer(&control, "pointerdown", x, y);
    range_pointer(&control, "pointerup", x, y);
    let thumb = control
        .query_selector("[aria-label='Price minimum']")
        .unwrap()
        .unwrap();
    // A 12px thumb travels 68.25px. (35 - 6) / 68.25 * 10000.
    assert_eq!(
        thumb.get_attribute("aria-valuenow").as_deref(),
        Some("4249")
    );
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn wide_peek_leaves_space_for_its_readout_and_rail() {
    let doc = document();
    let host = doc.create_element("div").unwrap();
    host.set_id("app");
    host.set_class_name("wide-peek");
    host.set_attribute("style", "width:230px").unwrap();
    doc.body().unwrap().append_child(&host).unwrap();
    let app = mikui_web::prelude::Mikui::new().unwrap();
    host.remove_attribute("id").unwrap();
    let mount = app
        .child(
            MessageScroller::new("Chat", "Context")
                .scripted_chat("Reset", "Done", false, 35)
                .exchange("one", "Question", "Answer")
                .previous_context("Peek", 64, 1_000_000, 999_999),
        )
        .mount()
        .unwrap();
    // Mirror the viewer's layout utilities in this standalone wasm test.
    let style = doc.create_element("style").unwrap();
    style.set_text_content(Some(concat!(
        ".wide-peek .flex{display:flex}.wide-peek .gap-2{gap:8px}",
        ".wide-peek .flex-col{flex-direction:column}.wide-peek .w-full{width:100%}",
        ".wide-peek .w-28{width:112px}.wide-peek .h-4{height:16px}",
        ".wide-peek .shrink-0{flex-shrink:0}.wide-peek .text-xs{font-size:12px}",
    )));
    host.append_child(&style).unwrap();
    let track = mount
        .root()
        .query_selector("[data-slot=slider-track]")
        .unwrap()
        .unwrap();
    let text = track
        .previous_element_sibling()
        .unwrap()
        .first_element_child()
        .unwrap();
    assert_eq!(text.text_content().as_deref(), Some("999999px"));
    let rail = track.get_bounding_client_rect();
    let label = text.get_bounding_client_rect();
    assert!(label.bottom() <= rail.top() && label.right() <= rail.right());
    assert_eq!(rail.width(), 112.);
    let send = mount
        .root()
        .query_selector("[data-slot=message-scroller-send]")
        .unwrap()
        .unwrap();
    let bounds = send.get_bounding_client_rect();
    assert!(
        bounds.left() >= rail.right() && bounds.right() <= host.get_bounding_client_rect().right()
    );
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn scaled_dom_peek_uses_layout_pixels_for_the_thumb_inset() {
    let doc = document();
    let host = doc.create_element("div").unwrap();
    host.set_id("app");
    host.set_attribute(
        "style",
        "width:320px;transform:scale(0.5);transform-origin:top left",
    )
    .unwrap();
    doc.body().unwrap().append_child(&host).unwrap();
    let app = mikui_web::prelude::Mikui::new().unwrap();
    host.remove_attribute("id").unwrap();
    let mount = app
        .child(
            MessageScroller::new("Chat", "Change how much context appears")
                .scripted_chat("Reset", "Done", false, 35)
                .exchange("one", "Question", "Answer")
                .previous_context("Previous context peek", 64, 128, 64),
        )
        .mount()
        .unwrap();
    let track = mount
        .root()
        .query_selector("[data-slot=slider-track]")
        .unwrap()
        .unwrap();
    let track = track.dyn_into::<HtmlElement>().unwrap();
    // Keep the fixture dimensions stable when a live projection updates
    // the track's inline geometry between pointerdown and pointerup.
    host.set_class_name("scaled-peek");
    let style = doc.create_element("style").unwrap();
    style.set_text_content(Some(
        ".scaled-peek [data-slot=slider-track]{width:80px!important;height:16px;flex:none!important}",
    ));
    host.append_child(&style).unwrap();
    let rect = track.get_bounding_client_rect();
    assert_eq!(track.offset_width(), 80);
    assert_eq!(rect.width(), 40.);
    let thumb = track.query_selector("[role=slider]").unwrap().unwrap();
    let x = (rect.left() + 8.).round() as f32;
    let y = (rect.top() + rect.height() / 2.) as f32;
    range_pointer(&track, "pointerdown", x, y);
    assert_eq!(track.offset_width(), 80);
    range_pointer(&track, "pointerup", x, y);
    let value = thumb
        .get_attribute("aria-valuenow")
        .unwrap()
        .parse::<i32>()
        .unwrap();
    // Eight viewport pixels are sixteen layout pixels. The first eight
    // layout pixels account for the thumb radius and the rest set the value.
    assert!((71..=73).contains(&value), "unexpected peek value {value}");
    drop(mount);
    host.remove();
}

#[cfg(feature = "webgpu")]
#[wasm_bindgen_test(async)]
async fn webgpu_range_uses_inherited_rtl_for_pointer_and_keyboard() {
    use mikui_core::components::Mikui;
    use mikui_graphics::{WgpuRendererRegistry, WgpuTheme};
    use mikui_runtime::view_geometry::ElementAttributes;
    use web_sys::HtmlCanvasElement;

    let doc = document();
    let canvas: HtmlCanvasElement = doc.create_element("canvas").unwrap().dyn_into().unwrap();
    canvas
        .set_attribute("style", "width:420px;height:120px;display:block")
        .unwrap();
    doc.body().unwrap().append_child(&canvas).unwrap();
    let handle = mikui_web::canvas::mount(
        canvas.clone(),
        Mikui::new().child(rtl_range()),
        WgpuRendererRegistry::with_defaults(),
        WgpuTheme::default(),
        Box::new(mikui_text::BitmapTextSystem::new()),
        None,
        None,
        None,
    )
    .await
    .unwrap();
    let read = || {
        handle.inspect(|tree, layouts| {
            ["Price minimum", "Price maximum"].map(|label| {
                let (id, value) = tree
                    .nodes()
                    .find_map(|node| {
                        let attrs = &tree.presentation::<ElementAttributes>(node.id)?.0;
                        if attrs
                            .iter()
                            .any(|(name, value)| *name == "aria-label" && value == label)
                        {
                            let (_, value) =
                                attrs.iter().find(|(name, _)| *name == "aria-valuenow")?;
                            Some((node.id, value.parse::<i32>().unwrap()))
                        } else {
                            None
                        }
                    })
                    .unwrap();
                let point = layouts
                    .iter()
                    .find(|layout| layout.node == id)
                    .unwrap()
                    .rect
                    .center();
                let viewport = canvas.get_bounding_client_rect();
                (
                    value,
                    [
                        point.x + viewport.left() as f32,
                        point.y + viewport.top() as f32,
                    ],
                )
            })
        })
    };
    let values = || read().map(|(value, _)| value);
    let [(_, start), (_, upper)] = read();
    // Both at the minimum, so one over the other at the right end.
    assert_eq!(start, upper);
    let middle = handle.inspect(|tree, layouts| {
        layouts
            .iter()
            .find(|layout| {
                tree.get(layout.node)
                    .is_some_and(|node| node.class.raw().contains("slider-control"))
            })
            .unwrap()
            .rect
            .center()
            .x
    });
    assert!(start[0] > middle + canvas.get_bounding_client_rect().left() as f32);
    // The upper one leaves; the lower one stays.
    drag_left(&canvas, &canvas, start);
    let [lower, upper] = values();
    assert_eq!(lower, 0);
    assert!((20..50).contains(&upper));
    assert_eq!(handle.debug_focused_control(), "slider: Price maximum");
    key(&canvas, "End");
    assert_eq!(values(), [0, 100]);
    drag_left(&canvas, &canvas, read()[0].1);
    let [lower, upper] = values();
    assert!((20..50).contains(&lower));
    assert_eq!(upper, 100);
    assert_eq!(handle.debug_focused_control(), "slider: Price minimum");
    key(&canvas, "Tab");
    assert_eq!(handle.debug_focused_control(), "slider: Price maximum");
    // Right to left: Right goes down.
    key(&canvas, "ArrowRight");
    assert_eq!(values(), [lower, 99]);
    key(&canvas, "ArrowLeft");
    assert_eq!(values(), [lower, 100]);
    drag_left(&canvas, &canvas, read()[0].1);
    let [lower, _] = values();
    key(&canvas, "ArrowLeft");
    assert_eq!(values(), [lower + 1, 100]);
    key(&canvas, "ArrowRight");
    assert_eq!(values(), [lower, 100]);
    key(&canvas, "ArrowUp");
    assert_eq!(values(), [lower + 1, 100]);
    canvas.remove();
}
