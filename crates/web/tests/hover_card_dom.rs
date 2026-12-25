#![cfg(target_arch = "wasm32")]
//! Browser regressions for the default registry, delayed preview and Escape.
//!
//! Runs against the DOM, so it needs a real browser:
//! `wasm-pack test --headless --chrome crates/web` (or `--firefox`).

use mikui_core::components::{Button, HoverCard, Mikui as CoreMikui};
use mikui_runtime::{AppTree, NodeId, NodeKind, TextVariant};
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;
use wasm_bindgen::{closure::Closure, JsCast};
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

fn mount_retained_preview(card: HoverCard) -> (mikui_web::DomMount, web_sys::HtmlElement) {
    let host = element(r#"<div id="app"></div>"#);
    let app = mikui_web::prelude::Mikui::new().unwrap();
    host.remove_attribute("id").unwrap();
    let mount = app.child(card).mount().unwrap();
    (mount, host)
}

#[wasm_bindgen_test]
async fn retained_controls_in_a_scrollable_preview_update_before_and_after_open() {
    use mikui_core::components::TextField;
    use mikui_runtime::NodeKind;

    let (mount, host) = mount_retained_preview(
        HoverCard::with_trigger(Button::new("Profile"))
            .open_delay(Duration::ZERO)
            .child(TextField::new("Initial"))
            .child(Button::new("Apply")),
    );
    let (button, field) = {
        let tree = mount.tree();
        let button = tree
            .nodes()
            .find(|node| matches!(&node.kind, NodeKind::Button(props) if props.label == "Apply"))
            .unwrap()
            .id;
        let field = tree
            .nodes()
            .find(|node| matches!(node.kind, NodeKind::TextField(_)))
            .unwrap()
            .id;
        (button, field)
    };
    assert!(mount.set_button_state(button, "Saved", false).unwrap());
    assert!(mount
        .set_text_field_state(field, "Before", "", false)
        .unwrap());
    let trigger = preview_element(&mount, "[data-slot=hover-card-trigger]");
    let panel = preview_element(&mount, "[data-slot=hover-card-content]");
    mouse_boundary(&trigger, "pointerenter");
    until("the preview opens", || is_open(&panel)).await;
    let action = panel.query_selector("button").unwrap().unwrap();
    let input = panel
        .query_selector("input")
        .unwrap()
        .unwrap()
        .dyn_into::<web_sys::HtmlInputElement>()
        .unwrap();
    assert_eq!(action.text_content().as_deref(), Some("Saved"));
    assert_eq!(input.value(), "Before");
    assert!(mount.set_button_state(button, "Updated", true).unwrap());
    assert!(mount
        .set_text_field_state(field, "After", "", false)
        .unwrap());
    assert_eq!(action.text_content().as_deref(), Some("Updated"));
    assert!(action.has_attribute("disabled"));
    assert_eq!(input.value(), "After");
    drop(mount);
    host.remove();
}

fn mount_rich_preview() -> (mikui_web::DomMount, web_sys::HtmlElement) {
    mount_retained_preview(
        HoverCard::with_trigger(Button::new("Product"))
            .open_delay(Duration::from_millis(30))
            .close_delay(Duration::from_millis(30))
            .heading("Details")
            .child(Button::new("View product").on_press(|| {})),
    )
}

fn preview_element(mount: &mikui_web::DomMount, selector: &str) -> web_sys::HtmlElement {
    mount
        .root()
        .query_selector(selector)
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap()
}

fn mouse_boundary(target: &web_sys::HtmlElement, name: &str) {
    let window = document().default_view().unwrap();
    let constructor: js_sys::Function = js_sys::Reflect::get(&window, &"PointerEvent".into())
        .unwrap()
        .unchecked_into();
    let options = js_sys::Object::new();
    js_sys::Reflect::set(&options, &"pointerType".into(), &"mouse".into()).unwrap();
    let event =
        js_sys::Reflect::construct(&constructor, &js_sys::Array::of2(&name.into(), &options))
            .unwrap()
            .unchecked_into();
    target.dispatch_event(&event).unwrap();
}

#[wasm_bindgen_test]
async fn rich_preview_uses_hover_delay_and_remains_open_across_its_interactive_content() {
    let (mount, host) = mount_rich_preview();
    let trigger = preview_element(&mount, "[data-slot=hover-card-trigger]");
    let panel = preview_element(&mount, "[data-slot=hover-card-content]");
    let button = preview_element(&mount, "[data-slot=hover-card-content] button");
    stop_time();
    mouse_boundary(&trigger, "pointerenter");
    assert!(!is_open(&panel));
    mouse_boundary(&trigger, "pointerleave");
    advance(40.);
    settle().await;
    assert!(!is_open(&panel));

    mouse_boundary(&trigger, "pointerenter");
    advance(29.);
    settle().await;
    assert!(!is_open(&panel), "one millisecond of the delay is left");
    advance(2.);
    until("the preview opens", || is_open(&panel)).await;
    let heading = preview_element(&mount, "h4[data-slot=hover-card-heading]");
    assert!(!heading.id().is_empty());
    assert_eq!(
        panel.get_attribute("aria-labelledby").as_deref(),
        Some(heading.id().as_str())
    );
    assert_eq!(heading.text_content().as_deref(), Some("Details"));
    let heading_id = mount.tree().nodes().find(|node| {
        matches!(&node.kind, NodeKind::Text(text) if text.variant == TextVariant::Heading4 && text.content == "Details")
    }).unwrap().id;
    assert!(mount.set_text(heading_id, "Updated details").unwrap());
    assert_eq!(heading.text_content().as_deref(), Some("Updated details"));
    assert_eq!(
        panel.get_attribute("aria-labelledby").as_deref(),
        Some(heading.id().as_str())
    );
    let height = panel.get_bounding_client_rect().height();
    assert!(
        (20.0..140.0).contains(&height),
        "intrinsic height: {height}"
    );
    mouse_boundary(&trigger, "pointerleave");
    mouse_boundary(&panel, "pointerenter");
    advance(40.);
    settle().await;
    assert!(is_open(&panel));
    button.focus().unwrap();
    mouse_boundary(&panel, "pointerleave");
    advance(40.);
    settle().await;
    assert!(is_open(&panel));
    button.blur().unwrap();
    advance(29.);
    settle().await;
    assert!(is_open(&panel), "one millisecond of the delay is left");
    advance(2.);
    until("the preview closes", || !is_open(&panel)).await;
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
async fn tall_preview_without_heading_uses_trigger_name_and_scrolls_to_its_action() {
    let (mount, host) = mount_retained_preview(
        HoverCard::with_trigger(Button::new("Product"))
            .open_delay(Duration::ZERO)
            .content("Long preview content continues on the next line. ".repeat(100))
            .child(Button::new("View product").on_press(|| {})),
    );
    let trigger = preview_element(&mount, "[data-slot=hover-card-trigger]");
    let panel = preview_element(&mount, "[data-slot=hover-card-content]");
    let viewport = preview_element(&mount, "[data-slot=hover-card-viewport]");
    let action = preview_element(&mount, "[data-slot=hover-card-content] button");
    mouse_boundary(&trigger, "pointerenter");
    until("the preview opens", || is_open(&panel)).await;
    assert_eq!(
        panel.get_attribute("aria-label").as_deref(),
        Some("Product")
    );
    assert!(viewport.scroll_height() > viewport.client_height());
    let before = action.get_bounding_client_rect().bottom();
    viewport.set_scroll_top(viewport.scroll_height());
    settle().await;
    assert!(viewport.scroll_top() > 0);
    assert!(action.get_bounding_client_rect().bottom() < before);
    assert!(
        action.get_bounding_client_rect().bottom()
            <= viewport.get_bounding_client_rect().bottom() + 1.0
    );
    // Model a narrow, tall viewport immediately before a wider, shorter
    // resize. At the final width the old height would fit the whole body.
    let old_height = viewport.scroll_height() + 80;
    let style = panel.style();
    style.set_property("max-height", "none").unwrap();
    style.set_property("width", "112px").unwrap();
    style
        .set_property("height", &format!("{old_height}px"))
        .unwrap();
    assert!(viewport.scroll_height() > old_height);
    viewport.set_scroll_top(80);
    assert_eq!(viewport.scroll_top(), 80);
    web_sys::window()
        .unwrap()
        .dispatch_event(&web_sys::Event::new("resize").unwrap())
        .unwrap();
    until("the panel is laid out again", || {
        panel.client_width() > 112 && viewport.client_height() < old_height
    })
    .await;
    settle().await;
    assert_eq!(viewport.scroll_top(), 80);
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
async fn rich_preview_opens_for_keyboard_focus_and_escape_suppresses_reopening() {
    let (mount, host) = mount_rich_preview();
    let trigger = preview_element(&mount, "[data-slot=hover-card-trigger]");
    let panel = preview_element(&mount, "[data-slot=hover-card-content]");
    stop_time();
    trigger.focus().unwrap();
    advance(31.);
    until("focus opens the preview", || is_open(&panel)).await;
    assert_eq!(
        document().active_element().unwrap(),
        web_sys::Element::from(trigger.clone())
    );
    trigger.dispatch_event(&escape_event()).unwrap();
    assert!(!is_open(&panel));
    advance(40.);
    settle().await;
    assert!(!is_open(&panel));
    assert_eq!(
        document().active_element().unwrap(),
        web_sys::Element::from(trigger.clone())
    );
    trigger.blur().unwrap();
    trigger.focus().unwrap();
    advance(31.);
    until("a new focus opens the preview", || is_open(&panel)).await;
    drop(mount);
    host.remove();
}

async fn sleep_ms(ms: i32) {
    let promise = js_sys::Promise::new(&mut |resolve, _reject| {
        let window = web_sys::window().expect("window");
        let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms);
    });
    JsFuture::from(promise).await.expect("timer promise");
}

thread_local! {
    static NOW: Cell<Option<f64>> = const { Cell::new(None) };
}

/// Move the time that cards read forward by `ms`; it stands still otherwise,
/// so no delay ends because the machine is slow.
///
/// The first call replaces `performance.now()` for the rest of the page. It is
/// never given back: time would run backwards for a card that is still there.
/// The run time that the test runner prints is therefore too short.
fn advance(ms: f64) {
    let performance = document().default_view().unwrap().performance().unwrap();
    let now = NOW.get().unwrap_or_else(|| {
        let now = Closure::wrap(Box::new(|| NOW.get().unwrap()) as Box<dyn Fn() -> f64>);
        let start = performance.now();
        js_sys::Reflect::set(&performance, &"now".into(), now.as_ref()).unwrap();
        now.forget();
        start
    });
    NOW.set(Some(now + ms));
    assert_eq!(performance.now(), now + ms, "cards read the test's time");
}

/// Stop the time that cards read.
fn stop_time() {
    advance(0.);
}

/// Wait for a state that must come. The limit only ends a broken test, and is
/// short enough for several to fail before the runner stops the whole file.
async fn until(what: &str, ready: impl Fn() -> bool) {
    let start = js_sys::Date::now();
    while !ready() {
        assert!(
            js_sys::Date::now() - start < 5_000.,
            "never happened: {what}"
        );
        sleep_ms(5).await;
    }
}

/// Let every wake-up a card has asked for run, before "nothing happened" is
/// checked. A browser runs timeouts in the order they are due and frames in
/// the order they were asked for, so these come after the card's own. Every
/// delay in this file is shorter than the timeout.
async fn settle() {
    sleep_ms(60).await;
    for _ in 0..2 {
        let promise = js_sys::Promise::new(&mut |resolve, _reject| {
            let window = web_sys::window().expect("window");
            window.request_animation_frame(&resolve).expect("a frame");
        });
        JsFuture::from(promise).await.expect("frame promise");
    }
}

fn is_open(panel: &web_sys::HtmlElement) -> bool {
    panel.matches(":popover-open").unwrap()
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
    let open = || mikui_core::components::is_hover_card_open(&tree.borrow(), trigger_id);
    stop_time();

    let enter = web_sys::MouseEvent::new("mouseenter").expect("MouseEvent::new");
    trigger
        .dispatch_event(&enter)
        .expect("dispatch_event should succeed");
    assert!(!open(), "must not open immediately on hover");

    advance(29.);
    settle().await;
    assert!(!open(), "must not open before the open delay has elapsed");
    advance(2.);
    until("it opens once the open delay has elapsed", open).await;

    let leave = web_sys::MouseEvent::new("mouseleave").expect("MouseEvent::new");
    trigger
        .dispatch_event(&leave)
        .expect("dispatch_event should succeed");
    assert!(open(), "must not close immediately on leaving");

    advance(29.);
    settle().await;
    assert!(open(), "must not close before the close delay has elapsed");
    advance(2.);
    until("it closes once the close delay has elapsed", || !open()).await;
    retire(&trigger);
}

#[wasm_bindgen_test]
async fn focusing_the_trigger_opens_it_the_same_way_hovering_does() {
    let (trigger, tree) = mount_hover_card(
        HoverCard::new("Hover me")
            .content("Details")
            .open_delay(Duration::from_millis(30)),
    );
    let trigger_id = trigger_node_id(&tree);
    let open = || mikui_core::components::is_hover_card_open(&tree.borrow(), trigger_id);
    stop_time();

    let focusin = web_sys::FocusEvent::new("focusin").expect("FocusEvent::new");
    trigger
        .dispatch_event(&focusin)
        .expect("dispatch_event should succeed");

    advance(31.);
    until("it opens", open).await;
    retire(&trigger);
}

#[wasm_bindgen_test]
async fn escape_closes_it_immediately_and_suppresses_a_reopen_while_still_hovering() {
    let (trigger, tree) = mount_hover_card(
        HoverCard::new("Hover me")
            .content("Details")
            .open_delay(Duration::from_millis(30)),
    );
    let trigger_id = trigger_node_id(&tree);
    let open = || mikui_core::components::is_hover_card_open(&tree.borrow(), trigger_id);
    stop_time();

    let enter = web_sys::MouseEvent::new("mouseenter").expect("MouseEvent::new");
    trigger
        .dispatch_event(&enter)
        .expect("dispatch_event should succeed");
    advance(31.);
    until("it opens", open).await;

    let init = web_sys::KeyboardEventInit::new();
    init.set_key("Escape");
    init.set_bubbles(true);
    let escape = web_sys::KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &init)
        .expect("KeyboardEvent::new_with_keyboard_event_init_dict");
    trigger
        .dispatch_event(&escape)
        .expect("dispatch_event should succeed");
    assert!(!open());

    // Review (#672 — the same bug this fixes on `mikui-graphics`): still
    // hovering, Escape must suppress a reopen rather than merely having
    // restarted the open-delay timer.
    advance(40.);
    settle().await;
    assert!(!open());
    retire(&trigger);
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
    let open = || mikui_core::components::is_hover_card_open(&tree.borrow(), trigger_id);
    stop_time();

    let enter = web_sys::MouseEvent::new("mouseenter").expect("MouseEvent::new");
    trigger
        .dispatch_event(&enter)
        .expect("dispatch_event should succeed");
    assert!(!open(), "not open yet — still inside the opening delay");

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
    advance(40.);
    settle().await;
    assert!(!open());
    retire(&trigger);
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
    let open = || mikui_core::components::is_hover_card_open(&tree.borrow(), trigger_id);
    stop_time();

    let enter = web_sys::MouseEvent::new("mouseenter").expect("MouseEvent::new");
    trigger
        .dispatch_event(&enter)
        .expect("dispatch_event should succeed");
    advance(31.);
    until("it opens", open).await;

    let init = web_sys::KeyboardEventInit::new();
    init.set_key("Escape");
    init.set_bubbles(true);
    let escape = web_sys::KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &init)
        .expect("KeyboardEvent::new_with_keyboard_event_init_dict");
    let body: web_sys::EventTarget = document().body().expect("document body").into();
    body.dispatch_event(&escape)
        .expect("dispatch_event should succeed");

    assert!(!open());
    retire(&trigger);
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
    settle().await;
    assert!(!mikui_core::components::is_hover_card_open(
        &tree.borrow(),
        id
    ));
    wrapper.remove();
}

fn escape_event() -> web_sys::KeyboardEvent {
    let init = web_sys::KeyboardEventInit::new();
    init.set_key("Escape");
    init.set_bubbles(true);
    init.set_cancelable(true);
    web_sys::KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &init)
        .expect("KeyboardEvent::new_with_keyboard_event_init_dict")
}

fn element(html: &str) -> web_sys::HtmlElement {
    let host = document().create_element("div").expect("div");
    host.set_inner_html(html);
    let child = host
        .first_element_child()
        .expect("one child")
        .dyn_into::<web_sys::HtmlElement>()
        .expect("HtmlElement");
    document()
        .body()
        .expect("body")
        .append_child(&child)
        .expect("append");
    child
}

fn portal() -> Option<web_sys::HtmlElement> {
    document()
        .query_selector(".mikui-hover-card-content[data-slot=hover-card-content]")
        .expect("query")
        .and_then(|e| e.dyn_into().ok())
}

fn hover(trigger: &web_sys::HtmlButtonElement) {
    let enter = web_sys::MouseEvent::new("mouseenter").expect("MouseEvent::new");
    trigger.dispatch_event(&enter).expect("dispatch_event");
}

/// Take the card away. One whose trigger has left the page closes at the next
/// event, so nothing is left to wait for.
fn retire(trigger: &web_sys::HtmlButtonElement) {
    trigger.remove();
    let leave = web_sys::MouseEvent::new("mouseleave").expect("MouseEvent::new");
    trigger.dispatch_event(&leave).expect("dispatch_event");
    assert!(portal().is_none(), "the card is gone with its trigger");
}

#[wasm_bindgen_test]
async fn escape_from_a_focused_menu_item_is_left_to_the_menu_while_a_preview_is_pending() {
    // Review finding: the card consumed Escape in the capture phase, so a focused Menubar item never saw it.
    let (trigger, tree) = mount_hover_card(
        HoverCard::new("Hover me")
            .content("Details")
            .open_delay(Duration::from_millis(40)),
    );
    let trigger_id = trigger_node_id(&tree);
    let bar = element(
        r#"<div role="menubar"><button role="menuitem" id="menu-item">File</button></div>"#,
    );
    let seen = Rc::new(RefCell::new(0));
    let counter = Rc::clone(&seen);
    let handler = Closure::wrap(Box::new(move |event: web_sys::Event| {
        // Deliberately not prevented: the card must leave the key alone because the target is inside a menu.
        let _ = &event;
        *counter.borrow_mut() += 1;
    }) as Box<dyn FnMut(web_sys::Event)>);
    bar.add_event_listener_with_callback("keydown", handler.as_ref().unchecked_ref())
        .expect("listener");
    stop_time();
    hover(&trigger);
    settle().await;
    let item = bar.query_selector("#menu-item").unwrap().unwrap();
    item.dispatch_event(&escape_event())
        .expect("dispatch_event");
    assert_eq!(*seen.borrow(), 1, "the menu receives the first Escape");
    let open = || mikui_core::components::is_hover_card_open(&tree.borrow(), trigger_id);
    assert!(!open(), "the preview is still pending");
    // The pending preview was not cancelled by it and still opens.
    advance(41.);
    until("the pending preview opens", open).await;
    // Open or pending, the key belongs to the menu.
    item.dispatch_event(&escape_event())
        .expect("dispatch_event");
    assert_eq!(*seen.borrow(), 2, "the menu receives the second Escape");
    assert!(open(), "the open preview is left alone");
    // An Escape from outside any menu now dismisses the card.
    document()
        .body()
        .unwrap()
        .dispatch_event(&escape_event())
        .expect("dispatch_event");
    assert!(!mikui_core::components::is_hover_card_open(
        &tree.borrow(),
        trigger_id
    ));
    bar.remove();
    drop(handler);
    retire(&trigger);
}

#[wasm_bindgen_test]
async fn clipping_uses_viewport_space_under_a_transformed_ancestor() {
    // Review finding: a client box was added unscaled to a transformed bounding rect. Under scale(.5) a 40px-tall clip is
    // 20px in the viewport; a trigger laid out at 60px (viewport 30px) is below its edge but used to count as visible.
    let style = "position:relative;width:200px;height:40px;overflow:hidden;transform:scale(.5);transform-origin:0 0";
    let (clipped, _tree) = mount_hover_card(
        HoverCard::new("Clipped")
            .content("Details")
            .open_delay(Duration::from_millis(10)),
    );
    let box_ = element(&format!(
        r#"<div style="{style}"><div style="height:60px"></div></div>"#
    ));
    box_.append_child(&clipped)
        .expect("move the trigger into the clip");
    stop_time();
    hover(&clipped);
    advance(20.);
    settle().await;
    assert!(
        portal().is_none(),
        "a fully clipped trigger must not open a body portal"
    );
    retire(&clipped);
    box_.remove();

    // Partly visible: laid out at 30px (viewport 15px), 36px tall, so it still crosses the 20px viewport edge.
    let (partial, tree) = mount_hover_card(
        HoverCard::new("Partial")
            .content("Details")
            .open_delay(Duration::from_millis(10)),
    );
    let box_ = element(&format!(
        r#"<div style="{style}"><div style="height:30px"></div></div>"#
    ));
    box_.append_child(&partial)
        .expect("move the trigger into the clip");
    hover(&partial);
    advance(20.);
    until("a partly visible trigger anchors the portal", || {
        portal().is_some()
    })
    .await;
    assert!(mikui_core::components::is_hover_card_open(
        &tree.borrow(),
        trigger_node_id(&tree)
    ));
    retire(&partial);
    box_.remove();
}

#[wasm_bindgen_test]
async fn the_portal_carries_the_triggers_computed_direction_including_a_nested_override() {
    // Review finding: the body portal inherited the page direction. The page here is LTR.
    let (rtl, _tree) = mount_hover_card(
        HoverCard::new("Rtl")
            .content("Details")
            .open_delay(Duration::from_millis(10)),
    );
    let scope = element(r#"<div dir="rtl"></div>"#);
    scope
        .append_child(&rtl)
        .expect("move the trigger into the RTL scope");
    stop_time();
    hover(&rtl);
    advance(20.);
    until("the portal opens", || portal().is_some()).await;
    assert_eq!(portal().expect("portal").dir(), "rtl");
    retire(&rtl);
    scope.remove();

    let (nested, _tree) = mount_hover_card(
        HoverCard::new("Ltr")
            .content("Details")
            .open_delay(Duration::from_millis(10)),
    );
    let scope = element(r#"<div dir="rtl"><div dir="ltr" id="inner"></div></div>"#);
    scope
        .query_selector("#inner")
        .unwrap()
        .unwrap()
        .append_child(&nested)
        .expect("move the trigger into the LTR override");
    hover(&nested);
    advance(20.);
    until("the portal opens", || portal().is_some()).await;
    assert_eq!(portal().expect("portal").dir(), "ltr");
    retire(&nested);
    scope.remove();
}
