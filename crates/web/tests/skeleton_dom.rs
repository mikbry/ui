#![cfg(target_arch = "wasm32")]
//! The DOM Skeleton's pulse comes from the generated rules of the stylesheet.
use std::cell::RefCell;
use std::rc::Rc;

use mikui_core::animation::set_reduced_motion;
use mikui_core::components::{Mikui, Skeleton, View};
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use wasm_bindgen::prelude::*;
use wasm_bindgen_test::*;
use web_sys::Element;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen(inline_js = "export function computed(element, property) {
    return getComputedStyle(element).getPropertyValue(property);
}
export function opacityAt(element, millis) {
    const [pulse] = element.getAnimations();
    pulse.pause();
    pulse.currentTime = millis;
    return Number(getComputedStyle(element).opacity);
}
export function mediaOfAnimation(name) {
    const found = [];
    const walk = (rules, media) => {
        for (const rule of rules) {
            if (rule.style?.animationName === name) found.push(media);
            if (rule.cssRules) walk(rule.cssRules, rule.media?.mediaText ?? media);
        }
    };
    for (const sheet of document.styleSheets) walk(sheet.cssRules, '');
    return found.join(';');
}")]
extern "C" {
    fn computed(element: &Element, property: &str) -> String;
    #[wasm_bindgen(js_name=opacityAt)]
    fn opacity_at(element: &Element, millis: f64) -> f64;
    #[wasm_bindgen(js_name=mediaOfAnimation)]
    fn media_of_animation(name: &str) -> String;
}

#[wasm_bindgen_test]
fn the_pulse_runs_stops_for_reduced_motion_and_keeps_an_opacity_class() {
    let doc = &document();
    let style = doc.create_element("style").unwrap();
    style.set_text_content(Some(&format!(
        "@layer mikui-defaults {{ .opacity-40 {{ opacity: 0.4 }} }}\n{}",
        mikui_web::DEFAULT_COMPONENT_CSS
    )));
    doc.head().unwrap().append_child(&style).unwrap();
    let (tree, _) = Mikui::new()
        .child(Skeleton::new().class("opacity-40"))
        .into_parts();
    let owner = Rc::new(RefCell::new(tree));
    let root = render_tree(
        &owner.borrow(),
        doc,
        &WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )
    .unwrap();
    doc.body().unwrap().append_child(&root).unwrap();
    let skeleton = root.query_selector(".skeleton").unwrap().unwrap();

    // One of the two switches is the system's, which a test cannot change:
    // the rule is under its media query.
    assert_eq!(
        media_of_animation("mikui-skeleton"),
        "(prefers-reduced-motion: no-preference)"
    );
    let system_reduced = web_sys::window()
        .unwrap()
        .match_media("(prefers-reduced-motion: reduce)")
        .unwrap()
        .unwrap()
        .matches();
    assert!(!system_reduced, "run without a reduced-motion preference");
    for (property, value) in [
        ("animation-name", "mikui-skeleton"),
        ("animation-duration", "2s"),
        ("animation-timing-function", "cubic-bezier(0.4, 0, 0.6, 1)"),
        ("animation-iteration-count", "infinite"),
    ] {
        assert_eq!(computed(&skeleton, property), value, "{property}");
    }
    // The class's own opacity at both ends, the measured one in the middle.
    for (millis, opacity) in [(0., 0.4), (1000., 0.5), (2000., 0.4)] {
        assert!(
            (opacity_at(&skeleton, millis) - opacity).abs() < 1e-3,
            "at {millis}"
        );
    }

    set_reduced_motion(true);
    let stopped = (
        computed(&skeleton, "animation-name"),
        computed(&skeleton, "opacity"),
    );
    set_reduced_motion(false);
    let resumed = computed(&skeleton, "animation-name");
    root.remove();
    style.remove();
    assert_eq!(stopped, ("none".to_string(), "0.4".to_string()));
    assert_eq!(resumed, "mikui-skeleton");
}

#[wasm_bindgen_test]
fn the_pulse_multiplies_with_the_opacity_of_the_node() {
    let doc = &document();
    let style = doc.create_element("style").unwrap();
    style.set_text_content(Some(mikui_web::DEFAULT_COMPONENT_CSS));
    doc.head().unwrap().append_child(&style).unwrap();
    let (mut tree, _) = Mikui::new()
        .child(Skeleton::new())
        .child(Skeleton::new())
        .child(View::new().child(Skeleton::new()))
        .into_parts();
    let ids = tree.get(tree.root()).unwrap().children.clone();
    // Hidden, half, and in a half container, whose own opacity comes on top.
    for (id, opacity) in ids.into_iter().zip([0., 0.5, 0.5]) {
        assert!(tree.set_opacity(id, opacity));
    }
    let owner = Rc::new(RefCell::new(tree));
    let root = render_tree(
        &owner.borrow(),
        doc,
        &WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )
    .unwrap();
    doc.body().unwrap().append_child(&root).unwrap();
    let found = root.query_selector_all(".skeleton").unwrap();
    let shown: Vec<_> = (0..found.length())
        .map(|i| {
            let skeleton: Element = found.item(i).unwrap().unchecked_into();
            [0., 1000.].map(|millis| opacity_at(&skeleton, millis))
        })
        .collect();
    root.remove();
    style.remove();
    assert_eq!(shown, [[0., 0.], [0.5, 0.25], [1., 0.5]]);
}
