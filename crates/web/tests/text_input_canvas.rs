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
use mikui_graphics::{WgpuRendererRegistry, WgpuTheme};
use mikui_runtime::{AppTree, NodeId, NodeKind, TextFieldKind};
use mikui_web::canvas::CanvasHandle;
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
        let [left, top, width, height] = self.rect(id);
        script(
            "for (const type of ['pointerdown', 'pointerup']) {
                el.dispatchEvent(new PointerEvent(type, {clientX: a, clientY: b,
                    pointerId: 1, pointerType: 'mouse', isPrimary: true, button: 0}));
             }",
            &self.canvas,
            &(left + width / 2.0).into(),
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
            "el.dispatchEvent(new InputEvent('input',
                {inputType: 'insertFromComposition', bubbles: true}))",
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
