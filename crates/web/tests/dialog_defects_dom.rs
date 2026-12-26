#![cfg(target_arch = "wasm32")]
//! A long `Dialog` title beside the corner close button.
//!
//! The reference's title box spans the panel less its 16 px of padding on each
//! side, and its button lies 8 px from the corner, 28 px wide: the box ends 20
//! px past the button's start edge. In a panel of 384 px the box is at 16 and
//! 352 wide, and the button starts at 348.

use mikui_core::components::{Dialog, Mikui as CoreMikui};
use mikui_runtime::AppTree;
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

const TITLE: &str = "it is to be or so it is to do as we go to it or so it is to be as we do";

fn find(root: &web_sys::Element, selector: &str) -> web_sys::HtmlElement {
    root.query_selector(selector)
        .expect("selector")
        .unwrap_or_else(|| panic!("no {selector}"))
        .dyn_into()
        .expect("html element")
}

#[wasm_bindgen_test]
fn a_long_title_and_the_close_button_lie_as_in_the_reference() {
    let css = document().create_element("style").expect("style");
    css.set_text_content(Some(&format!(
        "{} h2, p {{ margin: 0 }}",
        mikui_web::DEFAULT_COMPONENT_CSS
    )));
    let (tree, _) = CoreMikui::new()
        .child(Dialog::new("Open", TITLE))
        .into_parts();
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
    let panel = find(&body, "dialog[open].mikui-retained-dialog");

    let origin = panel.get_bounding_client_rect();
    let title = find(&panel, "h2").get_bounding_client_rect();
    let close = find(&panel, ".dialog-corner-close").get_bounding_client_rect();
    let found = [
        origin.width(),
        title.left() - origin.left(),
        title.width(),
        close.left() - origin.left(),
        close.width(),
    ];
    css.remove();
    wrapper.remove();
    for (found, reference) in found.iter().zip([384.0, 16.0, 352.0, 348.0, 28.0]) {
        assert!((found - reference).abs() <= 1.0, "{found} and {reference}");
    }
}
