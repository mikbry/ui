#![cfg(target_arch = "wasm32")]
//! Browser regression test for a PR #662 review finding (#581).
//!
//! `render_radio_group` generated its native `<input type="radio">`
//! `name` attribute solely from the radio group's own tree-local
//! `NodeId` (`index`/`generation`). Two independent `Mikui`/`WebApp`
//! mounts on the same page — each a fresh `AppTree`, so each one's first
//! radio group gets the same raw `(index, generation)` — produced the
//! *same* generated `name`. The browser's own radio-grouping is purely
//! `name`-based and document-wide, not scoped to either mount's own DOM
//! subtree, so selecting an option in one mount's group silently
//! unchecked the other mount's own selection in the DOM, without ever
//! touching that other mount's tree (whose own `selected` prop stayed
//! stale, now disagreeing with what the browser itself shows checked).
//!
//! Mirrors `dispatch_scope.rs`'s own "two mounts with colliding raw ids"
//! pattern, for the radio-group `name` collision instead of an action id
//! one.
//!
//! Runs against the DOM, so it needs a real browser:
//! `wasm-pack test --headless --chrome crates/web` (or `--firefox`).

use std::cell::RefCell;
use std::rc::Rc;

use mikui_core::components::{Mikui as CoreMikui, RadioGroup};
use mikui_runtime::NodeKind;
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

/// Build a tree with a single radio group (`"A"`/`"B"`, nothing selected
/// initially), render it into a wrapper appended to `<body>`, and return
/// the tree's own `owner` handle (to read `selected` back afterward) plus
/// the two real `<input type="radio">` elements the test can `.click()`.
fn mount_radio_group_tree() -> (
    Rc<RefCell<mikui_runtime::AppTree>>,
    web_sys::HtmlInputElement,
    web_sys::HtmlInputElement,
) {
    let core = CoreMikui::new().child(RadioGroup::new().option("A").option("B"));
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

    let input_a = wrapper
        .query_selector(".radio-group-option:nth-child(1) input")
        .expect("query_selector")
        .expect("option A's radio input")
        .dyn_into::<web_sys::HtmlInputElement>()
        .expect("input is an HtmlInputElement");
    let input_b = wrapper
        .query_selector(".radio-group-option:nth-child(2) input")
        .expect("query_selector")
        .expect("option B's radio input")
        .dyn_into::<web_sys::HtmlInputElement>()
        .expect("input is an HtmlInputElement");

    (tree_rc, input_a, input_b)
}

fn selected_option(tree_rc: &Rc<RefCell<mikui_runtime::AppTree>>) -> Option<u64> {
    let tree_ref = tree_rc.borrow();
    let root = tree_ref.get(tree_ref.root()).expect("root node");
    let group_id = root.children[0];
    let NodeKind::Custom { props, .. } = &tree_ref.get(group_id).expect("group node").kind else {
        panic!("expected a Custom radio_group node")
    };
    props.get("selected").and_then(|v| v.as_u64())
}

#[wasm_bindgen_test]
fn two_mounts_with_colliding_group_names_select_independently() {
    let (tree_a, input_a0, input_a1) = mount_radio_group_tree();
    let (tree_b, input_b0, input_b1) = mount_radio_group_tree();

    // Precondition: both trees are fresh `AppTree`s, so the first radio
    // group registered in each gets the exact same raw `(index,
    // generation)` — the collision this test guards against, not a
    // contrived one. The old, unfixed `name` generation would have made
    // these two groups share one native group name.
    assert_ne!(
        input_a0.name(),
        input_b0.name(),
        "each mount's radio group must get its own unique native \
         `name`, not one shared with the other mount"
    );

    input_a1.click();
    assert_eq!(
        selected_option(&tree_a),
        Some(1),
        "clicking A's second option must select it in A's own tree"
    );
    assert_eq!(
        selected_option(&tree_b),
        None,
        "clicking A's option must not touch B's tree at all"
    );
    assert!(
        !input_b0.checked() && !input_b1.checked(),
        "clicking A's option must not uncheck B's own (still-unselected) \
         radio inputs in the DOM"
    );

    input_b0.click();
    assert_eq!(
        selected_option(&tree_a),
        Some(1),
        "clicking B's option must not change A's own tree selection"
    );
    assert!(
        input_a1.checked(),
        "A's own selected input must stay checked in the DOM after B's \
         unrelated group changes"
    );
    assert_eq!(
        selected_option(&tree_b),
        Some(0),
        "clicking B's first option must select it in B's own tree"
    );
}

#[wasm_bindgen_test]
fn radio_fields_deliver_reentrant_changes_in_order_and_protect_focus() {
    use mikui_core::components::{RadioItem, View};
    let changes = Rc::new(RefCell::new(Vec::new()));
    let log = changes.clone();
    let owner = Rc::new(RefCell::new(
        None::<std::rc::Weak<RefCell<mikui_runtime::AppTree>>>,
    ));
    let probe = owner.clone();
    let group = RadioGroup::fields("Choices")
        .default_value("a")
        .item(RadioItem::new("a", "A"))
        .item(RadioItem::new("b", "B"))
        .item(RadioItem::new("c", "C"))
        .on_change(move |value| {
            let tree = probe.borrow().as_ref().unwrap().upgrade().unwrap();
            assert!(tree.try_borrow().is_ok());
            log.borrow_mut().push(value.to_owned());
        });
    let disabled = RadioGroup::fields("Unavailable")
        .disabled(true)
        .item(RadioItem::new("d", "D"));
    let core = CoreMikui::new().child(View::new().child(group).child(disabled));
    let (tree, _) = core.into_parts();
    let tree = Rc::new(RefCell::new(tree));
    owner.replace(Some(Rc::downgrade(&tree)));
    let doc = document();
    let wrapper = render_tree(
        &tree.borrow(),
        &doc,
        &WebRendererRegistry::with_defaults(),
        "",
        &tree,
    )
    .unwrap();
    doc.body().unwrap().append_child(&wrapper).unwrap();
    let choice = |value: &str| {
        wrapper
            .query_selector(&format!("[data-value='{value}']"))
            .unwrap()
            .unwrap()
            .dyn_into::<web_sys::HtmlElement>()
            .unwrap()
    };
    let a = choice("a");
    let b = choice("b");
    let c = choice("c");
    let d = choice("d");
    a.focus().unwrap();
    let nested = wasm_bindgen::closure::Closure::<dyn FnMut()>::new(move || c.click());
    b.add_event_listener_with_callback("focus", nested.as_ref().unchecked_ref())
        .unwrap();
    b.click();
    assert_eq!(&*changes.borrow(), &["b", "c"]);
    assert_eq!(
        choice("c").get_attribute("aria-checked").as_deref(),
        Some("true")
    );
    let init = web_sys::MouseEventInit::new();
    init.set_cancelable(true);
    init.set_bubbles(true);
    let press = web_sys::MouseEvent::new_with_mouse_event_init_dict("mousedown", &init).unwrap();
    assert!(!d.dispatch_event(&press).unwrap());
    assert!(!d.has_attribute("tabindex"));
    b.remove_event_listener_with_callback("focus", nested.as_ref().unchecked_ref())
        .unwrap();
    wrapper.remove();
}

/// An invalid radio's circle looks the same with and without focus, so its row
/// has to show the focus.
#[wasm_bindgen_test]
fn an_invalid_radio_shows_a_line_round_its_row_on_focus() {
    use mikui_core::components::RadioItem;
    let doc = document();
    let body = doc.body().unwrap();
    let style = doc.create_element("style").unwrap();
    style.set_text_content(Some(include_str!("../styles.css")));
    body.append_child(&style).unwrap();
    for selected in [None, Some("a")] {
        let mut group = RadioGroup::fields("Choices")
            .invalid(true)
            .item(RadioItem::new("a", "A"));
        if let Some(value) = selected {
            group = group.default_value(value);
        }
        let (tree, _) = CoreMikui::new().child(group).into_parts();
        let tree = Rc::new(RefCell::new(tree));
        let registry = WebRendererRegistry::with_defaults();
        let wrapper = render_tree(&tree.borrow(), &doc, &registry, "", &tree).unwrap();
        body.append_child(&wrapper).unwrap();
        let find = |selector: &str| wrapper.query_selector(selector).unwrap().unwrap();
        let row = find("[data-slot='radio-group-item']")
            .dyn_into::<web_sys::HtmlElement>()
            .unwrap();
        let circle = find("[data-slot='radio-group-indicator']");
        let read = |element: &web_sys::Element, name: &str| {
            let style = web_sys::window().unwrap().get_computed_style(element);
            style.unwrap().unwrap().get_property_value(name).unwrap()
        };
        let halo = read(&circle, "outline");
        assert_eq!(read(&row, "outline-style"), "none", "{selected:?}");

        let options = js_sys::Object::new();
        js_sys::Reflect::set(&options, &"focusVisible".into(), &true.into()).unwrap();
        row.focus_with_options(options.unchecked_ref()).unwrap();
        assert!(row.matches(":focus-visible").unwrap());
        let line = ["outline-style", "outline-width", "outline-offset"];
        assert_eq!(line.map(|name| read(&row, name)), ["solid", "2px", "3px"]);
        assert_eq!(read(&row, "outline-color"), "oklch(0.708 0 0)");
        // The error halo stays the only one round the circle.
        assert_eq!(read(&circle, "outline"), halo);
        wrapper.remove();
    }
    style.remove();
}
