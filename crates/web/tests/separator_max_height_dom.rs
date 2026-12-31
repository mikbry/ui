//! A vertical `Separator` within a maximum height, its own or its parent's.
//! The numbers are those of `mikui-layout`'s separator tests.
#![cfg(target_arch = "wasm32")]

use mikui_core::components::{Mikui, Separator, SeparatorOrientation, View};
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

/// The utilities the classes name, in Tailwind's order and, as an application's,
/// outside the library's layer.
const UTILITIES: &str = "
    .flex { display: flex } .h-5 { height: 20px } .h-10 { height: 40px }
    .h-40 { height: 160px } .w-4 { width: 16px } .w-80 { width: 320px }
    .max-h-4 { max-height: 16px } .max-h-10 { max-height: 40px }
    .flex-col { flex-direction: column } .flex-wrap { flex-wrap: wrap }
    .items-center { align-items: center } .shrink-0 { flex-shrink: 0 }";

/// y and height of the separator and of the box beside it, then the height of
/// the view around them.
fn measure(class: &str, sep: &str) -> ([f64; 2], [f64; 2], f64) {
    let body = document().body().unwrap();
    let style = document().create_element("style").unwrap();
    style.set_text_content(Some(&format!(
        "{}{UTILITIES}",
        mikui_web::DEFAULT_COMPONENT_CSS
    )));
    body.append_child(&style).unwrap();
    let line = Separator::new()
        .orientation(SeparatorOrientation::Vertical)
        .class(sep);
    let other = View::new().class("w-4 h-5 shrink-0");
    // In a column the box follows the separator.
    let view = View::new().class(class);
    let column = class.contains("flex-col");
    let view = if column {
        view.child(line).child(other)
    } else {
        view.child(other).child(line)
    };
    let (tree, _) = Mikui::new().child(view).into_parts();
    let owner = Rc::new(RefCell::new(tree));
    let registry = WebRendererRegistry::with_defaults();
    let wrapper = render_tree(&owner.borrow(), &document(), &registry, "", &owner).unwrap();
    body.append_child(&wrapper).unwrap();
    let parent = wrapper.query_selector(".w-80").unwrap().unwrap();
    let outer = parent.get_bounding_client_rect();
    let span = |index| {
        let rect = parent
            .children()
            .item(index)
            .unwrap()
            .get_bounding_client_rect();
        [rect.y() - outer.y(), rect.height()]
    };
    let (line, other) = if column { (0, 1) } else { (1, 0) };
    let measured = (span(line), span(other), outer.height());
    wrapper.remove();
    style.remove();
    measured
}

#[wasm_bindgen_test]
fn its_own_cap_holds_in_a_row() {
    assert_eq!(
        measure("flex h-10 items-center w-80", "max-h-4"),
        ([12.0, 16.0], [10.0, 20.0], 40.0)
    );
}

#[wasm_bindgen_test]
fn its_own_cap_holds_in_a_column() {
    assert_eq!(
        measure("flex flex-col h-40 w-80", "max-h-4"),
        ([0.0, 16.0], [16.0, 20.0], 160.0)
    );
}

#[wasm_bindgen_test]
fn the_cap_of_a_column_holds() {
    assert_eq!(
        measure("flex flex-col h-40 max-h-10 w-80", ""),
        ([0.0, 40.0], [40.0, 20.0], 40.0)
    );
}

#[wasm_bindgen_test]
fn the_cap_of_a_wrapping_row_holds() {
    assert_eq!(
        measure("flex flex-wrap h-40 max-h-10 w-80", ""),
        ([0.0, 40.0], [0.0, 20.0], 40.0)
    );
}
