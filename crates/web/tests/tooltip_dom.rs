#![cfg(target_arch = "wasm32")]

use mikui_core::components::{Mikui, Tooltip};
use mikui_core::geometry::{Point, Rect, Size};
use mikui_core::headless::TooltipState;
use mikui_core::overlay::{DismissOn, OverlayEntry, OverlayStack};
use mikui_runtime::{AppTree, NodeId, NodeKind};
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::tooltip::TooltipBinding;
use std::{cell::RefCell, rc::Rc, time::Duration};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use wasm_bindgen_test::*;
use web_sys::{
    Element, Event, HtmlElement, KeyboardEvent, KeyboardEventInit, MouseEvent, MouseEventInit,
};

wasm_bindgen_test_configure!(run_in_browser);

struct Row {
    binding: Option<TooltipBinding>,
    root: Element,
    anchor: HtmlElement,
    bubble: Element,
    stack: Rc<RefCell<OverlayStack>>,
    _tree: Rc<RefCell<AppTree>>,
}

impl Row {
    fn new() -> Self {
        let doc = web_sys::window().unwrap().document().unwrap();
        let core = Mikui::new().child(Tooltip::new("<Save>"));
        let (tree, _) = core.into_parts();
        let id = tree.get(tree.root()).unwrap().children[0];
        let NodeKind::Custom { props, .. } = &tree.get(id).unwrap().kind else {
            panic!()
        };
        let props = props.clone();
        let tree = Rc::new(RefCell::new(tree));
        let root = render_tree(
            &tree.borrow(),
            &doc,
            &WebRendererRegistry::with_defaults(),
            "",
            &tree,
        )
        .unwrap();
        let anchor = doc
            .create_element("button")
            .unwrap()
            .dyn_into::<HtmlElement>()
            .unwrap();
        anchor.set_text_content(Some("Save"));
        anchor
            .set_attribute("aria-describedby", "host-description")
            .unwrap();
        root.append_child(&anchor).unwrap();
        doc.body().unwrap().append_child(&root).unwrap();
        let bubble = root.query_selector("[role=tooltip]").unwrap().unwrap();
        let stack = Rc::new(RefCell::new(OverlayStack::new()));
        let binding = TooltipBinding::new(
            anchor.clone().into(),
            bubble.clone(),
            props,
            TooltipState::with_delays(Duration::from_millis(80), Duration::from_millis(40)),
            stack.clone(),
            id,
        )
        .unwrap();
        Self {
            binding: Some(binding),
            root,
            anchor,
            bubble,
            stack,
            _tree: tree,
        }
    }

    fn event(&self, name: &str) {
        self.anchor
            .dispatch_event(&Event::new(name).unwrap())
            .unwrap();
    }

    fn shown(&self) -> bool {
        self.bubble
            .unchecked_ref::<HtmlElement>()
            .style()
            .get_property_value("display")
            .unwrap()
            != "none"
    }

    fn escape(&self) {
        let init = KeyboardEventInit::new();
        init.set_key("Escape");
        self.anchor
            .owner_document()
            .unwrap()
            .dispatch_event(
                &KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &init).unwrap(),
            )
            .unwrap();
    }
}

impl Drop for Row {
    fn drop(&mut self) {
        drop(self.binding.take());
        self.root.remove();
    }
}

async fn sleep(ms: i32) {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        web_sys::window()
            .unwrap()
            .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms)
            .unwrap();
    });
    JsFuture::from(promise).await.unwrap();
}

#[wasm_bindgen_test(async)]
async fn real_dom_preserves_pointer_delay_focus_grace_and_escape() {
    let row = Row::new();
    assert_eq!(row.bubble.text_content().unwrap(), "<Save>");
    assert!(!row.shown());
    row.event("pointerenter");
    assert!(!row.shown());
    row.event("pointerleave");
    sleep(120).await;
    assert!(!row.shown(), "leaving cancels delayed open");
    row.event("pointerenter");
    sleep(120).await;
    assert!(row.shown());
    row.event("pointerleave");
    assert!(row.shown(), "pointer leave gets grace");
    row.anchor.focus().unwrap();
    sleep(70).await;
    assert!(row.shown(), "focus cancels pending hide");
    row.escape();
    assert!(!row.shown());
    row.event("pointerenter");
    sleep(120).await;
    assert!(!row.shown(), "Escape suppresses both sources");
    row.event("pointerleave");
    row.anchor.blur().unwrap();
    row.anchor.focus().unwrap();
    assert!(row.shown(), "fresh focus opens immediately");
    row.anchor.blur().unwrap();
    assert!(!row.shown(), "blur without hover hides immediately");
}

#[wasm_bindgen_test(async)]
async fn row_drop_cancels_pending_work_and_preserves_surviving_overlay() {
    let mut row = Row::new();
    row.event("pointerenter");
    drop(row.binding.take());
    sleep(120).await;
    assert!(!row.shown());
    assert_eq!(
        row.anchor.get_attribute("aria-describedby").unwrap(),
        "host-description"
    );
    row.anchor.focus().unwrap();
    assert!(!row.shown(), "dropped listeners cannot reopen");
    assert!(row.stack.borrow().is_empty());

    let mut replacement = Row::new();
    replacement.anchor.focus().unwrap();
    let other = NodeId::from_raw(999, 0);
    replacement.stack.borrow_mut().push(OverlayEntry {
        node: other,
        rect: Rect::new(Point::new(0.0, 0.0), Size::new(10.0, 10.0)),
        owned: vec![],
        dismiss: DismissOn {
            escape: true,
            outside_press: true,
            focus_loss: true,
        },
        modal: true,
        trigger: None,
    });
    replacement.escape();
    assert!(replacement.shown(), "covered tooltip ignores Escape");
    drop(replacement.binding.take());
    assert_eq!(replacement.stack.borrow().top_node(), Some(other));
    assert_eq!(replacement.stack.borrow().len(), 1);
}

#[wasm_bindgen_test(async)]
async fn reduced_motion_keeps_interaction_delay_and_no_animation() {
    let row = Row::new();
    mikui_core::animation::set_reduced_motion(true);
    row.event("pointerenter");
    assert!(!row.shown());
    sleep(120).await;
    assert!(row.shown());
    let style = web_sys::window()
        .unwrap()
        .get_computed_style(&row.bubble)
        .unwrap()
        .unwrap();
    assert_eq!(style.get_property_value("animation-name").unwrap(), "none");
    assert_eq!(
        style.get_property_value("transition-duration").unwrap(),
        "0s"
    );
    let rect = row.bubble.get_bounding_client_rect();
    assert!(rect.x() >= 0.0 && rect.y() >= 0.0);
    assert!(row.bubble.get_attribute("tabindex").is_none());
    mikui_core::animation::set_reduced_motion(false);
}

#[wasm_bindgen_test(async)]
async fn outside_press_cancels_pending_show_and_open_tooltip() {
    let row = Row::new();
    let outside = || {
        let init = MouseEventInit::new();
        init.set_bubbles(true);
        init.set_client_x(10000);
        init.set_client_y(10000);
        row.anchor
            .owner_document()
            .unwrap()
            .body()
            .unwrap()
            .dispatch_event(
                &MouseEvent::new_with_mouse_event_init_dict("pointerdown", &init).unwrap(),
            )
            .unwrap();
    };
    row.event("pointerenter");
    outside();
    sleep(120).await;
    assert!(!row.shown());
    row.event("pointerleave");
    row.event("pointerenter");
    sleep(120).await;
    assert!(row.shown());
    outside();
    assert!(!row.shown());
    assert!(row.stack.borrow().is_empty());
}
