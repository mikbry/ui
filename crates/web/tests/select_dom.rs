//! The real Select in the document.

#![cfg(target_arch = "wasm32")]

use mikui_core::components::{
    Button, Combobox, Component, Dialog, DropdownMenu, Field, MenuEntry, Mikui, Popover,
    ScrollArea, Select, SelectOption, Tooltip, View,
};
use mikui_runtime::reconcile::reconcile;
use mikui_runtime::tree::Retired;
use mikui_runtime::AppTree;
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::{document, window};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use wasm_bindgen_test::*;
use web_sys::{Element, HtmlElement, HtmlInputElement};

wasm_bindgen_test_configure!(run_in_browser);

/// Banana is disabled.
fn fruit() -> Select {
    Select::new()
        .aria_label("Fruit")
        .name("fruit")
        .placeholder("Pick")
        .item(SelectOption::new("apple", "Apple"))
        .item(SelectOption::new("banana", "Banana").disabled(true))
        .item(SelectOption::new("blueberry", "Blueberry"))
        .item(SelectOption::new("cherry", "Cherry"))
}

struct Page {
    host: Element,
    owner: Rc<RefCell<AppTree>>,
}

impl Page {
    fn new(view: impl Component + 'static) -> Self {
        let body = document().body().unwrap();
        let style = document().create_element("style").unwrap();
        // With the one utility a test asks of its application.
        style.set_text_content(Some(&format!(
            "{}\n.w-full {{ width: 100%; }}",
            mikui_web::DEFAULT_COMPONENT_CSS
        )));
        let host = document().create_element("div").unwrap();
        host.set_attribute("data-mikui-root", "").unwrap();
        host.set_attribute(
            "style",
            "position:fixed;left:40px;top:200px;width:300px;font:14px/20px sans-serif",
        )
        .unwrap();
        host.append_child(&style).unwrap();
        body.append_child(&host).unwrap();
        let tree = Mikui::new().child(view).into_parts().0;
        let owner = Rc::new(RefCell::new(tree));
        let wrapper = render_tree(
            &owner.borrow(),
            &document(),
            &WebRendererRegistry::with_defaults(),
            "",
            &owner,
        )
        .unwrap();
        host.append_child(&wrapper).unwrap();
        // Geometry is read at once; the motion has its own tests. After the
        // renderer, which sets this from the user's own preference.
        document()
            .document_element()
            .unwrap()
            .set_attribute("data-mikui-reduced-motion", "")
            .unwrap();
        Self { host, owner }
    }

    /// The view runs again, and the document is told.
    fn run(&self, view: impl Component + 'static) {
        let spare = Mikui::new().child(view).into_parts().0;
        let root = self.owner.borrow().root();
        let spare_root = spare.root();
        Retired::with_borrow(&self.owner, |live, retired| {
            reconcile(live, root, spare, spare_root, retired)
        })
        .unwrap();
        mikui_web::render::refresh_windowed_collections(&self.owner).unwrap();
    }

    /// An open overlay may have moved what it holds out of the host.
    fn find(&self, selector: &str) -> HtmlElement {
        self.host
            .query_selector(selector)
            .unwrap()
            .or_else(|| document().query_selector(selector).unwrap())
            .unwrap_or_else(|| panic!("no {selector}"))
            .unchecked_into()
    }

    fn trigger(&self) -> HtmlElement {
        self.find("[role=combobox]")
    }

    fn input(&self) -> HtmlInputElement {
        self.find("[data-slot=select-input]").unchecked_into()
    }

    fn panel(&self) -> HtmlElement {
        self.find("[role=listbox]")
    }

    fn item(&self, label: &str) -> HtmlElement {
        self.find(&format!("[role=option][aria-label='{label}']"))
    }

    fn open(&self) -> bool {
        let said = self.trigger().get_attribute("aria-expanded").as_deref() == Some("true");
        let shown = self
            .find(".select-positioner")
            .matches(":popover-open")
            .unwrap();
        assert!(!said || shown, "expanded without a list on the screen");
        said
    }

    fn highlighted(&self) -> Option<String> {
        self.host
            .query_selector("[role=option][data-highlighted]")
            .unwrap()
            .and_then(|item| item.get_attribute("aria-label"))
    }

    fn shown_value(&self) -> String {
        self.find("[data-slot=select-value]")
            .text_content()
            .unwrap()
    }

    fn focus_is(&self, element: &Element) -> bool {
        document().active_element().as_ref() == Some(element)
    }

    /// Press a key where the focus is. Returns whether it was consumed.
    fn key(&self, key: &str) -> bool {
        let target: Element = document().active_element().unwrap();
        !send(
            &target,
            "KeyboardEvent",
            "keydown",
            &format!("{{key: '{key}'}}"),
        )
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        if let Some(root) = self.host.last_element_child() {
            mikui_web::render::dispose_windowed_collections(&root);
        }
        self.host.remove();
        document()
            .document_element()
            .unwrap()
            .remove_attribute("data-mikui-reduced-motion")
            .unwrap();
    }
}

/// Returns false when the event was cancelled.
fn send(target: &Element, class: &str, name: &str, init: &str) -> bool {
    let script = format!(
        "return target.dispatchEvent(new {class}('{name}', \
         Object.assign({{bubbles: true, cancelable: true, composed: true}}, {init})));"
    );
    js_sys::Function::new_with_args("target", &script)
        .call1(&JsValue::NULL, target)
        .unwrap()
        .as_bool()
        .unwrap()
}

fn mouse(target: &Element, name: &str) {
    let class = if name.starts_with("pointer") {
        "PointerEvent"
    } else {
        "MouseEvent"
    };
    send(
        target,
        class,
        name,
        "{button: 0, detail: 1, pointerType: 'mouse'}",
    );
}

/// What a browser sends for one press and release.
fn press(target: &Element) {
    for name in ["pointerdown", "mousedown", "pointerup", "mouseup", "click"] {
        mouse(target, name);
    }
}

async fn wait(milliseconds: i32) {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        window()
            .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, milliseconds)
            .unwrap();
    });
    JsFuture::from(promise).await.unwrap();
}

#[wasm_bindgen_test]
fn the_trigger_is_a_button_that_stands_where_the_select_was_placed() {
    let page = Page::new(fruit().class("w-full"));
    let trigger = page.trigger();
    assert_eq!(trigger.tag_name(), "BUTTON");
    assert_eq!(trigger.get_attribute("type").as_deref(), Some("button"));
    assert_eq!(
        trigger.get_attribute("data-slot").as_deref(),
        Some("select-trigger")
    );
    assert_eq!(
        trigger.get_attribute("aria-label").as_deref(),
        Some("Fruit")
    );
    assert!(trigger.has_attribute("data-placeholder"));
    assert!(trigger.class_list().contains("select-trigger"));
    assert!(page.host.query_selector("select").unwrap().is_none());
    assert_eq!(page.shown_value(), "Pick");
    assert!(trigger.query_selector("svg").unwrap().is_some());
    assert_eq!(trigger.get_bounding_client_rect().width(), 300.);
    assert!(!page.open());
    assert!(!page
        .find(".select-positioner")
        .matches(":popover-open")
        .unwrap());
    assert_eq!(page.input().value(), "");
}

#[wasm_bindgen_test]
fn a_press_opens_and_a_press_chooses_once() {
    let calls = Rc::new(Cell::new(0));
    let seen = calls.clone();
    let page = Page::new(fruit().on_value_change(move |value| {
        assert_eq!(value, "cherry");
        seen.set(seen.get() + 1);
    }));
    let trigger = page.trigger();
    mouse(&trigger, "pointerdown");
    mouse(&trigger, "mousedown");
    assert!(page.open(), "the press opens, before the release");
    mouse(&trigger, "mouseup");
    mouse(&trigger, "click");
    assert!(page.open(), "the click of the opening press does nothing");
    let panel = page.panel();
    assert_eq!(
        trigger.get_attribute("aria-controls"),
        panel.get_attribute("id")
    );
    assert!(panel.contains(document().active_element().as_ref().map(AsRef::as_ref)));

    press(&page.item("Banana"));
    assert!(page.open(), "a disabled option cannot be chosen");
    press(&page.item("Cherry"));
    assert!(!page.open());
    assert_eq!(calls.get(), 1);
    assert_eq!(page.shown_value(), "Cherry");
    assert_eq!(page.input().value(), "cherry");
    assert!(!trigger.has_attribute("data-placeholder"));
    assert!(page.focus_is(&trigger));
}

#[wasm_bindgen_test]
fn a_press_on_the_open_trigger_and_outside_the_list_close_it() {
    let page = Page::new(fruit());
    press(&page.trigger());
    press(&page.trigger());
    assert!(!page.open());
    press(&page.trigger());
    let backdrop = page.find(".select-backdrop");
    assert!(backdrop.matches(":popover-open").unwrap());
    press(&backdrop);
    assert!(!page.open());
    assert!(page.focus_is(&page.trigger()));
    assert!(!backdrop.matches(":popover-open").unwrap());
}

/// Such a browser does not know the `popover` attribute, so it hides nothing.
#[wasm_bindgen_test]
fn a_closed_list_does_not_cover_the_page_without_the_popover_api() {
    let page = Page::new(fruit());
    let trigger = page.trigger();
    let popups = [".select-backdrop", ".select-positioner"].map(|popup| page.find(popup));
    let at = |element: &Element| {
        let rect = element.get_bounding_client_rect();
        document()
            .element_from_point(
                (rect.left() + rect.width() / 2.) as f32,
                (rect.top() + rect.height() / 2.) as f32,
            )
            .expect("an element on the screen")
    };
    for popup in &popups {
        // Shadow the platform method on this one instance only.
        assert!(js_sys::Reflect::set(popup, &"showPopover".into(), &JsValue::UNDEFINED).unwrap());
    }
    for _ in 0..2 {
        for popup in &popups {
            popup.remove_attribute("popover").unwrap();
        }
        assert!(
            trigger.contains(Some(&at(&trigger))),
            "a closed list covers the page"
        );
        for popup in &popups {
            assert_eq!(popup.get_bounding_client_rect().width(), 0.);
        }

        press(&trigger);
        for popup in &popups {
            assert!(popup.get_bounding_client_rect().width() > 0.);
        }
        let cherry = page.item("Cherry");
        assert!(
            cherry.contains(Some(&at(&cherry))),
            "the backdrop covers the open list"
        );
        press(&cherry);
        assert_eq!(page.shown_value(), "Cherry");
    }
}

#[wasm_bindgen_test]
fn keys_open_move_choose_and_dismiss_each_once() {
    let page = Page::new(fruit());
    let changes = Rc::new(Cell::new(0));
    let seen = changes.clone();
    let listener = wasm_bindgen::closure::Closure::<dyn Fn(web_sys::Event)>::new(move |_| {
        seen.set(seen.get() + 1);
    });
    page.host
        .add_event_listener_with_callback("change", listener.as_ref().unchecked_ref())
        .unwrap();
    let trigger = page.trigger();
    trigger.focus().unwrap();

    assert!(page.key("ArrowDown"));
    assert!(page.open());
    assert_eq!(page.highlighted().as_deref(), Some("Apple"));
    assert!(page.focus_is(&page.item("Apple")));
    assert!(page.key("ArrowDown"));
    assert_eq!(page.highlighted().as_deref(), Some("Banana"));
    assert!(page.key("ArrowDown"));
    assert_eq!(page.highlighted().as_deref(), Some("Blueberry"));
    assert!(page.key("Enter"));
    assert!(!page.open());
    assert_eq!(page.input().value(), "blueberry");
    assert!(page.focus_is(&trigger));
    assert_eq!(changes.get(), 1);

    assert!(page.key("Enter"));
    assert!(page.open());
    assert_eq!(page.highlighted().as_deref(), Some("Blueberry"));
    assert!(page.key("End"));
    assert!(page.key("Escape"));
    assert!(!page.open());
    assert_eq!(page.input().value(), "blueberry");
    assert!(page.focus_is(&trigger));
    assert!(!page.key("Escape"), "a closed list leaves Escape alone");

    // Typed on a closed Select, a character chooses.
    page.key("c");
    assert_eq!(page.input().value(), "cherry");
    assert!(!page.open());
    assert_eq!(changes.get(), 2);
}

#[wasm_bindgen_test]
fn tab_closes_the_list_and_leaves_the_trigger_for_the_browser() {
    let page = Page::new(fruit());
    page.trigger().focus().unwrap();
    page.key("ArrowDown");
    assert!(!page.key("Tab"));
    assert!(!page.open());
    assert!(page.focus_is(&page.trigger()));
}

#[wasm_bindgen_test]
fn a_form_has_the_value_and_is_reset_and_required() {
    let page = Page::new(fruit().required(true));
    let form = document().create_element("form").unwrap();
    let root = page.host.last_element_child().unwrap();
    form.append_child(&root).unwrap();
    page.host.append_child(&form).unwrap();
    let form: web_sys::HtmlFormElement = form.unchecked_into();
    let sent = || {
        js_sys::Function::new_with_args("form", "return new FormData(form).get('fruit')")
            .call1(&JsValue::NULL, &form)
            .unwrap()
            .as_string()
    };
    assert_eq!(sent(), None, "nothing is sent without a choice");
    assert!(!form.check_validity());
    // The browser would point at the hidden input: the trigger takes over.
    assert!(!form.report_validity());
    assert!(page.focus_is(&page.trigger()));
    page.key("a");
    assert_eq!(sent().as_deref(), Some("apple"));
    assert!(form.check_validity());
}

#[wasm_bindgen_test]
async fn a_form_reset_restores_the_first_value() {
    let page = Page::new(fruit().selected(3));
    let form = document().create_element("form").unwrap();
    form.append_child(&page.host.last_element_child().unwrap())
        .unwrap();
    page.host.append_child(&form).unwrap();
    let form: web_sys::HtmlFormElement = form.unchecked_into();
    page.trigger().focus().unwrap();
    page.key("a");
    assert_eq!(page.input().value(), "apple");
    form.reset();
    wait(10).await;
    assert_eq!(page.input().value(), "cherry");
    assert_eq!(page.shown_value(), "Cherry");
}

/// Put the Select of `page` in a form of its own.
fn in_form(page: &Page) -> web_sys::HtmlFormElement {
    let form = document().create_element("form").unwrap();
    form.append_child(&page.host.last_element_child().unwrap())
        .unwrap();
    page.host.append_child(&form).unwrap();
    form.unchecked_into()
}

/// What the form would send for `fruit`, read now.
fn sent_by(form: &web_sys::HtmlFormElement) -> Option<String> {
    js_sys::Function::new_with_args("form", "return new FormData(form).get('fruit')")
        .call1(&JsValue::NULL, form)
        .unwrap()
        .as_string()
}

/// A listed item without a value, one with an empty value and one with a value.
fn empties() -> Select {
    Select::new()
        .aria_label("Fruit")
        .name("fruit")
        .item(SelectOption::without_value("Choose"))
        .item(SelectOption::new("", "None"))
        .item(SelectOption::new("apple", "Apple"))
}

#[wasm_bindgen_test]
fn only_a_choice_is_sent_and_an_empty_value_is_one() {
    let page = Page::new(empties().required(true));
    let form = in_form(&page);
    assert_eq!(
        sent_by(&form),
        None,
        "the item without a value is no choice"
    );
    assert!(!form.check_validity());
    let changes = Rc::new(Cell::new(0));
    let seen = changes.clone();
    let listener = wasm_bindgen::closure::Closure::<dyn Fn(web_sys::Event)>::new(move |_| {
        seen.set(seen.get() + 1);
    });
    form.add_event_listener_with_callback("change", listener.as_ref().unchecked_ref())
        .unwrap();
    press(&page.trigger());
    press(&page.item("None"));
    assert_eq!(sent_by(&form).as_deref(), Some(""), "a chosen empty value");
    assert_eq!(changes.get(), 1, "the form is told of the choice");
    assert!(
        !form.check_validity(),
        "required still refuses an empty value"
    );
    press(&page.trigger());
    press(&page.item("Choose"));
    assert_eq!(sent_by(&form), None);
    assert_eq!(changes.get(), 2);
}

#[wasm_bindgen_test]
async fn a_reset_is_sent_at_once_with_the_built_choice() {
    let page = Page::new(fruit().selected(3));
    let form = in_form(&page);
    page.trigger().focus().unwrap();
    page.key("a");
    // Neither a new start value nor a new order moves the built choice.
    page.run(
        Select::new()
            .aria_label("Fruit")
            .name("fruit")
            .placeholder("Pick")
            .item(SelectOption::new("cherry", "Cherry"))
            .item(SelectOption::new("apple", "Apple"))
            .item(SelectOption::new("banana", "Banana").disabled(true))
            .item(SelectOption::new("blueberry", "Blueberry"))
            .selected(3),
    );
    assert_eq!(sent_by(&form).as_deref(), Some("apple"));
    form.reset();
    assert_eq!(sent_by(&form).as_deref(), Some("cherry"));
    wait(10).await;
    assert_eq!(sent_by(&form).as_deref(), Some("cherry"));
    assert_eq!(page.shown_value(), "Cherry");
}

#[wasm_bindgen_test]
async fn a_reset_to_no_choice_is_sent_at_once_as_nothing() {
    let page = Page::new(fruit());
    let form = in_form(&page);
    page.trigger().focus().unwrap();
    page.key("a");
    page.run(fruit().selected(3));
    form.reset();
    assert_eq!(sent_by(&form), None);
    wait(10).await;
    assert_eq!(sent_by(&form), None);
    assert_eq!(page.shown_value(), "Pick");
}

#[wasm_bindgen_test]
async fn a_reset_brings_back_the_name_and_a_cancelled_one_changes_nothing() {
    let page = Page::new(empties().selected(2));
    let form = in_form(&page);
    press(&page.trigger());
    press(&page.item("Choose"));
    assert_eq!(sent_by(&form), None);
    form.reset();
    assert_eq!(sent_by(&form).as_deref(), Some("apple"));
    wait(10).await;

    press(&page.trigger());
    press(&page.item("Choose"));
    let cancel =
        wasm_bindgen::closure::Closure::<dyn Fn(web_sys::Event)>::new(|event: web_sys::Event| {
            event.prevent_default();
        });
    form.add_event_listener_with_callback("reset", cancel.as_ref().unchecked_ref())
        .unwrap();
    form.reset();
    assert_eq!(sent_by(&form), None);
    wait(10).await;
    assert_eq!(sent_by(&form), None);
    assert_eq!(page.shown_value(), "Choose");
}

#[wasm_bindgen_test]
async fn a_reset_whose_propagation_is_stopped_is_sent_at_once() {
    let page = Page::new(empties().selected(2));
    let form = in_form(&page);
    let cancel = Rc::new(Cell::new(false));
    let cancelled = cancel.clone();
    let stop = wasm_bindgen::closure::Closure::<dyn Fn(web_sys::Event)>::new(
        move |event: web_sys::Event| {
            event.stop_propagation();
            if cancelled.get() {
                event.prevent_default();
            }
        },
    );
    form.add_event_listener_with_callback("reset", stop.as_ref().unchecked_ref())
        .unwrap();
    press(&page.trigger());
    press(&page.item("Choose"));
    form.reset();
    assert_eq!(sent_by(&form).as_deref(), Some("apple"), "stopped");
    wait(10).await;

    press(&page.trigger());
    press(&page.item("Choose"));
    cancel.set(true);
    form.reset();
    assert_eq!(sent_by(&form), None, "stopped and cancelled");
    wait(10).await;
    assert_eq!(sent_by(&form), None);
    assert_eq!(page.shown_value(), "Choose");
}

#[wasm_bindgen_test]
async fn a_reset_cancelled_above_the_form_changes_nothing_at_once() {
    let page = Page::new(empties().selected(2));
    let form = in_form(&page);
    let cancel =
        wasm_bindgen::closure::Closure::<dyn Fn(web_sys::Event)>::new(|event: web_sys::Event| {
            event.prevent_default();
        });
    page.host
        .add_event_listener_with_callback("reset", cancel.as_ref().unchecked_ref())
        .unwrap();
    press(&page.trigger());
    press(&page.item("Choose"));
    form.reset();
    assert_eq!(sent_by(&form), None);
    wait(10).await;
    assert_eq!(sent_by(&form), None);
}

#[wasm_bindgen_test]
fn an_open_list_gives_back_an_overflow_written_with_a_variable() {
    let root: HtmlElement = document().document_element().unwrap().unchecked_into();
    let before = root.get_attribute("style");
    let style = root.style();
    style
        .set_property_with_priority("overflow", "var(--page-overflow)", "important")
        .unwrap();
    let page = Page::new(fruit());
    press(&page.trigger());
    let locked = style.get_property_value("overflow-y").unwrap();
    press(&page.trigger());
    let after = style.get_property_value("overflow").unwrap();
    let priority = style.get_property_priority("overflow");
    match before {
        Some(before) => root.set_attribute("style", &before).unwrap(),
        None => root.remove_attribute("style").unwrap(),
    }
    assert_eq!(locked, "hidden");
    assert_eq!(
        (after.as_str(), priority.as_str()),
        ("var(--page-overflow)", "important")
    );
}

#[wasm_bindgen_test]
async fn a_row_press_does_not_choose_what_a_view_moved_under_it() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let view = |labels: [&str; 3]| {
        let seen = calls.clone();
        labels
            .into_iter()
            .fold(Select::new().aria_label("Fruit"), |select, label| {
                select.item(SelectOption::new(label, label))
            })
            .on_value_change(move |value| seen.borrow_mut().push(value.to_owned()))
    };
    for (next, under) in [
        (["Apple", "Cherry", "Banana"], "reordered"),
        (["Apple", "Quince", "Cherry"], "replaced"),
    ] {
        let page = Page::new(view(["Apple", "Banana", "Cherry"]));
        press(&page.trigger());
        // Past the time after which a release alone would choose.
        wait(450).await;
        let pressed = page.item("Banana");
        mouse(&pressed, "pointerdown");
        mouse(&pressed, "mousedown");
        page.run(view(next));
        let now: Element = page
            .panel()
            .query_selector_all("[role=option]")
            .unwrap()
            .item(1)
            .unwrap()
            .unchecked_into();
        for name in ["pointerup", "mouseup", "click"] {
            mouse(&now, name);
        }
        assert!(calls.borrow().is_empty(), "{under}: {:?}", calls.borrow());
        assert!(page.open(), "{under}");
        press(&page.item("Cherry"));
        assert_eq!(*calls.borrow(), ["Cherry"], "{under}");
        calls.borrow_mut().clear();
    }
}

#[wasm_bindgen_test]
fn an_open_list_gives_the_page_back_its_own_overflow() {
    let root: HtmlElement = document().document_element().unwrap().unchecked_into();
    let before = root.get_attribute("style");
    let own = [
        ("overflow-x", "clip", ""),
        ("overflow-y", "scroll", "important"),
        ("scrollbar-gutter", "stable both-edges", "important"),
    ];
    let style = root.style();
    for (name, value, priority) in own {
        style
            .set_property_with_priority(name, value, priority)
            .unwrap();
    }
    let page = Page::new(fruit());
    press(&page.trigger());
    let locked = style.get_property_value("overflow-y").unwrap();
    press(&page.trigger());
    let after = own.map(|(name, ..)| {
        (
            name,
            style.get_property_value(name).unwrap(),
            style.get_property_priority(name),
        )
    });
    match before {
        Some(before) => root.set_attribute("style", &before).unwrap(),
        None => root.remove_attribute("style").unwrap(),
    }
    assert_eq!(locked, "hidden", "the page does not scroll under the list");
    for ((name, value, priority), (_, is, has)) in own.into_iter().zip(after) {
        assert_eq!((is.as_str(), has.as_str()), (value, priority), "{name}");
    }
}

#[wasm_bindgen_test]
fn a_disabled_select_and_a_disabled_fieldset_open_nothing() {
    let page = Page::new(fruit().disabled(true));
    assert!(page.trigger().matches(":disabled").unwrap());
    assert!(page.input().disabled());
    press(&page.trigger());
    assert!(!page.open());
    drop(page);

    let page = Page::new(fruit());
    let fieldset = document().create_element("fieldset").unwrap();
    fieldset.set_attribute("disabled", "").unwrap();
    fieldset
        .append_child(&page.host.last_element_child().unwrap())
        .unwrap();
    page.host.append_child(&fieldset).unwrap();
    press(&page.trigger());
    assert!(!page.open());
}

#[wasm_bindgen_test]
fn a_field_and_a_label_name_the_trigger_and_focus_it() {
    let page = Page::new(Field::new("Kind", fruit()).description("Any one"));
    let trigger = page.trigger();
    let label: HtmlElement = page.find("label");
    assert_eq!(label.get_attribute("for"), trigger.get_attribute("id"));
    assert!(trigger.get_attribute("aria-labelledby").is_some());
    assert!(trigger.get_attribute("aria-describedby").is_some());
    // Named once there is a choice to send.
    assert_eq!(page.input().get_attribute("name"), None);
    label.click();
    assert!(page.focus_is(&trigger));
    assert!(!page.open());
}

#[wasm_bindgen_test]
fn a_trigger_inside_a_label_is_only_focused_by_it() {
    let page = Page::new(fruit());
    let label: HtmlElement = document().create_element("label").unwrap().unchecked_into();
    let words = document().create_element("span").unwrap();
    label.append_child(&words).unwrap();
    label
        .append_child(&page.host.last_element_child().unwrap())
        .unwrap();
    page.host.append_child(&label).unwrap();
    words.unchecked_ref::<HtmlElement>().click();
    assert!(page.focus_is(&page.trigger()));
    assert!(!page.open());
    press(&page.trigger());
    assert!(page.open());
    press(&page.item("Cherry"));
    assert!(!page.open(), "the label did not open it again");
    assert_eq!(page.input().value(), "cherry");
}

#[wasm_bindgen_test]
fn a_list_aligned_with_its_trigger_puts_the_chosen_text_over_the_value() {
    let page = Page::new(fruit().selected(2));
    press(&page.trigger());
    let middle = |element: &Element| {
        let rect = element.get_bounding_client_rect();
        rect.top() + rect.height() / 2.
    };
    let value = page.find("[data-slot=select-value]");
    let text = page
        .item("Blueberry")
        .query_selector(".select-item-text")
        .unwrap()
        .unwrap();
    assert!(
        (middle(&text) - middle(&value)).abs() <= 1.,
        "{} {}",
        middle(&text),
        middle(&value)
    );
}

#[wasm_bindgen_test]
fn a_list_not_aligned_stands_below_its_trigger() {
    let page = Page::new(fruit().align_item_with_trigger(false));
    press(&page.trigger());
    let trigger = page.trigger().get_bounding_client_rect();
    let panel = page.panel().get_bounding_client_rect();
    assert!(
        (panel.top() - trigger.bottom() - 4.).abs() <= 1.,
        "{} {}",
        panel.top(),
        trigger.bottom()
    );
    assert!(panel.width() >= trigger.width() - 1.);
    assert!(panel.height() > 60.);
}

/// A list long enough to scroll.
fn numbers() -> Select {
    (0..60).fold(Select::new().aria_label("Number"), |select, at| {
        select.item(SelectOption::new(format!("{at}"), format!("Item {at}")))
    })
}

fn inside(outer: &Element, inner: &Element) -> bool {
    let outer = outer.get_bounding_client_rect();
    let inner = inner.get_bounding_client_rect();
    inner.top() >= outer.top() - 1. && inner.bottom() <= outer.bottom() + 1.
}

#[wasm_bindgen_test]
fn a_view_that_runs_again_keeps_the_open_list() {
    let page = Page::new(fruit());
    page.trigger().focus().unwrap();
    page.key("ArrowDown");
    page.key("ArrowDown");
    page.key("ArrowDown");
    let trigger = page.trigger();
    let item = page.item("Blueberry");

    page.run(
        fruit()
            .item(SelectOption::new("fig", "Fig"))
            .placeholder("Choose"),
    );
    assert!(page.open());
    assert_eq!(page.trigger(), trigger);
    assert_eq!(page.item("Blueberry"), item);
    assert_eq!(page.highlighted().as_deref(), Some("Blueberry"));
    assert!(page.focus_is(&item));
    assert_eq!(page.shown_value(), "Choose");
    assert!(inside(&page.panel(), &page.item("Fig")));

    page.run(
        Select::new()
            .aria_label("Fruit")
            .item(SelectOption::new("apple", "Green apple"))
            .item(SelectOption::new("blueberry", "Blueberry").disabled(true)),
    );
    assert!(page.open());
    assert_eq!(
        page.host
            .query_selector_all("[role=option]")
            .unwrap()
            .length(),
        2
    );
    assert!(page.item("Blueberry").has_attribute("data-disabled"));
    assert!(page
        .panel()
        .contains(document().active_element().as_ref().map(AsRef::as_ref)));
    press(&page.item("Green apple"));
    assert_eq!(page.input().value(), "apple");
}

#[wasm_bindgen_test]
fn a_select_that_leaves_the_view_closes_and_lets_go() {
    let page = Page::new(fruit());
    let held = Rc::strong_count(&page.owner);
    press(&page.trigger());
    assert!(page.open());
    page.run(Button::new("Gone"));
    assert!(page
        .host
        .query_selector("[role=listbox]")
        .unwrap()
        .is_none());
    assert!(page
        .host
        .query_selector("[role=combobox]")
        .unwrap()
        .is_none());
    assert!(Rc::strong_count(&page.owner) < held);
    let style = document()
        .document_element()
        .unwrap()
        .get_attribute("style")
        .unwrap_or_default();
    assert!(!style.contains("hidden"), "{style}");
}

#[wasm_bindgen_test]
fn the_direction_of_the_tree_reaches_the_trigger_and_the_list() {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let app = mikui_web::prelude::Mikui::new().unwrap();
    host.remove_attribute("id").unwrap();
    let mount = app
        .child(mikui_core::components::View::new().child(fruit().align_item_with_trigger(false)))
        .mount()
        .unwrap();
    let find = |selector: &str| {
        mount
            .root()
            .query_selector(selector)
            .unwrap()
            .unwrap()
            .unchecked_into::<HtmlElement>()
    };
    press(&find("[role=combobox]"));
    let root = mount.tree().get(mount.tree().root()).unwrap().children[0];
    mount
        .set_direction(root, Some(mikui_runtime::Direction::Rtl))
        .unwrap();
    for selector in ["[role=combobox]", "[role=listbox]"] {
        let style = window().get_computed_style(&find(selector)).unwrap();
        let direction = style.unwrap().get_property_value("direction");
        assert_eq!(direction.unwrap(), "rtl", "{selector}");
    }
    drop(mount);
    host.remove();
}

#[wasm_bindgen_test]
fn a_press_dragged_to_an_option_chooses_it_on_release() {
    let page = Page::new(fruit());
    let trigger = page.trigger();
    mouse(&trigger, "pointerdown");
    mouse(&trigger, "mousedown");
    let item = page.item("Cherry");
    send(
        &item,
        "PointerEvent",
        "pointermove",
        "{buttons: 1, movementY: 40, pointerType: 'mouse'}",
    );
    assert_eq!(page.highlighted().as_deref(), Some("Cherry"));
    mouse(&item, "mouseup");
    assert!(!page.open());
    assert_eq!(page.input().value(), "cherry");
}

#[wasm_bindgen_test]
fn a_release_outside_the_list_closes_it_and_one_on_the_trigger_does_not() {
    let page = Page::new(fruit().align_item_with_trigger(false));
    let trigger = page.trigger();
    mouse(&trigger, "pointerdown");
    mouse(&trigger, "mousedown");
    let rect = trigger.get_bounding_client_rect();
    let at = |x: f64, y: f64| format!("{{button: 0, clientX: {x}, clientY: {y}}}");
    send(
        &trigger,
        "MouseEvent",
        "mouseup",
        &at(rect.left() + 3., rect.top() + 3.),
    );
    assert!(page.open());
    press(&trigger);
    assert!(!page.open());

    mouse(&trigger, "pointerdown");
    mouse(&trigger, "mousedown");
    send(
        &document().body().unwrap(),
        "MouseEvent",
        "mouseup",
        &at(2., 2.),
    );
    assert!(!page.open());
}

#[wasm_bindgen_test]
fn characters_typed_in_the_open_list_move_the_highlight() {
    let page = Page::new(fruit());
    page.trigger().focus().unwrap();
    page.key("ArrowDown");
    assert!(page.key("c"));
    assert!(page.open());
    assert_eq!(page.highlighted().as_deref(), Some("Cherry"));
    assert_eq!(page.input().value(), "");
}

#[wasm_bindgen_test]
fn a_long_aligned_list_has_arrows_and_reaches_its_ends() {
    let page = Page::new(numbers().selected(30));
    press(&page.trigger());
    let panel = page.panel();
    let height = window().inner_height().unwrap().as_f64().unwrap();
    let rect = panel.get_bounding_client_rect();
    assert!(rect.top() >= 0. && rect.bottom() <= height);
    let up = page.find(".select-scroll-up");
    let down = page.find(".select-scroll-down");
    assert!(up.get_bounding_client_rect().height() > 0.);
    assert!(down.get_bounding_client_rect().height() > 0.);
    assert!(page.key("End"));
    assert!(inside(&panel, &page.item("Item 59")));
    assert!(page.key("Home"));
    assert!(inside(&panel, &page.item("Item 0")));
}

#[wasm_bindgen_test]
async fn a_scroll_arrow_under_a_moving_pointer_scrolls() {
    let page = Page::new(numbers().selected(30));
    press(&page.trigger());
    let top = || page.item("Item 40").get_bounding_client_rect().top();
    let before = top();
    let down = page.find(".select-scroll-down");
    send(
        &down,
        "PointerEvent",
        "pointermove",
        "{movementY: 2, pointerType: 'mouse'}",
    );
    wait(200).await;
    assert!(top() < before - 1., "{} {before}", top());
    send(
        &down,
        "PointerEvent",
        "pointerout",
        "{pointerType: 'mouse'}",
    );
    let after = top();
    wait(120).await;
    assert_eq!(top(), after);
}

#[wasm_bindgen_test]
fn a_long_list_that_is_not_aligned_scrolls_in_its_panel() {
    let page = Page::new(numbers().align_item_with_trigger(false));
    page.trigger().focus().unwrap();
    page.key("ArrowDown");
    let height = window().inner_height().unwrap().as_f64().unwrap();
    let panel = page.panel();
    let rect = panel.get_bounding_client_rect();
    assert!(rect.top() >= 0. && rect.bottom() <= height);
    assert!(panel.scroll_height() > panel.client_height());
    page.key("End");
    assert!(panel.scroll_top() > 0);
    assert!(inside(&panel, &page.item("Item 59")));
}

#[wasm_bindgen_test]
fn an_open_list_locks_the_page_and_a_resize_closes_an_aligned_one() {
    let page = Page::new(fruit());
    let locked = || {
        document()
            .document_element()
            .unwrap()
            .get_attribute("style")
            .is_some_and(|style| style.contains("overflow: hidden"))
    };
    press(&page.trigger());
    assert!(locked());
    window()
        .dispatch_event(&web_sys::Event::new("resize").unwrap())
        .unwrap();
    assert!(!page.open());
    assert!(!locked());
}

#[wasm_bindgen_test]
fn a_finger_opens_a_list_that_is_not_aligned_and_leaves_the_page_scrolling() {
    let page = Page::new(fruit());
    let trigger = page.trigger();
    send(
        &trigger,
        "PointerEvent",
        "pointerdown",
        "{button: 0, pointerType: 'touch'}",
    );
    mouse(&trigger, "mousedown");
    mouse(&trigger, "click");
    assert!(page.open());
    assert!(!page
        .find(".select-positioner")
        .has_attribute("data-aligned"));
    assert!(
        page.panel().get_bounding_client_rect().top()
            >= trigger.get_bounding_client_rect().bottom()
    );
    let style = document()
        .document_element()
        .unwrap()
        .get_attribute("style");
    assert!(!style.unwrap_or_default().contains("overflow: hidden"));
}

#[wasm_bindgen_test]
async fn the_panel_leaves_after_its_closing_motion_where_there_is_one() {
    let page = Page::new(fruit().align_item_with_trigger(false));
    let on_screen = || {
        page.find(".select-positioner")
            .matches(":popover-open")
            .unwrap()
    };
    press(&page.trigger());
    page.trigger().focus().unwrap();
    press(&page.trigger());
    assert!(!on_screen(), "reduced motion");

    document()
        .document_element()
        .unwrap()
        .remove_attribute("data-mikui-reduced-motion")
        .unwrap();
    press(&page.trigger());
    wait(200).await;
    press(&page.trigger());
    assert!(!page.open());
    let reduced = window()
        .match_media("(prefers-reduced-motion: reduce)")
        .unwrap()
        .unwrap()
        .matches();
    if !reduced {
        assert!(on_screen(), "the closing motion is still to run");
        assert!(page.panel().has_attribute("data-closed"));
        wait(300).await;
    }
    assert!(!on_screen());
}

#[wasm_bindgen_test]
fn a_list_in_a_dialog_stands_above_it_and_escape_closes_the_list_only() {
    let page = Page::new(Dialog::new("Edit", "Title").child(fruit()));
    page.find("[data-slot=dialog-trigger], button:not([role=combobox])")
        .click();
    let dialog = document()
        .query_selector("dialog[open]")
        .unwrap()
        .expect("an open dialog");
    press(&page.trigger());
    let item = page.item("Cherry");
    let rect = item.get_bounding_client_rect();
    let hit = document()
        .element_from_point(
            (rect.left() + 4.) as f32,
            (rect.top() + rect.height() / 2.) as f32,
        )
        .unwrap();
    assert!(item.contains(Some(&hit)), "{}", hit.outer_html());
    assert!(page.key("Escape"));
    assert!(!page.open());
    assert!(dialog.has_attribute("open"));
    assert!(page.focus_is(&page.trigger()));
}

#[wasm_bindgen_test]
fn a_menu_that_opens_closes_the_list() {
    let page = Page::new(
        mikui_core::components::View::new()
            .child(DropdownMenu::new(Button::new("More")).entries([MenuEntry::new("One")]))
            .child(fruit()),
    );
    press(&page.trigger());
    page.find("[data-slot=dropdown-menu-trigger]").click();
    assert!(!page.open());
    assert!(page
        .find("[data-slot=dropdown-menu-content]")
        .matches(":popover-open")
        .unwrap());
    press(&page.trigger());
    assert!(page.open());
    assert!(!page
        .find("[data-slot=dropdown-menu-content]")
        .matches(":popover-open")
        .unwrap());
}

#[wasm_bindgen_test]
fn legacy_options_keep_their_decimal_index_as_the_value() {
    let seen = Rc::new(Cell::new(None));
    let record = seen.clone();
    let page = Page::new(
        Select::new()
            .aria_label("Theme")
            .option("Light")
            .option("Dark")
            .selected(1)
            .on_change(move |index| record.set(Some(index))),
    );
    assert_eq!(page.input().value(), "1");
    press(&page.trigger());
    press(&page.item("Light"));
    assert_eq!(page.input().value(), "0");
    assert_eq!(seen.get(), Some(0));
}

/// With the list over its trigger, one still press is released on an item and
/// the browser clicks what holds both.
#[wasm_bindgen_test]
fn a_still_press_released_over_an_aligned_list_leaves_it_open() {
    let page = Page::new(fruit().selected(2));
    let trigger = page.trigger();
    mouse(&trigger, "pointerdown");
    mouse(&trigger, "mousedown");
    let item = page.item("Blueberry");
    mouse(&item, "mouseup");
    mouse(&page.find(".select-root"), "click");
    assert!(page.open());
    assert_eq!(page.input().value(), "blueberry");
}

/// The hold is what the user did, not how long the page took to come to it.
#[wasm_bindgen_test]
async fn a_click_that_a_slow_page_handles_late_is_no_long_press() {
    let page = Page::new(fruit().selected(2));
    let trigger = page.trigger();
    mouse(&trigger, "pointerdown");
    mouse(&trigger, "mousedown");
    let item = page.item("Blueberry");
    // Released at once, while the page is busy with the list.
    let release = js_sys::Function::new_with_args(
        "target",
        "const release = new MouseEvent('mouseup', {bubbles: true, button: 0, detail: 1}); \
         const end = performance.now() + 500; while (performance.now() < end); \
         target.dispatchEvent(release);",
    );
    release.call1(&JsValue::NULL, &item).unwrap();
    assert!(page.open(), "a click left the list open");
    mouse(&page.find(".select-backdrop"), "mousedown");
    assert!(!page.open());

    mouse(&trigger, "pointerdown");
    mouse(&trigger, "mousedown");
    wait(450).await;
    mouse(&page.item("Blueberry"), "mouseup");
    assert!(!page.open(), "a long press chooses the option under it");
    assert_eq!(page.input().value(), "blueberry");
}

#[wasm_bindgen_test]
fn a_popover_a_combobox_a_tooltip_and_a_sheet_close_an_open_list() {
    let page = Page::new(
        View::new()
            .child(fruit())
            .child(Popover::new("More", "Title"))
            .child(Combobox::new("Find").item("One"))
            .child(Tooltip::new("Save the file").trigger(Button::new("Save"))),
    );
    let opens = |what: &str, open: &dyn Fn()| {
        press(&page.trigger());
        assert!(page.open(), "before {what}");
        open();
        assert!(!page.open(), "{what} left the list open");
    };
    opens("a popover", &|| {
        page.find("[data-slot=popover-trigger]").click()
    });
    page.find("[data-slot=popover-trigger]").click();
    opens("a combobox", &|| {
        let input = page.find("input[role=combobox]");
        input.focus().unwrap();
        press(&input);
    });
    opens("a tooltip", &|| {
        let save = page.find("[data-slot=tooltip-trigger], button[aria-describedby]");
        save.focus().unwrap();
    });
    opens("a sheet", &|| {
        let content = document().create_element("p").unwrap();
        let sheet = mikui_web::sheet::WebSheet::new(
            &document(),
            "Sheet",
            mikui_core::headless::Sheet::new(),
            content,
            None,
        )
        .unwrap();
        sheet.open().unwrap();
    });
}

#[wasm_bindgen_test]
fn a_select_works_inside_a_popover_and_inside_a_scroll_area() {
    for view in [
        View::new().child(Popover::new("More", "Title").child(fruit())),
        View::new().child(ScrollArea::new().child(fruit())),
    ] {
        let page = Page::new(view);
        if page
            .host
            .query_selector("[data-slot=popover-trigger]")
            .unwrap()
            .is_some()
        {
            page.find("[data-slot=popover-trigger]").click();
        }
        press(&page.trigger());
        assert!(page.open());
        let item = page.item("Cherry");
        let rect = item.get_bounding_client_rect();
        let hit = document()
            .element_from_point(
                (rect.left() + 4.) as f32,
                (rect.top() + rect.height() / 2.) as f32,
            )
            .unwrap();
        assert!(item.contains(Some(&hit)), "{}", hit.outer_html());
        assert!(page.key("Escape"));
        assert!(!page.open());
        press(&page.trigger());
        press(&page.item("Cherry"));
        assert_eq!(page.input().value(), "cherry");
    }
}

#[wasm_bindgen_test]
async fn a_list_follows_its_trigger_when_an_ancestor_scrolls() {
    let page = Page::new(fruit().align_item_with_trigger(false));
    let root = page.host.last_element_child().unwrap();
    let scroller: HtmlElement = document().create_element("div").unwrap().unchecked_into();
    scroller
        .set_attribute("style", "height:100px;overflow:auto")
        .unwrap();
    let filler: HtmlElement = document().create_element("div").unwrap().unchecked_into();
    filler.set_attribute("style", "height:400px").unwrap();
    scroller.append_child(&root).unwrap();
    scroller.append_child(&filler).unwrap();
    page.host.append_child(&scroller).unwrap();
    press(&page.trigger());
    let gap = || {
        page.panel().get_bounding_client_rect().top()
            - page.trigger().get_bounding_client_rect().bottom()
    };
    let before = gap();
    scroller.set_scroll_top(20);
    wait(50).await;
    assert!((gap() - before).abs() <= 1., "{} {before}", gap());
}

#[wasm_bindgen_test]
fn a_view_that_runs_again_keeps_the_scroll_and_takes_the_new_language() {
    let french = |word: &str| {
        (0..60).fold(Select::new().aria_label(word), |select, at| {
            select.item(SelectOption::new(format!("{at}"), format!("{word} {at}")))
        })
    };
    let page = Page::new(french("Item").align_item_with_trigger(false));
    press(&page.trigger());
    page.panel().set_scroll_top(300);
    page.run(french("Numéro").align_item_with_trigger(false));
    assert!(page.open());
    assert_eq!(page.panel().scroll_top(), 300);
    assert_eq!(
        page.trigger().get_attribute("aria-label").as_deref(),
        Some("Numéro")
    );
    assert_eq!(
        page.item("Numéro 5").text_content().as_deref(),
        Some("Numéro 5")
    );
}

#[wasm_bindgen_test]
fn a_fields_errors_reach_the_trigger_and_an_empty_label_leaves_its_name() {
    let page = Page::new(Field::new("Kind", fruit()).errors(["Choose one"]));
    let trigger = page.trigger();
    assert_eq!(
        trigger.get_attribute("aria-invalid").as_deref(),
        Some("true")
    );
    let described = trigger.get_attribute("aria-describedby").unwrap();
    let alert = page.find("[role=alert]");
    assert!(
        described.split(' ').any(|id| id == alert.id()),
        "{described}"
    );
    drop(page);

    let page = Page::new(Field::new("", fruit()));
    assert_eq!(
        page.trigger().get_attribute("aria-label").as_deref(),
        Some("Fruit")
    );
}
