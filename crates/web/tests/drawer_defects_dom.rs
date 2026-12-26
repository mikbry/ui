#![cfg(target_arch = "wasm32")]
//! The page's style of an open `Drawer` follows the edge and the breakpoint
//! that its geometry follows.
//!
//! A test cannot size its window, so the breakpoints are set from the width it
//! has: below it, above it, or between it and what a scrollbar leaves.
//!
//! The expected values are the reference's: a header's gap is `gap-0.5` below
//! the breakpoint and `md:gap-1.5` from it; it is centered on a top or bottom
//! panel at any width, and below the breakpoint only there; a centered panel
//! is a dialog with `p-6` and `gap-6`, the same on either side of it.

use mikui_core::components::{
    drawer::{Edge, SnapPoint},
    Button, Drawer, Mikui as CoreMikui, View,
};
use mikui_runtime::reconcile::reconcile;
use mikui_runtime::tree::Retired;
use mikui_runtime::{AppTree, Direction};
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

struct Page(Vec<web_sys::Element>);

impl Drop for Page {
    fn drop(&mut self) {
        for element in &self.0 {
            element.remove();
        }
    }
}

fn open(drawer: Drawer, dir: &str) -> (Page, web_sys::HtmlElement, Rc<RefCell<AppTree>>) {
    let css = format!(
        "{} p {{ margin: 0 }} .flex {{ display: flex }} .flex-col {{ flex-direction: column }} \
         .hidden {{ display: none }} @media (min-width: 768px) {{ .md\\:flex {{ display: flex }} \
         .md\\:hidden {{ display: none }} }}",
        mikui_web::DEFAULT_COMPONENT_CSS
    );
    open_with(drawer, dir, &css)
}

fn open_with(
    drawer: Drawer,
    dir: &str,
    sheet: &str,
) -> (Page, web_sys::HtmlElement, Rc<RefCell<AppTree>>) {
    // A failed case never drops its page: remove what it left.
    let left = document()
        .query_selector_all("[data-case]")
        .expect("selector");
    for index in 0..left.length() {
        let node = left.item(index).expect("node");
        node.unchecked_into::<web_sys::Element>().remove();
    }
    let css = document().create_element("style").expect("style");
    css.set_attribute("data-case", "").expect("mark");
    css.set_text_content(Some(sheet));
    let (mut tree, _) = CoreMikui::new().child(drawer).into_parts();
    if dir == "rtl" {
        let root = tree.get(tree.root()).expect("root").children[0];
        assert!(tree.set_direction(root, Some(Direction::Rtl)));
    }
    let tree: Rc<RefCell<AppTree>> = Rc::new(RefCell::new(tree));
    let wrapper = render_tree(
        &tree.borrow(),
        &document(),
        &WebRendererRegistry::with_defaults(),
        "",
        &tree,
    )
    .expect("render_tree");
    wrapper.set_attribute("data-case", "").expect("mark");
    let body = document().body().expect("body");
    body.append_child(&css).expect("append");
    body.append_child(&wrapper).expect("append");
    find(&wrapper, "button").click();
    let panel = find(&wrapper, "dialog[open][data-slot=drawer-content]");
    (Page(vec![css, wrapper]), panel, tree)
}

fn find(root: &web_sys::Element, selector: &str) -> web_sys::HtmlElement {
    root.query_selector(selector)
        .expect("selector")
        .unwrap_or_else(|| panic!("no {selector}"))
        .dyn_into()
        .expect("html element")
}

fn style(element: &web_sys::Element, property: &str) -> String {
    web_sys::window()
        .expect("window")
        .get_computed_style(element)
        .expect("style")
        .expect("style")
        .get_property_value(property)
        .expect("property")
}

/// The width the page's media queries see.
fn window_width() -> f32 {
    web_sys::window()
        .expect("window")
        .inner_width()
        .expect("width")
        .as_f64()
        .expect("number") as f32
}

/// Below this window, whatever its size.
fn below() -> f32 {
    window_width() - 100.0
}

/// Above this window, whatever its size.
fn above() -> f32 {
    window_width() + 200.0
}

fn drawer(side: Edge, wide: Edge, breakpoint: f32) -> Drawer {
    let mut recipe = mikui_style::drawer::drawer();
    recipe.geometry.breakpoint = breakpoint;
    Drawer::new(Button::new("Open"), "Title")
        .description("Description")
        .placeholder()
        .close(Button::new("Done"))
        .side(side)
        .wide_side(wide)
        .recipe(recipe)
}

/// The header's gap and alignment, the placeholder's `flex-grow`, the close
/// button's display, and the panel's own padding and gap.
fn read(panel: &web_sys::Element) -> [String; 7] {
    let header = find(panel, "[data-slot=drawer-header]");
    let placeholder = find(panel, "[data-slot=drawer-placeholder]");
    let close = panel
        .query_selector("[data-slot=drawer-close-button]")
        .expect("selector")
        .map_or_else(|| "none".into(), |close| style(&close, "display"));
    [
        style(&header, "row-gap"),
        style(&header, "text-align"),
        style(&placeholder, "flex-grow"),
        close,
        style(panel, "padding-top"),
        style(panel, "padding-left"),
        style(panel, "row-gap"),
    ]
}

fn styles(drawer: Drawer, dir: &str) -> [String; 7] {
    let (_page, panel, _) = open(drawer, dir);
    read(&panel)
}

/// What a panel on `edge` has, below the breakpoint or from it.
fn expected(edge: Edge, wide: bool) -> [String; 7] {
    let centered = edge == Edge::Center;
    [
        if wide || centered { "6px" } else { "2px" },
        // A top or bottom panel centers its header at any width.
        if matches!(edge, Edge::Top | Edge::Bottom) {
            "center"
        } else {
            "start"
        },
        if matches!(edge, Edge::Left | Edge::Right) {
            "1"
        } else {
            "0"
        },
        if centered { "flex" } else { "none" },
        if centered { "24px" } else { "0px" },
        if centered { "24px" } else { "0px" },
        if centered { "24px" } else { "normal" },
    ]
    .map(str::to_owned)
}

const EDGES: [Edge; 4] = [Edge::Top, Edge::Right, Edge::Bottom, Edge::Left];

/// With the default breakpoint the stylesheet and the geometry switch together,
/// in a window that no scrollbar narrows to below it.
#[wasm_bindgen_test]
fn at_the_default_breakpoint_the_style_follows_the_edge() {
    let wide_window = window_width() >= 768.0;
    for dir in ["ltr", "rtl"] {
        for side in EDGES {
            for wide in EDGES {
                let edge = if wide_window { wide } else { side };
                assert_eq!(
                    styles(drawer(side, wide, 768.0), dir),
                    expected(edge, wide_window),
                    "{dir} {side:?} to {wide:?}"
                );
            }
        }
    }
}

#[wasm_bindgen_test]
fn past_a_lower_breakpoint_a_left_panel_has_the_wide_style_of_its_edge() {
    let found = styles(drawer(Edge::Bottom, Edge::Left, below()), "ltr");
    assert_eq!(found, expected(Edge::Left, true));
}

#[wasm_bindgen_test]
fn past_a_lower_breakpoint_a_bottom_panel_has_the_wide_style_of_its_edge() {
    let found = styles(drawer(Edge::Left, Edge::Bottom, below()), "ltr");
    assert_eq!(found, expected(Edge::Bottom, true));
}

#[wasm_bindgen_test]
fn past_a_lower_breakpoint_a_centered_panel_has_its_close_button() {
    let found = styles(drawer(Edge::Bottom, Edge::Center, below()), "ltr");
    assert_eq!(found[3], "flex", "the close button's display");
}

#[wasm_bindgen_test]
fn past_a_lower_breakpoint_a_centered_panel_has_its_padding() {
    let found = styles(drawer(Edge::Bottom, Edge::Center, below()), "ltr");
    assert_eq!(found[4..], ["24px", "24px", "24px"], "padding and gap");
}

#[wasm_bindgen_test]
fn below_a_higher_breakpoint_a_bottom_panel_is_not_styled_as_its_left_edge() {
    let found = styles(drawer(Edge::Bottom, Edge::Left, above()), "ltr");
    assert_eq!(found, expected(Edge::Bottom, false));
}

#[wasm_bindgen_test]
fn below_a_higher_breakpoint_a_left_panel_is_not_styled_as_its_bottom_edge() {
    let found = styles(drawer(Edge::Left, Edge::Bottom, above()), "ltr");
    assert_eq!(found, expected(Edge::Left, false));
}

#[wasm_bindgen_test]
fn below_a_higher_breakpoint_a_bottom_panel_has_no_close_button() {
    let found = styles(drawer(Edge::Bottom, Edge::Center, above()), "ltr");
    assert_eq!(found[3], "none", "the close button's display");
}

#[wasm_bindgen_test]
fn below_a_higher_breakpoint_a_bottom_panel_has_no_centered_padding() {
    let found = styles(drawer(Edge::Bottom, Edge::Center, above()), "ltr");
    assert_eq!(found[4..], ["0px", "0px", "normal"], "padding and gap");
}

#[wasm_bindgen_test]
fn a_centered_side_is_a_centered_panel_below_the_breakpoint() {
    let found = styles(drawer(Edge::Center, Edge::Bottom, above()), "ltr");
    assert_eq!(found, expected(Edge::Center, false));
    let found = styles(drawer(Edge::Center, Edge::Bottom, below()), "ltr");
    assert_eq!(found, expected(Edge::Bottom, true));
}

#[wasm_bindgen_test]
fn the_narrow_window_handle_follows_the_recipes_breakpoint() {
    for (breakpoint, shown) in [(above(), "flex"), (below(), "none")] {
        let drawer = drawer(Edge::Bottom, Edge::Bottom, breakpoint).mobile_swipe_handle(true);
        let (_page, panel, _) = open(drawer, "ltr");
        let handle = find(&panel, "[data-slot=drawer-handle]");
        assert_eq!(style(&handle, "display"), shown, "from {breakpoint}");
    }
}

/// A nested panel is inside its parent's, and keeps a style of its own.
#[wasm_bindgen_test]
fn a_centered_parent_leaves_a_nested_panel_its_own_style() {
    let inner = drawer(Edge::Bottom, Edge::Left, above());
    let outer = drawer(Edge::Bottom, Edge::Center, below()).footer(inner);
    let (_page, outer, _) = open(outer, "ltr");
    find(
        &outer,
        "[data-slot=drawer-footer] [data-slot=drawer-trigger]",
    )
    .click();
    let inner = find(&outer, "dialog[open][data-slot=drawer-content]");
    assert_eq!(read(&inner), expected(Edge::Bottom, false));
}

/// The application gives an open panel another edge: the tree it renders is
/// reconciled with a new run, and the window reports a size.
fn moved_while_open(from: Edge, to: Edge) {
    let (_page, panel, tree) = open(drawer(from, from, above()), "ltr");
    let (next, _) = CoreMikui::new().child(drawer(to, to, above())).into_parts();
    let (root, next_root) = (tree.borrow().root(), next.root());
    Retired::with_borrow(&tree, |live, retired| {
        reconcile(live, root, next, next_root, retired)
    })
    .expect("reconcile");
    let window = web_sys::window().expect("window");
    window
        .dispatch_event(&web_sys::Event::new("resize").expect("event"))
        .expect("resize");
    let data = panel.get_attribute("data-edge");
    let name = match to {
        Edge::Left => "left",
        Edge::Bottom => "bottom",
        _ => unreachable!(),
    };
    assert_eq!(data.as_deref(), Some(name), "data-edge");
    assert_eq!(read(&panel), expected(to, false));
}

#[wasm_bindgen_test]
fn an_open_panel_moved_to_the_left_takes_the_left_style() {
    moved_while_open(Edge::Bottom, Edge::Left);
}

#[wasm_bindgen_test]
fn an_open_panel_moved_to_the_bottom_takes_the_bottom_style() {
    moved_while_open(Edge::Left, Edge::Bottom);
}

/// Its parts take the spacing of the new edge, not only the panel its name.
#[wasm_bindgen_test]
fn an_open_centered_panel_moved_to_the_bottom_takes_its_spacing() {
    moved_while_open(Edge::Center, Edge::Bottom);
}

/// Run the view again with `next` and have the window report a size.
fn run_again(tree: &Rc<RefCell<AppTree>>, next: Drawer) {
    let (next, _) = CoreMikui::new().child(next).into_parts();
    let (root, next_root) = (tree.borrow().root(), next.root());
    Retired::with_borrow(tree, |live, retired| {
        reconcile(live, root, next, next_root, retired)
    })
    .expect("reconcile");
    resize();
}

fn resize() {
    web_sys::window()
        .expect("window")
        .dispatch_event(&web_sys::Event::new("resize").expect("event"))
        .expect("resize");
}

/// The attributes written below `panel` by a `resize`: any on a part, and on
/// the panel itself those that are not its place in the window.
fn written_by_a_resize(panel: &web_sys::Element) -> Vec<String> {
    let callback = js_sys::Function::new_no_args("");
    let observer = web_sys::MutationObserver::new(&callback).expect("observer");
    let options = web_sys::MutationObserverInit::new();
    options.set_attributes(true);
    options.set_subtree(true);
    observer
        .observe_with_options(panel, &options)
        .expect("observe");
    resize();
    observer
        .take_records()
        .iter()
        .map(|record| record.unchecked_into::<web_sys::MutationRecord>())
        .filter_map(|record| {
            let name = record.attribute_name()?;
            let own = record.target()?.is_same_node(Some(panel));
            (!(own && name == "style")).then_some(name)
        })
        .collect()
}

#[wasm_bindgen_test]
fn a_resize_that_changes_nothing_writes_no_attribute() {
    let (_page, panel, _) = open(drawer(Edge::Bottom, Edge::Center, below()), "ltr");
    assert_eq!(written_by_a_resize(&panel), Vec::<String>::new());
}

#[wasm_bindgen_test]
fn an_open_panel_takes_the_snap_points_of_a_later_run() {
    let of = || drawer(Edge::Bottom, Edge::Bottom, above());
    let (_page, panel, tree) = open(of(), "ltr");
    assert_eq!(panel.get_attribute("data-snaps").as_deref(), Some("false"));
    run_again(&tree, of().snap_points([SnapPoint::Pixels(300.0)]));
    assert_eq!(panel.get_attribute("data-snaps").as_deref(), Some("true"));
}

/// A later run writes what it changed, not what something else did.
#[wasm_bindgen_test]
fn a_later_run_leaves_an_attribute_it_did_not_change() {
    let of = || drawer(Edge::Bottom, Edge::Bottom, above());
    let (_page, panel, tree) = open(of(), "ltr");
    panel.set_attribute("aria-label", "Other").expect("set");
    run_again(&tree, of());
    assert_eq!(panel.get_attribute("aria-label").as_deref(), Some("Other"));
}

/// A media query counts a classic scrollbar and `clientWidth` does not. The
/// media query decides the breakpoint, as in the reference; the panel is still
/// placed inside the width the scrollbar leaves.
#[wasm_bindgen_test]
fn beside_a_scrollbar_the_media_querys_width_decides_the_breakpoint() {
    let root = document().document_element().expect("root");
    let inner = root.client_width() as f32;
    // Whether a scrollbar takes width depends on the system, so the window
    // says that one of 15 px does. The parity check of Drawer has a real one.
    let window = web_sys::window().expect("window");
    let outer = inner + 15.0;
    let real = window.inner_width().expect("width");
    window.set_inner_width(&outer.into()).expect("replaceable");
    // The breakpoint lies between the two widths.
    let (_page, panel, _) = open(drawer(Edge::Bottom, Edge::Center, outer - 5.0), "ltr");
    let found = read(&panel);
    let rect = panel.get_bounding_client_rect();
    window.set_inner_width(&real).expect("restore");
    assert_eq!(found, expected(Edge::Center, true), "{outer} and {inner}");
    // The geometry has switched too: a centered panel, not one on the bottom.
    assert_eq!(rect.width(), 425.0, "the panel's width");
    let middle = rect.x() + rect.width() / 2.0;
    assert!(
        (middle - f64::from(inner) / 2.0).abs() < 1.0,
        "centered at {middle} of {inner}"
    );
}

/// Whether a page without a stylesheet shows the narrow-window handle and the
/// close button, those the panel has.
fn shown_without_a_stylesheet(panel: &web_sys::Element) -> (bool, bool) {
    let shown = |slot: &str| {
        panel
            .query_selector(&format!("[data-slot={slot}]"))
            .expect("selector")
            .is_some_and(|part| style(&part, "display") != "none")
    };
    (shown("drawer-handle"), shown("drawer-close-button"))
}

fn responsive(breakpoint: f32) -> Drawer {
    drawer(Edge::Bottom, Edge::Center, breakpoint).mobile_swipe_handle(true)
}

#[wasm_bindgen_test]
fn without_a_stylesheet_each_side_of_the_breakpoint_shows_its_own_parts() {
    for (breakpoint, handle, close) in [(above(), true, false), (below(), false, true)] {
        let (_page, panel, _) = open_with(responsive(breakpoint), "ltr", "");
        assert_eq!(
            shown_without_a_stylesheet(&panel),
            (handle, close),
            "from {breakpoint}"
        );
    }
}

#[wasm_bindgen_test]
fn without_a_stylesheet_a_later_breakpoint_is_followed() {
    let (_page, panel, tree) = open_with(responsive(above()), "ltr", "");
    run_again(&tree, responsive(below()));
    assert_eq!(shown_without_a_stylesheet(&panel), (false, true));
    run_again(&tree, responsive(above()));
    assert_eq!(shown_without_a_stylesheet(&panel), (true, false));
}

#[wasm_bindgen_test]
fn without_a_stylesheet_a_handle_for_every_width_is_shown() {
    let of = || drawer(Edge::Bottom, Edge::Bottom, below());
    let (_page, panel, tree) = open_with(of().mobile_swipe_handle(true), "ltr", "");
    assert!(!shown_without_a_stylesheet(&panel).0, "for narrow windows");
    run_again(&tree, of().swipe_handle(true));
    assert!(shown_without_a_stylesheet(&panel).0, "for every width");
    run_again(&tree, of().mobile_swipe_handle(true));
    assert!(
        !shown_without_a_stylesheet(&panel).0,
        "for narrow windows again"
    );
}

/// A view can center a panel that is open, and put it back on an edge.
#[wasm_bindgen_test]
fn an_open_panel_that_a_view_centers_has_a_working_close_button() {
    for sheet in [true, false] {
        let of = |edge| drawer(edge, edge, above());
        let (_page, panel, tree) = if sheet {
            open(of(Edge::Bottom), "ltr")
        } else {
            open_with(of(Edge::Bottom), "ltr", "")
        };
        let focused = document().active_element();
        run_again(&tree, of(Edge::Center));
        assert_eq!(document().active_element(), focused, "focus stays");
        let close = find(&panel, "[data-slot=drawer-close-button]");
        let description = find(&panel, "[data-slot=drawer-description]");
        assert_ne!(style(&close, "display"), "none", "sheet {sheet}");
        // A centered panel does not balance its description.
        assert_eq!(style(&description, "text-wrap"), "wrap", "sheet {sheet}");
        run_again(&tree, of(Edge::Bottom));
        assert_eq!(style(&close, "display"), "none", "sheet {sheet}");
        assert_eq!(style(&description, "text-wrap"), "balance", "sheet {sheet}");
        run_again(&tree, of(Edge::Center));
        close.click();
        assert!(!panel.has_attribute("open"), "sheet {sheet}");
    }
}

/// A scroll with no change in the tree writes nothing to a long panel. On a
/// side the panel is as high as the window, so nothing is measured again.
#[wasm_bindgen_test]
fn a_scroll_writes_nothing_to_an_open_panel() {
    let mut list = View::new().class("flex flex-col");
    for index in 0..200 {
        list = list.child(Button::new(format!("Row {index}")));
    }
    let (page, panel, _) = open(drawer(Edge::Left, Edge::Left, above()).child(list), "ltr");
    let body = find(&panel, "[data-slot=drawer-body]");
    let observer =
        web_sys::MutationObserver::new(&js_sys::Function::new_no_args("")).expect("observer");
    let options = web_sys::MutationObserverInit::new();
    options.set_attributes(true);
    options.set_child_list(true);
    options.set_subtree(true);
    // The wrapper holds the trigger too.
    observer
        .observe_with_options(&page.0[1], &options)
        .expect("observe");
    for top in [40, 80, 120] {
        body.set_scroll_top(top);
        assert_eq!(body.scroll_top(), top, "the body did not scroll");
        body.dispatch_event(&web_sys::Event::new("scroll").expect("event"))
            .expect("scroll");
    }
    let written: Vec<_> = observer
        .take_records()
        .iter()
        .map(|record| record.unchecked_into::<web_sys::MutationRecord>())
        .map(|record| record.attribute_name().unwrap_or_else(|| "child".into()))
        .collect();
    assert_eq!(written, Vec::<String>::new());
}
