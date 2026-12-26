#![cfg(target_arch = "wasm32")]

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

use mikui_core::application::Application;
use mikui_core::components::{
    combobox::{ComboboxAppearance, Snapshot},
    Combobox, Mikui,
};
use mikui_runtime::{AppTree, NodeId, NodeKind};
use mikui_web::render::{dispose_windowed_collections, render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use mikui_web::DomMount;
use wasm_bindgen::{closure::Closure, prelude::wasm_bindgen, JsCast};
use wasm_bindgen_test::*;
use web_sys::{Element, Event, HtmlElement, HtmlInputElement, KeyboardEvent, KeyboardEventInit};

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

// A view that runs again. The page runs no views by itself, so the host hands
// the mounted Combobox what its view returns now.

/// What a run of the view can differ in.
#[derive(Clone, Copy)]
struct View {
    /// A label that starts with `-` is a disabled option.
    options: &'static [&'static str],
    placeholder: &'static str,
    empty: &'static str,
    class: &'static str,
    disabled: bool,
    form: Form,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Form {
    Plain,
    Nova,
    Clearable,
    Multiple,
    Popup,
}

const FORMS: [Form; 4] = [Form::Plain, Form::Nova, Form::Multiple, Form::Popup];

const VIEW: View = View {
    options: &["Angular", "Astro", "Ember"],
    placeholder: "Pick",
    empty: "Nothing here",
    class: "",
    disabled: false,
    form: Form::Plain,
};

type Hits = Rc<RefCell<Vec<String>>>;

impl View {
    fn build(self, hits: &Hits) -> Combobox {
        let log = Rc::clone(hits);
        let options = self.options;
        let combo = Combobox::new("Framework").appearance(ComboboxAppearance {
            nova: self.form != Form::Plain,
            clearable: self.form == Form::Clearable,
            multiple: self.form == Form::Multiple,
            popup: self.form == Form::Popup,
            ..Default::default()
        });
        let combo = (options.iter()).fold(combo, |combo, label| match label.strip_prefix('-') {
            Some(label) => combo.item_disabled(label),
            None => combo.item(*label),
        });
        combo
            .placeholder(self.placeholder)
            .empty_message(self.empty)
            .class(self.class)
            .on_select(move |at| {
                let label = options[at].trim_start_matches('-');
                log.borrow_mut().push(label.to_owned());
            })
            .disabled(self.disabled)
    }
}

struct Page {
    mount: DomMount,
    id: NodeId,
    input: HtmlInputElement,
    hits: Hits,
}

fn mount_view(view: View) -> Page {
    let hits = Hits::default();
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let app = mikui_web::Mikui::new().unwrap();
    host.remove_attribute("id").unwrap();
    let mount = app.child(view.build(&hits)).mount().unwrap();
    let id = mount
        .tree()
        .nodes()
        .find(|node| {
            matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == "combobox")
        })
        .unwrap()
        .id;
    let input = input(mount.root(), "Framework");
    Page {
        mount,
        id,
        input,
        hits,
    }
}

fn click(element: &Element) {
    element.unchecked_ref::<HtmlElement>().click();
}

impl Page {
    /// Focused, its list open and `text` typed.
    fn typed(view: View, text: &str) -> Self {
        let page = mount_view(view);
        page.open();
        set_query(&page.input, text);
        page
    }

    fn open(&self) {
        if self.one(".combobox-toggle").is_none() {
            self.input.focus().unwrap();
            self.input.click();
        } else {
            click(&self.one(".combobox-toggle").unwrap());
        }
        assert_focused(&self.input);
    }

    fn run(&self, view: View) {
        self.mount
            .update_combobox(self.id, view.build(&self.hits))
            .unwrap();
    }

    fn one(&self, selector: &str) -> Option<Element> {
        self.mount.root().query_selector(selector).unwrap()
    }

    fn count(&self, selector: &str) -> u32 {
        self.mount
            .root()
            .query_selector_all(selector)
            .unwrap()
            .length()
    }

    fn option(&self, label: &str) -> Element {
        let all = self
            .mount
            .root()
            .query_selector_all("[role='option']")
            .unwrap();
        (0..all.length())
            .map(|at| all.item(at).unwrap().dyn_into::<Element>().unwrap())
            .find(|option| option.text_content().as_deref() == Some(label))
            .expect("an option")
    }

    fn shown(&self) -> Vec<String> {
        let all = self
            .mount
            .root()
            .query_selector_all("[role='option']:not([hidden])")
            .unwrap();
        (0..all.length())
            .filter_map(|at| all.item(at).unwrap().text_content())
            .collect()
    }

    /// The model's list, as the page should show it.
    fn model(&self) -> Snapshot {
        let tree = self.mount.tree();
        let NodeKind::Custom { props, .. } = &tree.get(self.id).unwrap().kind else {
            panic!("a Combobox")
        };
        Snapshot::from_props(props).unwrap()
    }

    #[track_caller]
    fn assert_agrees(&self) {
        let state = self.model();
        let model = &state.model;
        let labels: Vec<_> = (0..model.len())
            .filter(|&at| model.is_item_visible(at))
            .map(|at| model.items()[at].label().to_owned())
            .collect();
        assert_eq!(self.shown(), labels);
        let highlighted = model
            .selected_index()
            .filter(|&at| model.is_open() && !model.is_item_disabled(at))
            .filter(|&at| model.is_item_visible(at))
            .map(|at| model.items()[at].label().to_owned());
        assert_eq!(active(&self.input), highlighted);
        for at in (0..model.len()).filter(|&at| model.is_item_visible(at)) {
            let label = model.items()[at].label();
            let selected = if state.appearance.nova {
                state.is_value(at)
            } else if model.is_open() {
                highlighted.as_deref() == Some(label)
            } else {
                model.is_value(at)
            };
            assert_eq!(
                self.option(label).get_attribute("aria-selected").as_deref(),
                Some(if selected { "true" } else { "false" }),
                "{label}"
            );
        }
        let expanded = if model.is_open() { "true" } else { "false" };
        assert_eq!(
            self.input.get_attribute("aria-expanded").as_deref(),
            Some(expanded)
        );
    }

    /// The same input, still being typed in, with its list open.
    #[track_caller]
    fn assert_editing(&self, text: &str) {
        assert_eq!(self.count("input"), 1);
        assert_eq!(self.one("input").as_ref(), Some(self.input.as_ref()));
        assert_focused(&self.input);
        assert_eq!(self.input.value(), text);
        assert!(self.model().model.is_open());
        self.assert_agrees();
    }

    #[track_caller]
    fn assert_shut(&self) {
        assert!(!self.model().model.is_open());
        assert_closed(&self.input);
    }
}

#[wasm_bindgen_test]
fn an_open_list_and_its_input_stay_when_the_view_runs_again() {
    for form in FORMS {
        let view = View { form, ..VIEW };
        for next in [
            view,
            View {
                placeholder: "Choose",
                ..view
            },
            View {
                options: &["Angular", "Astro", "Elm"],
                ..view
            },
        ] {
            let page = Page::typed(view, "Ast");
            key(&page.input, "ArrowDown");
            page.input.set_selection_range(1, 2).unwrap();
            let list = page.input.get_attribute("aria-controls");
            assert_eq!(page.shown(), ["Astro"], "{form:?}");
            for _ in 0..2 {
                page.run(next);
                page.assert_editing("Ast");
                assert_eq!(page.shown(), ["Astro"], "{form:?}");
                assert_eq!(active(&page.input).as_deref(), Some("Astro"), "{form:?}");
                assert_eq!(page.input.selection_start().unwrap(), Some(1));
                assert_eq!(page.input.selection_end().unwrap(), Some(2));
                assert_eq!(page.input.placeholder(), next.placeholder);
                assert_eq!(page.input.get_attribute("aria-controls"), list);
            }
            assert!(key(&page.input, "Escape"));
            page.assert_shut();
            assert!(page.hits.borrow().is_empty());
        }
    }
}

#[wasm_bindgen_test]
fn a_view_of_state_updates_the_message_of_an_empty_list() {
    let app = Application::new();
    let state = app.state("Nothing here");
    let view = move || View {
        empty: state.get(),
        ..VIEW
    };
    let page = Page::typed(view(), "zz");
    state.set("No match");
    page.run(view());
    page.assert_editing("zz");
    let shown = page.one(".combobox-empty").unwrap();
    assert_eq!(shown.text_content().as_deref(), Some("No match"));
    let status = page.one("[role='status']").unwrap();
    assert_eq!(status.text_content().as_deref(), Some("No match"));
}

#[wasm_bindgen_test]
fn the_list_closes_after_a_run_on_escape_blur_disabled_and_hidden() {
    for form in FORMS {
        let view = View { form, ..VIEW };
        for next in [
            View {
                disabled: true,
                ..view
            },
            View {
                class: "hidden",
                ..view
            },
        ] {
            let page = Page::typed(view, "Ast");
            page.run(next);
            page.assert_shut();
            assert_eq!(page.input.disabled(), next.disabled);
            // Nothing opens it again, and it works when it is back.
            page.run(view);
            page.assert_shut();
            assert!(!page.input.disabled());
            page.input.blur().unwrap();
            page.open();
            set_query(&page.input, "Emb");
            click(&page.option("Ember"));
            assert_eq!(*page.hits.borrow(), ["Ember"], "{form:?}");
        }
        let page = Page::typed(view, "Ast");
        page.run(view);
        page.input.blur().unwrap();
        page.assert_shut();
        assert!(page.hits.borrow().is_empty());
    }
}

#[wasm_bindgen_test]
fn a_combobox_that_starts_disabled_works_once_a_run_enables_it() {
    let page = mount_view(View {
        disabled: true,
        ..VIEW
    });
    page.run(VIEW);
    page.open();
    click(&page.option("Astro"));
    assert_eq!(*page.hits.borrow(), ["Astro"]);
}

#[wasm_bindgen_test]
fn a_disposed_combobox_leaves_no_listener() {
    let page = Page::typed(VIEW, "A");
    page.run(View {
        options: &["Astro", "Ash"],
        ..VIEW
    });
    let (input, option) = (page.input.clone(), page.option("Ash"));
    let hits = page.hits.clone();
    drop(page);
    click(&option);
    assert!(hits.borrow().is_empty());
    assert_eq!(Rc::strong_count(&hits), 1, "the handlers are freed");
    drop(input);
}

#[wasm_bindgen_test]
fn enter_after_the_options_changed_chooses_the_highlighted_one_or_none() {
    for form in FORMS {
        let view = View { form, ..VIEW };
        for (options, chosen) in [
            (&["Aurelia", "Angular", "Astro", "Ember"][..], Some("Astro")),
            (&["Angular", "Ember"], None),
            (&["Angular", "-Astro", "Ember"], None),
        ] {
            let page = Page::typed(view, "Ast");
            key(&page.input, "ArrowDown");
            page.run(View { options, ..view });
            page.assert_editing("Ast");
            key(&page.input, "Enter");
            let expected: Vec<_> = chosen.into_iter().collect();
            assert_eq!(*page.hits.borrow(), expected, "{form:?} {options:?}");
        }
    }
}

#[wasm_bindgen_test]
fn a_press_on_an_old_option_chooses_nothing() {
    for form in FORMS {
        let view = View { form, ..VIEW };
        for options in [
            &["Aurelia", "Angular", "Astro", "Ember"][..],
            &["Angular", "-Astro", "Ember"],
            &["Astro", "Angular", "Ember"],
            &["Angular", "Astro"],
        ] {
            let page = Page::typed(view, "A");
            let old = page.option("Astro");
            page.run(View { options, ..view });
            // The browser sends the click of a press to the element it began on.
            click(&old);
            assert!(page.hits.borrow().is_empty(), "{form:?} {options:?}");
            page.assert_editing("A");
        }
        let page = Page::typed(view, "Ast");
        let row = page.option("Astro");
        page.run(View {
            placeholder: "Choose",
            ..view
        });
        click(&row);
        assert_eq!(*page.hits.borrow(), ["Astro"], "{form:?}");
    }
}

#[wasm_bindgen_test]
fn a_press_on_a_chip_or_the_toggle_does_not_outlive_its_meaning() {
    let other = &["Aurelia", "Angular", "Astro", "Ember"];
    let view = View {
        form: Form::Multiple,
        ..VIEW
    };
    let page = Page::typed(view, "Ast");
    click(&page.option("Astro"));
    let chip = "[aria-label='Remove Astro']";
    let old = page.one(chip).unwrap();
    page.run(View {
        options: other,
        ..view
    });
    click(&old);
    assert_eq!(page.model().values, [2]);
    let kept = page.one(chip).unwrap();
    page.run(View {
        options: other,
        placeholder: "Choose",
        ..view
    });
    click(&kept);
    assert!(page.model().values.is_empty());

    let view = View {
        form: Form::Clearable,
        ..VIEW
    };
    let page = Page::typed(view, "Ast");
    click(&page.option("Astro"));
    let toggle = page.one(".combobox-toggle").unwrap();
    assert_eq!(
        toggle.get_attribute("data-action").as_deref(),
        Some("clear")
    );
    toggle.unchecked_ref::<HtmlElement>().focus().unwrap();
    mouse(&toggle, "mousedown");
    // The chosen option is gone, so the same button would now open the list.
    page.run(View {
        options: &["Angular", "Ember"],
        ..view
    });
    mouse(&toggle, "click");
    page.assert_shut();
    assert_eq!(page.one(".combobox-toggle").as_ref(), Some(&toggle));
    assert_eq!(document().active_element().as_ref(), Some(&toggle));
    assert_eq!(
        toggle.get_attribute("data-action").as_deref(),
        Some("toggle")
    );
    // The next press is for what the button does now.
    mouse(&toggle, "mousedown");
    mouse(&toggle, "click");
    assert!(page.model().model.is_open());
}

/// The event of a pointer, which has a click count, unlike `click()`.
fn mouse(element: &Element, name: &str) {
    let init = web_sys::MouseEventInit::new();
    init.set_bubbles(true);
    init.set_cancelable(true);
    init.set_detail(1);
    let event = web_sys::MouseEvent::new_with_mouse_event_init_dict(name, &init).unwrap();
    element.dispatch_event(&event).unwrap();
}

#[wasm_bindgen(inline_js = "
    export function hide_move_before(hidden) {
        if (hidden) {
            window.moveBefore_ = Element.prototype.moveBefore;
            Element.prototype.moveBefore = undefined;
        } else {
            Element.prototype.moveBefore = window.moveBefore_;
        }
    }
")]
extern "C" {
    fn hide_move_before(hidden: bool);
}

#[wasm_bindgen_test]
fn without_move_before_a_moved_input_loses_focus_and_the_list_closes() {
    for (from, to) in [
        (Form::Plain, Form::Nova),
        (Form::Nova, Form::Popup),
        (Form::Popup, Form::Plain),
    ] {
        let page = Page::typed(View { form: from, ..VIEW }, "Ast");
        hide_move_before(true);
        page.run(View { form: to, ..VIEW });
        hide_move_before(false);
        assert_eq!(page.one("input").as_ref(), Some(page.input.as_ref()));
        assert_ne!(
            document().active_element().as_ref(),
            Some(page.input.as_ref())
        );
        page.assert_shut();
        page.assert_agrees();
        assert!(page.hits.borrow().is_empty());
    }
}

#[wasm_bindgen_test]
fn a_run_for_another_part_of_the_view_keeps_a_press() {
    // The page cannot write a sibling of a Combobox, so only the Combobox is
    // run, with what it had.
    for form in FORMS {
        let view = View { form, ..VIEW };
        let page = Page::typed(view, "Ast");
        let row = page.option("Astro");
        page.run(view);
        page.assert_editing("Ast");
        click(&row);
        assert_eq!(*page.hits.borrow(), ["Astro"], "{form:?}");
    }
}

#[wasm_bindgen_test]
fn a_change_of_appearance_keeps_the_focused_input() {
    let forms = [
        Form::Plain,
        Form::Nova,
        Form::Multiple,
        Form::Popup,
        Form::Plain,
        Form::Popup,
        Form::Nova,
    ];
    let page = Page::typed(
        View {
            form: forms[0],
            ..VIEW
        },
        "Ast",
    );
    for (step, form) in forms.into_iter().enumerate() {
        page.run(View { form, ..VIEW });
        assert_eq!(
            document().active_element().as_ref(),
            Some(page.input.as_ref()),
            "step {step} to {form:?}"
        );
        page.assert_editing("Ast");
        // As a first render of this appearance has it.
        let fresh = Page::typed(View { form, ..VIEW }, "Ast");
        for selector in [
            "input",
            ".combobox-field",
            ".combobox-toggle",
            ".combobox-chip",
            ".combobox-popup > input",
            "[data-combobox-nova]",
            "[data-combobox-button]",
            "[data-combobox-multiple]",
            "[aria-multiselectable]",
        ] {
            assert_eq!(
                page.count(selector),
                fresh.count(selector),
                "{form:?} {selector}"
            );
        }
        drop(fresh);
        // The other page took the focus, which closed the list.
        page.open();
        set_query(&page.input, "Ast");
    }
}
