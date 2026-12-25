#![cfg(target_arch = "wasm32")]
//! The DOM projection of a retained `Drawer`: the text style of its header and
//! the height of its panel.
//!
//! Runs against the DOM, so it needs a real browser:
//! `wasm-pack test --headless --chrome crates/web`.

use mikui_core::components::{Button, Drawer, Mikui as CoreMikui, View};
use mikui_runtime::AppTree;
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

fn open(drawer: Drawer) -> (Page, web_sys::HtmlElement) {
    let css = document().create_element("style").expect("style");
    // With the reset and the utilities that an application's page has.
    css.set_text_content(Some(&format!(
        "{} p {{ margin: 0 }} .flex {{ display: flex }} .flex-col {{ flex-direction: column }}",
        mikui_web::DEFAULT_COMPONENT_CSS
    )));
    let (tree, _) = CoreMikui::new().child(drawer).into_parts();
    let tree: Rc<RefCell<AppTree>> = Rc::new(RefCell::new(tree));
    let wrapper = render_tree(
        &tree.borrow(),
        &document(),
        &WebRendererRegistry::with_defaults(),
        "",
        &tree,
    )
    .expect("render_tree");
    let body = document().body().expect("body");
    body.append_child(&css).expect("append");
    body.append_child(&wrapper).expect("append");
    find(&wrapper, "button").click();
    let panel = find(&body, "dialog[open][data-slot=drawer-content]");
    (Page(vec![css, wrapper]), panel)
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

fn text_style(panel: &web_sys::Element, slot: &str) -> [String; 2] {
    let text = find(panel, &format!("[data-slot={slot}]"));
    ["font-size", "font-weight"].map(|property| style(&text, property))
}

#[wasm_bindgen_test]
fn the_title_and_the_description_take_the_text_style_of_the_recipe() {
    let drawer = || Drawer::new(Button::new("Open"), "Title").description("Description");
    let (page, panel) = open(drawer());
    assert_eq!(text_style(&panel, "drawer-title"), ["16px", "500"]);
    assert_eq!(text_style(&panel, "drawer-description"), ["14px", "400"]);
    drop(page);

    let mut recipe = mikui_style::drawer::drawer();
    recipe.title = "text-2xl font-semibold";
    recipe.description = "text-xs text-destructive";
    let (_page, panel) = open(drawer().recipe(recipe));
    assert_eq!(text_style(&panel, "drawer-title"), ["24px", "600"]);
    assert_eq!(text_style(&panel, "drawer-description"), ["12px", "400"]);
}

#[wasm_bindgen_test]
fn a_bottom_panel_is_as_high_as_its_content() {
    let (_page, panel) = open(
        Drawer::new(Button::new("Open"), "Title")
            .child(View::new())
            .close(Button::new("Done")),
    );
    let bottom = |element: &web_sys::Element| element.get_bounding_client_rect().bottom();
    let footer = find(&panel, "[data-slot=drawer-footer]");
    assert!((bottom(&panel) - bottom(&footer) - 1.0).abs() < 0.6);
    let view = web_sys::window().expect("window").inner_height();
    let view = view.expect("height").as_f64().expect("number");
    assert!((bottom(&panel) - (view - 8.0)).abs() < 0.6);
    let parts: f64 = ["drawer-header", "drawer-body", "drawer-footer"]
        .iter()
        .map(|slot| {
            find(&panel, &format!("[data-slot={slot}]"))
                .get_bounding_client_rect()
                .height()
        })
        .sum();
    assert!(panel.get_bounding_client_rect().height() - parts - 2.0 < 0.6);
}
