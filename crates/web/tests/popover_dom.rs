#![cfg(target_arch = "wasm32")]
//! Native focus transitions between ordinary child controls and nested dialogs.
use mikui_core::components::{Button, Popover, TextField};
use mikui_web::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;
use web_sys::HtmlElement;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
fn visible_popover_anchors_survive_root_and_propagated_body_overflow_on_scroll() {
    let doc = document();
    let window = doc.default_view().unwrap();
    let root = doc.document_element().unwrap();
    let body = doc.body().unwrap();
    let height = root.client_height();
    let host = doc.create_element("div").unwrap();
    host.set_id("overflow-popover");
    host.set_attribute(
        "style",
        &format!(
            "position:absolute;left:8px;top:{}px;height:{height}px",
            height + 72
        ),
    )
    .unwrap();
    body.append_child(&host).unwrap();
    let style = doc.create_element("style").unwrap();
    doc.head().unwrap().append_child(&style).unwrap();
    let original_scroll = (window.scroll_x().unwrap(), window.scroll_y().unwrap());

    for css in [
        "html{overflow-y:scroll}body{overflow:visible}",
        "html{height:100%;overflow:visible}body{height:100%;overflow-x:hidden}",
    ] {
        style.set_text_content(Some(css));
        let mount = Mikui::new_in("overflow-popover")
            .unwrap()
            .child(
                mikui_core::components::View::new()
                    .class("overflow-hidden")
                    .child(
                        Popover::with_trigger(Button::new("Open"))
                            .child(Button::new("Apply").on_press(|| {})),
                    ),
            )
            .mount()
            .unwrap();
        let trigger = element(&mount, "[data-slot=popover-trigger]");
        let clipper = mount.root().first_element_child().unwrap();
        clipper
            .set_attribute("style", "height:64px;overflow:hidden")
            .unwrap();
        let spacer = doc.create_element("div").unwrap();
        spacer.set_attribute("style", "height:120px").unwrap();
        clipper.append_child(&spacer).unwrap();
        window.scroll_to_with_x_and_y(0., f64::from(height));
        assert_eq!(window.scroll_y().unwrap(), f64::from(height), "{css}");
        let before = trigger.get_bounding_client_rect();
        assert!(
            before.top() >= 0. && before.bottom() < f64::from(height),
            "{css}"
        );

        trigger.click();
        assert_eq!(
            trigger.get_attribute("aria-expanded").as_deref(),
            Some("true"),
            "{css}"
        );
        assert!(
            element(&mount, "[data-slot=popover-content]")
                .get_bounding_client_rect()
                .height()
                > 0.,
            "{css}"
        );

        clipper.set_scroll_top(100);
        clipper
            .dispatch_event(&web_sys::Event::new("scroll").unwrap())
            .unwrap();
        assert_eq!(
            trigger.get_attribute("aria-expanded").as_deref(),
            Some("false"),
            "{css}"
        );
        drop(mount);
    }
    style.remove();
    host.remove();
    window.scroll_to_with_x_and_y(original_scroll.0, original_scroll.1);
}

fn element(mount: &DomMount, selector: &str) -> HtmlElement {
    mount
        .root()
        .query_selector(selector)
        .unwrap()
        .unwrap()
        .dyn_into()
        .unwrap()
}

#[wasm_bindgen_test]
fn action_only_panel_receives_focus_and_preserves_trigger_attributes() {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let mount = Mikui::new()
        .unwrap()
        .child(
            Popover::with_trigger(Button::new("Open").title("More options"))
                .child(Button::new("Apply").on_press(|| {})),
        )
        .mount()
        .unwrap();
    let trigger = element(&mount, "[data-slot=popover-trigger]");
    assert_eq!(trigger.title(), "More options");
    trigger.click();
    assert!(element(&mount, "dialog button").matches(":focus").unwrap());
    host.remove();
}

#[wasm_bindgen_test]
fn focus_leaving_nested_scopes_closes_only_the_panels_it_exits() {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let mount = Mikui::new()
        .unwrap()
        .child(
            Popover::with_trigger(Button::new("Outer"))
                .child(Popover::with_trigger(Button::new("Inner")).child(TextField::new("Edit")))
                .child(Button::new("Keep open").title("Inside").on_press(|| {})),
        )
        .child(Button::new("Next").title("Outside").on_press(|| {}))
        .mount()
        .unwrap();
    let outer = element(&mount, "[data-slot=popover-trigger]");
    let inner = element(&mount, "dialog [data-slot=popover-trigger]");
    let expanded =
        |trigger: &HtmlElement| trigger.get_attribute("aria-expanded").as_deref() == Some("true");
    outer.click();
    assert!(inner.matches(":focus").unwrap());
    inner.click();
    assert!(element(&mount, "input").matches(":focus").unwrap());
    element(&mount, "[title=Inside]").focus().unwrap();
    assert!(expanded(&outer));
    assert!(!expanded(&inner));
    inner.click();
    assert!(element(&mount, "input").matches(":focus").unwrap());
    let outside = element(&mount, "[title=Outside]");
    outside.focus().unwrap();
    assert!(outside.matches(":focus").unwrap());
    assert!(!expanded(&inner));
    assert!(!expanded(&outer));
    host.remove();
}

#[wasm_bindgen_test]
fn focus_leaving_a_programmatically_opened_sibling_does_not_close_both() {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let mount = Mikui::new()
        .unwrap()
        .child(Popover::with_trigger(Button::new("One").title("First")).text("First panel"))
        .child(Popover::with_trigger(Button::new("Two").title("Second")).text("Second panel"))
        .child(Button::new("Next").title("Outside").on_press(|| {}))
        .mount()
        .unwrap();
    let first = element(&mount, "[title=First]");
    let second = element(&mount, "[title=Second]");
    let expanded =
        |trigger: &HtmlElement| trigger.get_attribute("aria-expanded").as_deref() == Some("true");
    first.click();
    second.click();
    assert!(expanded(&first) && expanded(&second));
    element(&mount, "[title=Outside]").focus().unwrap();
    assert!(!expanded(&second));
    assert!(expanded(&first));
    host.remove();
}

#[wasm_bindgen_test]
fn focus_exit_follows_ancestors_across_an_interleaved_sibling() {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let mount = Mikui::new()
        .unwrap()
        .child(
            Popover::with_trigger(Button::new("One").title("Outer")).child(
                Popover::with_trigger(Button::new("Nested").title("Inner"))
                    .child(TextField::new("Edit")),
            ),
        )
        .child(Popover::with_trigger(Button::new("Two").title("Sibling")).text("Independent"))
        .child(Button::new("Next").title("Outside").on_press(|| {}))
        .mount()
        .unwrap();
    let outer = element(&mount, "[title=Outer]");
    let inner = element(&mount, "[title=Inner]");
    let sibling = element(&mount, "[title=Sibling]");
    let expanded =
        |trigger: &HtmlElement| trigger.get_attribute("aria-expanded").as_deref() == Some("true");
    outer.click();
    sibling.click();
    inner.click();
    assert!(expanded(&outer) && expanded(&sibling) && expanded(&inner));
    element(&mount, "[title=Outside]").focus().unwrap();
    assert!(!expanded(&inner));
    assert!(expanded(&sibling));
    assert!(!expanded(&outer));
    host.remove();
}

#[wasm_bindgen_test]
fn roving_focus_lands_on_the_selected_native_button() {
    use mikui_core::components::{ToggleGroup, ToggleGroupItem};
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let mount = Mikui::new()
        .unwrap()
        .child(
            Popover::with_trigger(Button::new("Open"))
                .child(
                    ToggleGroup::single("Style")
                        .item(ToggleGroupItem::new("Plain"))
                        .item(ToggleGroupItem::new("Bold").pressed(true)),
                )
                .child(TextField::new("Label")),
        )
        .mount()
        .unwrap();
    element(&mount, "[data-slot=popover-trigger]").click();
    let selected = element(&mount, "[data-slot=toggle-group-item][tabindex='0']");
    assert_eq!(selected.inner_text(), "Bold");
    assert!(selected.matches(":focus").unwrap());
    host.remove();
}

#[wasm_bindgen_test]
fn opening_skips_a_button_outside_the_native_tab_order() {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let mount = Mikui::new()
        .unwrap()
        .child(
            Popover::with_trigger(Button::new("Open"))
                .child(Button::new("Apply").class("calendar-day").on_press(|| {}))
                .child(TextField::new("First").class("calendar-day"))
                .child(TextField::new("Second")),
        )
        .mount()
        .unwrap();
    element(&mount, "[data-slot=popover-trigger]").click();
    assert_eq!(element(&mount, "dialog button").tab_index(), -1);
    assert!(element(&mount, "input").matches(":focus").unwrap());
    host.remove();
}

#[wasm_bindgen_test]
fn opening_focus_respects_native_link_tab_order() {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let mount = Mikui::new()
        .unwrap()
        .child(
            Popover::with_trigger(Button::new("Open"))
                .child(
                    Button::new("Details")
                        .link("#details")
                        .class("calendar-day"),
                )
                .child(TextField::new("Label")),
        )
        .mount()
        .unwrap();
    element(&mount, "[data-slot=popover-trigger]").click();
    let link = element(&mount, "dialog a[href]");
    assert_eq!(link.tab_index(), 0);
    assert!(link.matches(":focus").unwrap());
    host.remove();
}

fn filtered_links() -> mikui_core::components::PopoverContent {
    Popover::with_trigger(Button::new("Open"))
        .child(
            Button::new("First")
                .link("about:blank")
                .class("calendar-day"),
        )
        .child(Button::new("Second").link("about:blank"))
        .child(TextField::new("").placeholder("Label"))
}

#[wasm_bindgen_test]
fn opening_skips_links_filtered_by_the_browser() {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let mount = Mikui::new()
        .unwrap()
        .child(filtered_links())
        .mount()
        .unwrap();
    element(&mount, "[data-slot=popover-trigger]").click();
    assert!(!element(&mount, "dialog a").has_attribute("href"));
    assert!(element(&mount, "input").matches(":focus").unwrap());
    host.remove();
}

#[wasm_bindgen_test]
fn filtered_links_do_not_depend_on_native_dialog_autofocus() {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let mount = Mikui::new()
        .unwrap()
        .child(filtered_links())
        .mount()
        .unwrap();
    let panel = element(&mount, "dialog");
    js_sys::Reflect::set(
        panel.as_ref(),
        &"showPopover".into(),
        &wasm_bindgen::JsValue::UNDEFINED,
    )
    .unwrap();
    let trigger = element(&mount, "[data-slot=popover-trigger]");
    trigger.focus().unwrap();
    trigger.click();
    assert!(panel.has_attribute("data-mikui-fixed-popup"));
    assert!(element(&mount, "input").matches(":focus").unwrap());
    host.remove();
}

#[cfg(feature = "webgpu")]
#[wasm_bindgen_test]
async fn canvas_uses_projected_tab_order_when_native_links_are_filtered() {
    use mikui_core::components::Mikui as CoreApp;
    use mikui_graphics::{WgpuRendererRegistry, WgpuTheme};
    use web_sys::{HtmlCanvasElement, KeyboardEvent, KeyboardEventInit};
    let canvas: HtmlCanvasElement = document()
        .create_element("canvas")
        .unwrap()
        .dyn_into()
        .unwrap();
    canvas
        .style()
        .set_css_text("position:fixed;top:0;left:0;width:600px;height:340px");
    document().body().unwrap().append_child(&canvas).unwrap();
    let handle = mikui_web::canvas::mount(
        canvas.clone(),
        CoreApp::new().child(filtered_links()),
        WgpuRendererRegistry::with_defaults(),
        WgpuTheme::default(),
        Box::new(mikui_text::BitmapTextSystem::new()),
        None,
        None,
        None,
    )
    .await
    .unwrap();
    canvas.focus().unwrap();
    let key = |name| {
        let init = KeyboardEventInit::new();
        init.set_key(name);
        init.set_bubbles(true);
        init.set_cancelable(true);
        canvas
            .dispatch_event(
                &KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &init).unwrap(),
            )
            .unwrap();
    };
    if !handle.debug_focused_node_is_some() {
        key("Tab");
    }
    assert_eq!(handle.debug_focused_control(), "Button: Open");
    key("Enter");
    let actual = handle.debug_focused_control();
    drop(handle);
    canvas.remove();
    assert_eq!(actual, "TextField: Label");
}
