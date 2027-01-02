#![cfg(target_arch = "wasm32")]
//! What turns in the Web renderer's `Spinner`, and about which point.

use std::{cell::RefCell, rc::Rc};

use mikui_core::components::{Mikui, Spinner};
use mikui_web::render::{render_tree, WebRendererRegistry};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_test::*;
use web_sys::Element;

wasm_bindgen_test_configure!(run_in_browser);

fn computed(element: &Element, property: &str) -> String {
    web_sys::window()
        .unwrap()
        .get_computed_style(element)
        .unwrap()
        .unwrap()
        .get_property_value(property)
        .unwrap()
}

fn call(target: &JsValue, method: &str) -> JsValue {
    js_sys::Reflect::get(target, &method.into())
        .unwrap()
        .unchecked_into::<js_sys::Function>()
        .call0(target)
        .unwrap()
}

/// Mount `spinner` and return its svg.
fn mount(spinner: Spinner) -> (Element, Element, Element) {
    let document = web_sys::window().unwrap().document().unwrap();
    let style = document.create_element("style").unwrap();
    style.set_text_content(Some(mikui_web::DEFAULT_COMPONENT_CSS));
    document.head().unwrap().append_child(&style).unwrap();
    let (tree, _) = Mikui::new().child(spinner).into_parts();
    let owner = Rc::new(RefCell::new(tree));
    let mounted = render_tree(
        &owner.borrow(),
        &document,
        &WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )
    .unwrap();
    document.body().unwrap().append_child(&mounted).unwrap();
    let svg = mounted.query_selector("svg[role=status]").unwrap().unwrap();
    (svg, mounted, style)
}

/// One stroke in `view_box`.
fn glyph(view_box: &str, d: &str) -> mikui_runtime::IconDocument {
    mikui_svg::parse_svg(&format!(
        r#"<svg viewBox="{view_box}" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="{d}"/></svg>"#
    ))
    .unwrap()
    .into()
}

/// The box of `part` as left, top, right and bottom from the middle of `svg`,
/// with its animation stopped at `ms`.
fn stopped(svg: &Element, part: &Element, ms: f64) -> [f64; 4] {
    let animation = js_sys::Array::from(&call(part, "getAnimations")).get(0);
    call(&animation, "pause");
    js_sys::Reflect::set(&animation, &"currentTime".into(), &ms.into()).unwrap();
    let middle = svg.get_bounding_client_rect();
    let x = middle.left() + middle.width() / 2.0;
    let y = middle.top() + middle.height() / 2.0;
    let r = part.get_bounding_client_rect();
    [r.left() - x, r.top() - y, r.right() - x, r.bottom() - y]
}

/// The box at an eighth of the turn is the box around the corners of the still
/// one, turned by 45 degrees about the middle of the svg.
fn assert_turns_about_the_middle(svg: &Element, part: &Element) {
    use mikui_style::measured::shadcn_nova::spinner::ROOT_ANGLE;

    assert_eq!(computed(part, "animation-name"), "mikui-spinner");
    let [left, top, right, bottom] = stopped(svg, part, 0.0);
    let eighth = ROOT_ANGLE.duration.as_secs_f64() * 1000.0 / 8.0;
    let turned = stopped(svg, part, eighth);
    let (sin, cos) = std::f64::consts::FRAC_PI_4.sin_cos();
    let corners = [(left, top), (right, top), (left, bottom), (right, bottom)]
        .map(|(x, y)| (x * cos - y * sin, x * sin + y * cos));
    let xs = corners.map(|c| c.0);
    let ys = corners.map(|c| c.1);
    let low = |v: [f64; 4]| v.into_iter().fold(f64::MAX, f64::min);
    let high = |v: [f64; 4]| v.into_iter().fold(f64::MIN, f64::max);
    let expected = [low(xs), low(ys), high(xs), high(ys)];
    assert!(
        turned
            .iter()
            .zip(expected)
            .all(|(a, b)| (a - b).abs() < 0.05),
        "still {:?}, turned {turned:?}, expected {expected:?}, origin {} in {}",
        [left, top, right, bottom],
        computed(part, "transform-origin"),
        computed(part, "transform-box"),
    );
}

// Without motion there is no animation to stop.
fn motion() -> bool {
    !web_sys::window()
        .unwrap()
        .match_media("(prefers-reduced-motion: reduce)")
        .unwrap()
        .unwrap()
        .matches()
}

#[wasm_bindgen_test]
fn the_arc_turns_about_the_middle() {
    assert!(motion());
    let (svg, mounted, style) = mount(Spinner::new());
    assert!(svg.query_selector("g").unwrap().is_none());
    assert_turns_about_the_middle(&svg, &svg.first_element_child().unwrap());
    mounted.remove();
    style.remove();
}

#[wasm_bindgen_test]
fn a_glyph_turns_as_one_group_about_the_middle_of_its_view_box() {
    assert!(motion());
    // The same ink, off the middle, in a frame at zero and in one that is not.
    for (view_box, d) in [("0 0 24 24", "M14 3h5"), ("12 -6 24 24", "M26 -3h5")] {
        let (svg, mounted, style) = mount(Spinner::new().icon(glyph(view_box, d)));
        assert_eq!(svg.child_element_count(), 1);
        let group = svg.first_element_child().unwrap();
        assert_eq!(group.local_name(), "g");
        assert_eq!(group.child_element_count(), 1);
        assert_eq!(svg.get_attribute("aria-label").as_deref(), Some("Loading"));
        assert!(!svg.has_attribute("aria-hidden"));
        // The turning glyph is not cut at the corners of the still svg.
        assert_eq!(computed(&svg, "overflow"), "visible");
        // At rest the ink is at (2..7, -9) units from the middle, at 16px for 24.
        for (a, b) in stopped(&svg, &group, 0.0)
            .into_iter()
            .zip([2.0, -9.0, 7.0, -9.0])
        {
            assert!((a - b * 2.0 / 3.0).abs() < 0.05, "{view_box}: {a} {b}");
        }
        assert_turns_about_the_middle(&svg, &group);
        mounted.remove();
        style.remove();
    }
}
