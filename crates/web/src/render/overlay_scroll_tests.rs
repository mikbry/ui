use super::WALKS;
use crate::render::{render_tree, WebRendererRegistry};
use mikui_core::components::{drawer::Edge, Button, Drawer, Mikui, View};
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::JsCast;
use wasm_bindgen_test::wasm_bindgen_test;
use web_sys::{Element, HtmlElement};

fn find(root: &Element, selector: &str) -> HtmlElement {
    root.query_selector(selector)
        .unwrap()
        .unwrap_or_else(|| panic!("no {selector}"))
        .dyn_into()
        .unwrap()
}

/// A scroll with no change in the tree costs a long panel nothing.
#[wasm_bindgen_test]
fn a_scroll_neither_walks_an_open_panel_nor_writes() {
    if web_sys::window().is_none() {
        return;
    }
    // On a side the panel is as high as the window: nothing is measured again.
    let mut list = View::new();
    for index in 0..200 {
        list = list.child(Button::new(format!("Row {index}")));
    }
    let drawer = Drawer::new(Button::new("Open"), "Title")
        .side(Edge::Left)
        .child(list);
    let (tree, _) = Mikui::new().child(drawer).into_parts();
    let tree = Rc::new(RefCell::new(tree));
    let doc = crate::utils::document();
    let wrapper = render_tree(
        &tree.borrow(),
        &doc,
        &WebRendererRegistry::with_defaults(),
        "",
        &tree,
    )
    .unwrap();
    doc.body().unwrap().append_child(&wrapper).unwrap();
    find(&wrapper, "button").click();
    let body = find(&wrapper, "dialog[open] [data-slot=drawer-body]");
    // No stylesheet here: give the body a height of its own to scroll in.
    body.style().set_property("height", "100px").unwrap();
    body.style().set_property("display", "block").unwrap();
    let observer = web_sys::MutationObserver::new(&js_sys::Function::new_no_args("")).unwrap();
    let options = web_sys::MutationObserverInit::new();
    options.set_attributes(true);
    options.set_child_list(true);
    options.set_subtree(true);
    observer.observe_with_options(&wrapper, &options).unwrap();
    let walks = WALKS.get();
    for top in [40, 80, 120] {
        body.set_scroll_top(top);
        assert_eq!(body.scroll_top(), top, "the body did not scroll");
        body.dispatch_event(&web_sys::Event::new("scroll").unwrap())
            .unwrap();
    }
    let written: Vec<_> = observer
        .take_records()
        .iter()
        .map(|record| record.unchecked_into::<web_sys::MutationRecord>())
        .map(|record| record.attribute_name().unwrap_or_else(|| "child".into()))
        .collect();
    let walked = WALKS.get() - walks;
    super::super::windowed::dispose_windowed_collections(&wrapper);
    wrapper.remove();
    assert_eq!((walked, written), (0, Vec::<String>::new()));
}
