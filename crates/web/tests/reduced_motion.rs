#![cfg(target_arch = "wasm32")]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use mikui_core::animation::set_reduced_motion;
use mikui_core::components::{
    Checkbox, Mikui, SegmentedSelect, Select, Table, TableCell, TableRow, Tabs, Text, TextField,
    Textarea,
};
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_test::*;
use web_sys::{
    Document, Element, Event, HtmlButtonElement, HtmlElement, HtmlIFrameElement, HtmlInputElement,
    Node,
};

wasm_bindgen_test_configure!(run_in_browser);

fn computed(element: &Element, property: &str) -> String {
    element
        .owner_document()
        .unwrap()
        .default_view()
        .unwrap()
        .get_computed_style(element)
        .unwrap()
        .unwrap()
        .get_property_value(property)
        .unwrap()
}

fn transition_count(element: &Element) -> u32 {
    let get_animations: js_sys::Function =
        js_sys::Reflect::get(element, &JsValue::from_str("getAnimations"))
            .unwrap()
            .dyn_into()
            .unwrap();
    js_sys::Array::from(&get_animations.call0(element).unwrap()).length()
}

/// The colours a Table row transitions, as the measured reference does.
const ROW_COLORS: &str = "color, background-color, border-color, outline-color, \
    text-decoration-color, fill, stroke, --tw-gradient-from, --tw-gradient-via, --tw-gradient-to";

#[wasm_bindgen_test]
fn shared_preference_cancels_running_transitions_on_a_mounted_control() {
    assert_shared_preference_controls_transitions(&document());
}

#[wasm_bindgen_test]
fn shared_preference_cancels_running_transitions_in_a_same_origin_iframe() {
    let iframe = mount_iframe();
    let iframe_doc = iframe.content_document().unwrap();

    assert_shared_preference_controls_transitions(&iframe_doc);

    iframe.remove();
}

#[wasm_bindgen_test]
fn shared_preference_cancels_checkbox_focus_transition() {
    let doc = &document();
    let media = doc
        .default_view()
        .unwrap()
        .match_media("(prefers-reduced-motion: reduce)")
        .unwrap()
        .unwrap();
    let system_reduced = media.matches();
    let style = doc.create_element("style").unwrap();
    style.set_text_content(Some(mikui_web::DEFAULT_COMPONENT_CSS));
    doc.head().unwrap().append_child(&style).unwrap();
    // The shared preference applies only within a rendered Mikui root.
    let host = doc.create_element("input").unwrap();
    host.set_class_name("checkbox");
    host.set_attribute("type", "checkbox").unwrap();
    doc.body().unwrap().append_child(&host).unwrap();
    let (tree, _) = Mikui::new().child(Checkbox::new()).into_parts();
    let owner = Rc::new(RefCell::new(tree));
    let wrapper = render_tree(
        &owner.borrow(),
        doc,
        &WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )
    .unwrap();
    doc.body().unwrap().append_child(&wrapper).unwrap();
    let checkbox = wrapper.query_selector("input.checkbox").unwrap().unwrap();
    let input = checkbox.unchecked_ref::<HtmlInputElement>();

    set_reduced_motion(true);
    let idle = computed(&checkbox, "box-shadow");
    input.focus().unwrap();
    assert!(checkbox.matches(":focus-visible").unwrap());
    let focused = computed(&checkbox, "box-shadow");
    assert_ne!(focused, idle, "the production focus recipe must fire");
    assert_eq!(computed(&checkbox, "transition-property"), "none");
    assert_eq!(transition_count(&checkbox), 0);
    input.blur().unwrap();
    assert_eq!(computed(&checkbox, "box-shadow"), idle);

    set_reduced_motion(false);
    assert_eq!(computed(&checkbox, "transition-property"), "box-shadow");
    assert_eq!(computed(&checkbox, "transition-duration"), "0.15s");
    input.focus().unwrap();
    assert!(checkbox.matches(":focus-visible").unwrap());
    assert_ne!(computed(&checkbox, "box-shadow"), focused);
    assert_eq!(
        transition_count(&checkbox),
        1,
        "focus transition is in progress"
    );

    set_reduced_motion(true);
    assert_eq!(computed(&checkbox, "transition-property"), "none");
    assert_eq!(computed(&checkbox, "box-shadow"), focused);
    assert_eq!(
        transition_count(&checkbox),
        0,
        "running focus transition was cancelled"
    );
    assert_eq!(computed(&host, "transition-property"), "box-shadow");
    assert_eq!(media.matches(), system_reduced);
    // There is no system-media binding: the explicit shared preference is
    // authoritative under both system settings (also exercised in Chrome).
    input.blur().unwrap();
    assert_eq!(computed(&checkbox, "box-shadow"), idle);
    assert_eq!(transition_count(&checkbox), 0);
    set_reduced_motion(false);
    input.focus().unwrap();
    assert_eq!(transition_count(&checkbox), 1, "motion is restored");
    wrapper.remove();
    host.remove();
    style.remove();
}

#[wasm_bindgen_test]
fn reduced_motion_cancels_textarea_tabs_and_select_transitions() {
    let doc = document();
    let style = doc.create_element("style").unwrap();
    style.set_text_content(Some(mikui_web::DEFAULT_COMPONENT_CSS));
    doc.head().unwrap().append_child(&style).unwrap();
    let body = doc.body().unwrap();
    let host = doc.create_element("textarea").unwrap();
    host.set_class_name("textarea");
    body.append_child(&host).unwrap();

    let (tree, _) = Mikui::new()
        .child(Textarea::new("Example"))
        .child(
            Tabs::new()
                .tab("First", Text::new("First panel"))
                .tab("Second", Text::new("Second panel")),
        )
        .child(Select::native("Choice").option("First").option("Second"))
        .into_parts();
    let owner = Rc::new(RefCell::new(tree));
    let wrapper = render_tree(
        &owner.borrow(),
        &doc,
        &WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )
    .unwrap();
    body.append_child(&wrapper).unwrap();

    let controls = ["textarea.textarea", "button.tabs-trigger", "select.select"]
        .map(|selector| wrapper.query_selector(selector).unwrap().unwrap());
    set_reduced_motion(true);
    for control in &controls {
        assert_eq!(computed(control, "transition-property"), "none");
        let style = control.unchecked_ref::<HtmlElement>().style();
        style.set_property("color", "black").unwrap();
        assert_eq!(computed(control, "color"), "rgb(0, 0, 0)");
    }
    let host_properties = computed(&host, "transition-property");
    assert_eq!(host_properties, "color, border-color, box-shadow, opacity");

    set_reduced_motion(false);
    for control in &controls {
        // The Tabs trigger moves every property, as the reference does.
        let moved = computed(control, "transition-property");
        match control.tag_name().as_str() {
            "BUTTON" => assert_eq!(moved, "all"),
            _ => assert!(moved.contains("color")),
        }
        let style = control.unchecked_ref::<HtmlElement>().style();
        style.set_property("color", "white").unwrap();
        assert_eq!(transition_count(control), 1);
    }

    set_reduced_motion(true);
    for control in &controls {
        assert_eq!(computed(control, "color"), "rgb(255, 255, 255)");
        assert_eq!(transition_count(control), 0);
    }
    assert_eq!(computed(&host, "transition-property"), host_properties);
    set_reduced_motion(false);
    wrapper.remove();
    host.remove();
    style.remove();
}

fn mount_iframe() -> HtmlIFrameElement {
    let doc = document();
    mount_iframe_in(&doc, &doc.body().unwrap())
}

fn mount_iframe_in(doc: &Document, parent: &Node) -> HtmlIFrameElement {
    // The document may belong to a different JavaScript realm.
    let iframe = doc
        .create_element("iframe")
        .unwrap()
        .unchecked_into::<HtmlIFrameElement>();
    parent.append_child(&iframe).unwrap();
    iframe
}

#[wasm_bindgen_test]
async fn table_renders_with_controls_and_cancels_row_transitions_in_a_same_origin_iframe() {
    let iframe = mount_iframe();
    let doc = iframe.content_document().unwrap();
    let style = doc.create_element("style").unwrap();
    style.set_text_content(Some(mikui_web::DEFAULT_COMPONENT_CSS));
    doc.head().unwrap().append_child(&style).unwrap();
    let (tree, _) = Mikui::new()
        .child(SegmentedSelect::new().option("First").option("Second"))
        .child(
            Table::new().row(
                TableRow::new()
                    .cell(TableCell::text("Visible").class("w-20 max-w-20"))
                    .cell(TableCell::text("Hidden").class("hidden")),
            ),
        )
        .child(TextField::new("Example"))
        .into_parts();
    let owner = Rc::new(RefCell::new(tree));
    let wrapper = render_tree(
        &owner.borrow(),
        &doc,
        &WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )
    .expect("render mixed Table and controls in the iframe");
    doc.body().unwrap().append_child(&wrapper).unwrap();

    let find = |selector| wrapper.query_selector(selector).unwrap().unwrap();
    assert_eq!(
        find("table > colgroup > col")
            .get_attribute("style")
            .as_deref(),
        Some("width: 80px;")
    );
    assert_eq!(computed(&find("td.hidden"), "display"), "none");
    let row = find("tr.table-row");
    let row_style = row.unchecked_ref::<HtmlElement>().style();

    set_reduced_motion(true);
    // Change the property that :hover changes without relying on pointer position.
    row_style.set_property("background-color", "black").unwrap();
    assert_eq!(computed(&row, "background-color"), "rgb(0, 0, 0)");
    set_reduced_motion(false);
    assert_eq!(computed(&row, "transition-property"), ROW_COLORS);
    assert_eq!(computed(&row, "transition-duration"), "0.15s");
    row_style.set_property("background-color", "white").unwrap();
    assert_eq!(transition_count(&row), 1);

    set_reduced_motion(true);
    assert_eq!(computed(&row, "transition-property"), "none");
    assert_eq!(computed(&row, "background-color"), "rgb(255, 255, 255)");
    assert_eq!(transition_count(&row), 0);
    assert_eq!(
        computed(&find(".segmented-select-option"), "transition-property"),
        "none"
    );
    assert_eq!(
        computed(&find("input.text-field"), "transition-property"),
        "none"
    );
    row_style.set_property("background-color", "black").unwrap();
    assert_eq!(computed(&row, "background-color"), "rgb(0, 0, 0)");
    assert_eq!(transition_count(&row), 0);

    set_reduced_motion(false);
    assert_eq!(computed(&row, "transition-property"), ROW_COLORS);
    row_style.set_property("background-color", "white").unwrap();
    assert_eq!(transition_count(&row), 1);

    // Allow the existing Table observer to see attachment and then removal.
    wait_for_layout().await;
    wrapper.remove();
    wait_for_layout().await;
    iframe.remove();
}

#[wasm_bindgen_test]
async fn table_uses_the_iframe_viewport_and_resize_events() {
    let host = web_sys::window().unwrap();
    let host_is_wide = host.inner_width().unwrap().as_f64().unwrap() >= 768.0;
    let iframe = mount_iframe();
    let set_frame_width = |wide| {
        iframe
            .set_attribute("width", if wide { "1000" } else { "400" })
            .unwrap();
    };
    let initial_frame_is_wide = !host_is_wide;
    set_frame_width(initial_frame_is_wide);
    let doc = iframe.content_document().unwrap();
    let frame = doc.default_view().unwrap();
    assert_eq!(
        frame.inner_width().unwrap().as_f64().unwrap() >= 768.0,
        initial_frame_is_wide
    );
    let (tree, _) = Mikui::new()
        .child(
            Table::new().row(
                TableRow::new()
                    .cell(TableCell::text("Always visible").class("w-20 max-w-20"))
                    .cell(TableCell::text("Visible below md").class("w-24 max-w-24 md:hidden")),
            ),
        )
        .into_parts();
    let owner = Rc::new(RefCell::new(tree));
    let wrapper = render_tree(
        &owner.borrow(),
        &doc,
        &WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )
    .unwrap();
    // Keep the Table's parent the same size across viewport changes.
    wrapper.set_attribute("style", "width: 300px").unwrap();
    doc.body().unwrap().append_child(&wrapper).unwrap();
    let find = |selector| wrapper.query_selector(selector).unwrap().unwrap();
    let columns = || find("table > colgroup");
    let responsive_cell = find("td:last-child");
    let assert_layout = |wide| {
        let cols = columns().children();
        assert_eq!(cols.length(), if wide { 1 } else { 2 });
        assert_eq!(
            cols.item(0).unwrap().get_attribute("style").as_deref(),
            Some("width: 80px;")
        );
        if !wide {
            assert_eq!(
                cols.item(1).unwrap().get_attribute("style").as_deref(),
                Some("width: 96px;")
            );
        }
        assert_eq!(responsive_cell.class_list().contains("hidden"), wide);
        assert_eq!(responsive_cell.has_attribute("hidden"), wide);
        assert!(responsive_cell.class_list().contains("md:hidden"));
        assert_eq!(
            computed(&responsive_cell, "display"),
            if wide { "none" } else { "table-cell" }
        );
    };
    assert_layout(initial_frame_is_wide);
    wait_for_layout().await;

    // A window resize rebuilds the column plan synchronously, before any
    // ResizeObserver notification can run.
    let initial_columns = columns();
    host.dispatch_event(&Event::new("resize").unwrap()).unwrap();
    assert_eq!(columns(), initial_columns);
    frame
        .dispatch_event(&Event::new("resize").unwrap())
        .unwrap();
    assert_ne!(columns(), initial_columns);
    assert_layout(initial_frame_is_wide);

    for frame_is_wide in [host_is_wide, initial_frame_is_wide] {
        set_frame_width(frame_is_wide);
        wait_for_layout().await;
        assert_layout(frame_is_wide);
    }

    wrapper.remove();
    wait_for_layout().await;
    iframe.remove();
}

async fn wait_for_layout() {
    let window = web_sys::window().unwrap();
    for _ in 0..2 {
        let frame = js_sys::Promise::new(&mut |resolve, _| {
            window.request_animation_frame(&resolve).unwrap();
        });
        wasm_bindgen_futures::JsFuture::from(frame).await.unwrap();
    }
}

#[wasm_bindgen_test]
fn text_field_events_sync_focus_value_and_selection_in_an_iframe() {
    let iframe = mount_iframe();
    let iframe_doc = iframe.content_document().unwrap();
    let (tree, _) = Mikui::new().child(TextField::new("Example")).into_parts();
    let field_id = tree.get(tree.root()).unwrap().children[0];
    let owner = Rc::new(RefCell::new(tree));
    let wrapper = render_tree(
        &owner.borrow(),
        &iframe_doc,
        &WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )
    .unwrap();
    iframe_doc.body().unwrap().append_child(&wrapper).unwrap();
    let input = wrapper
        .query_selector("input.text-field")
        .unwrap()
        .unwrap()
        .unchecked_into::<HtmlInputElement>();
    let assert_field = |value, caret, anchor| {
        let tree = owner.borrow();
        let mikui_runtime::NodeKind::TextField(field) = &tree.get(field_id).unwrap().kind else {
            panic!("expected a text field");
        };
        assert_eq!(field.value, value);
        assert_eq!((field.caret, field.anchor), (caret, anchor));
    };

    input.focus().unwrap();
    assert_eq!(owner.borrow().focused_text_field(), Some(field_id));
    input.set_value("a😀b");
    input
        .set_selection_range_with_direction(1, 3, "backward")
        .unwrap();
    input.dispatch_event(&Event::new("input").unwrap()).unwrap();
    assert_field("a😀b", 1, Some(5));

    for (event, position, caret) in [
        ("selectionchange", 3, 5),
        ("keyup", 4, 6),
        ("mouseup", 1, 1),
    ] {
        input.set_selection_range(position, position).unwrap();
        input.dispatch_event(&Event::new(event).unwrap()).unwrap();
        assert_field("a😀b", caret, None);
    }

    input.set_selection_range(0, 0).unwrap();
    input.blur().unwrap();
    assert_eq!(owner.borrow().focused_text_field(), None);
    assert_field("a😀b", 0, None);

    iframe.remove();
}

#[wasm_bindgen_test]
async fn detached_iframe_documents_can_be_collected() {
    let window = web_sys::window().unwrap();
    // Explicit collection is available when Chromium starts with --js-flags=--expose-gc.
    let Ok(gc) = js_sys::Reflect::get(&window, &JsValue::from_str("gc"))
        .unwrap()
        .dyn_into::<js_sys::Function>()
    else {
        console_log!("Skipping collection check because the browser did not expose gc()");
        return;
    };
    let (segmented_doc, button) = detached_iframe_refs(
        Mikui::new().child(SegmentedSelect::new().option("First").option("Second")),
        "button",
        1,
    );
    let (text_field_doc, input) =
        detached_iframe_refs(Mikui::new().child(TextField::new("Example")), "input", 1);
    let (table_doc, table) = detached_iframe_refs(
        Mikui::new().child(Table::new().row(TableRow::new().cell(TableCell::text("Example")))),
        "table",
        1,
    );
    let (nested_table_doc, nested_table) = detached_iframe_refs(
        Mikui::new().child(Table::new().row(TableRow::new().cell(TableCell::text("Nested")))),
        "table",
        2,
    );
    let outer_iframe = mount_iframe();
    let (shadow_table_doc, shadow_table) = {
        let doc = outer_iframe.content_document().unwrap();
        let outer_host = doc.create_element("div").unwrap();
        doc.body().unwrap().append_child(&outer_host).unwrap();
        let outer_root = attach_closed_shadow(&outer_host);
        let inner_host = doc.create_element("div").unwrap();
        outer_root.append_child(&inner_host).unwrap();
        let inner_root = attach_closed_shadow(&inner_host);
        let iframe = mount_iframe_in(&doc, &inner_root);
        assert!(iframe.is_connected());
        let refs = mounted_control_refs(
            Mikui::new().child(Table::new().row(TableRow::new().cell(TableCell::text("Shadow")))),
            "table",
            &iframe.content_document().unwrap(),
        );
        // This mutation is visible only in the outer shadow root. Remove the
        // inner host before the first ResizeObserver delivery.
        inner_host.remove();
        refs
    };

    for _ in 0..5 {
        // A later task releases the keep-alive from creating or dereferencing a WeakRef.
        let next_task = js_sys::Promise::new(&mut |resolve, _| {
            window
                .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, 0)
                .unwrap();
        });
        wasm_bindgen_futures::JsFuture::from(next_task)
            .await
            .unwrap();
        gc.call0(&window).unwrap();
        let all_collected = [
            segmented_doc.deref().is_none(),
            button.deref().is_none(),
            text_field_doc.deref().is_none(),
            input.deref().is_none(),
            table_doc.deref().is_none(),
            table.deref().is_none(),
            nested_table_doc.deref().is_none(),
            nested_table.deref().is_none(),
            shadow_table_doc.deref().is_none(),
            shadow_table.deref().is_none(),
        ];
        if all_collected.into_iter().all(|collected| collected) {
            break;
        }
    }

    // Keep the outer iframe mounted through collection so its removal cannot
    // trigger cleanup through the top-level document observer.
    outer_iframe.remove();
    assert!(
        segmented_doc.deref().is_none() && button.deref().is_none(),
        "segmented select or its iframe document is still reachable"
    );
    assert!(
        text_field_doc.deref().is_none() && input.deref().is_none(),
        "text field or its iframe document is still reachable"
    );
    assert!(
        table_doc.deref().is_none() && table.deref().is_none(),
        "table or its iframe document is still reachable"
    );
    assert!(
        nested_table_doc.deref().is_none() && nested_table.deref().is_none(),
        "nested table or its iframe document is still reachable after removing the outer iframe"
    );
    assert!(
        shadow_table_doc.deref().is_none() && shadow_table.deref().is_none(),
        "table or its iframe document is still reachable after removing the inner shadow host"
    );
}

fn attach_closed_shadow(host: &Element) -> Node {
    let options = js_sys::Object::new();
    js_sys::Reflect::set(&options, &"mode".into(), &"closed".into()).unwrap();
    let attach = js_sys::Reflect::get(host, &"attachShadow".into())
        .unwrap()
        .dyn_into::<js_sys::Function>()
        .unwrap();
    // attachShadow returns a ShadowRoot, which extends Node in every realm.
    attach.call1(host, &options).unwrap().unchecked_into()
}

fn detached_iframe_refs(
    app: Mikui,
    selector: &str,
    iframe_depth: usize,
) -> (js_sys::WeakRef<Document>, js_sys::WeakRef<Element>) {
    let outer_iframe = mount_iframe();
    let mut doc = outer_iframe.content_document().unwrap();
    for _ in 1..iframe_depth {
        doc = mount_iframe_in(&doc, &doc.body().unwrap())
            .content_document()
            .unwrap();
    }
    let refs = mounted_control_refs(app, selector, &doc);
    // Remove the outer iframe in the same task as mounting, before ResizeObserver can run.
    outer_iframe.remove();
    refs
}

fn mounted_control_refs(
    app: Mikui,
    selector: &str,
    doc: &Document,
) -> (js_sys::WeakRef<Document>, js_sys::WeakRef<Element>) {
    let (tree, _) = app.into_parts();
    let owner = Rc::new(RefCell::new(tree));
    let wrapper = render_tree(
        &owner.borrow(),
        doc,
        &WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )
    .unwrap();
    doc.body().unwrap().append_child(&wrapper).unwrap();
    let doc_ref = js_sys::WeakRef::new(doc);
    let control_ref = js_sys::WeakRef::new(&wrapper.query_selector(selector).unwrap().unwrap());
    (doc_ref, control_ref)
}

fn assert_shared_preference_controls_transitions(doc: &Document) {
    set_reduced_motion(true);
    let style = doc.create_element("style").unwrap();
    style.set_text_content(Some(mikui_web::DEFAULT_COMPONENT_CSS));
    doc.head().unwrap().append_child(&style).unwrap();

    let selected = Rc::new(Cell::new(0));
    let current = Rc::clone(&selected);
    let (tree, _) = Mikui::new()
        .child(
            SegmentedSelect::new()
                .option("First")
                .option("Second")
                .on_change(move |index| current.set(index)),
        )
        .child(TextField::new("Example"))
        .into_parts();
    let owner = Rc::new(RefCell::new(tree));
    let wrapper = render_tree(
        &owner.borrow(),
        doc,
        &WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )
    .unwrap();
    doc.body().unwrap().append_child(&wrapper).unwrap();
    let option = |selector| {
        // The selector guarantees the button type even in a different window.
        wrapper
            .query_selector(selector)
            .unwrap()
            .unwrap()
            .unchecked_into::<HtmlButtonElement>()
    };
    let first = option("button.segmented-select-option:first-child");
    let second = option("button.segmented-select-option:last-child");
    let text_field = wrapper.query_selector(".text-field").unwrap().unwrap();

    assert_eq!(computed(&second, "transition-property"), "none");
    assert_eq!(computed(&text_field, "transition-property"), "none");
    let idle = computed(&second, "background-color");
    second.click();
    let active = computed(&second, "background-color");
    assert_ne!(idle, active);
    assert_eq!(selected.get(), 1);
    assert_eq!(transition_count(&second), 0);

    set_reduced_motion(false);
    assert_eq!(computed(&second, "transition-duration"), "0.15s, 0.15s");
    assert_eq!(
        computed(&text_field, "transition-property"),
        "color, border-color, box-shadow, opacity"
    );
    first.click();
    assert_eq!(
        second.get_attribute("aria-checked").as_deref(),
        Some("false")
    );
    assert_ne!(computed(&second, "background-color"), idle);
    assert!(transition_count(&second) > 0);

    set_reduced_motion(true);
    assert_eq!(computed(&second, "background-color"), idle);
    assert_eq!(computed(&text_field, "transition-property"), "none");
    assert_eq!(transition_count(&second), 0);
    assert_eq!(selected.get(), 0);

    second.click();
    assert_eq!(
        second.get_attribute("aria-checked").as_deref(),
        Some("true")
    );
    assert_eq!(computed(&second, "background-color"), active);
    assert_eq!(transition_count(&second), 0);
    assert_eq!(selected.get(), 1);

    set_reduced_motion(false);
    assert_eq!(computed(&second, "transition-duration"), "0.15s, 0.15s");
    wrapper.remove();
    style.remove();
}

fn assert_measured_turn(arc: &Element) {
    use mikui_style::measured::shadcn_nova::spinner::ROOT_ANGLE;

    let duration = format!("{}s", ROOT_ANGLE.duration.as_secs_f32());
    let [x1, y1, x2, y2] = ROOT_ANGLE.keyframes[0].easing;
    assert_eq!(computed(arc, "animation-name"), "mikui-spinner");
    assert_eq!(computed(arc, "animation-duration"), duration);
    assert_eq!(
        computed(arc, "animation-timing-function"),
        format!("cubic-bezier({x1}, {y1}, {x2}, {y2})")
    );
    assert_eq!(computed(arc, "animation-iteration-count"), "infinite");
}

#[wasm_bindgen_test]
fn spinner_takes_the_measured_size_of_its_place() {
    use mikui_core::components::{
        Badge, Button, ButtonIconPosition, InputGroup, InputGroupAlign, Spinner, TextField,
    };
    use mikui_runtime::{ButtonSize, NodeKind};
    use mikui_style::element::ButtonIconSize;
    use mikui_style::measured::shadcn_nova::spinner::{root_height, root_width, Place};

    let doc = document();
    let style = doc.create_element("style").unwrap();
    // A host's utility, in the layer Tailwind puts it in.
    style.set_text_content(Some(&format!(
        "{}@layer utilities {{ .size-8 {{ width: 2rem; height: 2rem }} }}",
        mikui_web::DEFAULT_COMPONENT_CSS
    )));
    doc.head().unwrap().append_child(&style).unwrap();
    let button = |size| {
        Button::new("Save")
            .size(size)
            .loading(ButtonIconPosition::Start)
    };
    let sized = [
        (ButtonSize::Xs, Place::Xs),
        (ButtonSize::Sm, Place::Sm),
        (ButtonSize::Default, Place::Default),
        (ButtonSize::IconXs, Place::IconXs),
    ];
    let mut app = Mikui::new();
    for (size, _) in sized {
        app = app.child(button(size));
    }
    let app = app
        .child(Badge::new("Syncing").spinner(ButtonIconPosition::End))
        .child(Spinner::new())
        .child(Spinner::new().class("size-8"))
        .child(button(ButtonSize::Inline))
        .child(button(ButtonSize::Sm).class("chosen"))
        .child(
            InputGroup::new(TextField::new(""))
                .nova()
                .addon_end_action(InputGroupAlign::InlineEnd, button(ButtonSize::Xs))
                .addon_end_action(InputGroupAlign::InlineEnd, button(ButtonSize::IconXs)),
        );
    let (mut tree, _) = app.into_parts();
    let chosen = tree
        .nodes()
        .find(|node| node.class.raw() == "chosen")
        .map(|node| node.id)
        .unwrap();
    assert!(matches!(
        tree.get(chosen).unwrap().kind,
        NodeKind::Button(_)
    ));
    tree.set_presentation(chosen, ButtonIconSize(20));
    let owner = Rc::new(RefCell::new(tree));
    let wrapper = render_tree(
        &owner.borrow(),
        &doc,
        &WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )
    .unwrap();
    doc.body().unwrap().append_child(&wrapper).unwrap();

    let generated = |place| (root_width(place).unwrap(), root_height(place));
    let inline = mikui_style::button::button("inline", false).icon as f32;
    let expected: Vec<_> = sized
        .iter()
        .map(|&(_, place)| generated(place))
        .chain([
            generated(Place::Badge),
            generated(Place::Alone),
            (32.0, 32.0),
            (inline, inline),
            (20.0, 20.0),
            generated(Place::Xs),
            // The group chooses its `icon-xs` actions' icon size.
            generated(Place::IconXs),
        ])
        .collect();
    let spinners = wrapper.query_selector_all("svg.mikui-spinner").unwrap();
    assert_eq!(spinners.length() as usize, expected.len());
    for (index, (width, height)) in expected.into_iter().enumerate() {
        let spinner: Element = spinners.item(index as u32).unwrap().unchecked_into();
        assert_eq!(
            (computed(&spinner, "width"), computed(&spinner, "height")),
            (format!("{width}px"), format!("{height}px")),
            "spinner {index}"
        );
    }
    wrapper.remove();
    style.remove();
}

#[wasm_bindgen_test]
async fn spinner_is_a_named_status_with_motion_only_while_visible() {
    use mikui_core::components::Spinner;
    let doc = document();
    let style = doc.create_element("style").unwrap();
    style.set_text_content(Some(mikui_web::DEFAULT_COMPONENT_CSS));
    doc.head().unwrap().append_child(&style).unwrap();
    let (tree, _) = Mikui::new()
        .child(Spinner::new())
        .child(Spinner::new().label("Saving changes").class("hidden"))
        .into_parts();
    let owner = Rc::new(RefCell::new(tree));
    let wrapper = render_tree(
        &owner.borrow(),
        &doc,
        &WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )
    .unwrap();
    wrapper
        .set_attribute("style", "color: rgb(25, 50, 90)")
        .unwrap();
    doc.body().unwrap().append_child(&wrapper).unwrap();
    let icon = wrapper.query_selector("svg[role=status]").unwrap().unwrap();
    let hidden = wrapper.query_selector("svg.hidden").unwrap().unwrap();
    let arc = icon.query_selector("path").unwrap().unwrap();
    assert_eq!(icon.get_attribute("aria-label").as_deref(), Some("Loading"));
    assert_eq!(
        hidden.get_attribute("aria-label").as_deref(),
        Some("Saving changes")
    );
    assert!(!icon.has_attribute("tabindex"));
    assert_eq!(icon.get_attribute("focusable").as_deref(), Some("false"));
    assert_eq!(icon.get_bounding_client_rect().width(), 16.0);
    assert_eq!(icon.get_bounding_client_rect().height(), 16.0);
    assert_eq!(computed(&arc, "stroke"), "rgb(25, 50, 90)");
    assert_eq!(
        transition_count(&hidden.query_selector("path").unwrap().unwrap()),
        0
    );
    let system_reduced = web_sys::window()
        .unwrap()
        .match_media("(prefers-reduced-motion: reduce)")
        .unwrap()
        .unwrap()
        .matches();
    if system_reduced {
        assert_eq!(transition_count(&arc), 0);
    } else {
        assert_measured_turn(&arc);
        assert_eq!(transition_count(&arc), 1);
        // The first browser frames can share a timestamp during startup.
        let before = computed(&arc, "transform");
        for _ in 0..10 {
            wait_for_layout().await;
            if computed(&arc, "transform") != before {
                break;
            }
        }
        assert_ne!(before, computed(&arc, "transform"));
    }
    set_reduced_motion(true);
    assert_eq!(computed(&arc, "animation-name"), "none");
    assert_eq!(transition_count(&arc), 0);
    assert_eq!(computed(&arc, "transform"), "none");
    assert_eq!(icon.get_bounding_client_rect().width(), 16.0);
    set_reduced_motion(false);
    assert_eq!(transition_count(&arc), u32::from(!system_reduced));
    wrapper.set_attribute("hidden", "").unwrap();
    assert_eq!(transition_count(&arc), 0);
    wrapper.remove_attribute("hidden").unwrap();
    assert_eq!(transition_count(&arc), u32::from(!system_reduced));
    wrapper.remove();
    wait_for_layout().await;
    assert_eq!(transition_count(&arc), 0);
    style.remove();
}
