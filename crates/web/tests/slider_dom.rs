#![cfg(target_arch = "wasm32")]
//! The Slider's elements in a browser: what no parity script drives.

use mikui_core::components::{
    slider::{self, SliderPart},
    Component, ControlledProgress, Field, FieldOrientation, Progress, RangeSlider, Slider,
    SliderOrientation, View,
};
use mikui_runtime::{Direction, NodeId};
use mikui_web::{utils::document, DomMount};
use wasm_bindgen::{prelude::*, JsCast};
use wasm_bindgen_test::*;
use web_sys::{Element, HtmlElement, HtmlInputElement};

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen(
    inline_js = "export function slider_pointer(element, type, x, y, pointerType) {
    element.dispatchEvent(new PointerEvent(type, {bubbles:true, cancelable:true,
        pointerId:7, pointerType, isPrimary:true, button:0,
        buttons:type==='pointerup'?0:1, clientX:x, clientY:y}));
}
export function slider_key(element, key, shiftKey) {
    element.dispatchEvent(new KeyboardEvent('keydown', {key, shiftKey, bubbles:true, cancelable:true}));
}"
)]
extern "C" {
    fn slider_pointer(element: &Element, kind: &str, x: f64, y: f64, pointer_type: &str);
    fn slider_key(element: &Element, key: &str, shift: bool);
}

/// A mounted view with the bundled stylesheet, removed when dropped.
struct Page {
    mount: Option<DomMount>,
    host: Element,
    style: Element,
}

impl Drop for Page {
    fn drop(&mut self) {
        drop(self.mount.take());
        self.host.remove();
        self.style.remove();
    }
}

impl Page {
    fn new(view: impl Component + 'static) -> Self {
        Self::styled(
            view,
            concat!(
                include_str!("../styles.css"),
                ".w-full{width:100%}",
                ".slider-control[data-orientation=vertical]{height:200px}",
            ),
        )
    }

    /// With `css` as the page's only stylesheet.
    fn styled(view: impl Component + 'static, css: &str) -> Self {
        Self::of(mikui_core::components::Mikui::new().child(view), css)
    }

    /// Mount a tree that the test has already changed.
    fn of(core: mikui_core::components::Mikui, css: &str) -> Self {
        let doc = document();
        let host = doc.create_element("div").unwrap();
        host.set_id("app");
        host.set_attribute("style", "width:320px;height:240px")
            .unwrap();
        let style = doc.create_element("style").unwrap();
        style.set_text_content(Some(css));
        doc.head().unwrap().append_child(&style).unwrap();
        doc.body().unwrap().append_child(&host).unwrap();
        let app = mikui_web::prelude::Mikui::from_core(core).unwrap();
        host.remove_attribute("id").unwrap();
        let mount = app.mount().unwrap();
        Self {
            mount: Some(mount),
            host,
            style,
        }
    }

    fn mount(&self) -> &DomMount {
        self.mount.as_ref().unwrap()
    }

    fn all(&self, selector: &str) -> Vec<Element> {
        let found = self.mount().root().query_selector_all(selector).unwrap();
        (0..found.length())
            .map(|i| found.item(i).unwrap().unchecked_into())
            .collect()
    }

    fn one(&self, selector: &str) -> Element {
        let mut found = self.all(selector);
        assert_eq!(found.len(), 1, "{selector}");
        found.remove(0)
    }

    fn inputs(&self) -> Vec<HtmlInputElement> {
        self.all(".slider-thumb > input")
            .into_iter()
            .map(|input| input.unchecked_into())
            .collect()
    }

    fn values(&self) -> Vec<String> {
        self.inputs().iter().map(|input| input.value()).collect()
    }

    /// The node the slider's component lowered to.
    fn top(&self) -> NodeId {
        let tree = self.mount().tree();
        let top = tree.get(tree.root()).unwrap().children[0];
        top
    }

    fn thumbs(&self) -> Vec<NodeId> {
        let tree = self.mount().tree();
        let root = tree
            .nodes()
            .find(|node| slider::part(&tree, node.id) == Some(SliderPart::Root))
            .unwrap()
            .id;
        slider::read(&tree, root).unwrap().thumbs
    }
}

fn focused() -> Option<Element> {
    document().active_element()
}

/// The point of `fraction` along the control, from its left or its bottom.
fn at(control: &Element, fraction: f64, vertical: bool) -> (f64, f64) {
    let rect = control.get_bounding_client_rect();
    // The 12px thumb travels the rest.
    if vertical {
        (
            rect.left() + rect.width() / 2.,
            rect.bottom() - 6. - (rect.height() - 12.) * fraction,
        )
    } else {
        (
            rect.left() + 6. + (rect.width() - 12.) * fraction,
            rect.top() + rect.height() / 2.,
        )
    }
}

fn set_input(input: &HtmlInputElement, value: &str) {
    input.set_value(value);
    let init = web_sys::EventInit::new();
    init.set_bubbles(true);
    let event = web_sys::Event::new_with_event_init_dict("input", &init).unwrap();
    input.dispatch_event(&event).unwrap();
}

fn percent(max: f32) -> Slider {
    Slider::new().max(max).step(5.0)
}

#[wasm_bindgen_test]
fn the_input_alone_has_the_role_the_name_and_the_tab_stop() {
    let page = Page::new(percent(100.0).values([20.0, 80.0]).label("Price"));
    for thumb in page.all(".slider-thumb") {
        for name in ["role", "tabindex", "aria-label", "aria-valuenow", "id"] {
            assert!(!thumb.has_attribute(name), "{name} on the div");
        }
        let input = thumb.first_element_child().unwrap();
        for (name, value) in [
            ("type", "range"),
            ("min", "0"),
            ("max", "100"),
            ("step", "any"),
            ("aria-label", "Price"),
        ] {
            assert_eq!(input.get_attribute(name).as_deref(), Some(value), "{name}");
        }
        assert!(!input.has_attribute("role") && !input.has_attribute("tabindex"));
    }
    assert_eq!(page.all("input").len(), 2);
    assert!(!page.one(".slider-control").has_attribute("tabindex"));
}

#[wasm_bindgen_test]
fn an_input_event_from_outside_reaches_the_tree_and_the_elements() {
    let page = Page::new(percent(100.0).values([20.0, 80.0]));
    let inputs = page.inputs();
    set_input(&inputs[0], "33");
    assert_eq!(page.values(), ["35", "80"]);
    assert_eq!(
        inputs[0].get_attribute("aria-valuenow").as_deref(),
        Some("35")
    );
    let range: HtmlElement = page.one(".slider-range").unchecked_into();
    let width = range.style().get_property_value("width").unwrap();
    assert!(width.contains("45%"), "{width}");
    // No further than the neighbour, and the input shows what was taken.
    set_input(&inputs[0], "95");
    assert_eq!(page.values(), ["80", "80"]);
    set_input(&inputs[0], "95");
    assert_eq!(page.values(), ["80", "80"]);
}

/// Assistive technology's increment can be smaller than the step.
#[wasm_bindgen_test]
fn a_change_smaller_than_the_step_moves_one_step() {
    let page = Page::new(percent(100.0).value(20.0));
    let input = &page.inputs()[0];
    for (given, shown) in [("21", "25"), ("24", "20")] {
        set_input(input, given);
        assert_eq!(page.values(), [shown], "{given}");
        assert_eq!(input.value(), shown, "{given}");
    }
}

#[wasm_bindgen_test]
fn a_controlled_progress_follows_its_sliders_input() {
    let page = Page::new(ControlledProgress::new(
        Progress::new("Upload"),
        percent(100.0).value(20.0),
    ));
    set_input(&page.inputs()[0], "60");
    let progress = page.one("[role=progressbar]");
    assert_eq!(
        progress.get_attribute("aria-valuenow").as_deref(),
        Some("60")
    );
}

#[wasm_bindgen_test]
fn a_fields_label_names_and_focuses_the_first_input() {
    let page = Page::new(Field::new("Volume", percent(100.0).values([20.0, 80.0])));
    let label: web_sys::HtmlLabelElement = page.one("label").unchecked_into();
    let input = page.inputs().remove(0);
    assert!(!input.id().is_empty());
    assert_eq!(label.html_for(), input.id());
    assert_eq!(label.control().as_ref(), Some(input.unchecked_ref()));
    label.click();
    assert_eq!(focused().as_ref(), Some(input.unchecked_ref()));
}

#[wasm_bindgen_test]
fn a_disabled_slider_has_no_tab_stop_and_takes_nothing() {
    let page = Page::new(percent(100.0).value(20.0).disabled(true));
    let input = page.inputs().remove(0);
    assert!(input.disabled());
    for part in [".slider-root", ".slider-control", ".slider-thumb"] {
        assert!(page.one(part).has_attribute("data-disabled"), "{part}");
    }
    input.focus().unwrap();
    assert_ne!(focused().as_ref(), Some(input.unchecked_ref()));
    slider_key(&input, "End", false);
    set_input(&input, "90");
    let control = page.one(".slider-control");
    let (x, y) = at(&control, 1.0, false);
    slider_pointer(&control, "pointerdown", x, y, "mouse");
    slider_pointer(&control, "pointerup", x, y, "mouse");
    assert_eq!(page.values(), ["20"]);
}

#[wasm_bindgen_test]
fn an_arrow_with_shift_takes_a_large_step() {
    let page = Page::new(percent(200.0).value(20.0));
    let input = page.inputs().remove(0);
    slider_key(&input, "ArrowRight", false);
    assert_eq!(page.values(), ["25"]);
    slider_key(&input, "ArrowRight", true);
    assert_eq!(page.values(), ["75"]);
    // No shifted name for this key: it behaves as without shift.
    slider_key(&input, "End", true);
    assert_eq!(page.values(), ["200"]);
}

#[wasm_bindgen_test]
fn a_touch_drags_the_value_and_keeps_the_page_still() {
    let page = Page::new(percent(100.0).value(20.0));
    let control = page.one(".slider-control");
    let style = web_sys::window()
        .unwrap()
        .get_computed_style(&control)
        .unwrap()
        .unwrap();
    assert_eq!(style.get_property_value("touch-action").unwrap(), "none");
    let thumb = page.one(".slider-thumb");
    let (x, y) = at(&control, 0.2, false);
    slider_pointer(&thumb, "pointerdown", x, y, "touch");
    let (x, y) = at(&control, 0.7, false);
    // A child's implicit capture ending is not the drag's.
    slider_pointer(&thumb, "lostpointercapture", x, y, "touch");
    slider_pointer(&control, "pointermove", x, y + 60., "touch");
    assert_eq!(page.values(), ["70"]);
    slider_pointer(&control, "pointerup", x, y, "touch");
    let (x, y) = at(&control, 0.1, false);
    slider_pointer(&control, "pointermove", x, y, "touch");
    assert_eq!(page.values(), ["70"]);
}

#[wasm_bindgen_test]
fn a_vertical_slider_is_dragged_from_the_bottom_past_its_ends() {
    let page = Page::new(
        percent(100.0)
            .value(20.0)
            .orientation(SliderOrientation::Vertical),
    );
    let control = page.one(".slider-control");
    let (x, y) = at(&control, 0.75, true);
    slider_pointer(&control, "pointerdown", x, y, "mouse");
    assert_eq!(page.values(), ["75"]);
    let thumb = page.one(".slider-thumb").get_bounding_client_rect();
    assert!((thumb.top() + 6. - y).abs() < 8., "{} {y}", thumb.top());
    slider_pointer(&control, "pointermove", x, y - 1000., "mouse");
    assert_eq!(page.values(), ["100"]);
    slider_pointer(&control, "pointermove", x, y + 1000., "mouse");
    assert_eq!(page.values(), ["0"]);
    slider_pointer(&control, "pointerup", x, y + 1000., "mouse");
}

#[wasm_bindgen_test]
fn a_set_value_shows_and_keeps_the_focus() {
    let page = Page::new(percent(100.0).values([20.0, 80.0]));
    let input = page.inputs().remove(1);
    input.focus().unwrap();
    let thumbs = page.thumbs();
    page.mount().set_slider_value(thumbs[1], 64.0).unwrap();
    assert_eq!(page.values(), ["20", "65"]);
    assert_eq!(focused().as_ref(), Some(input.unchecked_ref()));
}

#[wasm_bindgen_test]
fn a_new_run_of_the_view_keeps_the_elements_the_focus_and_a_drag() {
    let page = Page::new(percent(100.0).values([20.0, 80.0]));
    let control = page.one(".slider-control");
    let thumbs = page.all(".slider-thumb");
    let (x, y) = at(&control, 0.2, false);
    slider_pointer(&thumbs[0], "pointerdown", x, y, "mouse");
    let first = page.inputs().remove(0);
    assert_eq!(focused().as_ref(), Some(first.unchecked_ref()));
    let run = |view: Slider| page.mount().update_slider(page.top(), view).unwrap();

    // A new range and step, and one more thumb than before.
    run(Slider::new()
        .max(200.0)
        .step(1.0)
        .values([20.0, 80.0, 150.0]));
    assert_eq!(page.all(".slider-thumb").len(), 3);
    assert_eq!(page.values(), ["20", "80", "150"]);
    assert_eq!(first.max(), "200");
    assert_eq!(focused().as_ref(), Some(first.unchecked_ref()));
    assert_eq!(page.one(".slider-control"), control);

    // The new thumb is heard.
    let third = page.inputs().remove(2);
    slider_key(&third, "ArrowRight", false);
    assert_eq!(page.values(), ["20", "80", "151"]);

    // Fewer thumbs. Their number changed, so the start values are taken.
    run(percent(100.0).value(40.0));
    assert_eq!(page.values(), ["40"]);
    assert_eq!(focused().as_ref(), Some(first.unchecked_ref()));

    slider_pointer(&control, "pointerup", x, y, "mouse");

    // The drag goes on after a run.
    run(percent(100.0).value(40.0).label("Volume"));
    let (x, y) = at(&control, 0.2, false);
    assert_eq!(page.values(), ["40"]);
    let now = page.all(".slider-thumb");
    assert_eq!(now.len(), 1);
    assert!(
        now[0] == thumbs[0],
        "the first thumb's element was replaced"
    );
    slider_pointer(&thumbs[0], "pointerdown", x, y, "mouse");
    assert_eq!(page.values(), ["20"], "the press");
    run(Slider::new().max(100.0).step(1.0).value(40.0));
    assert_eq!(page.values(), ["20"], "the run");
    let (x, y) = at(&control, 0.9, false);
    slider_pointer(&control, "pointermove", x, y, "mouse");
    slider_pointer(&control, "pointerup", x, y, "mouse");
    assert_eq!(page.values(), ["90"]);

    run(percent(100.0).orientation(SliderOrientation::Vertical));
    assert_eq!(
        control.get_attribute("data-orientation").as_deref(),
        Some("vertical")
    );
    let thumb: HtmlElement = page.one(".slider-thumb").unchecked_into();
    let style = thumb.style();
    assert!(!style.get_property_value("bottom").unwrap().is_empty());
    assert!(style
        .get_property_value("inset-inline-start")
        .unwrap()
        .is_empty());

    run(percent(100.0).disabled(true));
    assert!(first.disabled());
    run(percent(100.0));
    assert!(!first.disabled());
    slider_key(&first, "End", false);
    assert_eq!(page.values(), ["100"]);
}

#[wasm_bindgen_test]
fn a_range_slider_runs_again_and_shows_its_new_title() {
    let page = Page::new(RangeSlider::new("Price", [10.0, 90.0]));
    let input = page.inputs().remove(0);
    input.focus().unwrap();
    slider_key(&input, "ArrowRight", false);
    page.mount()
        .update_slider(page.top(), RangeSlider::new("Cost", [10.0, 90.0]))
        .unwrap();
    assert_eq!(page.values(), ["11", "90"]);
    assert_eq!(focused().as_ref(), Some(input.unchecked_ref()));
    let text = page.mount().root().text_content().unwrap();
    assert!(text.contains("Cost"), "{text}");
    // Another shape is another view.
    assert!(page
        .mount()
        .update_slider(page.top(), Slider::new())
        .is_err());
}

#[wasm_bindgen_test]
fn a_forms_reset_keeps_the_value() {
    let page = Page::new(percent(100.0).value(20.0));
    let form: web_sys::HtmlFormElement =
        document().create_element("form").unwrap().unchecked_into();
    page.host.append_child(&form).unwrap();
    form.append_child(page.mount().root()).unwrap();
    let input = page.inputs().remove(0);
    slider_key(&input, "End", false);
    form.reset();
    assert_eq!(input.value(), "100");
}

#[wasm_bindgen_test]
fn in_a_scrolled_right_to_left_parent_the_pointer_still_finds_its_place() {
    let page = Page::new(
        View::new()
            .direction(Direction::Rtl)
            .child(percent(100.0).value(20.0)),
    );
    page.host
        .set_attribute("style", "width:320px;height:40px;overflow:auto")
        .unwrap();
    let root: HtmlElement = page.mount().root().clone().unchecked_into();
    root.style()
        .set_property("padding", "100px 0 100px 0")
        .unwrap();
    page.host.set_scroll_top(90);
    assert_eq!(page.host.scroll_top(), 90);
    let control = page.one(".slider-control");
    let thumb = page.one(".slider-thumb");
    let centre = |element: &Element| {
        let rect = element.get_bounding_client_rect();
        rect.left() + rect.width() / 2.
    };
    // From the right, and without a script measuring anything.
    let (x, y) = at(&control, 0.8, false);
    assert!((centre(&thumb) - x).abs() < 1.5, "{} {x}", centre(&thumb));
    let (x, _) = at(&control, 0.3, false);
    slider_pointer(&control, "pointerdown", x, y, "mouse");
    assert_eq!(page.values(), ["70"]);
    assert!((centre(&thumb) - x).abs() < 1.5, "{} {x}", centre(&thumb));
    slider_pointer(&control, "pointerup", x, y, "mouse");
}

fn computed(element: &Element, property: &str) -> String {
    web_sys::window()
        .unwrap()
        .get_computed_style(element)
        .unwrap()
        .unwrap()
        .get_property_value(property)
        .unwrap()
}

/// The opt-in stylesheet is opt-in: without it a slider is drawn and dragged.
#[wasm_bindgen_test]
fn without_the_stylesheet_a_slider_is_drawn_and_takes_the_pointer() {
    // In a block, and in a flex row, where nothing gives it a width.
    for css in ["", "[data-mikui-root]{display:flex}"] {
        let page = Page::styled(percent(100.0).value(20.0), css);
        // `element_from_point` finds nothing outside the viewport.
        page.host.scroll_into_view();
        let control = page.one(".slider-control");
        let track = page.one(".slider-track");
        let thumb = page.one(".slider-thumb");
        let rail = track.get_bounding_client_rect();
        assert_eq!((rail.width(), rail.height()), (320., 4.), "{css}");
        for part in [&track, &page.one(".slider-range"), &thumb] {
            let fill = computed(part, "background-color");
            assert_ne!(fill, "rgba(0, 0, 0, 0)", "{}", part.class_name());
        }
        assert_eq!(computed(&thumb, "border-top-width"), "1px");
        let knob = thumb.get_bounding_client_rect();
        assert_eq!((knob.width(), knob.height()), (12., 12.));
        let (x, y) = at(&control, 0.2, false);
        assert!((knob.left() + 6. - x).abs() < 1., "{} {x}", knob.left());
        assert!((knob.top() + 6. - y).abs() < 1., "{} {y}", knob.top());
        // The page itself finds the control under the pointer.
        let (x, y) = at(&control, 0.7, false);
        let hit = document()
            .element_from_point(x as f32, y as f32)
            .expect("something under the pointer");
        assert!(control.contains(Some(&hit)), "{}", hit.class_name());
        slider_pointer(&hit, "pointerdown", x, y, "mouse");
        slider_pointer(&control, "pointerup", x, y, "mouse");
        assert_eq!(page.values(), ["70"], "{css}");
    }
}

#[wasm_bindgen_test]
fn without_the_stylesheet_a_vertical_slider_has_a_height() {
    let page = Page::styled(
        percent(100.0)
            .value(20.0)
            .orientation(SliderOrientation::Vertical),
        "",
    );
    page.host.scroll_into_view();
    let control = page.one(".slider-control");
    let rail = page.one(".slider-track").get_bounding_client_rect();
    assert_eq!((rail.width(), rail.height()), (4., 160.));
    let (x, y) = at(&control, 0.75, true);
    let hit = document()
        .element_from_point(x as f32, y as f32)
        .expect("something under the pointer");
    slider_pointer(&hit, "pointerdown", x, y, "mouse");
    slider_pointer(&control, "pointerup", x, y, "mouse");
    assert_eq!(page.values(), ["75"]);
}

/// The fallback loses to every other rule, in a layer or not.
#[wasm_bindgen_test]
fn any_rule_of_the_page_wins_over_the_fallback() {
    let page = Page::styled(
        percent(100.0).value(20.0),
        "@layer mikui-defaults{:where(.slider-track){background-color:rgb(1,2,3)}}
         :where(.slider-range){background-color:rgb(4,5,6)}",
    );
    let fill = |part| computed(&page.one(part), "background-color");
    assert_eq!(fill(".slider-track"), "rgb(1, 2, 3)");
    assert_eq!(fill(".slider-range"), "rgb(4, 5, 6)");
}

async fn frames(count: usize) {
    for _ in 0..count {
        let painted = js_sys::Promise::new(&mut |done, _| {
            web_sys::window()
                .unwrap()
                .request_animation_frame(&done)
                .unwrap();
        });
        wasm_bindgen_futures::JsFuture::from(painted).await.unwrap();
    }
}

/// A shadow root in the page's host, with `css` as its only stylesheet.
fn shadow_in(page: &Page, mode: web_sys::ShadowRootMode, css: &str) -> web_sys::ShadowRoot {
    let outer = document().create_element("div").unwrap();
    page.host.append_child(&outer).unwrap();
    let shadow = outer
        .attach_shadow(&web_sys::ShadowRootInit::new(mode))
        .unwrap();
    let style = document().create_element("style").unwrap();
    style.set_text_content(Some(css));
    shadow.append_child(&style).unwrap();
    shadow
}

/// The page's first slider is drawn.
fn assert_drawn(page: &Page, case: &str) {
    let first = |selector| page.all(selector).remove(0);
    let thumb = first(".slider-thumb");
    let rail = first(".slider-track").get_bounding_client_rect();
    assert!(rail.width() > 100., "{case}: {}", rail.width());
    assert_eq!(rail.height(), 4., "{case}");
    for part in [".slider-track", ".slider-range", ".slider-thumb"] {
        let fill = computed(&first(part), "background-color");
        assert_ne!(fill, "rgba(0, 0, 0, 0)", "{case}: {part}");
    }
    let knob = thumb.get_bounding_client_rect();
    assert_eq!((knob.width(), knob.height()), (12., 12.), "{case}");
}

/// The page's first slider is drawn, and a press at `percent` sets it.
fn assert_drawn_and_dragged(page: &Page, shadow: &web_sys::ShadowRoot, percent: u8, case: &str) {
    page.host.scroll_into_view();
    assert_drawn(page, case);
    let control = page.all(".slider-control").remove(0);
    let (x, y) = at(&control, f64::from(percent) / 100., false);
    let hit = shadow
        .element_from_point(x as f32, y as f32)
        .expect("something under the pointer");
    assert!(control.contains(Some(&hit)), "{case}: {}", hit.class_name());
    slider_pointer(&hit, "pointerdown", x, y, "mouse");
    slider_pointer(&control, "pointerup", x, y, "mouse");
    assert_eq!(page.values()[0], percent.to_string(), "{case}");
}

/// No stylesheet of the document reaches into a shadow root.
#[wasm_bindgen_test]
async fn without_the_stylesheet_a_slider_in_a_shadow_root_is_drawn_and_dragged() {
    use web_sys::ShadowRootMode::{Closed, Open};
    let errors = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let heard = errors.clone();
    let listener = Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
        let message = js_sys::Reflect::get(&event, &"message".into()).unwrap();
        heard.borrow_mut().push(message.as_string());
    });
    let window = web_sys::window().unwrap();
    window
        .add_event_listener_with_callback("error", listener.as_ref().unchecked_ref())
        .unwrap();
    // In a flex row nothing but the rules gives a slider a width.
    for css in ["", "[data-mikui-root]{display:flex}"] {
        for (mode, shown_before) in [(Open, false), (Closed, false), (Closed, true)] {
            let case = format!("{css:?} {mode:?}, shown before: {shown_before}");
            // Two sliders: one brings the rules, which change the size of both.
            let app = View::new()
                .class("w-full")
                .child(percent(100.0).value(20.0))
                .child(percent(100.0).value(40.0));
            let page = if css.is_empty() {
                Page::styled(app, "")
            } else {
                Page::styled(percent(100.0).value(20.0), "")
            };
            if shown_before {
                frames(3).await;
            }
            let shadow = shadow_in(&page, mode, css);
            shadow.append_child(page.mount().root()).unwrap();
            frames(3).await;
            assert_drawn_and_dragged(&page, &shadow, 70, &case);
            // From one shadow root to the next.
            let next = shadow_in(&page, mode, css);
            next.append_child(page.mount().root()).unwrap();
            frames(3).await;
            assert_drawn_and_dragged(&page, &next, 35, &format!("{case}, moved on"));
            let styles = next.query_selector_all("style").unwrap();
            assert_eq!(styles.length(), 2, "the host's and one fallback");
        }
    }
    window
        .remove_event_listener_with_callback("error", listener.as_ref().unchecked_ref())
        .unwrap();
    assert!(errors.borrow().is_empty(), "{:?}", errors.borrow());
}

/// A slider that takes no input is drawn there too.
#[wasm_bindgen_test]
async fn without_the_stylesheet_a_disabled_slider_in_a_shadow_root_is_drawn() {
    use web_sys::ShadowRootMode::{Closed, Open};
    let off = || percent(100.0).value(20.0).disabled(true);
    let mut failed = Vec::new();
    for mode in [Open, Closed] {
        for (name, page) in [
            ("slider", Page::styled(off(), "")),
            (
                "controlled progress",
                Page::styled(ControlledProgress::new(Progress::new("Upload"), off()), ""),
            ),
        ] {
            let case = format!("{name} {mode:?}");
            let shadow = shadow_in(&page, mode, "");
            shadow.append_child(page.mount().root()).unwrap();
            frames(3).await;
            if shadow
                .get_element_by_id("mikui-slider-fallback-style")
                .is_none()
            {
                let track = page.one(".slider-track").get_bounding_client_rect();
                let fill = computed(&page.one(".slider-track"), "background-color");
                failed.push(format!(
                    "{case}: no rules, track {}x{} {fill}",
                    track.width(),
                    track.height()
                ));
                continue;
            }
            assert_drawn(&page, &case);
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}

/// A removed slider is watched no more.
#[wasm_bindgen_test]
async fn a_removed_slider_brings_no_rules_to_a_shadow_root() {
    let off = percent(100.0).value(20.0).disabled(true);
    for view in [percent(100.0).value(20.0), off] {
        let mut page = Page::styled(view, "");
        let root = page.mount().root().clone();
        frames(3).await;
        drop(page.mount.take());
        let shadow = shadow_in(&page, web_sys::ShadowRootMode::Open, "");
        shadow.append_child(&root).unwrap();
        frames(3).await;
        assert!(shadow
            .get_element_by_id("mikui-slider-fallback-style")
            .is_none());
    }
}

#[wasm_bindgen_test]
async fn a_shadow_roots_own_rules_win_over_the_fallback() {
    let page = Page::styled(percent(100.0).value(20.0), "");
    let shadow = shadow_in(
        &page,
        web_sys::ShadowRootMode::Open,
        "@layer mikui-defaults{:where(.slider-track){background-color:rgb(1,2,3)}}
         :where(.slider-range){background-color:rgb(4,5,6)}",
    );
    shadow.append_child(page.mount().root()).unwrap();
    frames(3).await;
    let fill = |part| computed(&page.one(part), "background-color");
    assert_eq!(fill(".slider-thumb"), "rgb(255, 255, 255)");
    assert_eq!(fill(".slider-track"), "rgb(1, 2, 3)");
    assert_eq!(fill(".slider-range"), "rgb(4, 5, 6)");
}

/// Mount `view` with `set` applied first to the node of `part`.
fn transformed(
    view: impl Component + 'static,
    part: SliderPart,
    set: impl Fn(&mut mikui_runtime::AppTree, NodeId),
) -> Page {
    let mut core = mikui_core::components::Mikui::new().child(view);
    let tree = core.tree_mut();
    let id = tree
        .nodes()
        .find(|node| slider::part(tree, node.id) == Some(part))
        .unwrap()
        .id;
    set(tree, id);
    Page::of(core, include_str!("../styles.css"))
}

fn inline(element: &Element) -> String {
    element.get_attribute("style").unwrap_or_default()
}

#[wasm_bindgen_test]
fn a_transform_and_opacity_set_on_a_part_are_written() {
    for (part, selector) in [
        (SliderPart::Root, ".slider-root"),
        (SliderPart::Control, ".slider-control"),
        (SliderPart::Track, ".slider-track"),
        (SliderPart::Thumb, ".slider-thumb"),
    ] {
        let page = transformed(percent(100.0).value(20.0), part, |tree, id| {
            tree.set_rotation(id, 1.0);
            tree.set_scale(id, 2.0);
            tree.set_opacity(id, 0.5);
        });
        let element = page.one(selector);
        let check = |when| {
            let style = inline(&element);
            assert!(
                style.contains("rotate(1rad) scale(2)"),
                "{selector} {when}: {style}"
            );
            assert_eq!(computed(&element, "opacity"), "0.5", "{selector} {when}");
        };
        check("at mount");
        let thumbs = page.thumbs();
        page.mount().set_slider_value(thumbs[0], 60.0).unwrap();
        assert_eq!(page.values(), ["60"]);
        check("after a new value");
    }
}

#[wasm_bindgen_test]
fn a_disabled_sliders_opacity_is_the_stylesheets_times_the_applications() {
    let off = || percent(100.0).value(20.0).disabled(true);
    let page = Page::new(off());
    let control = page.one(".slider-control");
    assert_eq!(computed(&control, "opacity"), "0.5");
    assert!(
        !inline(&control).contains("opacity"),
        "{}",
        inline(&control)
    );

    let page = transformed(off(), SliderPart::Control, |tree, id| {
        tree.set_opacity(id, 0.5);
    });
    assert_eq!(computed(&page.one(".slider-control"), "opacity"), "0.25");

    // Inside the dimmed control, a part is not dimmed again.
    let page = transformed(off(), SliderPart::Thumb, |tree, id| {
        tree.set_opacity(id, 0.5);
    });
    assert_eq!(computed(&page.one(".slider-thumb"), "opacity"), "0.5");
}

/// Set and clear a Field's errors twice and read every thumb's input.
fn assert_errors_mark_every_thumb(case: &str, page: Page) {
    let field = page.top();
    let check = |invalid: Option<&str>| {
        assert_eq!(page.inputs().len(), 2, "{case}");
        for input in page.inputs() {
            let found = input.get_attribute("aria-invalid");
            assert_eq!(found.as_deref(), invalid, "{case}");
        }
    };
    check(None);
    for _ in 0..2 {
        assert!(page.mount().set_field_errors(field, ["Required"]).unwrap());
        check(Some("true"));
        let described = page.inputs()[0].get_attribute("aria-describedby");
        assert!(described.is_some_and(|ids| ids.contains("error")), "{case}");
        assert!(page
            .mount()
            .set_field_errors(field, Vec::<String>::new())
            .unwrap());
        check(None);
    }
}

#[wasm_bindgen_test]
fn a_fields_errors_mark_every_thumb() {
    let two = || percent(100.0).values([20.0, 80.0]);
    assert_errors_mark_every_thumb("enabled", Page::new(Field::new("Volume", two())));
    assert_errors_mark_every_thumb(
        "disabled",
        Page::new(Field::new("Volume", two().disabled(true))),
    );
    // The control is beside the content in these, not in it.
    let field = || Field::new("Volume", two());
    assert_errors_mark_every_thumb(
        "responsive",
        Page::new(field().orientation(FieldOrientation::Responsive)),
    );
    assert_errors_mark_every_thumb(
        "horizontal with a description",
        Page::new(
            field()
                .orientation(FieldOrientation::Horizontal)
                .description("Loudness"),
        ),
    );
}

#[wasm_bindgen_test]
fn a_field_mounted_invalid_clears_every_thumb() {
    for orientation in [FieldOrientation::Vertical, FieldOrientation::Responsive] {
        let view = Field::new("Volume", percent(100.0).values([20.0, 80.0]))
            .orientation(orientation)
            .errors(["Required"]);
        let page = Page::new(view);
        let field = page.top();
        assert!(page
            .mount()
            .set_field_errors(field, Vec::<String>::new())
            .unwrap());
        for input in page.inputs() {
            let found = input.get_attribute("aria-invalid");
            assert_eq!(found, None, "{orientation:?}");
        }
    }
}

#[wasm_bindgen_test]
fn a_set_value_snaps_and_takes_no_step_of_its_own() {
    let page = Page::new(Slider::new().max(100.0).step(10.0).value(50.0));
    let thumbs = page.thumbs();
    for (given, shown) in [(51.0, "50"), (49.0, "50"), (56.0, "60"), (61.0, "60")] {
        page.mount().set_slider_value(thumbs[0], given).unwrap();
        assert_eq!(page.values(), [shown], "{given}");
    }
}

#[wasm_bindgen_test]
fn a_set_value_moves_a_controlled_progress() {
    let page = Page::new(ControlledProgress::new(
        Progress::new("Upload").show_value(true),
        Slider::new().max(100.0).step(10.0).value(50.0),
    ));
    let bar = page.one("[role=progressbar]");
    let shown = || {
        (
            bar.get_attribute("aria-valuenow").unwrap(),
            bar.text_content().unwrap(),
        )
    };
    let thumbs = page.thumbs();
    for (given, value) in [(51.0, "50"), (72.0, "70")] {
        page.mount().set_slider_value(thumbs[0], given).unwrap();
        assert_eq!(page.values(), [value], "{given}");
        let (now, text) = shown();
        assert_eq!(now, value, "{given}");
        assert!(text.contains(&format!("{value}%")), "{given}: {text}");
    }
}

fn centre(element: &Element) -> (f64, f64) {
    let rect = element.get_bounding_client_rect();
    (
        rect.left() + rect.width() / 2.,
        rect.top() + rect.height() / 2.,
    )
}

/// Press and drag where the browser draws the thumb at 25 and at 75, on the
/// track and 40px beside it.
fn press_where_drawn(page: &Page, case: &str, failed: &mut Vec<String>) {
    let control = page.one(".slider-control");
    let thumb = page.one(".slider-thumb");
    let input = page.inputs().remove(0);
    // By the input, which works in a shadow root too.
    let set = |value: f32| {
        if input.value() != value.to_string() {
            set_input(&input, &value.to_string());
        }
    };
    let drawn = |value: f32| {
        set(value);
        centre(&thumb)
    };
    let (start, end) = (drawn(0.), drawn(100.));
    let length = (end.0 - start.0).hypot(end.1 - start.1);
    let beside = (
        -(end.1 - start.1) / length * 40.,
        (end.0 - start.0) / length * 40.,
    );
    let mut check = |what: String, expected: f32| {
        let found = page.values().remove(0);
        if found != expected.to_string() {
            failed.push(format!("{case}: {what}: {found}, not {expected}"));
        }
    };
    for value in [25., 75.] {
        for (place, off) in [("on the track", 0.), ("beside it", 1.)] {
            let at = drawn(value);
            let (x, y) = (at.0 + off * beside.0, at.1 + off * beside.1);
            set(50.);
            slider_pointer(&control, "pointerdown", x, y, "mouse");
            slider_pointer(&control, "pointerup", x, y, "mouse");
            check(format!("press {place}"), value);
        }
    }
    let (from, to) = (drawn(25.), drawn(75.));
    set(50.);
    slider_pointer(&control, "pointerdown", from.0, from.1, "mouse");
    let (x, y) = (to.0 + beside.0, to.1 + beside.1);
    slider_pointer(&control, "pointermove", x, y, "mouse");
    check("drag".into(), 75.);
    slider_pointer(&control, "pointerup", x, y, "mouse");
}

fn fine() -> Slider {
    Slider::new().max(100.0).step(1.0).value(50.0)
}

/// A transform of the slider, or of anything around it, turns its track.
#[wasm_bindgen_test]
fn a_rotated_slider_takes_the_pointer_where_it_is_drawn() {
    let mut failed = Vec::new();
    let vertical = || fine().orientation(SliderOrientation::Vertical);
    let rtl = || View::new().direction(Direction::Rtl).child(fine());
    let around = |page: Page, css: &str, case: &str, failed: &mut Vec<String>| {
        let style = format!("width:320px;height:240px;{css}");
        page.host.set_attribute("style", &style).unwrap();
        press_where_drawn(&page, case, failed);
    };
    for degrees in [90.0_f32, 180., 30.] {
        let page = transformed(fine(), SliderPart::Root, |tree, id| {
            tree.set_rotation(id, degrees.to_radians());
        });
        press_where_drawn(&page, &format!("slider {degrees}"), &mut failed);
        let css = format!("transform:rotate({degrees}deg)");
        let case = format!("parent {degrees}");
        around(Page::new(fine()), &css, &case, &mut failed);
    }
    for (css, case) in [
        ("rotate:90deg", "the rotate property"),
        ("transform:rotate(30deg) scale(1.5,0.5)", "rotated, scaled"),
        ("rotate:30deg;scale:1.5 0.5", "the two properties"),
        ("transform:scale(-1,1)", "mirrored"),
    ] {
        around(Page::new(fine()), css, case, &mut failed);
    }
    let turned = "transform:rotate(90deg)";
    around(Page::new(vertical()), turned, "vertical 90", &mut failed);
    let turned = "transform:rotate(30deg)";
    around(Page::new(vertical()), turned, "vertical 30", &mut failed);
    around(Page::new(rtl()), turned, "right to left 30", &mut failed);
    assert!(failed.is_empty(), "{failed:#?}");
}

#[wasm_bindgen_test]
async fn a_rotated_shadow_host_turns_the_pointer_too() {
    let page = Page::new(fine());
    let css = include_str!("../styles.css");
    let shadow = shadow_in(&page, web_sys::ShadowRootMode::Closed, css);
    shadow.append_child(page.mount().root()).unwrap();
    shadow
        .host()
        .set_attribute("style", "width:320px;transform:rotate(90deg)")
        .unwrap();
    frames(3).await;
    let mut failed = Vec::new();
    press_where_drawn(&page, "shadow host 90", &mut failed);

    // Turned by what stands around the slot that shows the slider.
    let page = Page::new(fine());
    let shadow = shadow_in(&page, web_sys::ShadowRootMode::Open, "");
    let around = document().create_element("div").unwrap();
    around
        .set_attribute("style", "width:320px;transform:rotate(90deg)")
        .unwrap();
    around.set_inner_html("<slot></slot>");
    shadow.append_child(&around).unwrap();
    shadow.host().append_child(page.mount().root()).unwrap();
    let style = document().create_element("style").unwrap();
    style.set_text_content(Some(css));
    document().head().unwrap().append_child(&style).unwrap();
    frames(3).await;
    press_where_drawn(&page, "slot 90", &mut failed);
    style.remove();
    assert!(failed.is_empty(), "{failed:#?}");
}
