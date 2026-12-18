#![cfg(target_arch = "wasm32")]

use mikui_core::components::{Mikui, Tooltip};
use mikui_core::geometry::{Point, Rect, Size};
use mikui_core::headless::TooltipState;
use mikui_core::overlay::{DismissOn, OverlayEntry, OverlayStack};
use mikui_runtime::{AppTree, NodeId, NodeKind};
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::tooltip::TooltipBinding;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};
use wasm_bindgen::{closure::Closure, JsCast};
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
    let press = MouseEventInit::new();
    press.set_bubbles(true);
    press.set_client_x(10000);
    press.set_client_y(10000);
    replacement
        .anchor
        .owner_document()
        .unwrap()
        .body()
        .unwrap()
        .dispatch_event(&MouseEvent::new_with_mouse_event_init_dict("pointerdown", &press).unwrap())
        .unwrap();
    assert!(replacement.shown(), "covered tooltip ignores outside press");
    assert_eq!(replacement.stack.borrow().top_node(), Some(other));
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
async fn outside_press_reaches_target_and_cancels_pending_show_and_open_tooltip() {
    let row = Row::new();
    let target = row
        .anchor
        .owner_document()
        .unwrap()
        .create_element("button")
        .unwrap();
    row.root.append_child(&target).unwrap();
    let received = Rc::new(Cell::new(0));
    let on_pointerdown = Closure::wrap(Box::new({
        let received = received.clone();
        let bubble = row.bubble.clone();
        let stack = row.stack.clone();
        move |event: Event| {
            assert!(
                !event.default_prevented(),
                "outside control keeps its default action"
            );
            assert_eq!(
                bubble
                    .unchecked_ref::<HtmlElement>()
                    .style()
                    .get_property_value("display")
                    .unwrap(),
                "none",
                "capture dismisses before the target handles the press"
            );
            assert!(stack.borrow().is_empty());
            received.set(received.get() + 1);
        }
    }) as Box<dyn FnMut(Event)>);
    target
        .add_event_listener_with_callback("pointerdown", on_pointerdown.as_ref().unchecked_ref())
        .unwrap();
    let outside = || {
        let init = MouseEventInit::new();
        init.set_bubbles(true);
        init.set_cancelable(true);
        init.set_client_x(10000);
        init.set_client_y(10000);
        target
            .dispatch_event(
                &MouseEvent::new_with_mouse_event_init_dict("pointerdown", &init).unwrap(),
            )
            .unwrap();
    };
    row.event("pointerenter");
    outside();
    assert_eq!(
        received.get(),
        1,
        "pending tooltip must allow target pointerdown"
    );
    sleep(120).await;
    assert!(!row.shown());
    row.event("pointerleave");
    row.event("pointerenter");
    sleep(120).await;
    assert!(row.shown());
    outside();
    assert_eq!(
        received.get(),
        2,
        "visible tooltip must allow target pointerdown"
    );
    assert!(!row.shown());
    assert!(row.stack.borrow().is_empty());
    target
        .remove_event_listener_with_callback("pointerdown", on_pointerdown.as_ref().unchecked_ref())
        .unwrap();
}

/// Counts the `error` events the window reports while it is alive. An
/// exception thrown by an event listener does not reach `dispatchEvent`'s
/// caller; the browser reports it to the window instead.
struct WindowErrors {
    count: Rc<Cell<u32>>,
    listener: Closure<dyn FnMut(Event)>,
}

impl WindowErrors {
    fn new() -> Self {
        let count = Rc::new(Cell::new(0));
        let listener = Closure::wrap(Box::new({
            let count = count.clone();
            move |event: Event| {
                count.set(count.get() + 1);
                // Keep the expected failure out of the test runner's log.
                event.prevent_default();
            }
        }) as Box<dyn FnMut(Event)>);
        web_sys::window()
            .unwrap()
            .add_event_listener_with_callback("error", listener.as_ref().unchecked_ref())
            .unwrap();
        Self { count, listener }
    }
}

impl Drop for WindowErrors {
    fn drop(&mut self) {
        web_sys::window()
            .unwrap()
            .remove_event_listener_with_callback("error", self.listener.as_ref().unchecked_ref())
            .unwrap();
    }
}

#[wasm_bindgen_test]
fn plain_keydown_event_does_not_throw() {
    let row = Row::new();
    let errors = WindowErrors::new();
    let doc = row.anchor.owner_document().unwrap();
    doc.dispatch_event(&Event::new("keydown").unwrap()).unwrap();
    assert_eq!(
        errors.count.get(),
        0,
        "a plain keydown event must not throw"
    );
}

#[wasm_bindgen_test]
fn binding_works_after_plain_keydown_event() {
    let mut row = Row::new();
    let errors = WindowErrors::new();
    let doc = row.anchor.owner_document().unwrap();
    doc.dispatch_event(&Event::new("keydown").unwrap()).unwrap();
    row.event("focus");
    assert!(row.shown(), "focus opens the tooltip after a plain keydown");
    row.escape();
    assert!(
        !row.shown(),
        "Escape closes the tooltip after a plain keydown"
    );
    drop(row.binding.take());
    assert_eq!(errors.count.get(), 0);
}

#[wasm_bindgen_test]
fn binding_works_after_plain_pointerdown_event() {
    let mut row = Row::new();
    let errors = WindowErrors::new();
    row.event("focus");
    assert!(row.shown());
    let doc = row.anchor.owner_document().unwrap();
    doc.dispatch_event(&Event::new("pointerdown").unwrap())
        .unwrap();
    assert_eq!(
        errors.count.get(),
        0,
        "a plain pointerdown event must not throw"
    );
    row.escape();
    assert!(
        !row.shown(),
        "Escape closes the tooltip after a plain pointerdown"
    );
    drop(row.binding.take());
    assert_eq!(errors.count.get(), 0);
}

#[wasm_bindgen_test]
fn keydown_that_is_not_a_keyboard_event_does_not_dismiss() {
    let row = Row::new();
    let errors = WindowErrors::new();
    row.event("focus");
    assert!(row.shown());
    let forged = Event::new("keydown").unwrap();
    js_sys::Reflect::set(&forged, &"key".into(), &"Escape".into()).unwrap();
    let doc = row.anchor.owner_document().unwrap();
    doc.dispatch_event(&forged).unwrap();
    assert!(row.shown(), "only a keyboard event's Escape dismisses");
    row.escape();
    assert!(!row.shown());
    assert_eq!(errors.count.get(), 0);
}

#[wasm_bindgen_test(async)]
async fn plain_pointerdown_does_not_cancel_pending_show() {
    let row = Row::new();
    let errors = WindowErrors::new();
    row.event("pointerenter");
    assert!(!row.shown());
    let doc = row.anchor.owner_document().unwrap();
    doc.dispatch_event(&Event::new("pointerdown").unwrap())
        .unwrap();
    sleep(120).await;
    assert!(row.shown(), "a plain pointerdown is ignored, not a press");
    assert_eq!(errors.count.get(), 0);
}
