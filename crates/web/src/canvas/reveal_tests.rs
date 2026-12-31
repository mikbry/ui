use super::*;
use wasm_bindgen_test::wasm_bindgen_test;

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::new(Point::new(x, y), Size::new(width, height))
}

#[wasm_bindgen_test]
fn a_key_reveals_and_a_press_does_not() {
    let node = mikui_runtime::AppTree::new().root();
    let mut reveal = PageReveal::default();
    reveal.moved(None, Some(node));
    assert_eq!(reveal.pending.take(), Some(Target::Focus(node)));
    reveal.moved(Some(node), Some(node));
    reveal.moved(Some(node), None);
    assert_eq!(reveal.pending, None, "no new focus");
    reveal.pointer();
    reveal.moved(None, Some(node));
    reveal.request(node);
    assert_eq!(reveal.pending, None, "the pointer's focus");
    reveal.keyboard();
    reveal.request(node);
    assert_eq!(reveal.pending.take(), Some(Target::Focus(node)));
    // The focus of a right or middle press, which counts as a key's.
    reveal.hold();
    reveal.keyboard();
    reveal.request(node);
    assert_eq!(reveal.pending, None);
    reveal.let_go();
    reveal.request(node);
    assert_eq!(reveal.pending.take(), Some(Target::Focus(node)));
    reveal.hold();
    reveal.native_focus(node);
    reveal.request(node);
    assert_eq!(reveal.pending, Some(Target::Focus(node)));
}

#[wasm_bindgen_test]
fn the_focus_of_a_pressed_native_element_is_the_pointers() {
    let node = mikui_runtime::AppTree::new().root();
    let mut reveal = PageReveal::default();
    reveal.press(node);
    reveal.native_focus(node);
    reveal.request(node);
    assert_eq!(reveal.pending, None);
    // Only the focus that the press gave.
    reveal.native_focus(node);
    reveal.request(node);
    assert_eq!(reveal.pending.take(), Some(Target::Focus(node)));
    reveal.press(node);
    reveal.release(node);
    reveal.native_focus(node);
    reveal.request(node);
    assert_eq!(reveal.pending, Some(Target::Focus(node)));
}

#[wasm_bindgen_test]
fn a_tab_reveals_only_where_it_ends() {
    let node = mikui_runtime::AppTree::new().root();
    let mut reveal = PageReveal::default();
    assert!(matches!(reveal.tab(), Some(PendingKeyOp::Tab)));
    reveal.request(node);
    assert_eq!(reveal.take(), None, "on the way");
    reveal.arrive();
    assert_eq!(reveal.take(), None, "it left the canvas");
    reveal.request(node);
    // No Tab is under way: the request holds.
    reveal.arrive();
    assert_eq!(reveal.take(), Some(Target::Focus(node)));
}

#[wasm_bindgen_test]
fn typing_reveals_the_caret_whatever_the_pointer_did() {
    let node = mikui_runtime::AppTree::new().root();
    let mut reveal = PageReveal::default();
    reveal.pointer();
    assert_eq!(reveal.ring(), 0.);
    reveal.caret(node);
    // The focus that the same input moves there does not replace it.
    reveal.keyboard();
    reveal.request(node);
    assert_eq!(reveal.pending, Some(Target::Caret(node)));
    assert_eq!(reveal.ring(), RING);
}

#[wasm_bindgen_test]
fn the_ring_is_shown_as_far_as_the_scroll_areas_show_it() {
    let control = rect(10., 100., 80., 30.);
    assert_eq!(shown(control, 3., []), rect(7., 97., 86., 36.));
    let area = rect(0., 0., 200., 110.);
    assert_eq!(shown(control, 3., [area]), rect(7., 97., 86., 13.));
    // Wholly outside: the area is scrolled after this, not the page alone.
    let above = rect(0., 0., 200., 50.);
    assert_eq!(shown(control, 3., [above]), rect(7., 97., 86., 36.));
}
