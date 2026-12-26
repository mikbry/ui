#![cfg(target_arch = "wasm32")]

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

use mikui_core::components::{combobox::ComboboxAppearance, Combobox, Mikui, View};
use mikui_runtime::{AppTree, Direction, NodeKind};
use mikui_web::render::{dispose_windowed_collections, render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use wasm_bindgen::{closure::Closure, JsCast};
use wasm_bindgen_test::*;
use web_sys::{
    Element, Event, HtmlDialogElement, HtmlElement, HtmlInputElement, KeyboardEvent,
    KeyboardEventInit,
};

wasm_bindgen_test_configure!(run_in_browser);

fn render_detached(app: Mikui) -> (Element, Weak<RefCell<AppTree>>) {
    let (tree, _) = app.into_parts();
    let owner = Rc::new(RefCell::new(tree));
    let doc = document();
    let root = render_tree(
        &owner.borrow(),
        &doc,
        &WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )
    .unwrap();
    (root, Rc::downgrade(&owner))
}

fn mount(app: Mikui) -> Element {
    let (root, _) = render_detached(app);
    document().body().unwrap().append_child(&root).unwrap();
    root
}

fn find(root: &Element, selector: &str) -> Element {
    root.query_selector(selector).unwrap().unwrap()
}

fn input(root: &Element, label: &str) -> HtmlInputElement {
    find(root, &format!("input[aria-label='{label}']"))
        .dyn_into()
        .unwrap()
}

fn set_query(input: &HtmlInputElement, query: &str) {
    input.set_value(query);
    input.dispatch_event(&Event::new("input").unwrap()).unwrap();
}

fn key(input: &HtmlInputElement, key: &str) -> bool {
    keydown(input, key, false, 0)
}

fn keydown(input: &HtmlInputElement, key: &str, composing: bool, code: u32) -> bool {
    let init = KeyboardEventInit::new();
    init.set_key(key);
    init.set_is_composing(composing);
    init.set_key_code(code);
    init.set_bubbles(true);
    init.set_cancelable(true);
    let event = KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &init).unwrap();
    !input.dispatch_event(&event).unwrap()
}

fn active(input: &HtmlInputElement) -> Option<String> {
    let id = input.get_attribute("aria-activedescendant")?;
    let option = document().get_element_by_id(&id).unwrap();
    assert!(!option.has_attribute("hidden"));
    let list_id = input.get_attribute("aria-controls").unwrap();
    assert_eq!(option.parent_element().unwrap().id(), list_id);
    option.text_content()
}

fn assert_focused(input: &HtmlInputElement) {
    assert_eq!(document().active_element().as_ref(), Some(input.as_ref()));
}

#[track_caller]
fn assert_closed(input: &HtmlInputElement) {
    assert_eq!(
        input.get_attribute("aria-expanded").as_deref(),
        Some("false")
    );
    assert_eq!(active(input), None);
    let list = document()
        .get_element_by_id(&input.get_attribute("aria-controls").unwrap())
        .unwrap();
    assert!(list.parent_element().unwrap().has_attribute("hidden"));
}

fn dispose(root: Element) {
    dispose_windowed_collections(&root);
    root.remove();
}

#[wasm_bindgen_test]
fn keyboard_navigation_and_native_input_keep_focus_and_commit_by_original_index() {
    let hits = Rc::new(RefCell::new(Vec::new()));
    let selections = Rc::clone(&hits);
    let root = mount(
        Mikui::new().child(
            Combobox::new("Fruit")
                .item("Apple")
                .item_disabled("Apricot")
                .item("Red Pear")
                .item("Banana")
                .value(3)
                .on_select(move |i| selections.borrow_mut().push(i)),
        ),
    );
    let input = input(&root, "Fruit");
    let list_id = input.get_attribute("aria-controls").unwrap();
    let list = document().get_element_by_id(&list_id).unwrap();
    assert_eq!(list.get_attribute("role").as_deref(), Some("listbox"));
    assert_eq!(input.get_attribute("role").as_deref(), Some("combobox"));
    assert_eq!(
        input.get_attribute("aria-autocomplete").as_deref(),
        Some("list")
    );
    assert_eq!(input.value(), "Banana");
    assert_closed(&input);
    input.focus().unwrap();

    assert!(key(&input, "ArrowDown"));
    assert_eq!(active(&input).as_deref(), Some("Banana"));
    set_query(&input, "A");
    input.set_selection_range(0, 0).unwrap();
    assert_eq!(active(&input).as_deref(), Some("Apple"));
    assert_eq!(input.selection_start().unwrap(), Some(0));
    assert!(key(&input, "ArrowDown"));
    assert_eq!(active(&input).as_deref(), Some("Red Pear"));
    assert!(key(&input, "ArrowUp"));
    assert_eq!(active(&input).as_deref(), Some("Apple"));
    assert!(key(&input, "ArrowUp"));
    assert_eq!(active(&input).as_deref(), Some("Banana"));

    assert!(!key(&input, " "));
    set_query(&input, "d P");
    assert_eq!(active(&input).as_deref(), Some("Red Pear"));
    assert_eq!(
        find(&list, "[aria-selected='true']")
            .text_content()
            .as_deref(),
        Some("Red Pear")
    );
    assert!(hits.borrow().is_empty());
    assert!(key(&input, "Enter"));
    assert_eq!(*hits.borrow(), [2]);
    assert_eq!(input.value(), "Red Pear");
    assert_eq!(
        find(&list, "[aria-selected='true']")
            .text_content()
            .as_deref(),
        Some("Red Pear")
    );
    assert_closed(&input);
    assert_focused(&input);
    assert!(!key(&input, "Enter"));
    assert_eq!(*hits.borrow(), [2]);
    dispose(root);
}

#[wasm_bindgen_test]
fn aria_selection_follows_the_active_suggestion_without_committing() {
    let root = mount(
        Mikui::new().child(
            Combobox::new("Fruit")
                .item("Apple")
                .item_disabled("Apricot")
                .item("Pear")
                .value(0),
        ),
    );
    let input = input(&root, "Fruit");
    input.click();
    assert!(key(&input, "ArrowDown"));
    assert_eq!(active(&input).as_deref(), Some("Pear"));
    let selected = "[role='option'][aria-selected='true']";
    assert_eq!(root.query_selector_all(selected).unwrap().length(), 1);
    let pear = find(&root, selected);
    assert_eq!(
        Some(pear.id()),
        input.get_attribute("aria-activedescendant")
    );
    assert!(pear.has_attribute("data-highlighted"));
    assert_eq!(
        find(&root, "[data-committed]").text_content().as_deref(),
        Some("Apple")
    );
    set_query(&input, "Apr");
    assert_eq!(active(&input), None);
    assert!(root.query_selector(selected).unwrap().is_none());
    assert!(key(&input, "Escape"));
    assert_eq!(input.value(), "Apple");
    dispose(root);
}

#[wasm_bindgen_test]
fn ime_keys_leave_navigation_confirmation_and_dismissal_to_the_browser() {
    let root = mount(Mikui::new().child(Combobox::new("Fruit").item("Apple").item("Pear")));
    let input = input(&root, "Fruit");
    for (composing, code) in [(true, 0), (false, 229)] {
        assert!(!keydown(&input, "ArrowDown", composing, code));
        assert_closed(&input);
        set_query(&input, "a");
        for key in ["ArrowDown", "ArrowUp", "Enter", "Escape"] {
            assert!(!keydown(&input, key, composing, code));
            assert_eq!(active(&input).as_deref(), Some("Apple"));
            assert_eq!(input.value(), "a");
        }
        assert!(key(&input, "Escape"));
        assert_eq!(input.value(), "");
    }
    dispose(root);
}

#[wasm_bindgen_test]
fn no_results_updates_an_existing_exposed_status_region() {
    let root = mount(
        Mikui::new().child(
            Combobox::new("Fruit")
                .item("Apple")
                .empty_message("No fruit"),
        ),
    );
    let input = input(&root, "Fruit");
    let status = find(&root, "[role='status']");
    assert!(status
        .closest("[hidden], [aria-hidden='true']")
        .unwrap()
        .is_none());
    assert_eq!(status.text_content().as_deref(), Some(""));
    set_query(&input, "x");
    assert_eq!(find(&root, "[role='status']"), status);
    assert_eq!(status.text_content().as_deref(), Some("No fruit"));
    let message = find(&root, ".combobox-empty");
    assert!(!message.has_attribute("hidden"));
    assert_eq!(
        message.get_attribute("aria-hidden").as_deref(),
        Some("true")
    );
    assert_eq!(message.text_content(), status.text_content());
    set_query(&input, "Ap");
    assert!(message.has_attribute("hidden"));
    assert_eq!(status.text_content().as_deref(), Some(""));
    set_query(&input, "x");
    assert_eq!(status.text_content().as_deref(), Some("No fruit"));
    assert!(key(&input, "Escape"));
    assert_eq!(status.text_content().as_deref(), Some(""));
    dispose(root);
}

#[wasm_bindgen_test]
fn escape_blur_outside_pointer_and_option_click_have_distinct_effects() {
    let hits = Rc::new(RefCell::new(Vec::new()));
    let selections = Rc::clone(&hits);
    let root = mount(
        Mikui::new()
            .child(
                Combobox::new("Fruit")
                    .item("Apple")
                    .item_disabled("Apricot")
                    .item("Banana")
                    .value(0)
                    .empty_message("No fruit")
                    .on_select(move |i| selections.borrow_mut().push(i)),
            )
            .child(mikui_core::components::Button::new("Next control")),
    );
    let input = input(&root, "Fruit");
    let next: HtmlElement = find(&root, "button").dyn_into().unwrap();
    input.focus().unwrap();
    input.click();
    set_query(&input, "Apr");
    assert_eq!(active(&input), None);
    assert!(!find(&root, "[aria-disabled='true']").has_attribute("hidden"));
    assert!(key(&input, "Enter"));
    assert_eq!(
        input.get_attribute("aria-expanded").as_deref(),
        Some("true")
    );

    set_query(&input, "missing");
    let status = find(&root, "[role='status']");
    assert!(!status.has_attribute("hidden"));
    assert_eq!(status.text_content().as_deref(), Some("No fruit"));
    assert_eq!(active(&input), None);
    assert!(key(&input, "Escape"));
    assert_closed(&input);
    assert_focused(&input);
    assert_eq!(input.value(), "Apple");
    input.click();
    assert_eq!(input.value(), "missing");
    assert!(!key(&input, "Tab"));
    next.focus().unwrap();
    assert_closed(&input);
    assert_eq!(document().active_element().as_ref(), Some(next.as_ref()));

    input.focus().unwrap();
    input.click();
    let outside = web_sys::MouseEventInit::new();
    outside.set_bubbles(true);
    next.dispatch_event(
        &web_sys::MouseEvent::new_with_mouse_event_init_dict("pointerdown", &outside).unwrap(),
    )
    .unwrap();
    assert_closed(&input);
    assert_focused(&input);
    assert!(hits.borrow().is_empty());

    set_query(&input, "ap");
    let disabled: HtmlElement = find(&root, "[aria-disabled='true']").dyn_into().unwrap();
    disabled.click();
    assert!(hits.borrow().is_empty());
    set_query(&input, "an");
    let banana = document()
        .get_element_by_id(&input.get_attribute("aria-activedescendant").unwrap())
        .unwrap();
    banana.unchecked_ref::<HtmlElement>().click();
    assert_eq!(input.value(), "Banana");
    assert_eq!(*hits.borrow(), [2]);
    assert_closed(&input);
    assert_focused(&input);
    dispose(root);
}

#[wasm_bindgen_test]
fn separate_mounts_have_unique_aria_ids_and_disabled_inputs_stay_closed() {
    let first = mount(Mikui::new().child(Combobox::new("First").item("One")));
    let second = mount(Mikui::new().child(Combobox::new("Second").disabled(true).item("Two")));
    let one = input(&first, "First");
    let two = input(&second, "Second");
    assert_ne!(
        one.get_attribute("aria-controls"),
        two.get_attribute("aria-controls")
    );
    one.focus().unwrap();
    one.click();
    assert_eq!(active(&one).as_deref(), Some("One"));
    assert!(two.disabled());
    two.click();
    assert!(!key(&two, "ArrowDown"));
    assert_closed(&two);
    dispose(first);
    dispose(second);
}

fn press(target: &Element) -> bool {
    let pointer = web_sys::MouseEventInit::new();
    pointer.set_bubbles(true);
    pointer.set_composed(true);
    pointer.set_cancelable(true);
    let press =
        web_sys::MouseEvent::new_with_mouse_event_init_dict("pointerdown", &pointer).unwrap();
    target.dispatch_event(&press).unwrap()
}

fn stopped_press(target: &Element) {
    let stop = Closure::<dyn Fn(Event)>::new(|event: Event| event.stop_propagation());
    target
        .add_event_listener_with_callback("pointerdown", stop.as_ref().unchecked_ref())
        .unwrap();
    assert!(press(target));
    target
        .remove_event_listener_with_callback("pointerdown", stop.as_ref().unchecked_ref())
        .unwrap();
}

#[wasm_bindgen_test]
fn outside_press_dismisses_even_when_the_target_stops_propagation() {
    let root = mount(Mikui::new().child(Combobox::new("Fruit").item("Apple")));
    let input = input(&root, "Fruit");
    input.focus().unwrap();
    input.click();
    stopped_press(&input);
    assert_eq!(active(&input).as_deref(), Some("Apple"));
    stopped_press(&root);
    assert_closed(&input);
    assert_focused(&input);
    dispose(root);
}

#[wasm_bindgen_test]
fn document_presses_before_first_attachment_preserve_outside_dismissal() {
    let (root, _) = render_detached(Mikui::new().child(Combobox::new("Fruit").item("Apple")));
    let input = input(&root, "Fruit");
    let body = document().body().unwrap();
    stopped_press(&body);
    stopped_press(&body);
    body.append_child(&root).unwrap();
    input.click();
    assert_eq!(active(&input).as_deref(), Some("Apple"));
    stopped_press(&body);
    assert_closed(&input);
    dispose(root);
}

#[wasm_bindgen_test]
fn a_press_after_removal_retires_the_document_listener() {
    let root = mount(Mikui::new().child(Combobox::new("Fruit").item("Apple")));
    let input = input(&root, "Fruit");
    input.click();
    root.remove();
    let body = document().body().unwrap();
    stopped_press(&body);
    // Reattaching the old DOM must not revive the retired listener.
    body.append_child(&root).unwrap();
    stopped_press(&body);
    assert_eq!(active(&input).as_deref(), Some("Apple"));
    dispose(root);
}

#[wasm_bindgen_test]
fn removing_an_open_combobox_releases_its_handler_before_dom_disposal() {
    let hits = Rc::new(Cell::new(0));
    let handler = Rc::clone(&hits);
    let (root, owner) = render_detached(
        Mikui::new().child(
            Combobox::new("Fruit")
                .item("Apple")
                .on_select(move |_| handler.set(handler.get() + 1)),
        ),
    );
    document().body().unwrap().append_child(&root).unwrap();
    let input = input(&root, "Fruit");
    input.click();
    assert_eq!(active(&input).as_deref(), Some("Apple"));

    let owner = owner.upgrade().unwrap();
    let id = {
        let tree = owner.borrow();
        tree.get(tree.root()).unwrap().children[0]
    };
    owner.borrow_mut().remove_node(id).unwrap();
    assert_eq!(Rc::strong_count(&hits), 1);
    // The projected option can still receive a late click before the next render.
    find(&root, "[role=option]")
        .dyn_into::<HtmlElement>()
        .unwrap()
        .click();
    assert_eq!(hits.get(), 0);
    dispose(root);
}

#[wasm_bindgen_test]
fn disposing_a_never_attached_combobox_releases_its_tree() {
    let (root, weak) = render_detached(Mikui::new().child(Combobox::new("Fruit").item("Apple")));
    stopped_press(&document().body().unwrap());
    assert!(weak.upgrade().is_some());
    dispose(root);
    assert!(weak.upgrade().is_none());
}

#[wasm_bindgen_test]
fn inside_pointer_events_survive_closed_shadow_retargeting() {
    let doc = document();
    let host = doc.create_element("div").unwrap();
    doc.body().unwrap().append_child(&host).unwrap();
    let shadow = host
        .attach_shadow(&web_sys::ShadowRootInit::new(
            web_sys::ShadowRootMode::Closed,
        ))
        .unwrap();
    let root = mount(Mikui::new().child(Combobox::new("Inside").item("One")));
    let input = input(&root, "Inside");
    // The host can move an already open projection into a closed tree.
    input.click();
    shadow.append_child(&root).unwrap();

    input.focus().unwrap();
    let option: HtmlElement = find(&root, "[role='option']").dyn_into().unwrap();
    stopped_press(&option);
    assert_eq!(
        input.get_attribute("aria-expanded").as_deref(),
        Some("true")
    );
    option.click();
    assert_eq!(input.value(), "One");
    assert_eq!(shadow.active_element().as_ref(), Some(input.as_ref()));
    input.click();
    stopped_press(&root);
    assert_eq!(
        input.get_attribute("aria-expanded").as_deref(),
        Some("false")
    );
    dispose(root);
    host.remove();
}

#[wasm_bindgen_test]
fn nested_synthetic_field_press_preserves_the_outer_host_dismissal() {
    let doc = document();
    let host = doc.create_element("div").unwrap();
    doc.body().unwrap().append_child(&host).unwrap();
    let shadow = host
        .attach_shadow(&web_sys::ShadowRootInit::new(
            web_sys::ShadowRootMode::Closed,
        ))
        .unwrap();
    let (root, _) = render_detached(Mikui::new().child(Combobox::new("Inside").item("One")));
    shadow.append_child(&root).unwrap();
    let input = input(&root, "Inside");
    input.focus().unwrap();
    input.click();

    // Both events look like host presses here. The field's shadow route
    // must resolve only the nested event before host dispatch resumes.
    let field = input.clone();
    let captures = Rc::new(Cell::new(0));
    let count = Rc::clone(&captures);
    let capture = Closure::<dyn Fn(Event)>::new(move |_| {
        count.set(count.get() + 1);
        if count.get() == 1 {
            assert!(press(&field));
            assert_eq!(
                field.get_attribute("aria-expanded").as_deref(),
                Some("true")
            );
        }
    });
    let callback = capture.as_ref().unchecked_ref();
    host.add_event_listener_with_callback_and_bool("pointerdown", callback, true)
        .unwrap();
    assert!(press(&host));
    assert_eq!(captures.get(), 2);
    assert_eq!(
        input.get_attribute("aria-expanded").as_deref(),
        Some("false")
    );
    assert_eq!(shadow.active_element().as_ref(), Some(input.as_ref()));
    host.remove_event_listener_with_callback_and_bool("pointerdown", callback, true)
        .unwrap();
    dispose(root);
    host.remove();
}

#[wasm_bindgen_test]
fn closed_shadow_host_padding_dismisses_but_bubbling_inside_presses_do_not() {
    let doc = document();
    let host = doc.create_element("div").unwrap();
    host.set_attribute("style", "padding: 20px").unwrap();
    doc.body().unwrap().append_child(&host).unwrap();
    let shadow = host
        .attach_shadow(&web_sys::ShadowRootInit::new(
            web_sys::ShadowRootMode::Closed,
        ))
        .unwrap();
    let (root, owner) = render_detached(Mikui::new().child(Combobox::new("Inside").item("One")));
    shadow.append_child(&root).unwrap();
    let input = input(&root, "Inside");
    input.focus().unwrap();
    input.click();
    assert!(press(&input));
    assert_eq!(
        input.get_attribute("aria-expanded").as_deref(),
        Some("true")
    );
    stopped_press(&host);
    assert_eq!(shadow.active_element().as_ref(), Some(input.as_ref()));
    assert_eq!(
        input.get_attribute("aria-expanded").as_deref(),
        Some("false")
    );
    // Repeat across two closed boundaries, then dispose just the control
    // with its temporary host and shadow listeners still installed.
    let inner = doc.create_element("div").unwrap();
    shadow.append_child(&inner).unwrap();
    let nested = inner
        .attach_shadow(&web_sys::ShadowRootInit::new(
            web_sys::ShadowRootMode::Closed,
        ))
        .unwrap();
    nested.append_child(&root).unwrap();
    input.focus().unwrap();
    input.click();
    assert!(press(&input));
    assert_eq!(
        input.get_attribute("aria-expanded").as_deref(),
        Some("true")
    );
    assert!(press(&inner));
    assert_eq!(
        input.get_attribute("aria-expanded").as_deref(),
        Some("false")
    );
    input.click();
    let stop = Closure::<dyn Fn(Event)>::new(|event: Event| {
        event.prevent_default();
        event.stop_propagation();
    });
    let callback = stop.as_ref().unchecked_ref();
    inner
        .add_event_listener_with_callback_and_bool("pointerdown", callback, true)
        .unwrap();
    // Both targets look like the host from outside. A stopped synthetic
    // event has no trusted hit test to disambiguate them.
    assert!(!press(&input));
    assert_eq!(
        input.get_attribute("aria-expanded").as_deref(),
        Some("true")
    );
    assert!(!press(&inner));
    assert_eq!(
        input.get_attribute("aria-expanded").as_deref(),
        Some("true")
    );
    assert_eq!(nested.active_element().as_ref(), Some(input.as_ref()));
    inner
        .remove_event_listener_with_callback_and_bool("pointerdown", callback, true)
        .unwrap();
    // Even a target removed by the host belongs to the disposed control.
    input.remove();
    dispose_windowed_collections(&find(&root, ".combobox"));
    assert!(owner.upgrade().is_none());
    dispose(root);
    host.remove();
}

fn event(input: &HtmlInputElement, name: &str) {
    input.dispatch_event(&Event::new(name).unwrap()).unwrap();
}

/// Pick an item as the program does, while nothing is interacting.
fn choose_in_the_model(owner: &Weak<RefCell<AppTree>>, index: usize) {
    use mikui_core::components::combobox::{self, Interaction};
    let owner = owner.upgrade().unwrap();
    let mut tree = owner.borrow_mut();
    let view = tree.get(tree.root()).unwrap().children[0];
    let id = tree.get(view).unwrap().children[0];
    for interaction in [Interaction::Open, Interaction::Choose(index)] {
        combobox::interact(&mut tree, id, interaction).unwrap();
    }
}

fn visible(input: &HtmlInputElement) -> Vec<String> {
    let list = document()
        .get_element_by_id(&input.get_attribute("aria-controls").unwrap())
        .unwrap();
    let options = list.query_selector_all("[role='option']:not([hidden])");
    let options = options.unwrap();
    (0..options.length())
        .map(|at| options.item(at).unwrap().text_content().unwrap())
        .collect()
}

/// Write the input as the input method leaves it, then end the composition.
fn end_composition(input: &HtmlInputElement, text: &str, order: &[&str]) {
    input.set_value(text);
    for &name in order {
        if name == "blur" {
            input.blur().unwrap();
        } else {
            event(input, name);
        }
    }
}

const ENDS: [&[&str]; 3] = [
    &["input", "compositionend"],
    &["compositionend", "input"],
    &["blur"],
];

#[wasm_bindgen_test]
fn a_composing_query_filters_without_rewriting_the_input() {
    for [first, second, composing] in [["Apple", "Pear", "Pe"], ["תפוח", "אגס", "אג"]] {
        for order in ENDS {
            for confirmed in [false, true] {
                let case = format!("{order:?} confirmed: {confirmed}, {first}");
                let combo = || Combobox::new("Fruit").item(first).item(second).value(0);
                let direction = if first == "Apple" {
                    Direction::Ltr
                } else {
                    Direction::Rtl
                };
                let view = View::new().direction(direction).child(combo());
                let (root, _owner) = render_detached(Mikui::new().child(view));
                let other = mount(Mikui::new().child(combo()));
                document().body().unwrap().append_child(&root).unwrap();
                let input = input(&root, "Fruit");
                input.focus().unwrap();
                event(&input, "compositionstart");
                input.set_value(composing);
                input.set_selection_range(1, 1).unwrap();
                event(&input, "input");
                assert_eq!(visible(&input), [second], "{case}");
                assert_eq!(input.value(), composing, "{case}");
                assert_eq!(input.selection_start().unwrap(), Some(1), "{case}");
                assert_eq!(input.selection_end().unwrap(), Some(1), "{case}");

                let text = if confirmed { composing } else { first };
                end_composition(&input, text, order);
                if !confirmed || order == ["blur"] {
                    assert_eq!(input.value(), first, "{case}");
                    assert_closed(&input);
                } else {
                    assert_eq!(input.value(), composing, "{case}");
                    assert_eq!(visible(&input), [second], "{case}");
                    assert_eq!(active(&input).as_deref(), Some(second), "{case}");
                }
                assert_eq!(
                    find(&other, "input")
                        .unchecked_into::<HtmlInputElement>()
                        .value(),
                    first
                );
                dispose(root);
                dispose(other.clone());
            }
        }
    }
}

#[wasm_bindgen_test]
fn a_cancelled_composition_gives_back_an_open_list() {
    for order in &ENDS[..2] {
        let combo = Combobox::new("Fruit")
            .item("Apple")
            .item("Banana")
            .item("Cherry");
        let root = mount(Mikui::new().child(combo));
        let input = input(&root, "Fruit");
        input.focus().unwrap();
        set_query(&input, "an");
        set_query(&input, "a");
        key(&input, "ArrowDown");
        assert_eq!(active(&input).as_deref(), Some("Banana"));
        event(&input, "compositionstart");
        set_query(&input, "ach");
        assert_eq!(visible(&input), Vec::<String>::new());
        end_composition(&input, "a", order);
        assert_eq!(input.value(), "a", "{order:?}");
        assert_eq!(visible(&input), ["Apple", "Banana"], "{order:?}");
        assert_eq!(active(&input).as_deref(), Some("Banana"), "{order:?}");
        dispose(root);
    }
}

#[wasm_bindgen_test]
fn a_confirmed_query_is_not_filtered_again_at_the_end() {
    // A highlight that filtering would clear survives `compositionend`.
    let combo = Combobox::new("Fruit")
        .item("Apple")
        .item("Banana")
        .appearance(ComboboxAppearance {
            nova: true,
            ..Default::default()
        });
    let root = mount(Mikui::new().child(combo));
    let first = input(&root, "Fruit");
    first.focus().unwrap();
    event(&first, "compositionstart");
    set_query(&first, "a");
    key(&first, "ArrowDown");
    event(&first, "compositionend");
    assert_eq!(active(&first).as_deref(), Some("Apple"));
    dispose(root);

    // Nor does the `input` that follows it open a list closed meanwhile.
    let combo = Combobox::new("Fruit").item("Apple").item("Pear");
    let view = View::new().child(combo);
    let (root, owner) = render_detached(Mikui::new().child(view));
    document().body().unwrap().append_child(&root).unwrap();
    let second = input(&root, "Fruit");
    second.focus().unwrap();
    event(&second, "compositionstart");
    set_query(&second, "Pe");
    event(&second, "compositionend");
    // Only "Pear" matches the query.
    choose_in_the_model(&owner, 1);
    event(&second, "input");
    let owner = owner.upgrade().unwrap();
    let open = owner
        .borrow()
        .nodes()
        .any(|node| matches!(&node.kind, NodeKind::Custom { props, .. } if props["open"] == true));
    assert!(!open);
    dispose(root);
}

#[wasm_bindgen_test]
fn a_program_change_during_a_cancelled_composition_shows() {
    for order in ENDS {
        for typed_after in [false, true] {
            let case = format!("{order:?} typed after: {typed_after}");
            let combo = Combobox::new("Fruit").item("Apple").item("Pear").value(0);
            let view = View::new().child(combo);
            let (root, owner) = render_detached(Mikui::new().child(view));
            document().body().unwrap().append_child(&root).unwrap();
            let input = input(&root, "Fruit");
            input.focus().unwrap();
            event(&input, "compositionstart");
            set_query(&input, "Pe");
            choose_in_the_model(&owner, 1);
            if typed_after {
                set_query(&input, "Pea");
                assert_eq!(visible(&input), ["Pear"], "{case}");
            }
            assert_eq!(input.value(), if typed_after { "Pea" } else { "Pe" });
            end_composition(&input, "Apple", order);
            assert_eq!(input.value(), "Pear", "{case}");
            assert_closed(&input);
            dispose(root);
        }
    }
}

#[wasm_bindgen_test]
fn a_cancelled_composition_keeps_the_query_left_by_a_backdrop_press() {
    let combo = Combobox::new("Fruit").item("Apple").item("Pear");
    let (root, _owner) = render_detached(Mikui::new().child(combo));
    let dialog: HtmlDialogElement = document()
        .create_element("dialog")
        .unwrap()
        .unchecked_into();
    dialog.append_child(&root).unwrap();
    document().body().unwrap().append_child(&dialog).unwrap();
    dialog.show_modal().unwrap();
    let input = input(&root, "Fruit");
    input.focus().unwrap();
    set_query(&input, "Pe");
    let press: Event = js_sys::eval(
        "new PointerEvent('pointerdown', {isPrimary: true, button: 0, bubbles: true,
            cancelable: true, clientX: -1, clientY: -1})",
    )
    .unwrap()
    .unchecked_into();
    dialog.dispatch_event(&press).unwrap();
    assert_closed(&input);
    assert_eq!(input.value(), "Pe");

    event(&input, "compositionstart");
    set_query(&input, "Pea");
    end_composition(&input, "Pe", &ENDS[0]);
    assert_eq!(input.value(), "Pe");
    assert_closed(&input);
    dispose(root);
    dialog.remove();
}

#[wasm_bindgen_test]
fn a_clear_made_during_a_composition_stays() {
    for order in &ENDS[..2] {
        let combo = Combobox::new("Fruit")
            .item("Apple")
            .item("Pear")
            .value(0)
            .appearance(ComboboxAppearance {
                nova: true,
                clearable: true,
                ..Default::default()
            });
        let root = mount(Mikui::new().child(combo));
        let input = input(&root, "Fruit");
        input.focus().unwrap();
        event(&input, "compositionstart");
        set_query(&input, "Pe");
        let clear: HtmlElement = find(&root, "button[data-action='clear']").unchecked_into();
        clear.click();
        assert_eq!(input.value(), "", "{order:?}");
        for &name in *order {
            event(&input, name);
        }
        assert_eq!(input.value(), "", "{order:?}");
        assert_closed(&input);
        assert!(root.query_selector("[data-committed]").unwrap().is_none());
        dispose(root);
    }
}

#[wasm_bindgen_test]
fn a_chip_removed_during_a_cancelled_composition_stays_removed() {
    let combo = Combobox::new("Fruit")
        .item("Apple")
        .item("Pear")
        .values([0, 1])
        .appearance(ComboboxAppearance {
            nova: true,
            multiple: true,
            ..Default::default()
        });
    let root = mount(Mikui::new().child(combo));
    let input = input(&root, "Fruit");
    input.focus().unwrap();
    event(&input, "compositionstart");
    set_query(&input, "Pe");
    let remove: HtmlElement = find(&root, "button[aria-label='Remove Apple']").unchecked_into();
    remove.click();
    end_composition(&input, "", &ENDS[0]);
    let chip = |label: &str| {
        let remove = find(&root, &format!("button[aria-label='Remove {label}']"));
        remove.parent_element().unwrap().has_attribute("hidden")
    };
    assert!(chip("Apple") && !chip("Pear"));
    assert_closed(&input);
    dispose(root);
}

#[wasm_bindgen_test]
fn a_choice_made_during_a_composition_stays() {
    for order in [
        &["input", "compositionend"][..],
        &["compositionend", "input"],
    ] {
        let chosen = Rc::new(Cell::new(0));
        let seen = chosen.clone();
        let root = mount(
            Mikui::new().child(
                Combobox::new("Fruit")
                    .item("Apple")
                    .item("Pear")
                    .on_select(move |_| seen.set(seen.get() + 1)),
            ),
        );
        let input = input(&root, "Fruit");
        input.focus().unwrap();
        input.click();
        event(&input, "compositionstart");
        set_query(&input, "Pe");
        let option: HtmlElement = root
            .query_selector_all("[role='option']")
            .unwrap()
            .item(1)
            .unwrap()
            .unchecked_into();
        option.click();
        assert_eq!(input.value(), "Pear", "{order:?}");
        for &name in order {
            event(&input, name);
        }
        assert_eq!(input.value(), "Pear", "{order:?}");
        assert_closed(&input);
        assert_eq!(chosen.get(), 1, "{order:?}");
        dispose(root);
    }
}

/// A mounted Combobox that shows "Banana", its input and its node.
fn mount_fruit(
    rtl: bool,
) -> (
    Element,
    mikui_web::DomMount,
    HtmlInputElement,
    mikui_runtime::NodeId,
) {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let app = mikui_web::Mikui::new().unwrap();
    host.remove_attribute("id").unwrap();
    let direction = if rtl { Direction::Rtl } else { Direction::Ltr };
    let mount = app
        .child(
            View::new()
                .direction(direction)
                .child(Combobox::new("Fruit").item("Apple").item("Banana").value(1)),
        )
        .mount()
        .unwrap();
    let id = {
        let tree = mount.tree();
        let view = tree.get(tree.root()).unwrap().children[0];
        tree.get(view).unwrap().children[0]
    };
    let input = input(mount.root(), "Fruit");
    (host, mount, input, id)
}

fn query(mount: &mikui_web::DomMount, id: mikui_runtime::NodeId) -> String {
    match &mount.tree().get(id).unwrap().kind {
        NodeKind::Custom { props, .. } => props["query"].as_str().unwrap_or("").to_owned(),
        _ => panic!("a Combobox"),
    }
}

fn compose_query(input: &HtmlInputElement, text: &str) {
    input.focus().unwrap();
    input
        .dispatch_event(&Event::new("compositionstart").unwrap())
        .unwrap();
    set_query(input, text);
}

#[wasm_bindgen_test]
fn the_mount_confirms_and_cancels_a_combobox() {
    for rtl in [false, true] {
        for confirm in [true, false] {
            let case = format!("rtl: {rtl}, confirm: {confirm}");
            let (host, mount, input, id) = mount_fruit(rtl);
            let close = || {
                if confirm {
                    mount.confirm_text_composition(id).unwrap()
                } else {
                    mount.cancel_text_composition(id).unwrap()
                }
            };
            assert!(!close(), "{case}");
            assert!(!mount.is_composing(id), "{case}");
            compose_query(&input, "Ap");
            assert!(mount.is_composing(id), "{case}");
            input.set_selection_range(1, 1).unwrap();
            // The input method commits when the element loses focus.
            let live = Rc::new(Cell::new(true));
            let (session, target) = (live.clone(), input.clone());
            let on_blur = Closure::<dyn FnMut()>::new(move || {
                if session.replace(false) {
                    set_query(&target, "late");
                    target
                        .dispatch_event(&Event::new("compositionend").unwrap())
                        .unwrap();
                }
            });
            input
                .add_event_listener_with_callback("blur", on_blur.as_ref().unchecked_ref())
                .unwrap();
            assert!(close(), "{case}");
            assert!(!close(), "{case}");
            assert!(!mount.is_composing(id), "{case}");
            assert!(!live.get(), "the browser's composition ends: {case}");
            assert_focused(&input);
            if confirm {
                assert_eq!(input.value(), "Ap", "{case}");
                assert_eq!(query(&mount, id), "Ap", "{case}");
                assert_eq!(input.selection_start().unwrap(), Some(1), "{case}");
                assert_eq!(input.selection_end().unwrap(), Some(1), "{case}");
                assert_eq!(
                    input.get_attribute("aria-expanded").as_deref(),
                    Some("true"),
                    "{case}"
                );
            } else {
                assert_eq!(input.value(), "Banana", "{case}");
                assert_eq!(query(&mount, id), "", "{case}");
                assert_closed(&input);
            }
            drop(mount);
            host.remove();
        }
    }
}

#[wasm_bindgen_test]
fn a_combobox_that_loses_focus_on_the_way_closes() {
    for confirm in [true, false] {
        let (host, mount, input, id) = mount_fruit(false);
        let other: HtmlInputElement = document()
            .create_element("input")
            .unwrap()
            .dyn_into()
            .unwrap();
        host.append_child(&other).unwrap();
        compose_query(&input, "Ap");
        let target = other.clone();
        let on_blur = Closure::<dyn FnMut()>::new(move || target.focus().unwrap());
        input
            .add_event_listener_with_callback("blur", on_blur.as_ref().unchecked_ref())
            .unwrap();
        assert!(if confirm {
            mount.confirm_text_composition(id).unwrap()
        } else {
            mount.cancel_text_composition(id).unwrap()
        });
        assert_focused(&other);
        assert_closed(&input);
        drop(mount);
        host.remove();
    }
}

#[wasm_bindgen_test]
fn closing_a_combobox_again_from_blur_does_nothing() {
    for (confirm, again) in [(true, true), (true, false), (false, true), (false, false)] {
        let case = format!("confirm: {confirm}, again: {again}");
        let (host, mount, input, id) = mount_fruit(false);
        let mount = Rc::new(mount);
        compose_query(&input, "Ap");
        let nested = Rc::new(std::cell::RefCell::new(Vec::new()));
        let (inner, seen) = (Rc::clone(&mount), Rc::clone(&nested));
        let on_blur = Closure::<dyn FnMut()>::new(move || {
            let composing = inner.is_composing(id);
            let closed = if again {
                inner.confirm_text_composition(id)
            } else {
                inner.cancel_text_composition(id)
            };
            seen.borrow_mut().push((closed.ok(), composing));
        });
        input
            .add_event_listener_with_callback("blur", on_blur.as_ref().unchecked_ref())
            .unwrap();
        let closed = if confirm {
            mount.confirm_text_composition(id)
        } else {
            mount.cancel_text_composition(id)
        };
        input
            .remove_event_listener_with_callback("blur", on_blur.as_ref().unchecked_ref())
            .unwrap();
        assert!(closed.unwrap(), "{case}");
        assert_eq!(*nested.borrow(), [(Some(false), false)], "{case}");
        assert!(!mount.is_composing(id), "{case}");
        let (shown, asked) = if confirm {
            ("Ap", "Ap")
        } else {
            ("Banana", "")
        };
        assert_eq!(input.value(), shown, "{case}");
        assert_eq!(query(&mount, id), asked, "{case}");
        drop(mount);
        host.remove();
    }
}

#[wasm_bindgen_test]
fn a_combobox_whose_close_fails_is_not_left_composing() {
    for confirm in [true, false] {
        // The native `blur` is taken at mount.
        let restore: js_sys::Function = js_sys::Function::new_no_args(
            "const prototype = HTMLElement.prototype, blur = prototype.blur;
             prototype.blur = function () {
                 if (this.dataset.failBlur) throw new Error('blur');
                 return blur.call(this);
             };
             return () => { prototype.blur = blur; };",
        )
        .call0(&wasm_bindgen::JsValue::NULL)
        .unwrap()
        .unchecked_into();
        let (host, mount, input, id) = mount_fruit(false);
        restore.call0(&wasm_bindgen::JsValue::NULL).unwrap();
        compose_query(&input, "Ap");
        input.set_attribute("data-fail-blur", "true").unwrap();
        let closed = if confirm {
            mount.confirm_text_composition(id)
        } else {
            mount.cancel_text_composition(id)
        };
        assert!(closed.is_err(), "confirm: {confirm}");
        assert!(!mount.is_composing(id), "confirm: {confirm}");
        assert_eq!(input.value(), if confirm { "Ap" } else { "Banana" });
        set_query(&input, "Ban");
        assert_eq!(query(&mount, id), "Ban", "confirm: {confirm}");
        drop(mount);
        host.remove();
    }
}
