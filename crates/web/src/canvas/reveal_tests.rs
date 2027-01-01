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
fn focus_handed_on_for_the_pointer_is_the_pointers() {
    let mut tree = mikui_runtime::AppTree::new();
    let node = tree.root();
    let other = tree.push_view_unchecked(node, Default::default());
    let mut reveal = PageReveal::default();
    reveal.press(other);
    reveal.hand(node);
    reveal.native_focus(node);
    reveal.request(node);
    assert_eq!(reveal.pending, None);
    // The press on the other element is still noted.
    reveal.native_focus(other);
    reveal.request(other);
    assert_eq!(reveal.pending, None);
    // Only that focus, and none once it is taken back.
    reveal.native_focus(node);
    reveal.request(node);
    assert_eq!(reveal.pending.take(), Some(Target::Focus(node)));
    reveal.hand(node);
    reveal.take_back();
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

/// Whether the canvas cancels the release of `button` at a point of it.
fn release_cancelled(canvas: &HtmlCanvasElement, button: i16, (x, y): (f32, f32)) -> bool {
    let at = canvas.get_bounding_client_rect();
    let init = web_sys::MouseEventInit::new();
    init.set_button(button);
    init.set_client_x((at.left() + f64::from(x)) as i32);
    init.set_client_y((at.top() + f64::from(y)) as i32);
    init.set_bubbles(true);
    init.set_cancelable(true);
    let event = web_sys::MouseEvent::new_with_mouse_event_init_dict("mouseup", &init).unwrap();
    canvas.dispatch_event(&event).unwrap();
    event.default_prevented()
}

/// Linux pastes into the focused field as the middle button is let go, and
/// scrolls the page to it.
#[wasm_bindgen_test]
async fn a_middle_press_pastes_only_on_the_focused_field() {
    use mikui_core::components::{Mikui, TextField, View};
    let document = crate::utils::document();
    let canvas: HtmlCanvasElement = document.create_element("canvas").unwrap().unchecked_into();
    canvas
        .style()
        .set_css_text("position:fixed;top:0;left:0;width:400px;height:400px");
    document.body().unwrap().append_child(&canvas).unwrap();
    let column = View::new()
        .class("flex flex-col items-start gap-6 p-6")
        .child(TextField::new("").class("w-64"))
        .child(TextField::new("").class("w-64"));
    let handle = crate::canvas::mount(
        canvas.clone(),
        Mikui::new().child(column),
        mikui_graphics::WgpuRendererRegistry::with_defaults(),
        mikui_graphics::WgpuTheme::default(),
        Box::new(mikui_text::BitmapTextSystem::new()),
        None,
        None,
        None,
    )
    .await
    .unwrap();
    let fields: Vec<(f32, f32)> = {
        let app = handle.inner.borrow();
        let tree = app.core.tree();
        app.layouts
            .iter()
            .filter(|layout| {
                tree.get(layout.node)
                    .is_some_and(|node| matches!(node.kind, NodeKind::TextField(_)))
            })
            .map(|layout| {
                let Rect { origin, size } = layout.rect;
                (origin.x + size.width / 2., origin.y + size.height / 2.)
            })
            .collect()
    };
    let [first, second] = fields[..] else {
        panic!("two fields: {fields:?}");
    };
    let empty = (390., 390.);
    assert!(release_cancelled(&canvas, 1, first), "no field has focus");
    canvas.focus().unwrap();
    let focused = handle.inner.borrow().core.tree().focused_text_field();
    assert!(focused.is_some(), "the first field has the focus");
    assert!(!release_cancelled(&canvas, 1, first), "on that field");
    assert!(release_cancelled(&canvas, 1, second), "on the other field");
    assert!(release_cancelled(&canvas, 1, empty), "beside the fields");
    for button in [0, 2] {
        assert!(!release_cancelled(&canvas, button, empty), "{button}");
    }
    canvas.remove();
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

#[wasm_bindgen_test]
fn a_scale_is_taken_as_measured() {
    assert_eq!(measured_scale(150.), 1.5);
    assert_eq!(measured_scale(101.), 1.01);
    for none in [0., -100., f64::NAN, f64::INFINITY] {
        assert_eq!(measured_scale(none), 1., "{none}");
    }
}
