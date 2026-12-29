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
use mikui_runtime::{AppTree, Direction, NodeId, NodeKind};
use mikui_web::render::{dispose_windowed_collections, render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use mikui_web::DomMount;
use wasm_bindgen::{closure::Closure, prelude::wasm_bindgen, JsCast};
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
    value: Option<usize>,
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
    value: None,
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
        let combo = match self.value {
            Some(value) => combo.value(value),
            None => combo,
        };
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
                let view = mikui_core::components::View::new()
                    .direction(direction)
                    .child(combo());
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
    let view = mikui_core::components::View::new().child(combo);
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
            let view = mikui_core::components::View::new().child(combo);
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
            mikui_core::components::View::new()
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

// Compositions while the view runs again.

impl Page {
    /// Start a composition and let the input method put `text` in the input.
    /// Returns the text it started from.
    fn compose(&self, text: &str) -> String {
        // The popup's input takes focus only while its list is open.
        if self.one(".combobox-popup > input").is_some() && !self.model().model.is_open() {
            self.open();
        }
        self.input.focus().unwrap();
        let start = self.input.value();
        event(&self.input, "compositionstart");
        self.input.set_value(text);
        self.input.set_selection_range(1, 1).unwrap();
        event(&self.input, "input");
        start
    }

    /// The same input, still composing `text`.
    #[track_caller]
    fn assert_composing(&self, text: &str) {
        self.assert_editing(text);
        assert!(self.mount.is_composing(self.id));
        assert_eq!(self.input.selection_start().unwrap(), Some(1));
        assert_eq!(self.input.selection_end().unwrap(), Some(1));
    }

    fn chosen(&self) -> Vec<String> {
        let state = self.model();
        (0..state.model.len())
            .filter(|&at| state.is_value(at))
            .map(|at| state.model.items()[at].label().to_owned())
            .collect()
    }

    /// Choose `label` with the pointer and forget the report.
    fn choose(&self, label: &str) {
        self.open();
        click(&self.option(label));
        self.hits.borrow_mut().clear();
        if self.model().model.is_open() {
            key(&self.input, "Escape");
        }
    }
}

/// The input method leaves `text` and ends.
fn finish(input: &HtmlInputElement, text: &str) {
    end_composition(input, text, ENDS[0]);
}

#[wasm_bindgen_test]
fn a_composition_goes_on_while_the_view_runs_again() {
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
            for confirmed in [true, false] {
                let case = format!("{form:?} confirmed: {confirmed}");
                let page = Page::typed(view, "A");
                page.compose("Ast");
                for _ in 0..2 {
                    page.run(next);
                    page.assert_composing("Ast");
                }
                finish(&page.input, if confirmed { "Ast" } else { "A" });
                let (text, shown): (_, &[&str]) = if confirmed {
                    ("Ast", &["Astro"])
                } else {
                    ("A", &["Angular", "Astro"])
                };
                page.assert_editing(text);
                assert_eq!(page.shown(), shown, "{case}");
                assert!(!page.mount.is_composing(page.id), "{case}");
                assert!(page.hits.borrow().is_empty(), "{case}");
            }
        }
    }
}

#[wasm_bindgen_test]
fn a_cancel_gives_back_the_chosen_option_wherever_the_run_put_it() {
    for form in FORMS {
        let view = View { form, ..VIEW };
        for (options, chosen) in [
            (&["Aurelia", "Angular", "Astro", "Ember"][..], Some("Astro")),
            (&["Ember", "Astro", "Angular"], Some("Astro")),
            (&["Angular", "Ember"], None),
        ] {
            let case = format!("{form:?} {options:?}");
            let page = mount_view(view);
            page.choose("Astro");
            let start = page.compose("Em");
            page.run(View { options, ..view });
            page.assert_composing("Em");
            finish(&page.input, &start);
            // The popup had to be open to take the composition.
            assert_eq!(page.model().model.is_open(), form == Form::Popup, "{case}");
            page.assert_agrees();
            assert_eq!(page.chosen(), Vec::from_iter(chosen), "{case}");
            // An open input shows the query, which was empty.
            let shown = if matches!(form, Form::Multiple | Form::Popup) {
                ""
            } else {
                chosen.unwrap_or("")
            };
            assert_eq!(page.input.value(), shown, "{case}");
            assert!(page.hits.borrow().is_empty(), "{case}");
        }
    }
}

#[wasm_bindgen_test]
fn a_cancel_gives_back_the_highlight_of_the_same_option() {
    for form in FORMS {
        let view = View { form, ..VIEW };
        for (options, highlighted) in [
            (&["Aurelia", "Angular", "Astro", "Ember"][..], Some("Astro")),
            (&["Angular", "Ember"], None),
        ] {
            let page = Page::typed(view, "A");
            while active(&page.input).as_deref() != Some("Astro") {
                key(&page.input, "ArrowDown");
            }
            page.compose("Am");
            page.run(View { options, ..view });
            finish(&page.input, "A");
            page.assert_editing("A");
            assert_eq!(active(&page.input).as_deref(), highlighted, "{form:?}");
            key(&page.input, "Enter");
            assert_eq!(*page.hits.borrow(), Vec::from_iter(highlighted), "{form:?}");
        }
    }
}

#[wasm_bindgen_test]
fn enter_after_a_confirm_takes_the_highlighted_option_or_none() {
    for form in FORMS {
        let view = View { form, ..VIEW };
        for options in [
            &["Aurelia", "Angular", "Astro", "Ember"][..],
            &["Angular", "Ember"],
        ] {
            let page = mount_view(view);
            page.choose("Ember");
            page.compose("Ast");
            page.run(View { options, ..view });
            finish(&page.input, "Ast");
            page.assert_editing("Ast");
            let highlighted = active(&page.input);
            if form == Form::Plain && options.contains(&"Astro") {
                assert_eq!(highlighted.as_deref(), Some("Astro"));
            }
            assert!(page.hits.borrow().is_empty());
            key(&page.input, "Enter");
            assert_eq!(*page.hits.borrow(), Vec::from_iter(highlighted), "{form:?}");
        }
    }
}

/// A run decides the start value of a list that had no option.
#[wasm_bindgen_test]
fn a_value_decided_during_a_composition_shows_after_a_cancel() {
    for form in [Form::Plain, Form::Nova, Form::Popup] {
        let empty = View {
            options: &[],
            form,
            ..VIEW
        };
        let decided = View {
            value: Some(1),
            form,
            ..VIEW
        };
        for confirmed in [true, false] {
            let case = format!("{form:?} confirmed: {confirmed}");
            let page = mount_view(empty);
            page.compose("Em");
            page.run(decided);
            assert_eq!(page.input.value(), "Em", "{case}");
            assert!(page.mount.is_composing(page.id), "{case}");
            assert_eq!(page.chosen(), ["Astro"], "{case}");
            finish(&page.input, if confirmed { "Em" } else { "" });
            assert_eq!(page.chosen(), ["Astro"], "{case}");
            if confirmed {
                page.assert_editing("Em");
                assert_eq!(page.shown(), ["Ember"], "{case}");
            } else {
                // The popup was open to compose, and is again.
                if form == Form::Popup {
                    page.assert_editing("");
                } else {
                    assert_eq!(page.input.value(), "Astro", "{case}");
                    page.assert_shut();
                }
            }
            assert!(page.hits.borrow().is_empty(), "{case}");
        }
    }
}

#[wasm_bindgen_test]
fn disabling_or_hiding_a_composing_combobox_closes_it_for_good() {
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
            for confirmed in [true, false] {
                let case = format!("{form:?} {} confirmed: {confirmed}", next.class);
                let page = Page::typed(view, "A");
                page.compose("Ast");
                page.run(next);
                page.assert_shut();
                finish(&page.input, if confirmed { "Ast" } else { "A" });
                assert!(!page.mount.is_composing(page.id), "{case}");
                page.assert_shut();
                page.run(view);
                page.assert_shut();
                assert!(page.hits.borrow().is_empty(), "{case}");
            }
        }
    }
}

#[wasm_bindgen_test]
fn a_composing_combobox_that_is_removed_leaves_nothing() {
    let page = Page::typed(VIEW, "A");
    page.compose("Ast");
    let (input, hits) = (page.input.clone(), page.hits.clone());
    drop(page);
    finish(&input, "Ast");
    finish(&input, "A");
    assert!(hits.borrow().is_empty());
    assert_eq!(Rc::strong_count(&hits), 1, "the handlers are freed");
}

/// A move with `Element.moveBefore` keeps focus, so the composition goes on.
#[wasm_bindgen_test]
fn a_change_of_appearance_keeps_a_composition() {
    let page = Page::typed(VIEW, "A");
    let blurs = Rc::new(Cell::new(0));
    let seen = Rc::clone(&blurs);
    let on_blur = Closure::<dyn FnMut()>::new(move || seen.set(seen.get() + 1));
    page.input
        .add_event_listener_with_callback("blur", on_blur.as_ref().unchecked_ref())
        .unwrap();
    page.compose("Ast");
    for form in [Form::Nova, Form::Popup, Form::Plain] {
        page.run(View { form, ..VIEW });
        page.assert_composing("Ast");
        assert_eq!(blurs.get(), 0, "{form:?}");
    }
    finish(&page.input, "A");
    page.assert_editing("A");
}

/// Without it the input loses focus, which ends the composition and closes.
/// Not every browser says so with a `blur`.
#[wasm_bindgen_test]
fn without_move_before_a_change_of_appearance_ends_a_composition() {
    for silent in [false, true] {
        let page = Page::typed(VIEW, "A");
        page.compose("Ast");
        let swallow = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
            if silent {
                event.stop_immediate_propagation();
            }
        });
        let swallow = swallow.as_ref().unchecked_ref();
        document()
            .add_event_listener_with_callback_and_bool("blur", swallow, true)
            .unwrap();
        hide_move_before(true);
        page.run(View {
            form: Form::Nova,
            ..VIEW
        });
        hide_move_before(false);
        document()
            .remove_event_listener_with_callback_and_bool("blur", swallow, true)
            .unwrap();
        for _ in 0..2 {
            assert!(!page.mount.is_composing(page.id), "silent: {silent}");
            page.assert_shut();
            page.assert_agrees();
            assert_eq!(page.input.value(), "", "silent: {silent}");
            assert!(page.hits.borrow().is_empty());
            // What the browser may still send changes nothing.
            event(&page.input, "compositionend");
            event(&page.input, "input");
        }
    }
}

#[wasm_bindgen_test]
fn a_cancel_does_not_reopen_the_list_of_a_disabled_owner() {
    let view = View {
        form: Form::Nova,
        ..VIEW
    };
    let page = Page::typed(view, "A");
    page.compose("Ast");
    // A press outside that leaves the focus where it is.
    press(&document().body().unwrap());
    page.assert_shut();
    assert!(page.mount.is_composing(page.id));
    page.run(View {
        disabled: true,
        ..view
    });
    finish(&page.input, "A");
    page.assert_shut();
}

const MANY: &[&str] = &["O1", "O2", "O3", "O4", "O5", "O6", "O7", "O8", "O9"];

#[wasm_bindgen_test]
fn an_update_reveals_a_highlight_that_it_moved_and_keeps_any_other_scroll() {
    let view = View {
        options: MANY,
        ..VIEW
    };
    let page = Page::typed(view, "");
    let list = page.one("[role='listbox']").unwrap();
    list.set_attribute("style", "height:60px;overflow-y:auto")
        .unwrap();
    key(&page.input, "ArrowDown");
    key(&page.input, "ArrowDown");
    let highlighted = active(&page.input).unwrap();
    // The user scrolls away from it.
    list.set_scroll_top(1000);
    let scrolled = list.scroll_top();
    assert!(scrolled > 0);
    for next in [
        View {
            placeholder: "Choose",
            ..view
        },
        // Other rows are drawn again.
        View {
            options: &["O1", "O2", "O3", "O4", "O5", "O6", "O7", "O8", "Last"],
            ..view
        },
    ] {
        page.run(next);
        assert_eq!(active(&page.input).as_deref(), Some(highlighted.as_str()));
        assert_eq!(list.scroll_top(), scrolled, "{}", next.placeholder);
    }
    // A row above the highlight gets taller.
    let sheet = document().create_element("style").unwrap();
    sheet.set_text_content(Some("[role='listbox'] small { display: block }"));
    document().body().unwrap().append_child(&sheet).unwrap();
    let taller = MANY.iter().skip(1).fold(
        Combobox::new("Framework").described_item("O1", "first"),
        |combo, &label| combo.item(label),
    );
    page.mount.update_combobox(page.id, taller).unwrap();
    assert_eq!(active(&page.input).as_deref(), Some(highlighted.as_str()));
    assert_eq!(list.scroll_top(), scrolled, "a description");
    sheet.remove();
    page.run(View {
        options: &["O1", "O3", "O4", "O5", "O6", "O7", "O8", "O2", "O9"],
        ..view
    });
    let row = page.option(&highlighted).get_bounding_client_rect();
    let shown = list.get_bounding_client_rect();
    assert!(row.top() >= shown.top() - 1.0 && row.bottom() <= shown.bottom() + 1.0);
}

#[wasm_bindgen_test]
fn an_update_that_makes_other_rows_taller_keeps_a_shown_highlight_in_view() {
    let page = Page::typed(
        View {
            options: MANY,
            ..VIEW
        },
        "",
    );
    let list = page.one("[role='listbox']").unwrap();
    list.set_attribute("style", "height:60px;overflow-y:auto")
        .unwrap();
    let sheet = document().create_element("style").unwrap();
    sheet.set_text_content(Some("[role='listbox'] small { display: block }"));
    document().body().unwrap().append_child(&sheet).unwrap();
    for _ in 0..4 {
        key(&page.input, "ArrowDown");
    }
    let highlighted = active(&page.input).unwrap();
    let in_view = || {
        let row = page.option(&highlighted).get_bounding_client_rect();
        let shown = list.get_bounding_client_rect();
        row.top() >= shown.top() - 1.0 && row.bottom() <= shown.bottom() + 1.0
    };
    assert!(in_view());
    let before = list.scroll_top();
    // The highlight keeps its place, but the rows above push it down.
    let taller =
        (MANY.iter().enumerate()).fold(Combobox::new("Framework"), |combo, (index, &label)| {
            match index {
                0..=2 => combo.described_item(label, "more"),
                _ => combo.item(label),
            }
        });
    page.mount.update_combobox(page.id, taller).unwrap();
    assert_eq!(active(&page.input).as_deref(), Some(highlighted.as_str()));
    assert!(list.scroll_top() > before);
    assert!(in_view());
    sheet.remove();
}

#[wasm_bindgen_test]
fn a_class_that_makes_the_rows_taller_keeps_a_shown_highlight_in_view() {
    let view = View {
        options: MANY,
        ..VIEW
    };
    let page = Page::typed(view, "");
    let list = page.one("[role='listbox']").unwrap();
    list.set_attribute("style", "height:60px;overflow-y:auto")
        .unwrap();
    let sheet = document().create_element("style").unwrap();
    sheet.set_text_content(Some(".tall [role='option'] { padding-top: 20px }"));
    document().body().unwrap().append_child(&sheet).unwrap();
    for _ in 0..4 {
        key(&page.input, "ArrowDown");
    }
    let highlighted = active(&page.input).unwrap();
    let in_view = || {
        let row = page.option(&highlighted).get_bounding_client_rect();
        let shown = list.get_bounding_client_rect();
        row.top() >= shown.top() - 1.0 && row.bottom() <= shown.bottom() + 1.0
    };
    assert!(in_view());
    let before = list.scroll_top();
    page.run(View {
        class: "tall",
        ..view
    });
    assert_eq!(active(&page.input).as_deref(), Some(highlighted.as_str()));
    assert!(list.scroll_top() > before);
    assert!(in_view());
    sheet.remove();
}

#[wasm_bindgen_test]
fn a_run_that_changes_the_selection_mode_replaces_the_rows() {
    for (before, after) in [(Form::Nova, Form::Multiple), (Form::Multiple, Form::Nova)] {
        let view = View {
            form: before,
            ..VIEW
        };
        let page = Page::typed(view, "");
        let pressed = page.option("Astro");
        page.run(View {
            form: after,
            ..view
        });
        click(&pressed);
        assert!(page.hits.borrow().is_empty(), "{before:?} {after:?}");
        assert!(page.model().values.is_empty());
        assert_eq!(page.model().model.value(), None);
    }
}

/// The width of the document that holds it decides, not that of the script.
#[wasm_bindgen_test]
fn a_combobox_in_a_frame_is_hidden_by_the_width_of_the_frame() {
    for (width, hidden) in [(1000, false), (400, true)] {
        let view = View {
            class: "hidden md:block",
            ..VIEW
        };
        let frame: web_sys::HtmlIFrameElement = document()
            .create_element("iframe")
            .unwrap()
            .dyn_into()
            .unwrap();
        frame
            .set_attribute("style", &format!("border:0;width:{width}px;height:300px"))
            .unwrap();
        document().body().unwrap().append_child(&frame).unwrap();
        let page = mount_view(view);
        let body = frame.content_document().unwrap().body().unwrap();
        body.append_child(page.mount.root()).unwrap();
        page.input.focus().unwrap();
        page.input.click();
        set_query(&page.input, "Ast");
        assert_eq!(page.model().model.query() == "Ast", !hidden, "{width}");
        page.run(View {
            placeholder: "Choose",
            ..view
        });
        assert_eq!(page.model().model.is_open(), !hidden, "{width}");
        drop(page);
        frame.remove();
    }
}

/// Reads the tree when it is dropped, as a handler's captured value may.
struct Probe {
    page: Rc<RefCell<Option<Rc<DomMount>>>>,
    dropped: Rc<Cell<usize>>,
}

impl Drop for Probe {
    fn drop(&mut self) {
        if let Some(mount) = self.page.borrow().clone() {
            let _ = mount.tree().root();
            self.dropped.set(self.dropped.get() + 1);
        }
    }
}

#[wasm_bindgen_test]
fn an_update_drops_captured_values_when_the_tree_is_free() {
    let slot: Rc<RefCell<Option<Rc<DomMount>>>> = Rc::default();
    let dropped = Rc::new(Cell::new(0));
    let probed = |view: View| {
        let probe = Probe {
            page: Rc::clone(&slot),
            dropped: Rc::clone(&dropped),
        };
        view.build(&Hits::default()).on_select(move |_| {
            let _keep = &probe;
        })
    };
    let page = mount_view(VIEW);
    let (id, mount) = (page.id, Rc::new(page.mount));
    *slot.borrow_mut() = Some(Rc::clone(&mount));
    mount.update_combobox(id, probed(VIEW)).unwrap();
    mount.update_combobox(id, probed(VIEW)).unwrap();
    assert_eq!(dropped.get(), 1);
    let gone = mount.tree().root();
    assert!(mount.update_combobox(gone, probed(VIEW)).is_err());
    assert_eq!(dropped.get(), 2);
    let none = View {
        options: &["-Angular"],
        ..VIEW
    };
    mount.update_combobox(id, probed(none)).unwrap();
    assert_eq!(dropped.get(), 4);
    slot.borrow_mut().take();
}

// Placement: the reference's panel, with the styles that give it its sizes.
struct Placed {
    host: Element,
    style: Element,
    root: Element,
}

impl Drop for Placed {
    fn drop(&mut self) {
        dispose(self.root.clone());
        self.host.remove();
        self.style.remove();
    }
}

/// A Combobox 192 px wide whose top is `top` px down a page that can scroll.
fn placed(combo: Combobox, top: f64) -> Placed {
    let style = document().create_element("style").unwrap();
    // A theme's border color: without it the field has no border.
    style.set_text_content(Some(concat!(
        ":root { --input: #ddd; --border: #ddd }",
        include_str!("../styles.css")
    )));
    document().head().unwrap().append_child(&style).unwrap();
    let host = document().create_element("div").unwrap();
    host.set_attribute("style", "height:3000px").unwrap();
    document().body().unwrap().append_child(&host).unwrap();
    let wrapper = document().create_element("div").unwrap();
    wrapper
        .set_attribute(
            "style",
            &format!("position:absolute;left:40px;top:{top}px;width:192px"),
        )
        .unwrap();
    host.append_child(&wrapper).unwrap();
    let root = mount(Mikui::new().child(combo));
    wrapper.append_child(&root).unwrap();
    web_sys::window().unwrap().scroll_to_with_x_and_y(0.0, 0.0);
    Placed { host, style, root }
}

fn nova(items: usize, popup: bool, multiple: bool) -> Combobox {
    (0..items).fold(
        Combobox::new("Placed").appearance(ComboboxAppearance {
            nova: true,
            popup,
            multiple,
            ..Default::default()
        }),
        |combo, at| combo.item(format!("Item {at}")),
    )
}

/// The reference's clear button: a 16 px cross in a 24 px button.
#[wasm_bindgen_test]
fn the_clear_button_draws_a_cross_of_the_reference_size() {
    let combo = Combobox::new("Placed")
        .appearance(ComboboxAppearance {
            nova: true,
            clearable: true,
            ..Default::default()
        })
        .item("Astro")
        .value(0);
    let page = placed(combo, 40.0);
    let button = find(&page.root, r#".combobox-toggle[data-action="clear"]"#);
    let icon = find(&page.root, ".combobox-toggle-icon");
    let (outer, inner) = (
        button.get_bounding_client_rect(),
        icon.get_bounding_client_rect(),
    );
    assert_eq!([outer.width(), outer.height()], [24.0, 24.0]);
    assert_eq!([inner.width(), inner.height()], [16.0, 16.0]);
    assert_eq!(inner.x() - outer.x(), 4.0);
    assert_eq!(inner.y() - outer.y(), 4.0);
}

fn window_height() -> f64 {
    let window = web_sys::window().unwrap();
    window.inner_height().unwrap().as_f64().unwrap()
}

fn open_placed(page: &Placed, popup: bool) {
    if popup {
        let toggle: HtmlElement = find(&page.root, ".combobox-toggle").dyn_into().unwrap();
        toggle.click();
    } else {
        input(&page.root, "Placed").click();
    }
}

fn boxes(page: &Placed, anchor: &str) -> (web_sys::DomRect, web_sys::DomRect) {
    (
        find(&page.root, anchor).get_bounding_client_rect(),
        find(&page.root, ".combobox-popup").get_bounding_client_rect(),
    )
}

#[track_caller]
fn assert_px(found: f64, wanted: f64, what: &str) {
    assert!(
        (found - wanted).abs() <= 1.0,
        "{what}: {found}, not {wanted}"
    );
}

#[wasm_bindgen_test]
fn the_panel_stands_below_the_input_and_is_28_px_wider() {
    let page = placed(nova(5, false, false), 40.0);
    open_placed(&page, false);
    let (anchor, panel) = boxes(&page, "input[role=combobox]");
    assert_px(panel.left(), anchor.left(), "left");
    assert_px(panel.top(), anchor.bottom() + 6.0, "top");
    assert_px(panel.width(), anchor.width() + 28.0, "width");
    assert_px(panel.height(), 5.0 * 28.0 + 8.0, "height");
    let row = find(&page.root, "[role=option]").get_bounding_client_rect();
    assert_px(row.height(), 28.0, "row height");
    // The field is the reference's: its input, the button and the borders.
    let field = find(&page.root, ".combobox-field").get_bounding_client_rect();
    assert_px(anchor.left(), field.left() + 1.0, "input left");
    assert_px(
        field.width() - anchor.width(),
        29.2,
        "field around the input",
    );
}

#[wasm_bindgen_test]
fn chips_give_the_panel_the_field_width() {
    let page = placed(nova(5, false, true), 40.0);
    open_placed(&page, false);
    let (field, panel) = boxes(&page, ".combobox-field");
    assert_px(panel.left(), field.left(), "left");
    assert_px(panel.width(), field.width(), "width");
    assert_px(panel.top(), field.bottom() + 6.0, "top");
}

#[wasm_bindgen_test]
fn at_the_bottom_edge_the_panel_goes_above_and_stays_there_while_filtering() {
    let page = placed(nova(5, false, false), window_height() - 40.0);
    open_placed(&page, false);
    let (anchor, panel) = boxes(&page, "input[role=combobox]");
    assert_px(panel.bottom(), anchor.top() - 6.0, "bottom");
    set_query(&input(&page.root, "Placed"), "Item 1");
    let (anchor, panel) = boxes(&page, "input[role=combobox]");
    assert_px(panel.height(), 28.0 + 8.0, "filtered height");
    assert_px(panel.bottom(), anchor.top() - 6.0, "filtered bottom");
}

#[wasm_bindgen_test]
fn opening_the_popup_form_at_the_bottom_edge_does_not_scroll_the_page() {
    let page = placed(nova(20, true, false), window_height() - 40.0);
    open_placed(&page, true);
    let window = web_sys::window().unwrap();
    assert_eq!(window.scroll_y().unwrap(), 0.0, "the page scrolled");
    assert_focused(&input(&page.root, "Placed"));
    let (anchor, panel) = boxes(&page, ".combobox-field");
    assert_px(panel.bottom(), anchor.top() - 6.0, "bottom");
    assert!(panel.top() >= 5.0, "outside the window: {}", panel.top());
}

#[wasm_bindgen_test]
fn the_panel_is_as_high_as_the_room_and_follows_the_page() {
    let top = (window_height() / 2.0 - 16.0).floor();
    let page = placed(nova(30, true, false), top);
    open_placed(&page, true);
    let room = |anchor: &web_sys::DomRect| {
        let below = window_height() - anchor.bottom() - 6.0 - 5.0;
        below.max(anchor.top() - 6.0 - 5.0)
    };
    let (anchor, panel) = boxes(&page, ".combobox-field");
    assert_px(panel.width(), anchor.width() + 28.0, "width");
    assert_px(panel.height(), room(&anchor).min(288.0), "height");
    assert!(panel.top() >= 5.0 && panel.bottom() <= window_height() - 5.0);
    web_sys::window().unwrap().scroll_to_with_x_and_y(0.0, 40.0);
    document()
        .dispatch_event(&Event::new("scroll").unwrap())
        .unwrap();
    let (anchor, panel) = boxes(&page, ".combobox-field");
    let gap = if panel.top() > anchor.top() {
        panel.top() - anchor.bottom()
    } else {
        anchor.top() - panel.bottom()
    };
    assert_px(gap, 6.0, "gap after scrolling");
    web_sys::window().unwrap().scroll_to_with_x_and_y(0.0, 0.0);
}
