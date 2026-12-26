use super::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::wasm_bindgen_test;
use web_sys::{Event, HtmlElement, HtmlIFrameElement};

/// No stylesheet: the renderer alone hides and shows, as the window changes.
#[wasm_bindgen_test]
fn an_element_shown_on_one_side_of_a_width_follows_the_window() {
    if web_sys::window().is_none() {
        return;
    }
    let doc = crate::utils::document();
    let frame = doc
        .create_element("iframe")
        .unwrap()
        .dyn_into::<HtmlIFrameElement>()
        .unwrap();
    frame.set_width("320");
    doc.body().unwrap().append_child(&frame).unwrap();
    let inner = frame.content_document().unwrap();
    let window = inner.default_view().unwrap();
    let element = inner.create_element("button").unwrap();
    inner.body().unwrap().append_child(&element).unwrap();
    let mut tree = AppTree::new();
    let node = tree.push_view(tree.root(), "").unwrap();
    tree.set_presentation(
        node,
        ShownAt {
            from: 600.,
            narrow: false,
            wide: true,
        },
    );
    project(&tree, node, &element).unwrap();
    let hidden = || element.unchecked_ref::<HtmlElement>().hidden();
    assert!(hidden(), "at 320");
    for (width, expected) in [("700", false), ("320", true)] {
        frame.set_width(width);
        assert_eq!(window.inner_width().unwrap().as_f64(), width.parse().ok());
        window
            .dispatch_event(&Event::new("resize").unwrap())
            .unwrap();
        assert_eq!(hidden(), expected, "at {width}");
    }
    super::super::windowed::dispose_windowed_collections(&element);
    frame.remove();
}
