#![cfg(all(target_arch = "wasm32", feature = "webgpu"))]
//! The native proxies through which the canvas takes composed text and the
//! writes of tools. The events are scripted, as an input method sends them.

use std::cell::RefCell;
use std::rc::Rc;

use mikui_core::components::combobox::ComboboxAppearance;
use mikui_core::components::input_otp::InputOtpPattern;
use mikui_core::components::{
    Button, Combobox, Field, Form, InputOtp, Mikui, TextField, Textarea, View,
};
use mikui_core::headless::{Calendar, CalendarDate, CalendarRange};
use mikui_core::text_access::{edit_text, TextAccess};
use mikui_graphics::{WgpuRendererRegistry, WgpuTheme};
use mikui_runtime::{AppTree, Direction, NodeId, NodeKind, TextFieldKind};
use mikui_web::canvas::CanvasHandle;
use mikui_web::date_picker::{WebDatePicker, WebDatePickerLayer};
use mikui_web::utils::document;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_test::*;
use web_sys::{Element, HtmlCanvasElement, HtmlElement};

wasm_bindgen_test_configure!(run_in_browser);

type Reports = Rc<RefCell<Vec<String>>>;

fn record(reports: &Reports) -> impl Fn(String) + 'static {
    let reports = reports.clone();
    move |value| reports.borrow_mut().push(value)
}

struct Page {
    host: Element,
    canvas: HtmlCanvasElement,
    handle: CanvasHandle,
}

impl Drop for Page {
    fn drop(&mut self) {
        self.host.remove();
    }
}

async fn mount(core: Mikui) -> Page {
    let host = document().create_element("div").unwrap();
    host.set_attribute("style", "position:relative").unwrap();
    document().body().unwrap().append_child(&host).unwrap();
    let canvas: HtmlCanvasElement = document()
        .create_element("canvas")
        .unwrap()
        .dyn_into()
        .unwrap();
    canvas.style().set_css_text("width:400px;height:360px");
    host.append_child(&canvas).unwrap();
    let handle = mikui_web::canvas::mount(
        canvas.clone(),
        core,
        WgpuRendererRegistry::with_defaults(),
        WgpuTheme::default(),
        Box::new(mikui_text::BitmapTextSystem::new()),
        None,
        None,
        None,
    )
    .await
    .unwrap();
    Page {
        host,
        canvas,
        handle,
    }
}

fn script(body: &str, element: &JsValue, a: &JsValue, b: &JsValue) -> JsValue {
    js_sys::Function::new_with_args("el, a, b", body)
        .call3(&JsValue::UNDEFINED, element, a, b)
        .unwrap()
}

/// The element that has DOM focus, which must be a text proxy.
fn proxy() -> HtmlElement {
    let active = document().active_element().expect("focus");
    assert!(
        active.has_attribute("data-mikui-canvas-text-input"),
        "focus is on <{}>",
        active.tag_name()
    );
    active.unchecked_into()
}

fn value(element: &Element) -> String {
    script("return el.value", element, &JsValue::NULL, &JsValue::NULL)
        .as_string()
        .unwrap()
}

/// What an input method or a tool does to the element before its `input`.
fn set(element: &Element, value: &str, caret: usize) {
    script(
        "el.value = a; el.setSelectionRange(b, b)",
        element,
        &value.into(),
        &(caret as u32).into(),
    );
}

fn caret(element: &Element) -> u32 {
    script(
        "return el.selectionStart",
        element,
        &JsValue::NULL,
        &JsValue::NULL,
    )
    .as_f64()
    .unwrap() as u32
}

fn composition(element: &Element, kind: &str, data: &str) {
    script(
        "el.dispatchEvent(new CompositionEvent(a, {data: b, bubbles: true}))",
        element,
        &kind.into(),
        &data.into(),
    );
}

fn input(element: &Element, composing: bool) {
    script(
        "el.dispatchEvent(new InputEvent('input', {isComposing: a, bubbles: true}))",
        element,
        &composing.into(),
        &JsValue::NULL,
    );
}

/// The whole field as `value` with the caret after it, while composing.
fn compose(element: &Element, value: &str) {
    set(element, value, value.encode_utf16().count());
    input(element, true);
}

fn commit(element: &Element, value: &str, data: &str) {
    compose(element, value);
    composition(element, "compositionend", data);
}

/// Returns whether the page's default was left alone.
fn key(element: &Element, key: &str, code: u32, composing: bool) -> bool {
    let options = js_sys::Object::new();
    for (name, value) in [
        ("key", JsValue::from(key)),
        ("keyCode", code.into()),
        ("isComposing", composing.into()),
        ("bubbles", true.into()),
        ("cancelable", true.into()),
    ] {
        js_sys::Reflect::set(&options, &name.into(), &value).unwrap();
    }
    script(
        "return el.dispatchEvent(new KeyboardEvent('keydown', a))",
        element,
        &options,
        &JsValue::NULL,
    )
    .as_bool()
    .unwrap()
}

impl Page {
    fn editors(&self) -> Vec<NodeId> {
        self.handle.inspect(|tree, layouts| {
            layouts
                .iter()
                .map(|layout| layout.node)
                .filter(|&id| is_editor(tree, id))
                .collect()
        })
    }

    fn text(&self, id: NodeId) -> String {
        self.handle
            .inspect(|tree, _| match &tree.get(id).unwrap().kind {
                NodeKind::TextField(field) => field.value.clone(),
                NodeKind::Custom { props, .. } => props["value"].as_str().unwrap_or("").to_owned(),
                _ => unreachable!(),
            })
    }

    fn composing(&self, id: NodeId) -> bool {
        self.handle.inspect(|tree, _| tree.is_composing(id))
    }

    /// The rectangle of a node in viewport coordinates: left, top, width, height.
    fn rect(&self, id: NodeId) -> [f64; 4] {
        let rect = self.handle.inspect(|_, layouts| {
            layouts
                .iter()
                .find(|layout| layout.node == id)
                .unwrap()
                .rect
        });
        let canvas = self.canvas.get_bounding_client_rect();
        [
            canvas.left() + f64::from(rect.origin.x),
            canvas.top() + f64::from(rect.origin.y),
            f64::from(rect.size.width),
            f64::from(rect.size.height),
        ]
    }

    fn press(&self, id: NodeId) {
        let [left, _, width, _] = self.rect(id);
        self.press_at(id, left + width / 2.0);
    }

    fn press_at(&self, id: NodeId, x: f64) {
        let [_, top, _, height] = self.rect(id);
        script(
            "for (const type of ['pointerdown', 'pointerup']) {
                el.dispatchEvent(new PointerEvent(type, {clientX: a, clientY: b,
                    pointerId: 1, pointerType: 'mouse', isPrimary: true, button: 0}));
             }",
            &self.canvas,
            &x.into(),
            &(top + height / 2.0).into(),
        );
    }
}

fn is_editor(tree: &AppTree, id: NodeId) -> bool {
    tree.get(id).is_some_and(|node| match &node.kind {
        NodeKind::TextField(field) => field.kind != TextFieldKind::File,
        NodeKind::Custom { type_name, .. } => type_name == "textarea",
        _ => false,
    })
}

fn bounds(element: &Element) -> [f64; 4] {
    let rect = element.get_bounding_client_rect();
    [rect.left(), rect.top(), rect.width(), rect.height()]
}

fn near(a: [f64; 4], b: [f64; 4]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1.5)
}

fn form(reports: &Reports) -> Mikui {
    Mikui::new()
        .child(
            TextField::new("")
                .accessible_name("Name")
                .on_change(record(reports)),
        )
        .child(
            Textarea::new("")
                .accessible_name("Message")
                .on_change(record(reports)),
        )
        .child(Button::new("After").on_press(|| {}))
}

#[wasm_bindgen_test]
async fn a_field_in_a_right_to_left_page_is_typed_in_and_clicked_from_the_right() {
    let page = mount(
        Mikui::new().child(
            View::new()
                .direction(Direction::Rtl)
                .child(TextField::new("").accessible_name("Key")),
        ),
    )
    .await;
    page.canvas.focus().unwrap();
    let id = page.editors()[0];
    page.press(id);
    let element = proxy();
    let [left, _, width, _] = page.rect(id);
    let right = left + width;

    // The candidate window opens at the caret: at the right of an empty field.
    composition(&element, "compositionstart", "");
    compose(&element, "");
    assert!(bounds(&element)[0] > right - 20.0, "{:?}", bounds(&element));
    commit(&element, "", "");

    set(&element, "sk-", 3);
    input(&element, false);
    assert_eq!(page.text(id), "sk-");
    // Far enough apart not to be a double click. The text ends at its left.
    page.press_at(id, right - 1.0);
    assert_eq!(caret(&proxy()), 0, "right of the text");
    page.press_at(id, left + 20.0);
    assert_eq!(caret(&proxy()), 3, "left of the text");
}

#[wasm_bindgen_test]
async fn a_number_field_refuses_what_a_number_input_refuses() {
    let page = mount(
        Mikui::new().child(
            TextField::new("")
                .kind(TextFieldKind::Number)
                .accessible_name("Amount"),
        ),
    )
    .await;
    page.canvas.focus().unwrap();
    let id = page.editors()[0];
    page.press(id);
    for (typed, code) in [("1", 49), ("a", 65), ("2", 50), (" ", 32)] {
        key(&proxy(), typed, code, false);
    }
    assert_eq!(page.text(id), "12");
    assert_eq!(value(&proxy()), "12");

    // A paste or a tool writes the element.
    set(&proxy(), "a3b12", 3);
    input(&proxy(), false);
    assert_eq!(page.text(id), "312");
    assert_eq!(value(&proxy()), "312");
    assert_eq!(caret(&proxy()), 1);
    set(&proxy(), "312x", 4);
    input(&proxy(), false);
    assert_eq!(value(&proxy()), "312");
}

#[wasm_bindgen_test]
async fn a_form_takes_only_a_number_from_a_number_field() {
    // Optional, so only the text can stop the form.
    for (text, sent) in [
        ("", true),
        ("12", true),
        ("1,0", true),
        ("-", false),
        ("1-", false),
        ("1.5", false),
    ] {
        let submits = Reports::default();
        let count = submits.clone();
        let form = Form::new(
            View::new()
                .child(TextField::new(text).kind(TextFieldKind::Number))
                .child(Button::new("Send").submit()),
        )
        .on_submit(move || count.borrow_mut().push(String::new()));
        let page = mount(Mikui::new().child(form)).await;
        let button = page.handle.inspect(|tree, _| {
            tree.nodes()
                .find(|node| {
                    mikui_core::headless::form::role(tree, node.id)
                        == Some(mikui_core::headless::form::Role::Submit)
                })
                .unwrap()
                .id
        });
        page.press(button);
        assert_eq!(submits.borrow().len(), usize::from(sent), "{text:?}");
    }
}

#[wasm_bindgen_test]
async fn left_moves_forward_through_right_to_left_editors() {
    let page = mount(
        Mikui::new().child(
            View::new()
                .direction(Direction::Rtl)
                .child(TextField::new("ab שלום"))
                .child(Textarea::new("ab שלום")),
        ),
    )
    .await;
    page.canvas.focus().unwrap();
    for id in page.editors() {
        page.press(id);
        // The selection in UTF-16, and whether it runs backwards.
        let press = |name: &str, shift: bool| {
            let element = proxy();
            let prevented = script(
                "return !el.dispatchEvent(new KeyboardEvent('keydown',
                    {key: a, shiftKey: b, bubbles: true, cancelable: true}))",
                &element,
                &name.into(),
                &shift.into(),
            );
            assert_eq!(
                prevented.as_bool(),
                Some(true),
                "the browser moves no caret"
            );
            script(
                "return [el.selectionStart, el.selectionEnd,
                    el.selectionDirection === 'backward'].join()",
                &proxy(),
                &JsValue::NULL,
                &JsValue::NULL,
            )
            .as_string()
            .unwrap()
        };
        assert_eq!(press("Home", false), "0,0,false");
        assert_eq!(press("ArrowRight", false), "0,0,false");
        assert_eq!(press("ArrowLeft", false), "1,1,false");
        assert_eq!(press("ArrowLeft", false), "2,2,false");
        assert_eq!(press("ArrowRight", false), "1,1,false");
        assert_eq!(press("ArrowLeft", true), "1,2,false");
        assert_eq!(press("Home", false), "0,0,false");
        assert_eq!(press("End", true), "0,7,false");
        // Right goes to the right of the screen: the start of this line.
        assert_eq!(press("ArrowRight", false), "0,0,false");
        assert_eq!(press("End", false), "7,7,false");
        assert_eq!(press("ArrowLeft", false), "7,7,false");
        assert_eq!(press("ArrowRight", true), "6,7,true");
    }
}

#[wasm_bindgen_test]
async fn a_field_and_a_textarea_compose_confirm_and_cancel() {
    let reports = Reports::default();
    let page = mount(form(&reports)).await;
    page.canvas.focus().unwrap();
    for (index, name) in ["Name", "Message"].into_iter().enumerate() {
        let id = page.editors()[index];
        page.press(id);
        let element = proxy();
        assert_eq!(element.get_attribute("aria-label").as_deref(), Some(name));
        assert!(near(bounds(&element), page.rect(id)), "{name} at rest");
        assert_eq!(element.tab_index(), -1);
        reports.borrow_mut().clear();

        composition(&element, "compositionstart", "");
        compose(&element, "に");
        assert_eq!(page.text(id), "に");
        assert!(page.composing(id));
        let [left, top, width, height] = bounds(&element);
        let [field_left, field_top, field_width, field_height] = page.rect(id);
        assert!(width < 3.0, "{name}: a caret, not a field: {width}");
        assert!(left > field_left && left < field_left + field_width);
        assert!(top >= field_top && top + height <= field_top + field_height + 1.0);
        compose(&element, "にほん");
        assert!(
            bounds(&element)[0] > left,
            "{name}: the proxy follows the caret"
        );
        assert!(reports.borrow().is_empty());
        commit(&element, "日本", "日本");
        assert_eq!(page.text(id), "日本");
        assert!(!page.composing(id));
        assert_eq!(*reports.borrow(), ["日本"]);
        assert!(near(bounds(&element), page.rect(id)));

        // Escape belongs to the input method, which then ends with nothing.
        composition(&element, "compositionstart", "");
        compose(&element, "日本ご");
        assert!(key(&element, "Escape", 229, true));
        commit(&element, "日本", "");
        assert_eq!(page.text(id), "日本");
        assert!(!page.composing(id));
        assert_eq!(
            reports.borrow().len(),
            1,
            "{name}: a cancel reports nothing"
        );
        assert_eq!(proxy(), element);
    }
}

#[wasm_bindgen_test]
async fn the_keys_of_an_input_method_are_not_the_editors() {
    let reports = Reports::default();
    let sent = Reports::default();
    let on_press = record(&sent);
    let page = mount(
        Mikui::new().child(Form::new(
            View::new()
                .child(
                    TextField::new("")
                        .accessible_name("Name")
                        .on_change(record(&reports)),
                )
                .child(
                    Button::new("Send")
                        .submit()
                        .on_press(move || on_press(String::new())),
                ),
        )),
    )
    .await;
    page.press(page.editors()[0]);
    let element = proxy();
    // The first key: `isComposing` is not yet set.
    assert!(key(&element, "a", 229, false));
    assert!(key(&element, "Backspace", 8, true));
    assert_eq!(page.text(page.editors()[0]), "");
    composition(&element, "compositionstart", "");
    commit(&element, "に", "に");
    // Safari confirms with an Enter that follows `compositionend`.
    assert!(key(&element, "Enter", 229, false));
    assert_eq!(page.text(page.editors()[0]), "に");
    assert!(sent.borrow().is_empty(), "no submit");
    assert_eq!(*reports.borrow(), ["に"]);
    // A real Enter still submits.
    assert!(!key(&element, "Enter", 13, false));
    assert_eq!(sent.borrow().len(), 1);
}

#[wasm_bindgen_test]
async fn a_combobox_composes_and_filters_at_the_end() {
    for popup in [false, true] {
        let reports = Reports::default();
        let selected = record(&reports);
        let page = mount(
            Mikui::new().child(
                Combobox::new("Language")
                    .item("Rust")
                    .item("日本語")
                    .on_select(move |index| selected(index.to_string()))
                    .appearance(ComboboxAppearance {
                        nova: true,
                        popup,
                        ..Default::default()
                    }),
            ),
        )
        .await;
        let id = page.editors()[0];
        page.canvas.focus().unwrap();
        let element = proxy();
        let open = |page: &Page| page.handle.debug_comboboxes().contains("\"open\":true");
        assert!(!open(&page));

        composition(&element, "compositionstart", "");
        assert!(!popup || open(&page), "a popup opens to show the text");
        compose(&element, "日");
        assert_eq!(page.text(id), "日");
        assert!(page.composing(id));
        let [left, _, width, _] = bounds(&element);
        assert!(width < 3.0, "popup {popup}: at the caret: {width}");
        compose(&element, "日日");
        assert!(bounds(&element)[0] > left, "popup {popup}");
        commit(&element, "日本", "日本");
        assert!(!page.composing(id));
        assert_eq!(page.text(id), "日本");
        assert_eq!(value(&element), "日本");
        assert!(open(&page), "the end filters");

        // A cancel goes back to the text at the start.
        composition(&element, "compositionstart", "");
        compose(&element, "日本語");
        commit(&element, "日本", "");
        assert_eq!(page.text(id), "日本", "popup: {popup}");
        assert!(reports.borrow().is_empty(), "composing selects nothing");
    }
}

#[wasm_bindgen_test]
async fn a_blur_or_a_press_elsewhere_keeps_what_is_shown() {
    let reports = Reports::default();
    let page = mount(form(&reports)).await;
    let [name, message] = page.editors()[..] else {
        panic!("two editors");
    };
    page.press(name);
    let element = proxy();
    composition(&element, "compositionstart", "");
    compose(&element, "に");
    element.blur().unwrap();
    assert!(!page.composing(name));
    assert_eq!(page.text(name), "に");
    assert_eq!(*reports.borrow(), ["に"]);
    assert_eq!(
        page.handle.inspect(|tree, _| tree.focused_text_field()),
        None,
        "focus left the canvas"
    );
    composition(&element, "compositionend", "に");
    assert_eq!(*reports.borrow(), ["に"]);

    page.press(name);
    let element = proxy();
    composition(&element, "compositionstart", "");
    compose(&element, "にほ");
    page.press(message);
    assert!(!page.composing(name));
    assert_eq!(page.text(name), "にほ");
    assert_eq!(page.text(message), "");
    assert_eq!(*reports.borrow(), ["に", "にほ"]);
    let next = proxy();
    assert_eq!(next.get_attribute("aria-label").as_deref(), Some("Message"));
    assert_eq!(value(&element), "にほ");
}

#[wasm_bindgen_test]
async fn a_program_confirms_cancels_and_writes_during_a_composition() {
    let reports = Reports::default();
    let page = mount(form(&reports)).await;
    let id = page.editors()[0];
    page.press(id);
    let element = proxy();

    composition(&element, "compositionstart", "");
    compose(&element, "に");
    page.handle.debug_edit_tree(|tree| {
        assert!(tree.confirm_text_composition(id));
    });
    assert_eq!(page.text(id), "に");
    assert_eq!(*reports.borrow(), ["に"]);
    assert_eq!(proxy(), element, "the field keeps focus");
    // What is left of that session is ignored.
    compose(&element, "にほ");
    assert_eq!(page.text(id), "に");
    assert_eq!(value(&element), "に");
    composition(&element, "compositionend", "にほ");
    assert_eq!(page.text(id), "に");

    composition(&element, "compositionstart", "");
    compose(&element, "にほ");
    page.handle.debug_edit_tree(|tree| {
        assert!(tree.cancel_text_composition(id));
    });
    assert_eq!(page.text(id), "に");
    assert_eq!(value(&element), "に");
    commit(&element, "にほん", "ほん");
    assert_eq!(page.text(id), "に");
    assert_eq!(value(&element), "に");
    assert_eq!(*reports.borrow(), ["に"]);

    // A program's write waits for the end, and the typed text wins.
    composition(&element, "compositionstart", "");
    compose(&element, "にほ");
    page.handle.debug_edit_tree(|tree| {
        tree.set_text_field_state(id, "program", 7, None, "", false);
    });
    assert_eq!(page.text(id), "にほ");
    assert_eq!(value(&element), "にほ");
    commit(&element, "にほ", "ほ");
    assert_eq!(page.text(id), "にほ");
    assert_eq!(*reports.borrow(), ["に", "にほ"]);
}

#[wasm_bindgen_test]
async fn a_tools_write_during_a_composition_is_held() {
    let reports = Reports::default();
    let page = mount(form(&reports)).await;
    page.canvas.focus().unwrap();
    for (index, id) in page.editors().into_iter().enumerate() {
        page.press(id);
        let element = proxy();
        reports.borrow_mut().clear();
        let write = |text: &str, shown: &str| {
            set(&element, text, text.len());
            input(&element, false);
            assert_eq!(page.text(id), shown, "editor {index}");
            assert_eq!(value(&element), shown, "editor {index}");
            assert_eq!(caret(&element) as usize, shown.encode_utf16().count());
            assert!(page.composing(id));
        };

        // Typed text wins over the held write, also when nothing follows it.
        composition(&element, "compositionstart", "");
        compose(&element, "に");
        write("tool", "に");
        compose(&element, "にほ");
        write("tool", "にほ");
        assert!(reports.borrow().is_empty());
        composition(&element, "compositionend", "にほ");
        assert_eq!(page.text(id), "にほ");
        assert_eq!(*reports.borrow(), ["にほ"]);

        // After a cancel the held write shows, and is reported once.
        composition(&element, "compositionstart", "");
        compose(&element, "にほん");
        write("tool", "にほん");
        commit(&element, "にほ", "");
        assert_eq!(page.text(id), "tool");
        assert_eq!(value(&element), "tool");
        assert_eq!(*reports.borrow(), ["にほ", "tool"]);

        // Safari's last events of a composition are not `composing`.
        composition(&element, "compositionstart", "");
        compose(&element, "toolに");
        set(&element, "tool日", 5);
        script(
            // Chrome empties a type that only Safari sends.
            "const event = new InputEvent('input', {bubbles: true});
             Object.defineProperty(event, 'inputType', {value: 'insertFromComposition'});
             el.dispatchEvent(event)",
            &element,
            &JsValue::NULL,
            &JsValue::NULL,
        );
        assert_eq!(page.text(id), "tool日");
        composition(&element, "compositionend", "日");
        assert_eq!(*reports.borrow(), ["にほ", "tool", "tool日"]);
    }
}

#[wasm_bindgen_test]
async fn a_tools_write_leaves_a_composing_popup_its_text() {
    let page = mount(
        Mikui::new().child(
            Combobox::new("Language")
                .item("Rust")
                .item("日本語")
                .value(0)
                .appearance(ComboboxAppearance {
                    nova: true,
                    popup: true,
                    ..Default::default()
                }),
        ),
    )
    .await;
    let id = page.editors()[0];
    page.canvas.focus().unwrap();
    let element = proxy();
    set(&element, "Rust", 4);
    composition(&element, "compositionstart", "");
    compose(&element, "Rust日");
    assert_eq!(page.text(id), "日");
    set(&element, "tool", 4);
    input(&element, false);
    assert_eq!(page.text(id), "日");
    assert_eq!(value(&element), "Rust日", "the element keeps its own text");
    compose(&element, "Rust日本");
    composition(&element, "compositionend", "日本");
    assert_eq!(page.text(id), "日本");
}

#[wasm_bindgen_test]
async fn a_tool_writes_the_value_and_the_selection() {
    let reports = Reports::default();
    let page = mount(
        Mikui::new()
            .child(
                TextField::new("")
                    .accessible_name("Name")
                    .on_change(record(&reports)),
            )
            .child(
                TextField::new("kept")
                    .accessible_name("Off")
                    .disabled(true)
                    .on_change(record(&reports)),
            )
            .child(
                TextField::new("kept")
                    .accessible_name("Fixed")
                    .class("readonly")
                    .on_change(record(&reports)),
            )
            .child(
                InputOtp::new(4)
                    .pattern(InputOtpPattern::Digits)
                    .accessible_name("Code")
                    .on_change({
                        let record = record(&reports);
                        move |value| record(value.to_owned())
                    }),
            )
            .child(
                TextField::new("")
                    .accessible_name("Secret")
                    .kind(TextFieldKind::Password),
            ),
    )
    .await;
    let element = |name: &str| -> Element {
        page.host
            .query_selector(&format!(
                "[data-mikui-canvas-text-input][aria-label='{name}']"
            ))
            .unwrap()
            .unwrap_or_else(|| panic!("a proxy named {name}"))
    };
    let editors = page.editors();
    // Without any press: the tool finds the element by its name.
    let name = element("Name");
    set(&name, "Ada", 3);
    input(&name, false);
    assert_eq!(page.text(editors[0]), "Ada");
    assert_eq!(*reports.borrow(), ["Ada"]);

    name.unchecked_ref::<HtmlElement>().focus().unwrap();
    assert_eq!(*proxy(), name);
    script(
        "el.setSelectionRange(1, 2); el.dispatchEvent(new Event('selectionchange'))",
        &name,
        &JsValue::NULL,
        &JsValue::NULL,
    );
    let selection = page
        .handle
        .inspect(|tree, _| match &tree.get(editors[0]).unwrap().kind {
            NodeKind::TextField(field) => (field.caret, field.anchor),
            _ => unreachable!(),
        });
    assert_eq!(selection, (2, Some(1)));
    assert_eq!(reports.borrow().len(), 1, "a selection is no change");

    // A press focuses the canvas; the editor's proxy takes focus back.
    page.canvas.focus().unwrap();
    assert_eq!(*proxy(), name);
    let undo = script(
        "const event = new InputEvent('beforeinput',
            {inputType: 'historyUndo', bubbles: true, cancelable: true});
         el.dispatchEvent(event);
         return event.defaultPrevented",
        &name,
        &JsValue::NULL,
        &JsValue::NULL,
    );
    assert_eq!(undo.as_bool(), Some(true), "no undo behind the tree's back");

    // A dead key in the middle leaves the caret after what it typed.
    set(&name, "Aéda", 2);
    input(&name, false);
    assert_eq!(page.text(editors[0]), "Aéda");
    assert_eq!(caret(&name), 2);
    assert_eq!(*reports.borrow(), ["Ada", "Aéda"]);
    reports.borrow_mut().clear();

    for (index, label) in [(1, "Off"), (2, "Fixed")] {
        let refused = element(label);
        set(&refused, "changed", 7);
        input(&refused, false);
        assert_eq!(page.text(editors[index]), "kept");
        assert_eq!(value(&refused), "kept");
    }
    assert!(element("Off").has_attribute("disabled"));
    assert!(element("Fixed").has_attribute("readonly"));
    assert!(reports.borrow().is_empty());

    let code = element("Code");
    set(&code, "ab", 2);
    input(&code, false);
    assert_eq!(value(&code), "", "the field's filter");
    set(&code, "123456", 6);
    input(&code, false);
    assert_eq!(value(&code), "1234", "the field's limit");
    assert_eq!(*reports.borrow(), ["1234"]);

    let secret = element("Secret");
    assert_eq!(secret.get_attribute("type").as_deref(), Some("password"));
    set(&secret, "hunter2", 7);
    input(&secret, false);
    assert_eq!(page.text(editors[4]), "hunter2");
    assert_eq!(value(&secret), "hunter2");
    assert!(!page.host.inner_html().contains("hunter2"));
}

/// As on the desktop: a selection that a tool makes takes whole clusters.
#[wasm_bindgen_test]
async fn a_tools_selection_inside_a_cluster_takes_the_whole_of_it() {
    let page = mount(Mikui::new().child(TextField::new("e\u{301}x"))).await;
    let editor = page.editors()[0];
    let element = page
        .host
        .query_selector("[data-mikui-canvas-text-input]")
        .unwrap()
        .expect("a proxy");
    let select = |start: u32, end: u32| {
        script(
            "el.setSelectionRange(a, b); el.dispatchEvent(new Event('selectionchange'))",
            &element,
            &start.into(),
            &end.into(),
        );
        let tree = page
            .handle
            .inspect(|tree, _| match &tree.get(editor).unwrap().kind {
                NodeKind::TextField(field) => (field.caret, field.anchor),
                _ => unreachable!(),
            });
        let shown = script(
            "return [el.selectionStart, el.selectionEnd].join()",
            &element,
            &JsValue::NULL,
            &JsValue::NULL,
        );
        (tree, shown.as_string().unwrap())
    };
    // In bytes in the tree, in UTF-16 in the element.
    assert_eq!(select(1, 2), ((3, Some(0)), "0,2".to_owned()));
    assert_eq!(select(0, 0), ((0, None), "0,0".to_owned()));
    // The tree has the caret there already, and the element is put back.
    assert_eq!(select(1, 1), ((0, None), "0,0".to_owned()));
}

/// A tool may name an offset inside a surrogate pair: a selection takes the
/// whole character, and a caret goes to its start.
#[wasm_bindgen_test]
async fn a_tools_selection_inside_a_surrogate_pair_takes_the_whole_character() {
    let core = Mikui::new()
        .child(TextField::new("a\u{1F600}b"))
        .child(Textarea::new("x\r\n\u{1F600}y"));
    let page = mount(core).await;
    let editors = page.editors();
    let proxies = page
        .host
        .query_selector_all("[data-mikui-canvas-text-input]")
        .unwrap();
    // The bytes of the emoji in the tree and its UTF-16 units in the element.
    for (index, bytes, units) in [(0, (1, 5), (1, 3)), (1, (3, 7), (2, 4))] {
        let element: Element = proxies.item(index).unwrap().dyn_into().unwrap();
        let select = |start: u32, end: u32, direction: &str| {
            script(
                "el.setSelectionRange(a[0], a[1], b);
                 el.dispatchEvent(new Event('selectionchange'))",
                &element,
                &js_sys::Array::of2(&start.into(), &end.into()),
                &direction.into(),
            );
            let tree = page.handle.inspect(|tree, _| {
                match &tree.get(editors[index as usize]).unwrap().kind {
                    NodeKind::TextField(field) => (field.caret, field.anchor),
                    NodeKind::Custom { props, .. } => (
                        props["caret"].as_u64().unwrap() as usize,
                        props["anchor"].as_u64().map(|at| at as usize),
                    ),
                    _ => unreachable!(),
                }
            });
            let shown = script(
                "return [el.selectionStart, el.selectionEnd].join()",
                &element,
                &JsValue::NULL,
                &JsValue::NULL,
            );
            (tree, shown.as_string().unwrap())
        };
        let whole = format!("{},{}", units.0, units.1);
        let inside = units.0 + 1;
        // Each end alone inside the pair, and one unit over both halves.
        for (start, end) in [(units.0, inside), (inside, units.1)] {
            assert_eq!(
                select(start, end, "forward"),
                ((bytes.1, Some(bytes.0)), whole.clone()),
                "{index}: {start}..{end}"
            );
            assert_eq!(
                select(start, end, "backward"),
                ((bytes.0, Some(bytes.1)), whole.clone()),
                "{index}: {start}..{end} backward"
            );
        }
        assert_eq!(
            select(inside, inside, "forward"),
            ((bytes.0, None), format!("{0},{0}", units.0)),
            "{index}: a caret"
        );
    }
}

#[wasm_bindgen_test]
async fn the_focused_editor_is_the_one_textbox_and_tab_goes_through() {
    let reports = Reports::default();
    let page = mount(form(&reports)).await;
    let outside: HtmlElement = document()
        .create_element("button")
        .unwrap()
        .dyn_into()
        .unwrap();
    document().body().unwrap().append_child(&outside).unwrap();
    let sentinel = |which: &str| -> HtmlElement {
        page.host
            .query_selector(&format!("[data-mikui-focus-sentinel='{which}']"))
            .unwrap()
            .unwrap()
            .dyn_into()
            .unwrap()
    };
    let stops = || {
        [
            sentinel("before").tab_index(),
            page.canvas.tab_index(),
            sentinel("after").tab_index(),
        ]
    };

    // Tab into the canvas, from either side.
    sentinel("before").focus().unwrap();
    let name = proxy();
    assert_eq!(name.get_attribute("aria-label").as_deref(), Some("Name"));
    assert!(!page.canvas.has_attribute("role"), "one textbox");
    assert_eq!(stops(), [-1, -1, -1]);

    // Through: a key on the canvas itself still works.
    assert!(!key(&page.canvas, "Tab", 9, false));
    let message = proxy();
    assert_eq!(
        message.get_attribute("aria-label").as_deref(),
        Some("Message")
    );
    assert!(!page.canvas.has_attribute("role"));
    assert!(!key(&message, "Tab", 9, false));
    assert_eq!(
        document().active_element().as_ref(),
        Some(page.canvas.as_ref()),
        "a button has no proxy"
    );
    // Out at the end: the browser moves, past stops that are all closed.
    assert!(key(&page.canvas, "Tab", 9, false));
    assert_eq!(sentinel("after").tab_index(), -1);
    outside.focus().unwrap();
    assert_eq!(stops(), [0, 0, 0]);
    assert_eq!(
        page.handle.inspect(|tree, _| tree.focused_text_field()),
        None
    );

    // And back from behind, then out at the start.
    sentinel("after").focus().unwrap();
    assert_eq!(
        document().active_element().as_ref(),
        Some(page.canvas.as_ref()),
        "the last control is a button"
    );
    let back = js_sys::Function::new_with_args(
        "el",
        "return el.dispatchEvent(new KeyboardEvent('keydown',
            {key: 'Tab', shiftKey: true, bubbles: true, cancelable: true}))",
    );
    back.call1(&JsValue::UNDEFINED, &page.canvas).unwrap();
    assert_eq!(proxy(), message);
    back.call1(&JsValue::UNDEFINED, &message).unwrap();
    assert_eq!(proxy(), name);
    assert!(back
        .call1(&JsValue::UNDEFINED, &name)
        .unwrap()
        .as_bool()
        .unwrap());
    assert_eq!(stops(), [-1, -1, -1], "nothing bounces the focus back");

    // Escape leaves the field, not the canvas.
    key(&name, "Escape", 27, false);
    assert_eq!(
        document().active_element().as_ref(),
        Some(page.canvas.as_ref())
    );
    assert_eq!(
        page.handle.inspect(|tree, _| tree.focused_text_field()),
        None
    );
    outside.remove();
}

#[wasm_bindgen_test]
async fn a_popup_with_a_selected_value_is_not_rewritten_at_the_start() {
    for select_all in [true, false] {
        let page = mount(
            Mikui::new().child(
                Combobox::new("Language")
                    .item("Rust")
                    .item("日本語")
                    .value(0)
                    .appearance(ComboboxAppearance {
                        nova: true,
                        popup: true,
                        ..Default::default()
                    }),
            ),
        )
        .await;
        let id = page.editors()[0];
        page.canvas.focus().unwrap();
        let element = proxy();
        assert_eq!(value(&element), "Rust");
        let from = if select_all { 0 } else { 4 };
        script(
            "el.setSelectionRange(a, 4); el.dispatchEvent(new Event('selectionchange'))",
            &element,
            &from.into(),
            &JsValue::NULL,
        );
        composition(&element, "compositionstart", "");
        assert_eq!(value(&element), "Rust", "the composition is the browser's");
        let typed = if select_all { "日" } else { "Rust日" };
        compose(&element, typed);
        assert_eq!(page.text(id), "日", "selected: {select_all}");
        composition(&element, "compositionend", "日");
        assert_eq!(page.text(id), "日");
        assert_eq!(value(&element), "日");
    }
}

#[wasm_bindgen_test]
async fn a_field_disabled_while_focused_gives_focus_to_the_canvas() {
    let reports = Reports::default();
    let page = mount(form(&reports)).await;
    let id = page.editors()[0];
    page.press(id);
    let element = proxy();
    page.handle.debug_edit_tree(|tree| {
        tree.set_text_field_presentation(id, "", true);
    });
    assert!(element.has_attribute("disabled"));
    assert_eq!(
        document().active_element().as_ref(),
        Some(page.canvas.as_ref())
    );
    element.blur().unwrap();
    page.canvas.blur().unwrap();
    assert_eq!(page.canvas.tab_index(), 0, "Tab reaches the canvas again");
    let sentinel = page
        .host
        .query_selector("[data-mikui-focus-sentinel='before']")
        .unwrap()
        .unwrap();
    assert_eq!(sentinel.unchecked_into::<HtmlElement>().tab_index(), 0);
}

#[wasm_bindgen_test]
async fn an_editor_hidden_while_composing_ends_its_composition() {
    let reports = Reports::default();
    let page = mount(form(&reports)).await;
    let id = page.editors()[0];
    page.press(id);
    let element = proxy();
    composition(&element, "compositionstart", "");
    compose(&element, "に");
    // A browser may end its session while the element leaves.
    let end = js_sys::Function::new_with_args(
        "el",
        "el.addEventListener('blur', () =>
            el.dispatchEvent(new CompositionEvent('compositionend', {data: 'に'})))",
    );
    end.call1(&JsValue::UNDEFINED, &element).unwrap();
    page.handle.debug_edit_tree(|tree| {
        tree.set_class(id, "hidden").unwrap();
    });
    assert!(!element.is_connected());
    assert!(!page.composing(id));
    assert_eq!(*reports.borrow(), ["に"]);
    assert_eq!(
        document().active_element().as_ref(),
        Some(page.canvas.as_ref())
    );
}

#[wasm_bindgen_test]
async fn a_field_around_a_textarea_names_and_marks_its_proxy() {
    let page = mount(
        Mikui::new().child(
            Field::new("Biography", Textarea::new(""))
                .required(true)
                .invalid(true),
        ),
    )
    .await;
    page.canvas.focus().unwrap();
    let element = proxy();
    assert_eq!(
        element.get_attribute("aria-label").as_deref(),
        Some("Biography")
    );
    assert!(element.has_attribute("required"));
    assert_eq!(
        element.get_attribute("aria-invalid").as_deref(),
        Some("true")
    );
}

#[wasm_bindgen_test]
async fn a_tools_write_of_the_composing_text_is_held_too() {
    let reports = Reports::default();
    let page = mount(form(&reports)).await;
    page.canvas.focus().unwrap();
    for (index, id) in page.editors().into_iter().enumerate() {
        page.press(id);
        let element = proxy();
        reports.borrow_mut().clear();
        let write = |text: &str| {
            set(&element, text, text.encode_utf16().count());
            input(&element, false);
        };

        composition(&element, "compositionstart", "");
        compose(&element, "に");
        write("に");
        assert!(reports.borrow().is_empty());
        commit(&element, "", "");
        assert_eq!(page.text(id), "に", "editor {index}");
        assert_eq!(value(&element), "に", "editor {index}");
        assert_eq!(*reports.borrow(), ["に"], "editor {index}");

        // The last write wins over an earlier held one.
        composition(&element, "compositionstart", "");
        compose(&element, "にほ");
        write("a");
        write("にほ");
        commit(&element, "に", "");
        assert_eq!(page.text(id), "にほ", "editor {index}");
        assert_eq!(*reports.borrow(), ["に", "にほ"], "editor {index}");
    }
}

async fn next_frame() {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        web_sys::window()
            .unwrap()
            .request_animation_frame(&resolve)
            .unwrap();
    });
    wasm_bindgen_futures::JsFuture::from(promise).await.unwrap();
}

/// Long enough for the browser to deliver its own events and draw a frame.
async fn settle() {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        web_sys::window()
            .unwrap()
            .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, 100)
            .unwrap();
    });
    wasm_bindgen_futures::JsFuture::from(promise).await.unwrap();
}

/// What a tool does, with the browser's own `selectionchange` to follow.
async fn select(element: &Element, from: u32, to: u32) {
    script(
        "el.setSelectionRange(a, b)",
        element,
        &from.into(),
        &to.into(),
    );
    settle().await;
}

fn selected(element: &Element) -> [u32; 2] {
    ["selectionStart", "selectionEnd"].map(|name| {
        js_sys::Reflect::get(element, &name.into())
            .unwrap()
            .as_f64()
            .unwrap() as u32
    })
}

impl Page {
    fn proxy_named(&self, name: &str) -> Element {
        self.host
            .query_selector(&format!(
                "[data-mikui-canvas-text-input][aria-label='{name}']"
            ))
            .unwrap()
            .unwrap_or_else(|| panic!("a proxy named {name}"))
    }

    fn selection(&self, id: NodeId) -> (usize, Option<usize>) {
        self.handle
            .inspect(|tree, _| match &tree.get(id).unwrap().kind {
                NodeKind::TextField(field) => (field.caret, field.anchor),
                NodeKind::Custom { props, .. } => (
                    props["caret"].as_u64().unwrap() as usize,
                    props["anchor"].as_u64().map(|at| at as usize),
                ),
                _ => unreachable!(),
            })
    }

    fn replace_selection(&self, id: NodeId, text: &str) {
        self.handle.debug_edit_tree(|tree| {
            edit_text(tree, id, TextAccess::ReplaceSelection(text)).unwrap();
        });
    }

    /// A program's caret and anchor for a textarea.
    fn place(&self, id: NodeId, caret: usize, anchor: Option<usize>) {
        self.handle.debug_edit_tree(|tree| {
            let NodeKind::Custom { props, .. } = &tree.get(id).unwrap().kind else {
                unreachable!()
            };
            let mut props = props.clone();
            props["caret"] = caret.into();
            props["anchor"] = anchor.into();
            tree.set_custom_props(id, &props);
        });
    }
}

#[wasm_bindgen_test]
async fn a_selection_in_a_textarea_with_other_line_breaks_reaches_the_tree() {
    for (raw, from, to) in [("a\r\nbc\r\nd", 3, 5), ("a\rbc\rd", 2, 4)] {
        let page = mount(Mikui::new().child(Textarea::new(raw).accessible_name("Notes"))).await;
        let id = page.editors()[0];
        page.press(id);
        let element = proxy();
        select(&element, 2, 4).await;
        assert_eq!(page.selection(id), (to, Some(from)), "{raw:?}");
        assert_eq!(page.text(id), raw, "a selection rewrites nothing");
        assert_eq!(selected(&element), [2, 4]);

        // The tree's selection in the element, and no event moves it on.
        page.place(id, from, Some(0));
        settle().await;
        assert_eq!(selected(&element), [0, 2], "{raw:?}");
        assert_eq!(page.selection(id), (from, Some(0)), "{raw:?}");
        // Also a caret between the two characters of one break.
        page.place(id, 2, None);
        settle().await;
        assert_eq!(page.selection(id), (2, None), "{raw:?}");
    }
}

#[wasm_bindgen_test]
async fn a_tool_selects_in_an_editor_without_focus() {
    let reports = Reports::default();
    let page = mount(
        Mikui::new()
            .child(
                TextField::new("hello")
                    .accessible_name("Name")
                    .on_change(record(&reports)),
            )
            .child(Textarea::new("a\r\nbc\r\nd").accessible_name("Notes"))
            .child(TextField::new("kept").accessible_name("Off").disabled(true)),
    )
    .await;
    let editors = page.editors();
    let (name, notes) = (page.proxy_named("Name"), page.proxy_named("Notes"));
    let focus = document().active_element();

    select(&name, 1, 3).await;
    assert_eq!(page.selection(editors[0]), (3, Some(1)));
    assert!(reports.borrow().is_empty(), "a selection is no change");
    page.replace_selection(editors[0], "X");
    assert_eq!(page.text(editors[0]), "hXlo");
    assert_eq!(value(&name), "hXlo");

    select(&notes, 2, 4).await;
    assert_eq!(page.selection(editors[1]), (5, Some(3)));
    page.replace_selection(editors[1], "X");
    assert_eq!(page.text(editors[1]), "a\r\nX\r\nd");
    assert_eq!(value(&notes), "a\nX\nd");
    assert_eq!(document().active_element(), focus, "focus stays");

    // A program's write keeps the caret it gave, also when a late event comes.
    page.handle.debug_edit_tree(|tree| {
        tree.set_text_field_state(editors[0], "program", 2, None, "", false);
    });
    script(
        "el.dispatchEvent(new Event('selectionchange'))",
        &name,
        &JsValue::NULL,
        &JsValue::NULL,
    );
    settle().await;
    assert_eq!(page.selection(editors[0]), (2, None));

    let off = page.proxy_named("Off");
    let kept = page.selection(editors[2]);
    select(&off, 1, 2).await;
    assert_eq!(page.selection(editors[2]), kept);
    assert_eq!(selected(&off), [4, 4], "the element shows the tree's again");
}

#[wasm_bindgen_test]
async fn a_hidden_code_that_composes_still_reports() {
    let reports = Reports::default();
    let changed = record(&reports);
    let page = mount(
        Mikui::new().child(
            InputOtp::new(4)
                .accessible_name("Code")
                .on_change(move |value| changed(value.to_owned())),
        ),
    )
    .await;
    let id = page.editors()[0];
    let element = page.proxy_named("Code");
    element.unchecked_ref::<HtmlElement>().focus().unwrap();
    // Until the focus ring has faded in, which draws frames of its own.
    for _ in 0..4 {
        settle().await;
    }
    composition(&element, "compositionstart", "");
    // Typing restarts the caret's blink: no frame of its own for half a second.
    compose(&element, "12");
    assert!(page.composing(id));
    page.handle.debug_edit_tree(|tree| {
        tree.set_class(id, "hidden").unwrap();
    });
    assert!(!element.is_connected());
    assert!(!page.composing(id));
    // In the next frame, long before the caret's blink would draw one.
    for _ in 0..2 {
        next_frame().await;
    }
    assert_eq!(
        (page.text(id), reports.borrow().clone()),
        ("12".to_owned(), vec!["12".to_owned()])
    );
}

#[wasm_bindgen_test]
async fn a_hidden_date_field_that_composes_still_updates_its_picker() {
    let reports = Reports::default();
    let page = mount(
        Mikui::new()
            .child(
                TextField::new("")
                    .accessible_name("Date")
                    .on_change(record(&reports)),
            )
            .child(Button::new("Pick").on_press(|| {})),
    )
    .await;
    let id = page.editors()[0];
    let button = page.handle.inspect(|tree, _| {
        tree.nodes()
            .find(|node| matches!(node.kind, NodeKind::Button(_)))
            .unwrap()
            .id
    });
    let layer = WebDatePickerLayer::new(&document(), Rc::default()).unwrap();
    let day = |day| CalendarDate::new(2026, 12, day).unwrap();
    let calendar = Calendar::new(day(1), CalendarRange::new(day(1), day(31)).unwrap());
    let picker = Rc::new(WebDatePicker::new(&layer, button, "Date", calendar).unwrap());
    let values = Reports::default();
    let update = record(&values);
    page.handle
        .attach_browser_date_picker(button, Some(id), picker, move |value| {
            update(value.unwrap_or_default())
        })
        .unwrap();
    page.press(id);
    let element = proxy();
    composition(&element, "compositionstart", "");
    compose(&element, "");
    // A tool's write is held, and shows when nothing was composed.
    set(&element, "2030", 4);
    input(&element, false);
    settle().await;
    values.borrow_mut().clear();
    page.handle.debug_edit_tree(|tree| {
        tree.set_class(id, "hidden").unwrap();
    });
    assert_eq!(*reports.borrow(), ["2030"]);
    settle().await;
    assert_eq!(*values.borrow(), ["2030"]);
}

/// A clipboard of the test's own, which records what is asked of it, until dropped.
struct Clipboard(js_sys::Array);

impl Clipboard {
    fn new() -> Self {
        let asked = js_sys::Array::new();
        script(
            "Object.defineProperty(navigator, 'clipboard', {configurable: true, value: {
                writeText: text => { el.push(text); return Promise.resolve(); },
                readText: () => { el.push('read'); return Promise.resolve('bye'); },
            }})",
            &asked,
            &JsValue::NULL,
            &JsValue::NULL,
        );
        Self(asked)
    }

    fn asked(&self) -> Vec<String> {
        self.0.iter().filter_map(|text| text.as_string()).collect()
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        script(
            "delete navigator.clipboard",
            &JsValue::NULL,
            &JsValue::NULL,
            &JsValue::NULL,
        );
    }
}

#[wasm_bindgen_test]
async fn cut_and_paste_leave_a_read_only_editor_and_the_clipboard_alone() {
    let page = mount(
        Mikui::new()
            .child(
                TextField::new("secret")
                    .accessible_name("Name")
                    .class("readonly"),
            )
            .child(
                Textarea::new("secret")
                    .accessible_name("Message")
                    .class("readonly"),
            )
            .child(TextField::new("secret").accessible_name("Late")),
    )
    .await;
    let clipboard = Clipboard::new();
    let editors = page.editors();
    let shortcut = |element: &Element, key: &str| {
        script(
            "el.dispatchEvent(new KeyboardEvent('keydown',
                {key: a, ctrlKey: true, bubbles: true, cancelable: true}))",
            element,
            &key.into(),
            &JsValue::NULL,
        );
    };
    for (name, &id) in ["Name", "Message"].into_iter().zip(&editors) {
        page.press(id);
        let element = page.proxy_named(name);
        assert_eq!(*proxy(), element);
        select(&element, 0, 6).await;
        let before = clipboard.asked().len();
        shortcut(&element, "x");
        shortcut(&element, "v");
        settle().await;
        assert_eq!(clipboard.asked()[before..], [""; 0], "{name}");
        assert_eq!(page.text(id), "secret", "{name}");
        // Copy still works.
        shortcut(&element, "c");
        settle().await;
        assert_eq!(clipboard.asked()[before..], ["secret"], "{name}");
    }

    // Made read-only while the clipboard is written: the text stays.
    let late = editors[2];
    page.press(late);
    let element = page.proxy_named("Late");
    select(&element, 0, 6).await;
    let before = clipboard.asked().len();
    shortcut(&element, "x");
    assert_eq!(clipboard.asked()[before..], ["secret"]);
    page.handle.debug_edit_tree(|tree| {
        tree.set_class(late, "readonly").unwrap();
    });
    settle().await;
    assert_eq!(page.text(late), "secret");
}

/// A filled Button writes on its own ground, where the page's text colour
/// would not be read.
#[wasm_bindgen_test]
async fn a_chosen_date_takes_the_colours_of_its_button() {
    use mikui_style::element::{Foreground, HoverForeground, Paint};
    let page =
        mount(Mikui::new().child(Button::new("Pick a date").placeholder(true).on_press(|| {})))
            .await;
    let button = page.handle.inspect(|tree, _| {
        tree.nodes()
            .find(|node| matches!(node.kind, NodeKind::Button(_)))
            .unwrap()
            .id
    });
    let tones = || {
        page.handle.inspect(|tree, _| {
            (
                tree.presentation::<Foreground>(button).map(|tone| tone.0),
                tree.presentation::<HoverForeground>(button)
                    .map(|tone| tone.0),
            )
        })
    };
    let muted = Some(Paint::MutedForeground);
    let write = page.handle.date_picker_binding(button, None, None);
    assert_eq!(tones(), (muted, muted));
    write(Some("1 December"), None);
    assert_eq!(tones(), (None, None));
    write(Some("Pick a date"), None);
    assert_eq!(tones(), (muted, muted));
}
