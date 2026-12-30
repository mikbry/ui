#![cfg(target_arch = "wasm32")]
//! A framed Scroll Area in the DOM: root, viewport and drawn bars (#1428).

use std::{cell::RefCell, rc::Rc};

use mikui_core::components::{Button, Carousel, Drawer, ScrollArea, Text, View};
use mikui_runtime::view_geometry::Frameless;
use mikui_web::prelude::*;
use mikui_web::render::{dispose_windowed_collections, render_tree, WebRendererRegistry};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use wasm_bindgen_test::*;
use web_sys::{
    Element, HtmlElement, MouseEvent, MouseEventInit, PointerEvent, PointerEventInit, WheelEvent,
    WheelEventInit,
};

wasm_bindgen_test_configure!(run_in_browser);

async fn settle() {
    for _ in 0..3 {
        JsFuture::from(js_sys::Promise::new(&mut |resolve, _| {
            web_sys::window()
                .unwrap()
                .request_animation_frame(&resolve)
                .unwrap();
        }))
        .await
        .unwrap();
    }
}

fn mount(area: ScrollArea) -> (Element, DomMount) {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    if document().query_selector("style#sheet").unwrap().is_none() {
        let style = document().create_element("style").unwrap();
        style.set_id("sheet");
        style.set_text_content(Some(mikui_web::DEFAULT_COMPONENT_CSS));
        document().head().unwrap().append_child(&style).unwrap();
    }
    document().body().unwrap().append_child(&host).unwrap();
    let app = Mikui::new().unwrap();
    host.remove_attribute("id").unwrap();
    let mount = app.child(area).mount().unwrap();
    (host, mount)
}

fn find(root: &Element, selector: &str) -> HtmlElement {
    root.query_selector(selector)
        .unwrap()
        .unwrap_or_else(|| panic!("no {selector}"))
        .unchecked_into()
}

fn parts(mount: &DomMount) -> (HtmlElement, HtmlElement) {
    let root = find(mount.root(), "[data-slot=scroll-area]");
    let viewport = find(&root, ":scope > [data-slot=scroll-area-viewport]");
    (root, viewport)
}

fn bar(root: &Element, orientation: &str) -> HtmlElement {
    find(
        root,
        &format!(":scope > [data-slot=scroll-area-scrollbar][data-orientation={orientation}]"),
    )
}

fn shown(element: &HtmlElement) -> bool {
    element.get_client_rects().length() > 0
}

/// The box of `element` from the area's border box.
fn place(root: &Element, element: &Element) -> [f64; 4] {
    let (area, part) = (
        root.get_bounding_client_rect(),
        element.get_bounding_client_rect(),
    );
    [
        part.x() - area.x(),
        part.y() - area.y(),
        part.width(),
        part.height(),
    ]
}

fn assert_place(root: &Element, element: &Element, expected: [f64; 4]) {
    let actual = place(root, element);
    assert!(
        actual
            .iter()
            .zip(expected)
            .all(|(a, e)| (a - e).abs() < 0.2),
        "{actual:?} is not {expected:?}"
    );
}

fn thumb(bar: &HtmlElement) -> HtmlElement {
    find(bar, "[data-slot=scroll-area-thumb]")
}

fn sized(viewport: &Element, style: &str) {
    viewport
        .first_element_child()
        .unwrap()
        .set_attribute(
            "style",
            &format!("display:flow-root;box-sizing:border-box;padding:0;border:0;margin:0;{style}"),
        )
        .unwrap();
}

fn area() -> ScrollArea {
    ScrollArea::new()
        .class("border rounded-md")
        .child(View::new().child(Text::new("Tags")))
}

const BOX: &str = "width:192px;height:288px";

#[wasm_bindgen_test]
async fn structure_and_the_measured_vertical_bar() {
    let (host, mount) = mount(area());
    let (root, viewport) = parts(&mount);
    root.set_attribute("style", BOX).unwrap();
    sized(&viewport, "height:1912px");
    settle().await;

    assert!(root.class_list().contains("scroll-area"));
    assert_eq!(root.child_element_count(), 2);
    assert_eq!(viewport.child_element_count(), 1);
    let vertical = bar(&root, "vertical");
    assert_eq!(
        vertical.get_attribute("aria-hidden").as_deref(),
        Some("true")
    );
    assert!(root
        .query_selector("[data-orientation=horizontal]")
        .unwrap()
        .is_none());

    let css = |element: &Element, name: &str| {
        web_sys::window()
            .unwrap()
            .get_computed_style(element)
            .unwrap()
            .unwrap()
            .get_property_value(name)
            .unwrap()
    };
    assert_eq!(css(&root, "overflow-x"), "visible");
    assert_eq!(css(&root, "position"), "relative");
    assert_eq!(css(&root, "border-top-width"), "1px");
    assert_eq!(css(&root, "border-top-left-radius"), "8px");
    assert_eq!(css(&viewport, "border-top-left-radius"), "8px");
    assert_eq!(css(&viewport, "overflow-x"), "auto");
    assert_eq!(css(&viewport, "overflow-y"), "auto");
    assert_eq!(css(&viewport, "scrollbar-width"), "none");
    assert_eq!(viewport.client_width(), 190);

    assert_place(&root, &vertical, [181., 1., 10., 286.]);
    assert_place(&root, &thumb(&vertical), [183., 2., 7., 42.5]);
    viewport.set_scroll_top(100);
    settle().await;
    assert_place(&root, &thumb(&vertical), [183., 16.9, 7., 42.5]);

    // Only the viewport takes the focus.
    root.focus().unwrap();
    assert!(document().active_element().as_ref() != Some(root.as_ref()));
    viewport.focus().unwrap();
    assert!(document().active_element().as_ref() == Some(viewport.as_ref()));
    assert!(!root.has_attribute("tabindex"));
    let stops = root.query_selector_all("[tabindex='0']").unwrap();
    assert_eq!(stops.length(), 1);
    assert_eq!(viewport.tab_index(), 0);
    host.remove();
}

#[wasm_bindgen_test]
async fn a_bar_follows_live_content_and_the_offset_and_focus_stay() {
    let (host, mount) = mount(
        ScrollArea::new()
            .child(View::new().child(Text::new("Short")))
            .child(Button::new("Press")),
    );
    let (root, viewport) = parts(&mount);
    root.set_attribute("style", BOX).unwrap();
    settle().await;
    let vertical = bar(&root, "vertical");
    assert!(!shown(&vertical));

    let (area, text, button) = {
        let tree = mount.tree();
        let area = tree.get(tree.root()).unwrap().children[0];
        let children = tree.get(area).unwrap().children.clone();
        (
            area,
            tree.get(children[0]).unwrap().children[0],
            children[1],
        )
    };
    assert!(mount.set_text(text, &"long words ".repeat(200)).unwrap());
    settle().await;
    assert!(shown(&vertical));

    let native = find(&viewport, "button");
    viewport.set_scroll_top(40);
    let options = web_sys::FocusOptions::new();
    options.set_prevent_scroll(true);
    native.focus_with_options(&options).unwrap();
    assert!(mount.set_button_state(button, "Pressed", false).unwrap());
    settle().await;
    assert_eq!(viewport.scroll_top(), 40);
    assert!(document().active_element().as_ref() == Some(native.as_ref()));
    // Structural updates do not reach into a Scroll Area.
    assert!(mount.insert_child(area, None, Text::new("More")).is_err());
    assert!(mount.remove_child(area, button).is_err());

    assert!(mount.set_text(text, "Short").unwrap());
    settle().await;
    assert!(!shown(&vertical));
    host.remove();
}

#[wasm_bindgen_test]
async fn both_bars_left_to_right_and_right_to_left() {
    for rtl in [false, true] {
        let (host, mount) = mount(area().horizontal_scrollbar());
        if rtl {
            host.set_attribute("dir", "rtl").unwrap();
        }
        let (root, viewport) = parts(&mount);
        root.set_attribute("style", BOX).unwrap();
        sized(&viewport, "width:500px;height:600px");
        settle().await;
        let (vertical, horizontal) = (bar(&root, "vertical"), bar(&root, "horizontal"));
        let (x, track_x, rest_x, end_x) = if rtl {
            (1., 11., 121.6, 12.)
        } else {
            (181., 1., 2., 111.6)
        };
        let thumb_x = x + if rtl { 1. } else { 2. };
        assert_place(&root, &vertical, [x, 1., 10., 286.]);
        assert_place(&root, &horizontal, [track_x, 277., 180., 10.]);
        assert_place(&root, &thumb(&vertical), [thumb_x, 2., 7., 135.4]);
        assert_place(&root, &thumb(&horizontal), [rest_x, 279., 68.4, 7.]);

        viewport.set_scroll_left(if rtl { -310 } else { 310 });
        viewport.set_scroll_top(314);
        settle().await;
        assert_place(&root, &thumb(&vertical), [thumb_x, 150.6, 7., 135.4]);
        assert_place(&root, &thumb(&horizontal), [end_x, 279., 68.4, 7.]);

        // Without the other bar the track takes the whole width again.
        sized(&viewport, "width:500px;height:10px");
        settle().await;
        assert!(!shown(&vertical));
        assert_place(&root, &horizontal, [1., 277., 190., 10.]);
        host.remove();
    }
}

/// The role, name and Tab stop of the one element of the area that has any.
fn named(root: &Element) -> (String, [Option<String>; 3]) {
    let mut found = Vec::new();
    let elements =
        [root.clone()]
            .into_iter()
            .chain(
                ["viewport", "scrollbar", "thumb"]
                    .into_iter()
                    .flat_map(|part| {
                        let all = root
                            .query_selector_all(&format!("[data-slot=scroll-area-{part}]"))
                            .unwrap();
                        (0..all.length())
                            .map(move |i| all.item(i).unwrap().unchecked_into::<Element>())
                    }),
            );
    for element in elements {
        let values = ["role", "aria-label", "tabindex"].map(|name| element.get_attribute(name));
        if values.iter().any(Option::is_some) {
            found.push((element.get_attribute("data-slot").unwrap(), values));
        }
    }
    assert_eq!(found.len(), 1, "{found:?}");
    found.remove(0)
}

fn one_viewport(role: &str, name: Option<&str>) -> (String, [Option<String>; 3]) {
    (
        "scroll-area-viewport".into(),
        [Some(role.into()), name.map(Into::into), Some("0".into())],
    )
}

#[wasm_bindgen_test]
async fn an_area_is_one_element_with_a_role_a_name_and_a_tab_stop() {
    for label in [Some("Release notes"), None, Some(" ")] {
        let mut area = area().horizontal_scrollbar();
        if let Some(label) = label {
            area = area.label(label);
        }
        let (host, mount) = mount(area);
        let (root, viewport) = parts(&mount);
        root.set_attribute("style", BOX).unwrap();
        sized(&viewport, "width:500px;height:600px");
        settle().await;
        assert!(shown(&bar(&root, "vertical")) && shown(&bar(&root, "horizontal")));
        let name = label.filter(|label| !label.trim().is_empty());
        let role = if name.is_some() { "region" } else { "group" };
        assert_eq!(named(&root), one_viewport(role, name), "{label:?}");
        host.remove();
    }
}

#[wasm_bindgen_test]
async fn a_live_update_keeps_the_name_on_the_viewport() {
    let (host, mount) = mount_in_body(
        View::new().child(ScrollArea::new().label("Notes").child(Text::new("Short"))),
    );
    let text = {
        let tree = mount.tree();
        let view = tree.get(tree.root()).unwrap().children[0];
        let area = tree.get(view).unwrap().children[0];
        tree.get(area).unwrap().children[0]
    };
    let root = find(mount.root(), "[data-slot=scroll-area]");
    assert!(mount.set_text(text, &"long words ".repeat(200)).unwrap());
    settle().await;
    assert_eq!(named(&root), one_viewport("region", Some("Notes")));
    host.remove();
}

#[wasm_bindgen_test]
async fn a_windowed_area_has_its_name_on_the_viewport() {
    let (host, mount) = mount(
        ScrollArea::windowed(100, 20.try_into().unwrap(), |i| {
            Text::new(format!("Row {i}"))
        })
        .class("h-48")
        .label("Rows"),
    );
    let (root, _) = parts(&mount);
    settle().await;
    // No Tab stop check: it stays -1, set before the first rows exist.
    let (slot, [role, name, _]) = named(&root);
    assert_eq!(slot, "scroll-area-viewport");
    assert_eq!(role.as_deref(), Some("region"));
    assert_eq!(name.as_deref(), Some("Rows"));
    host.remove();
}

#[wasm_bindgen_test]
async fn a_height_a_max_height_and_a_full_height_all_scroll() {
    for style in ["height:100px", "max-height:100px", "height:100%"] {
        let (host, mount) = mount(area());
        mount.root().set_attribute("style", "height:100px").unwrap();
        let (root, viewport) = parts(&mount);
        root.set_attribute("style", style).unwrap();
        sized(&viewport, "height:500px");
        settle().await;
        assert_eq!(root.offset_height(), 100, "{style}");
        assert_eq!(viewport.client_height(), 98, "{style}");
        assert_eq!(viewport.scroll_height(), 500, "{style}");
        assert!(shown(&bar(&root, "vertical")), "{style}");
        host.remove();
    }
}

#[wasm_bindgen_test]
fn the_class_is_split_between_root_and_viewport() {
    let (host, mount) = mount(ScrollArea::new().class("h-72 w-48 flex flex-col gap-4 md:p-4"));
    let (root, viewport) = parts(&mount);
    assert_eq!(
        root.class_name(),
        "scroll-area scroll-area-framed h-72 w-48"
    );
    assert_eq!(
        viewport.class_name(),
        "scroll-area-viewport flex flex-col gap-4 md:p-4"
    );
    host.remove();
}

#[wasm_bindgen_test]
fn a_frameless_area_is_one_element() {
    let core = mikui_core::components::Mikui::new().child(area());
    let (mut tree, _) = core.into_parts();
    let id = tree.get(tree.root()).unwrap().children[0];
    tree.set_presentation(id, Frameless);
    let owner = Rc::new(RefCell::new(tree));
    let wrapper = render_tree(
        &owner.borrow(),
        &document(),
        &WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )
    .unwrap();
    let element = wrapper.first_element_child().unwrap();
    assert_eq!(element.class_name(), "scroll-area border rounded-md");
    assert!(!element.has_attribute("data-slot"));
    assert_eq!(element.child_element_count(), 1);
    assert!(wrapper
        .query_selector("[data-slot^=scroll-area]")
        .unwrap()
        .is_none());
    dispose_windowed_collections(&wrapper);
}

#[wasm_bindgen_test]
async fn a_disposed_area_updates_no_more() {
    let (host, mount) = mount(area());
    let (root, viewport) = parts(&mount);
    root.set_attribute("style", BOX).unwrap();
    sized(&viewport, "height:1912px");
    settle().await;
    let grip = thumb(&bar(&root, "vertical"));
    let before = grip.get_attribute("style");

    dispose_windowed_collections(&root);
    viewport.set_scroll_top(100);
    sized(&viewport, "height:600px");
    settle().await;
    assert_eq!(grip.get_attribute("style"), before);
    host.remove();
}

#[wasm_bindgen_test]
fn a_hidden_area_takes_no_room() {
    let (host, mount) = mount(ScrollArea::new().class("hidden"));
    let (root, _) = parts(&mount);
    assert!(!shown(&root));
    host.remove();
}

#[wasm_bindgen_test]
async fn a_dropped_mount_stops_the_bars() {
    let (host, mount) = mount(area());
    let (root, viewport) = parts(&mount);
    root.set_attribute("style", BOX).unwrap();
    sized(&viewport, "height:1912px");
    settle().await;
    let track = bar(&root, "vertical");
    let styles = || {
        (
            track.get_attribute("style"),
            thumb(&track).get_attribute("style"),
        )
    };
    let before = styles();

    drop(mount);
    viewport.set_scroll_top(100);
    viewport
        .dispatch_event(&web_sys::Event::new("scroll").unwrap())
        .unwrap();
    settle().await;
    assert_eq!(styles(), before);
    host.remove();
}

/// Dispatches a pointer event `at` px from the left and the top of `bar`.
/// Returns whether its default was prevented.
fn pointer(
    target: &Element,
    bar: &Element,
    kind: &str,
    at: [f64; 2],
    id: i32,
    button: i16,
) -> bool {
    let rect = bar.get_bounding_client_rect();
    let init = PointerEventInit::new();
    init.set_bubbles(true);
    init.set_cancelable(true);
    init.set_pointer_id(id);
    init.set_is_primary(true);
    init.set_pointer_type("mouse");
    init.set_button(button);
    init.set_buttons(u16::from(kind != "pointerup"));
    init.set_client_x((rect.left() + at[0]).round() as i32);
    init.set_client_y((rect.top() + at[1]).round() as i32);
    let event = PointerEvent::new_with_event_init_dict(kind, &init).unwrap();
    !target.dispatch_event(&event).unwrap()
}

/// Whether the wheel's default was prevented.
fn wheel(target: &Element, delta: [f64; 2], mode: u32, ctrl: bool) -> bool {
    let init = WheelEventInit::new();
    init.set_bubbles(true);
    init.set_cancelable(true);
    init.set_delta_x(delta[0]);
    init.set_delta_y(delta[1]);
    init.set_delta_mode(mode);
    init.set_ctrl_key(ctrl);
    let event = WheelEvent::new_with_event_init_dict("wheel", &init).unwrap();
    !target.dispatch_event(&event).unwrap()
}

fn mousedown(target: &Element) -> bool {
    let init = MouseEventInit::new();
    init.set_bubbles(true);
    init.set_cancelable(true);
    let event = MouseEvent::new_with_mouse_event_init_dict("mousedown", &init).unwrap();
    !target.dispatch_event(&event).unwrap()
}

fn near(actual: i32, expected: f64) {
    assert!(
        (f64::from(actual) - expected).abs() <= 4.,
        "{actual} is not {expected}"
    );
}

/// The demo's size: track 286, thumb 42.5, travel 241.5, largest offset 1626.
async fn tall() -> (Element, DomMount, HtmlElement, HtmlElement, HtmlElement) {
    let (host, mount) = mount(area());
    let (root, viewport) = parts(&mount);
    root.set_attribute("style", BOX).unwrap();
    sized(&viewport, "height:1912px");
    settle().await;
    let track = bar(&root, "vertical");
    (host, mount, root, viewport, track)
}

#[wasm_bindgen_test]
async fn a_press_on_the_track_centres_the_thumb_and_goes_on_as_a_drag() {
    let (host, _mount, root, viewport, track) = tall().await;
    let offset = |at: f64| (at - 21.25 - 1.) / 241.5 * 1626.;
    for at in [200., 80.] {
        pointer(&track, &track, "pointerdown", [5., at], 1, 0);
        near(viewport.scroll_top(), offset(at));
        settle().await;
        let grip = place(&root, &thumb(&track));
        assert!((grip[1] + grip[3] / 2. - 1. - at).abs() < 1., "{grip:?}");
        pointer(&track, &track, "pointermove", [5., at + 24.], 1, 0);
        near(viewport.scroll_top(), offset(at + 24.));
        pointer(&track, &track, "pointerup", [5., at + 24.], 1, 0);
    }
    let after = viewport.scroll_top();
    pointer(&track, &track, "pointermove", [5., 250.], 1, 0);
    assert_eq!(viewport.scroll_top(), after);
    host.remove();
}

#[wasm_bindgen_test]
async fn a_press_between_two_pixels_counts_its_fraction() {
    let (host, _mount, _root, viewport, track) = tall().await;
    let top = track.get_bounding_client_rect().top().round();
    let press = |y: f64| {
        let init = PointerEventInit::new();
        init.set_bubbles(true);
        init.set_pointer_id(1);
        init.set_buttons(1);
        js_sys::Reflect::set(&init, &"clientY".into(), &(top + y).into()).unwrap();
        let down = PointerEvent::new_with_event_init_dict("pointerdown", &init).unwrap();
        track.dispatch_event(&down).unwrap();
        pointer(&track, &track, "pointerup", [5., y], 1, 0);
        viewport.scroll_top()
    };
    let whole = press(200.);
    let moved = f64::from(press(200.75) - whole);
    assert!((moved - 0.75 / 241.5 * 1626.).abs() <= 1., "{moved}");
    host.remove();
}

#[wasm_bindgen_test]
async fn a_thumb_drag_stays_in_range_and_belongs_to_one_pointer() {
    let (host, _mount, _root, viewport, track) = tall().await;
    let grip = thumb(&track);
    let step = |px: f64| px / 241.5 * 1626.;
    viewport.set_scroll_top(100);
    settle().await;

    // The right button.
    pointer(&grip, &track, "pointerdown", [5., 30.], 1, 2);
    pointer(&grip, &track, "pointermove", [5., 90.], 1, 0);
    pointer(&track, &track, "pointerdown", [5., 200.], 1, 2);
    assert_eq!(viewport.scroll_top(), 100);

    pointer(&grip, &track, "pointerdown", [5., 30.], 1, 0);
    assert_eq!(viewport.scroll_top(), 100);
    // A second pointer.
    pointer(&track, &track, "pointerdown", [5., 200.], 2, 0);
    pointer(&track, &track, "pointermove", [5., 220.], 2, 0);
    assert_eq!(viewport.scroll_top(), 100);
    pointer(&track, &track, "pointermove", [5., 60.], 1, 0);
    near(viewport.scroll_top(), 100. + step(30.));
    pointer(&track, &track, "pointermove", [5., 999.], 1, 0);
    assert_eq!(viewport.scroll_top(), 1626);
    pointer(&track, &track, "pointermove", [5., -999.], 1, 0);
    assert_eq!(viewport.scroll_top(), 0);

    // Content that grows gives the range at the move.
    sized(&viewport, "height:3000px");
    pointer(&track, &track, "pointermove", [5., 999.], 1, 0);
    assert_eq!(viewport.scroll_top(), 2714);
    pointer(&track, &track, "pointerup", [5., 999.], 1, 0);

    for end in ["pointercancel", "lostpointercapture"] {
        viewport.set_scroll_top(100);
        pointer(&grip, &track, "pointerdown", [5., 30.], 3, 0);
        pointer(&track, &track, end, [5., 30.], 3, 0);
        pointer(&track, &track, "pointermove", [5., 90.], 3, 0);
        assert_eq!(viewport.scroll_top(), 100, "{end}");
    }

    // A bar that disappears ends the drag.
    pointer(&grip, &track, "pointerdown", [5., 30.], 4, 0);
    sized(&viewport, "height:10px");
    settle().await;
    assert!(!shown(&track));
    sized(&viewport, "height:1912px");
    settle().await;
    pointer(&track, &track, "pointermove", [5., 90.], 4, 0);
    assert_eq!(viewport.scroll_top(), 0);
    host.remove();
}

#[wasm_bindgen_test]
async fn the_horizontal_bar_follows_the_pointer_in_both_directions() {
    for rtl in [false, true] {
        let (host, mount) = mount(area().horizontal_scrollbar());
        if rtl {
            host.set_attribute("dir", "rtl").unwrap();
        }
        let (root, viewport) = parts(&mount);
        root.set_attribute("style", BOX).unwrap();
        sized(&viewport, "width:500px;height:600px");
        settle().await;
        let track = bar(&root, "horizontal");
        let sign = if rtl { -1. } else { 1. };
        // Track 180, thumb 68.4, travel 109.6, largest offset 310.
        let from_start = |x: f64| if rtl { 180. - x } else { x };
        let grip = thumb(&track);
        // No pointer 7 exists, so its capture fails.
        pointer(&grip, &track, "pointerdown", [from_start(20.), 5.], 7, 0);
        pointer(&track, &track, "pointermove", [from_start(60.), 5.], 7, 0);
        near(viewport.scroll_left(), sign * 40. / 109.6 * 310.);
        pointer(&track, &track, "pointermove", [from_start(999.), 5.], 7, 0);
        near(viewport.scroll_left(), sign * 310.);
        pointer(&track, &track, "pointerup", [from_start(999.), 5.], 7, 0);

        pointer(&track, &track, "pointerdown", [from_start(80.), 5.], 7, 0);
        near(viewport.scroll_left(), sign * (80. - 35.2) / 109.6 * 310.);
        pointer(&track, &track, "pointermove", [from_start(-99.), 5.], 7, 0);
        near(viewport.scroll_left(), 0.);
        pointer(&track, &track, "pointerup", [from_start(-99.), 5.], 7, 0);
        host.remove();
    }
}

#[wasm_bindgen_test]
async fn a_wheel_over_a_bar_scrolls_its_axis_and_chains_at_an_edge() {
    for rtl in [false, true] {
        let (host, mount) = mount(area().horizontal_scrollbar());
        if rtl {
            host.set_attribute("dir", "rtl").unwrap();
        }
        let (root, viewport) = parts(&mount);
        root.set_attribute("style", BOX).unwrap();
        sized(&viewport, "width:500px;height:600px");
        settle().await;
        let (down, across) = (bar(&root, "vertical"), bar(&root, "horizontal"));
        // Toward the end of the line.
        let end = if rtl { -1. } else { 1. };

        for (bar, forward, at_start) in [
            (&down, [0., 40.], [0., -40.]),
            (&across, [40. * end, 0.], [-40. * end, 0.]),
        ] {
            let now = || {
                if bar == &down {
                    viewport.scroll_top()
                } else {
                    viewport.scroll_left().abs()
                }
            };
            assert!(!wheel(bar, at_start, 0, false), "at the start");
            assert!(!wheel(bar, forward, 0, true), "ctrl");
            assert!(
                !wheel(bar, [forward[1], forward[0]], 0, false),
                "other axis"
            );
            assert_eq!(now(), 0);
            assert!(wheel(&thumb(bar), forward, 0, false));
            assert_eq!(now(), 40);
            // Two lines.
            assert!(wheel(bar, [forward[0] / 20., forward[1] / 20.], 1, false));
            assert_eq!(now(), 120);
            assert!(wheel(bar, [forward[0] * 99., forward[1] * 99.], 0, false));
            assert!(!wheel(bar, forward, 0, false), "at the end");
        }
        assert_eq!(viewport.scroll_top(), 314);
        assert_eq!(viewport.scroll_left().abs(), 310);
        host.remove();
    }
}

#[wasm_bindgen_test]
async fn a_press_on_a_bar_keeps_the_focus_and_the_selection() {
    let (host, _mount, _root, _viewport, track) = tall().await;
    for target in [track.clone(), thumb(&track)] {
        assert!(mousedown(&target));
        // The press goes on to what closes a popup elsewhere.
        for kind in ["pointerdown", "pointerup"] {
            assert!(!pointer(&target, &track, kind, [5., 100.], 1, 0));
        }
    }
    let style = web_sys::window()
        .unwrap()
        .get_computed_style(&track)
        .unwrap()
        .unwrap();
    for (name, value) in [("touch-action", "none"), ("user-select", "none")] {
        assert_eq!(style.get_property_value(name).unwrap(), value);
    }
    assert_eq!(style.get_property_value("pointer-events").unwrap(), "auto");
    host.remove();
}

#[wasm_bindgen_test]
async fn a_drag_ends_with_its_area_and_no_listener_stays() {
    let (host, _mount, root, viewport, track) = tall().await;
    let grip = thumb(&track);
    pointer(&grip, &track, "pointerdown", [5., 30.], 1, 0);
    root.remove();
    pointer(&track, &track, "pointermove", [5., 90.], 1, 0);
    settle().await;
    pointer(&track, &track, "pointerup", [5., 90.], 1, 0);
    host.append_child(&root).unwrap();
    settle().await;

    dispose_windowed_collections(&root);
    viewport.set_scroll_top(100);
    pointer(&grip, &track, "pointerdown", [5., 30.], 1, 0);
    pointer(&track, &track, "pointermove", [5., 90.], 1, 0);
    pointer(&track, &track, "pointerdown", [5., 200.], 1, 0);
    assert!(!mousedown(&track));
    assert!(!wheel(&track, [0., 40.], 0, false));
    assert_eq!(viewport.scroll_top(), 100);
    host.remove();
}

/// A drag of the mouse by `by` px.
fn swipe(target: &Element, by: [f64; 2]) {
    let rect = target.get_bounding_client_rect();
    let at = [rect.width() / 2., rect.height() / 2.];
    pointer(target, target, "pointerdown", at, 1, 0);
    let to = [at[0] + by[0], at[1] + by[1]];
    pointer(target, target, "pointermove", to, 1, 0);
    pointer(target, target, "pointerup", to, 1, 0);
}

fn tall_area() -> ScrollArea {
    ScrollArea::new().child(View::new().child(Text::new("long words ".repeat(300))))
}

fn mount_in_body<C: mikui_core::components::Component + 'static>(child: C) -> (Element, DomMount) {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let mount = Mikui::new().unwrap().child(child).mount().unwrap();
    host.remove_attribute("id").unwrap();
    (host, mount)
}

#[wasm_bindgen_test]
async fn a_press_on_a_bar_inside_a_drawer_or_a_carousel_starts_no_swipe() {
    let (host, mount) =
        mount_in_body(Drawer::new(Button::new("Open"), "Title").child(tall_area().class("h-32")));
    find(mount.root(), "button").click();
    settle().await;
    let body = document().body().unwrap();
    let panel = find(&body, "dialog[open][data-slot=drawer-content]");
    let track = find(&panel, "[data-slot=scroll-area-scrollbar]");
    let down = [0., 400.];
    swipe(&track, down);
    assert!(panel.has_attribute("open"), "the bar swiped the drawer");
    // The same drag beside the bar does close it.
    swipe(&panel, down);
    assert!(!panel.has_attribute("open"));
    drop(mount);
    host.remove();

    let (host, mount) = mount_in_body(
        Carousel::new(Button::new("Back"), Button::new("Next"))
            .slide(tall_area().class("h-32"))
            .slide(Text::new("Two")),
    );
    settle().await;
    let next = find(mount.root(), "[data-slot=carousel-next]");
    let back = find(mount.root(), "[data-slot=carousel-previous]");
    let unmoved = || back.has_attribute("disabled") && !next.has_attribute("disabled");
    assert!(unmoved());
    let left = [-200., 0.];
    swipe(
        &find(mount.root(), "[data-slot=scroll-area-scrollbar]"),
        left,
    );
    assert!(unmoved(), "the bar swiped the carousel");
    swipe(
        &find(mount.root(), "[data-slot=scroll-area-viewport]"),
        left,
    );
    assert!(!unmoved());
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
async fn a_wheel_chains_at_an_edge_of_a_fractional_size() {
    for rtl in [false, true] {
        for part in [0.2, 0.4, 0.5, 0.6, 0.8] {
            let (host, mount) = mount(area().horizontal_scrollbar());
            if rtl {
                host.set_attribute("dir", "rtl").unwrap();
            }
            let (root, viewport) = parts(&mount);
            root.set_attribute(
                "style",
                &format!("width:{}px;height:{}px", 192. + part, 288. + part),
            )
            .unwrap();
            sized(
                &viewport,
                &format!("width:{}px;height:{}px", 500.7 - part, 600.7 - part),
            );
            settle().await;
            viewport.set_scroll_left(if rtl { -9999 } else { 9999 });
            viewport.set_scroll_top(9999);
            settle().await;
            let end = if rtl { -40. } else { 40. };
            let down = bar(&root, "vertical");
            let across = bar(&root, "horizontal");
            assert!(!wheel(&down, [0., 40.], 0, false), "down {part} {rtl}");
            assert!(!wheel(&across, [end, 0.], 0, false), "across {part} {rtl}");
            // Back toward the start the bar still takes it.
            assert!(wheel(&down, [0., -40.], 0, false), "up {part} {rtl}");
            assert!(wheel(&across, [-end, 0.], 0, false), "back {part} {rtl}");
            host.remove();
        }
    }
}

#[wasm_bindgen_test]
async fn an_absolute_child_scrolls_with_the_content() {
    let (host, mount) = mount(area());
    let (root, viewport) = parts(&mount);
    root.set_attribute("style", BOX).unwrap();
    sized(&viewport, "height:1912px");
    let child = document().create_element("div").unwrap();
    child
        .set_attribute("style", "position:absolute;top:50px;left:0;height:10px")
        .unwrap();
    viewport
        .first_element_child()
        .unwrap()
        .append_child(&child)
        .unwrap();
    settle().await;
    let top = || child.get_bounding_client_rect().top();
    let before = top();
    viewport.set_scroll_top(30);
    settle().await;
    assert!(
        (before - top() - 30.).abs() < 0.5,
        "moved {}",
        before - top()
    );
    let held = child.unchecked_ref::<HtmlElement>().offset_parent();
    assert!(held.as_ref() == Some(viewport.as_ref()));
    host.remove();
}

/// Dispatches a pointer event at the client point `at`, fractions kept.
fn pointer_at(target: &Element, kind: &str, at: [f64; 2]) {
    let init = PointerEventInit::new();
    init.set_bubbles(true);
    init.set_pointer_id(1);
    init.set_buttons(u16::from(kind != "pointerup"));
    for (name, value) in [("clientX", at[0]), ("clientY", at[1])] {
        js_sys::Reflect::set(&init, &name.into(), &value.into()).unwrap();
    }
    let event = PointerEvent::new_with_event_init_dict(kind, &init).unwrap();
    target.dispatch_event(&event).unwrap();
}

/// The thumb's centre on the screen.
fn centre(track: &HtmlElement) -> [f64; 2] {
    let rect = thumb(track).get_bounding_client_rect();
    [
        rect.left() + rect.width() / 2.,
        rect.top() + rect.height() / 2.,
    ]
}

#[wasm_bindgen_test]
async fn a_press_and_a_drag_follow_the_pointer_in_a_scaled_area() {
    for (orientation, rtl) in [
        ("vertical", false),
        ("horizontal", false),
        ("horizontal", true),
    ] {
        let (host, mount) = mount(area().horizontal_scrollbar());
        host.set_attribute("style", "transform:scale(2);transform-origin:0 0")
            .unwrap();
        if rtl {
            host.set_attribute("dir", "rtl").unwrap();
        }
        let (root, viewport) = parts(&mount);
        root.set_attribute("style", BOX).unwrap();
        sized(&viewport, "width:500px;height:600px");
        settle().await;
        let track = bar(&root, orientation);
        let axis = usize::from(orientation == "vertical");
        let toward_end = if rtl { -1. } else { 1. };

        let rect = track.get_bounding_client_rect();
        let mut press = [
            rect.left() + rect.width() / 2.,
            rect.top() + rect.height() / 2.,
        ];
        let length = [rect.width(), rect.height()][axis];
        press[axis] += toward_end * length * 0.05;
        pointer_at(&track, "pointerdown", press);
        settle().await;
        let at = centre(&track)[axis];
        assert!(
            (at - press[axis]).abs() <= 2.,
            "{orientation} {rtl}: the thumb is at {at}, pressed at {}",
            press[axis]
        );

        let mut to = press;
        to[axis] += toward_end * 20.;
        pointer_at(&track, "pointermove", to);
        settle().await;
        let moved = (centre(&track)[axis] - at) * toward_end;
        assert!(
            (moved - 20.).abs() <= 2.,
            "{orientation} {rtl}: the thumb moved {moved}"
        );
        pointer_at(&track, "pointerup", to);
        host.remove();
    }
}

#[wasm_bindgen_test]
async fn an_unscaled_area_of_a_fractional_size_has_scale_one() {
    let (host, mount) = mount(area());
    let (root, viewport) = parts(&mount);
    // The track is 98.5 px long; a rounded size would be 0.5% off.
    root.set_attribute("style", "width:192px;height:100.5px")
        .unwrap();
    sized(&viewport, "height:1912px");
    settle().await;
    let track = bar(&root, "vertical");
    assert_eq!(track.get_bounding_client_rect().height(), 98.5);
    let client = f64::from(viewport.client_height());
    // The shortest thumb, 16 px.
    let each = (1912. - client) / (client - 18.);
    let [x, y] = centre(&track);
    pointer_at(&thumb(&track), "pointerdown", [x, y]);
    pointer_at(&track, "pointermove", [x, y + 60.]);
    let offset = f64::from(viewport.scroll_top());
    assert!(
        (offset - 60. * each).abs() <= 1.,
        "{offset} is not {}",
        60. * each
    );
    pointer_at(&track, "pointerup", [x, y + 60.]);
    host.remove();
}
