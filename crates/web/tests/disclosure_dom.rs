#![cfg(target_arch = "wasm32")]
//! Browser regression tests for `render_disclosure_trigger` (#672 round
//! 4, finding #1: closed `Collapsible`/`Accordion` content used to be
//! structurally absent from the tree, with no default-component-API
//! path on any backend that could ever re-open it).
//!
//! Runs against the DOM, so it needs a real browser:
//! `wasm-pack test --headless --chrome crates/web` (or `--firefox`).

use mikui_core::components::{Accordion, AccordionItem, Collapsible, Mikui as CoreMikui, Text};
use mikui_runtime::AppTree;
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

/// Mounts `app` into `document().body()` — must be mounted, not just
/// rendered, for [`computed_display`] below to read anything but `""`
/// (an unconnected element's `getComputedStyle` is always empty per the
/// CSSOM spec, same gotcha `ensure_transformable_box`'s own doc in
/// `render.rs` already records).
fn mount(app: CoreMikui) -> (web_sys::Element, Rc<RefCell<AppTree>>) {
    let (tree, _unused_registry) = app.into_parts();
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
    (wrapper, tree_rc)
}

fn disclosure_triggers(wrapper: &web_sys::Element) -> Vec<web_sys::HtmlButtonElement> {
    let collection = wrapper
        .query_selector_all("button.disclosure-trigger")
        .expect("query_selector_all");
    (0..collection.length())
        .map(|i| {
            collection
                .item(i)
                .unwrap()
                .dyn_into::<web_sys::HtmlButtonElement>()
                .unwrap()
        })
        .collect()
}

fn computed_display(element: &web_sys::Element) -> String {
    web_sys::window()
        .unwrap()
        .get_computed_style(element)
        .unwrap()
        .unwrap()
        .get_property_value("display")
        .unwrap()
}

fn dispatch_click(target: &web_sys::EventTarget) {
    let init = web_sys::MouseEventInit::new();
    init.set_bubbles(true);
    let event = web_sys::MouseEvent::new_with_mouse_event_init_dict("click", &init)
        .expect("MouseEvent::new_with_mouse_event_init_dict");
    target
        .dispatch_event(&event)
        .expect("dispatch_event should succeed");
}

#[wasm_bindgen_test]
fn a_closed_collapsible_has_its_content_display_none_and_opens_on_click() {
    let (wrapper, _tree) = mount(
        CoreMikui::new().child(
            Collapsible::new("Section")
                .open(false)
                .child(Text::new("content")),
        ),
    );
    let trigger = &disclosure_triggers(&wrapper)[0];
    let content = trigger.next_element_sibling().expect("content sibling");

    assert_eq!(
        computed_display(&content),
        "none",
        "closed by default — inline `display: none` must actually win"
    );
    assert_eq!(
        trigger.get_attribute("aria-expanded").as_deref(),
        Some("false")
    );

    dispatch_click(trigger);

    assert_ne!(
        computed_display(&content),
        "none",
        "open must make the content's computed display something other \
         than `none` — a class name matching `hidden` without a real \
         `display: none` rule behind it would make `sync_disclosure_\
         group`'s own inline override silently win for nothing"
    );
    assert_eq!(
        trigger.get_attribute("aria-expanded").as_deref(),
        Some("true")
    );

    dispatch_click(trigger);
    assert_eq!(
        computed_display(&content),
        "none",
        "clicking the same trigger again must close it back up"
    );
    assert_eq!(
        trigger.get_attribute("aria-expanded").as_deref(),
        Some("false")
    );
}

#[wasm_bindgen_test]
fn the_trigger_glyph_is_in_its_own_aria_hidden_span_not_the_accessible_name() {
    // Same-class defect round 4's own DOM AlertDialog finding flagged:
    // folding the glyph into the whole button's `textContent` would
    // make the accessible name "v Section"/"> Section", redundant noise
    // once `aria-expanded` already states the open/closed fact.
    let (wrapper, _tree) = mount(CoreMikui::new().child(Collapsible::new("Section").open(false)));
    let trigger = &disclosure_triggers(&wrapper)[0];

    let glyph_span = trigger
        .query_selector(".disclosure-trigger-glyph")
        .expect("query_selector")
        .expect("a glyph span");
    assert_eq!(
        glyph_span.get_attribute("aria-hidden").as_deref(),
        Some("true")
    );
    assert_eq!(glyph_span.text_content(), Some(">".to_string()));
    assert_eq!(
        trigger.text_content(),
        Some("> Section".to_string()),
        "the glyph is still visually present in the button's own text"
    );

    dispatch_click(trigger);
    assert_eq!(
        glyph_span.text_content(),
        Some("v".to_string()),
        "sync_disclosure_group must rewrite only the glyph span's own text"
    );
}

#[wasm_bindgen_test]
fn the_trigger_advertises_aria_controls_matching_its_contents_id() {
    let (wrapper, _tree) = mount(CoreMikui::new().child(Collapsible::new("Section").open(false)));
    let trigger = &disclosure_triggers(&wrapper)[0];
    let content = trigger.next_element_sibling().expect("content sibling");

    let controls = trigger
        .get_attribute("aria-controls")
        .expect("aria-controls must be set");
    assert_eq!(
        content.get_attribute("id").as_deref(),
        Some(controls.as_str())
    );
    assert_eq!(
        document().get_element_by_id(&controls).as_ref(),
        Some(&content),
        "aria-controls must resolve to the real content element"
    );
}

#[wasm_bindgen_test]
fn opening_the_second_accordion_item_in_single_mode_closes_the_first_already_mounted_pair() {
    // The DOM-specific gotcha: this backend mounts the whole tree once.
    // Opening item 2 in single mode must also re-sync item 1's own
    // already-mounted trigger/content pair — not just item 2's.
    let (wrapper, tree) = mount(
        CoreMikui::new().child(
            Accordion::new()
                .item(AccordionItem::new("One").open(true).child(Text::new("1")))
                .item(AccordionItem::new("Two").child(Text::new("2"))),
        ),
    );
    let triggers = disclosure_triggers(&wrapper);
    let trigger_one = &triggers[0];
    let trigger_two = &triggers[1];
    let content_one = trigger_one.next_element_sibling().expect("content one");
    let content_two = trigger_two.next_element_sibling().expect("content two");

    assert_ne!(
        computed_display(&content_one),
        "none",
        "item one starts open"
    );
    assert_eq!(
        computed_display(&content_two),
        "none",
        "item two starts closed"
    );

    dispatch_click(trigger_two);

    assert_eq!(
        computed_display(&content_one),
        "none",
        "item one's own already-mounted pair must be re-synced closed"
    );
    assert_eq!(
        trigger_one.get_attribute("aria-expanded").as_deref(),
        Some("false")
    );
    assert_ne!(
        computed_display(&content_two),
        "none",
        "item two is now open"
    );
    assert_eq!(
        trigger_two.get_attribute("aria-expanded").as_deref(),
        Some("true")
    );

    let controls_one = trigger_one.get_attribute("aria-controls").unwrap();
    let controls_two = trigger_two.get_attribute("aria-controls").unwrap();
    assert_eq!(
        content_one.get_attribute("id").as_deref(),
        Some(controls_one.as_str())
    );
    assert_eq!(
        content_two.get_attribute("id").as_deref(),
        Some(controls_two.as_str())
    );
    assert_ne!(controls_one, controls_two);

    let _ = tree;
}

#[wasm_bindgen_test]
fn a_disabled_trigger_is_disabled_and_never_toggles() {
    let (wrapper, _tree) =
        mount(CoreMikui::new().child(Collapsible::new("Section").open(false).disabled(true)));
    let trigger = &disclosure_triggers(&wrapper)[0];
    let content = trigger.next_element_sibling().expect("content sibling");
    assert!(trigger.disabled());

    dispatch_click(trigger);

    assert_eq!(
        computed_display(&content),
        "none",
        "a disabled trigger must never open its content"
    );
}

#[wasm_bindgen_test]
fn two_collapsibles_on_the_same_page_get_distinct_content_ids() {
    let (wrapper, _tree) = mount(
        CoreMikui::new()
            .child(Collapsible::new("A").open(false))
            .child(Collapsible::new("B").open(false)),
    );
    let triggers = disclosure_triggers(&wrapper);
    let controls_a = triggers[0].get_attribute("aria-controls").unwrap();
    let controls_b = triggers[1].get_attribute("aria-controls").unwrap();
    assert_ne!(
        controls_a, controls_b,
        "two Collapsibles on the same page must not collide on the same id"
    );
}

/// Injects a `.hidden { display: none }` rule into `<head>` — exactly
/// what Tailwind content-scanning generates the moment `"hidden"`
/// appears as a literal under `crates/web/src/**/*.rs`, as
/// `examples/web-showcase/tailwind.config.js`'s own safelist already
/// does. Every other test in this file mounts with no stylesheet at
/// all, so none of them could ever catch a sync function that cleared
/// only the inline `display` and left the stale `"hidden"` class behind
/// — see `set_content_display`'s own doc.
fn inject_hidden_display_none_rule(document: &web_sys::Document) -> web_sys::Element {
    let style = document.create_element("style").expect("create style");
    style.set_text_content(Some(".hidden { display: none; }"));
    document
        .head()
        .expect("document head")
        .append_child(&style)
        .expect("append style");
    style
}

#[wasm_bindgen_test]
fn opening_still_shows_the_content_even_when_a_hidden_class_rule_is_loaded() {
    let style = inject_hidden_display_none_rule(&document());
    let (wrapper, _tree) = mount(
        CoreMikui::new().child(
            Collapsible::new("Section")
                .open(false)
                .child(Text::new("content")),
        ),
    );
    let trigger = &disclosure_triggers(&wrapper)[0];
    let content = trigger.next_element_sibling().expect("content sibling");

    assert_eq!(computed_display(&content), "none", "closed by default");

    dispatch_click(trigger);

    assert_ne!(
        computed_display(&content),
        "none",
        "a real `.hidden {{ display: none }}` rule must not keep the \
         content hidden after opening — clearing only the inline \
         `display` and leaving the stale `hidden` class on the element \
         would leave this rule in sole control, and it would win"
    );
    assert!(
        !content.class_list().contains("hidden"),
        "the hidden class token itself must be removed on open, not \
         just overridden inline"
    );

    style.remove();
}
