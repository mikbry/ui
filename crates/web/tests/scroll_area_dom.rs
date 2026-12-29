#![cfg(target_arch = "wasm32")]
//! A framed Scroll Area in the DOM: root, viewport and drawn bars (#1428).

use std::{cell::RefCell, rc::Rc};

use mikui_core::components::{Button, ScrollArea, Text, View};
use mikui_runtime::view_geometry::Frameless;
use mikui_web::prelude::*;
use mikui_web::render::{dispose_windowed_collections, render_tree, WebRendererRegistry};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use wasm_bindgen_test::*;
use web_sys::{Element, HtmlElement};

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
