#![cfg(target_arch = "wasm32")]
//! Browser regressions for the default registry, delayed preview and Escape.
//!
//! Runs against the DOM, so it needs a real browser:
//! `wasm-pack test --headless --chrome crates/web` (or `--firefox`).

use mikui_core::components::{HoverCard, Mikui as CoreMikui};
use mikui_runtime::{AppTree, NodeId};
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

/// Mounts a single `HoverCard` and returns its trigger `<button>` plus
/// the tree it's backed by.
fn mount_hover_card(card: HoverCard) -> (web_sys::HtmlButtonElement, Rc<RefCell<AppTree>>) {
    let core = CoreMikui::new().child(card);
    let (tree, _unused_registry) = core.into_parts();
    let tree_rc = Rc::new(RefCell::new(tree));

    let doc = document();
    let registry = WebRendererRegistry::with_defaults();
    let wrapper = {
        let tree_ref = tree_rc.borrow();
        render_tree(&tree_ref, &doc, &registry, "", &tree_rc).expect("render_tree")
    };
    doc.body()
        .expect("document body")
        .append_child(&wrapper)
        .expect("append wrapper");

    let trigger = wrapper
        .query_selector("button.hover-card-trigger")
        .expect("query_selector")
        .expect("a trigger button")
        .dyn_into::<web_sys::HtmlButtonElement>()
        .expect("trigger is an HtmlButtonElement");

    (trigger, tree_rc)
}

/// The trigger's own `NodeId` — `tree`'s root's only child is the
/// `HoverCard`'s wrapper `View`, whose own first child is the
/// `"hover_card_trigger"` node (see `HoverCard::lower_to_tree`).
fn trigger_node_id(tree: &Rc<RefCell<AppTree>>) -> NodeId {
    let tree_ref = tree.borrow();
    let root = tree_ref.root();
    let wrapper_id = tree_ref.get(root).unwrap().children[0];
    tree_ref.get(wrapper_id).unwrap().children[0]
}

async fn sleep_ms(ms: i32) {
    let promise = js_sys::Promise::new(&mut |resolve, _reject| {
        let window = web_sys::window().expect("window");
        let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms);
    });
    JsFuture::from(promise).await.expect("timer promise");
}

#[wasm_bindgen_test]
fn renders_on_the_default_registry_instead_of_failing() {
    // Review (#672): this used to fail outright — `render_tree`'s
    // generic `NodeKind::Custom` fallback rejects any `type_name` the
    // registry (`WebRendererRegistry::with_defaults()`, same one
    // `Mikui::run` uses) doesn't recognize.
    let (trigger, _tree) = mount_hover_card(HoverCard::new("Hover me").content("Details"));
    assert_eq!(trigger.text_content(), Some("Hover me".to_string()));
}

#[wasm_bindgen_test]
async fn hovering_opens_it_after_the_open_delay_and_leaving_closes_it_after_the_close_delay() {
    let (trigger, tree) = mount_hover_card(
        HoverCard::new("Hover me")
            .content("Details")
            .open_delay(Duration::from_millis(30))
            .close_delay(Duration::from_millis(30)),
    );
    let trigger_id = trigger_node_id(&tree);

    let enter = web_sys::MouseEvent::new("mouseenter").expect("MouseEvent::new");
    trigger
        .dispatch_event(&enter)
        .expect("dispatch_event should succeed");
    assert!(
        !mikui_core::components::is_hover_card_open(&tree.borrow(), trigger_id),
        "must not open immediately on hover"
    );

    sleep_ms(60).await;
    assert!(
        mikui_core::components::is_hover_card_open(&tree.borrow(), trigger_id),
        "must open once the open delay has elapsed"
    );

    let leave = web_sys::MouseEvent::new("mouseleave").expect("MouseEvent::new");
    trigger
        .dispatch_event(&leave)
        .expect("dispatch_event should succeed");
    assert!(
        mikui_core::components::is_hover_card_open(&tree.borrow(), trigger_id),
        "must not close immediately on leaving"
    );

    sleep_ms(60).await;
    assert!(
        !mikui_core::components::is_hover_card_open(&tree.borrow(), trigger_id),
        "must close once the close delay has elapsed"
    );
}

#[wasm_bindgen_test]
async fn focusing_the_trigger_opens_it_the_same_way_hovering_does() {
    let (trigger, tree) = mount_hover_card(
        HoverCard::new("Hover me")
            .content("Details")
            .open_delay(Duration::from_millis(30)),
    );
    let trigger_id = trigger_node_id(&tree);

    let focusin = web_sys::FocusEvent::new("focusin").expect("FocusEvent::new");
    trigger
        .dispatch_event(&focusin)
        .expect("dispatch_event should succeed");

    sleep_ms(60).await;
    assert!(mikui_core::components::is_hover_card_open(
        &tree.borrow(),
        trigger_id
    ));
}

#[wasm_bindgen_test]
async fn escape_closes_it_immediately_and_suppresses_a_reopen_while_still_hovering() {
    let (trigger, tree) = mount_hover_card(
        HoverCard::new("Hover me")
            .content("Details")
            .open_delay(Duration::from_millis(30)),
    );
    let trigger_id = trigger_node_id(&tree);

    let enter = web_sys::MouseEvent::new("mouseenter").expect("MouseEvent::new");
    trigger
        .dispatch_event(&enter)
        .expect("dispatch_event should succeed");
    sleep_ms(60).await;
    assert!(mikui_core::components::is_hover_card_open(
        &tree.borrow(),
        trigger_id
    ));

    let init = web_sys::KeyboardEventInit::new();
    init.set_key("Escape");
    init.set_bubbles(true);
    let escape = web_sys::KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &init)
        .expect("KeyboardEvent::new_with_keyboard_event_init_dict");
    trigger
        .dispatch_event(&escape)
        .expect("dispatch_event should succeed");
    assert!(!mikui_core::components::is_hover_card_open(
        &tree.borrow(),
        trigger_id
    ));

    // Review (#672 — the same bug this fixes on `mikui-wgpu`): still
    // hovering, Escape must suppress a reopen rather than merely having
    // restarted the open-delay timer.
    sleep_ms(60).await;
    assert!(!mikui_core::components::is_hover_card_open(
        &tree.borrow(),
        trigger_id
    ));
}

#[wasm_bindgen_test]
async fn escape_during_the_opening_delay_cancels_it_and_it_does_not_open_later() {
    // Review round 4: Escape pressed *before* `open_delay` elapses —
    // hovering, armed, but not yet open — used to do nothing at all.
    // The handler's own `!is_hover_card_open` early return is correctly
    // `true` in that window (there's nothing open yet), so it returned
    // immediately without ever canceling the pending `open_timer`; once
    // that timer later fired on its own, the card opened anyway, as if
    // Escape had never been pressed.
    let (trigger, tree) = mount_hover_card(
        HoverCard::new("Hover me")
            .content("Details")
            .open_delay(Duration::from_millis(30)),
    );
    let trigger_id = trigger_node_id(&tree);

    let enter = web_sys::MouseEvent::new("mouseenter").expect("MouseEvent::new");
    trigger
        .dispatch_event(&enter)
        .expect("dispatch_event should succeed");
    assert!(
        !mikui_core::components::is_hover_card_open(&tree.borrow(), trigger_id),
        "not open yet — still inside the opening delay"
    );

    let init = web_sys::KeyboardEventInit::new();
    init.set_key("Escape");
    init.set_bubbles(true);
    let escape = web_sys::KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &init)
        .expect("KeyboardEvent::new_with_keyboard_event_init_dict");
    trigger
        .dispatch_event(&escape)
        .expect("dispatch_event should succeed");

    // Still hovering, same pointer position, well past the original
    // `open_delay` — must stay closed throughout.
    sleep_ms(60).await;
    assert!(!mikui_core::components::is_hover_card_open(
        &tree.borrow(),
        trigger_id
    ));
}

#[wasm_bindgen_test]
async fn escape_closes_it_even_while_focus_sits_elsewhere_entirely() {
    // Round 2 of the review: an earlier fix wired Escape through the
    // trigger's own local `onkeydown`, which only ever fires while the
    // trigger itself holds DOM focus. A real Hover Card dismisses on
    // Escape the moment the pointer is merely hovering it, with focus
    // sitting anywhere else on the page (`document.body`, here).
    let (trigger, tree) = mount_hover_card(
        HoverCard::new("Hover me")
            .content("Details")
            .open_delay(Duration::from_millis(30)),
    );
    let trigger_id = trigger_node_id(&tree);

    let enter = web_sys::MouseEvent::new("mouseenter").expect("MouseEvent::new");
    trigger
        .dispatch_event(&enter)
        .expect("dispatch_event should succeed");
    sleep_ms(60).await;
    assert!(mikui_core::components::is_hover_card_open(
        &tree.borrow(),
        trigger_id
    ));

    let init = web_sys::KeyboardEventInit::new();
    init.set_key("Escape");
    init.set_bubbles(true);
    let escape = web_sys::KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &init)
        .expect("KeyboardEvent::new_with_keyboard_event_init_dict");
    let body: web_sys::EventTarget = document().body().expect("document body").into();
    body.dispatch_event(&escape)
        .expect("dispatch_event should succeed");

    assert!(!mikui_core::components::is_hover_card_open(
        &tree.borrow(),
        trigger_id
    ));
}

#[wasm_bindgen_test]
async fn disposal_retires_the_body_portal_and_its_listeners() {
    let (trigger, tree) = mount_hover_card(
        HoverCard::new("Profile")
            .content("Details")
            .open_delay(Duration::ZERO),
    );
    let id = trigger_node_id(&tree);
    let enter = web_sys::MouseEvent::new("mouseenter").unwrap();
    trigger.dispatch_event(&enter).unwrap();
    let panel_id = trigger.get_attribute("aria-describedby").unwrap();
    let panel = document().get_element_by_id(&panel_id).unwrap();
    assert_eq!(panel.text_content().as_deref(), Some("Details"));
    let wrapper = trigger.parent_element().unwrap().parent_element().unwrap();
    mikui_web::render::dispose_windowed_collections(&wrapper);
    assert!(!panel.is_connected());
    assert!(!trigger.has_attribute("aria-describedby"));
    trigger.dispatch_event(&enter).unwrap();
    sleep_ms(40).await;
    assert!(!mikui_core::components::is_hover_card_open(
        &tree.borrow(),
        id
    ));
    wrapper.remove();
}
