//! The panel of a Date Picker whose trigger is painted on a canvas.
#![cfg(all(target_arch = "wasm32", feature = "webgpu"))]

use mikui_core::components::{Button, Mikui, ScrollArea, Text, View};
use mikui_core::headless::{Calendar, CalendarDate, CalendarRange};
use mikui_graphics::{WgpuRendererRegistry, WgpuTheme};
use mikui_runtime::{NodeId, NodeKind};
use mikui_web::canvas::{mount, CanvasHandle};
use mikui_web::date_picker::{WebDatePicker, WebDatePickerLayer};
use std::rc::Rc;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_test::*;
use web_sys::{DomRect, HtmlCanvasElement, HtmlElement};

wasm_bindgen_test_configure!(run_in_browser);

fn document() -> web_sys::Document {
    mikui_web::utils::document()
}

fn window() -> web_sys::Window {
    web_sys::window().unwrap()
}

fn script(body: &str, element: &JsValue, a: f64, b: f64) {
    js_sys::Function::new_with_args("el, a, b", body)
        .call3(&JsValue::UNDEFINED, element, &a.into(), &b.into())
        .unwrap();
}

/// Counted in frames: a busy machine may draw none in a fixed time, and the
/// scroll event and the canvas both wait for one.
async fn settle() {
    for _ in 0..6 {
        let promise = js_sys::Promise::new(&mut |resolve, _| {
            window().request_animation_frame(&resolve).unwrap();
        });
        wasm_bindgen_futures::JsFuture::from(promise).await.unwrap();
    }
}

/// A canvas 220 px from the left of the page, with a picker on its Button.
struct Page {
    host: HtmlElement,
    canvas: HtmlCanvasElement,
    handle: CanvasHandle,
    button: NodeId,
    picker: Rc<WebDatePicker>,
}

impl Page {
    async fn new(core: Mikui) -> Self {
        let host: HtmlElement = document()
            .create_element("div")
            .unwrap()
            .dyn_into()
            .unwrap();
        host.set_attribute(
            "style",
            "position:absolute;left:220px;top:150px;height:3000px",
        )
        .unwrap();
        document().body().unwrap().append_child(&host).unwrap();
        let canvas: HtmlCanvasElement = document()
            .create_element("canvas")
            .unwrap()
            .dyn_into()
            .unwrap();
        canvas
            .style()
            .set_css_text("width:300px;height:200px;display:block");
        host.append_child(&canvas).unwrap();
        let handle = mount(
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
        let button = handle.inspect(|tree, _| {
            tree.nodes()
                .find(|node| matches!(node.kind, NodeKind::Button(_)))
                .unwrap()
                .id
        });
        let layer = WebDatePickerLayer::new(&document(), Default::default()).unwrap();
        let day = |day| CalendarDate::new(2026, 12, day).unwrap();
        let calendar = Calendar::new(day(1), CalendarRange::new(day(1), day(31)).unwrap());
        let picker = Rc::new(WebDatePicker::new(&layer, button, "Date", calendar).unwrap());
        let content: HtmlElement = document()
            .create_element("div")
            .unwrap()
            .dyn_into()
            .unwrap();
        content
            .set_attribute("style", "width:200px;height:80px")
            .unwrap();
        picker.set_calendar_content(content).unwrap();
        // Outside the canvas, as a host page mounts it.
        document()
            .body()
            .unwrap()
            .append_child(&picker.element())
            .unwrap();
        handle
            .attach_browser_date_picker(button, None, Rc::clone(&picker), |_| {})
            .unwrap();
        Self {
            host,
            canvas,
            handle,
            button,
            picker,
        }
    }

    /// The painted Button in the window: left, top, right, bottom.
    fn trigger(&self) -> [f64; 4] {
        let rect = self.handle.inspect(|_, layouts| {
            layouts
                .iter()
                .find(|layout| layout.node == self.button)
                .unwrap()
                .rect
        });
        let canvas = self.canvas.get_bounding_client_rect();
        let left = canvas.left() + f64::from(rect.origin.x);
        let top = canvas.top() + f64::from(rect.origin.y);
        [
            left,
            top,
            left + f64::from(rect.size.width),
            top + f64::from(rect.size.height),
        ]
    }

    fn panel(&self) -> DomRect {
        self.picker.popup_element().get_bounding_client_rect()
    }

    async fn open(&self) {
        let [left, top, right, bottom] = self.trigger();
        script(
            "for (const type of ['pointerdown', 'pointerup']) {
                el.dispatchEvent(new PointerEvent(type, {clientX: a, clientY: b,
                    pointerId: 1, pointerType: 'mouse', isPrimary: true, button: 0}));
             }",
            &self.canvas,
            (left + right) / 2.0,
            (top + bottom) / 2.0,
        );
        settle().await;
        assert!(self.picker.is_open());
    }

    fn assert_below(&self) {
        let (bottom, panel) = (self.trigger()[3], self.panel());
        assert!(
            (panel.top() - bottom - 4.0).abs() < 0.5,
            "panel top {} under trigger bottom {bottom}",
            panel.top()
        );
    }

    /// The default alignment centres the panel.
    fn assert_centred(&self) {
        let [left, _, right, _] = self.trigger();
        let panel = self.panel();
        let middle = (panel.left() + panel.right()) / 2.0;
        assert!(
            (middle - (left + right) / 2.0).abs() < 0.5,
            "panel middle {middle} over trigger {left}..{right}"
        );
    }

    fn drop_from_page(self) {
        window().scroll_to_with_x_and_y(0.0, 0.0);
        self.picker.element().remove();
        self.host.remove();
    }
}

fn button() -> Button {
    Button::new("Pick").class("w-24").on_press(|| {})
}

#[wasm_bindgen_test]
async fn the_panel_follows_the_painted_trigger_while_the_page_scrolls() {
    window().scroll_to_with_x_and_y(0.0, 0.0);
    let page = Page::new(Mikui::new().child(button())).await;
    page.open().await;
    page.assert_below();
    let before = page.trigger()[1];
    window().scroll_by_with_x_and_y(0.0, 60.0);
    settle().await;
    assert!((before - page.trigger()[1] - 60.0).abs() < 0.5);
    page.assert_below();
    page.assert_centred();
    page.drop_from_page();
}

#[wasm_bindgen_test]
async fn the_panel_follows_the_trigger_while_a_painted_scroll_area_scrolls() {
    let mut area = ScrollArea::new()
        .class("h-24")
        .child(View::new().class("h-10"))
        .child(button());
    for _ in 0..12 {
        area = area.child(View::new().class("h-10"));
    }
    let page = Page::new(Mikui::new().child(area)).await;
    page.open().await;
    page.assert_below();
    let [left, before, ..] = page.trigger();
    script(
        "el.dispatchEvent(new WheelEvent('wheel', {bubbles: true, cancelable: true,
            clientX: a, clientY: b, deltaY: 20}));",
        &page.canvas,
        left + 5.0,
        before + 5.0,
    );
    settle().await;
    assert!(page.trigger()[1] < before - 1.0, "the area did not scroll");
    page.assert_below();
    page.drop_from_page();
}

#[wasm_bindgen_test]
async fn a_right_to_left_panel_aligns_from_the_right_and_follows_the_scroll() {
    let root = document().document_element().unwrap();
    root.set_attribute("dir", "rtl").unwrap();
    window().scroll_to_with_x_and_y(0.0, 0.0);
    let page = Page::new(Mikui::new().child(button())).await;
    page.picker
        .set_placement(mikui_web::date_picker::DatePickerAlign::Start, 4.0)
        .unwrap();
    page.open().await;
    let assert_start = || {
        let right = page.trigger()[2];
        let panel = page.panel();
        assert!(
            (panel.right() - right).abs() < 0.5,
            "panel right {} at trigger right {right}",
            panel.right()
        );
    };
    assert_start();
    page.assert_below();
    let before = page.trigger()[1];
    window().scroll_by_with_x_and_y(0.0, 60.0);
    settle().await;
    assert!((before - page.trigger()[1] - 60.0).abs() < 0.5);
    assert_start();
    page.assert_below();
    root.remove_attribute("dir").unwrap();
    page.drop_from_page();
}

#[wasm_bindgen_test]
async fn a_description_made_from_markup_keeps_its_formatting_on_update() {
    let note = Text::from_markup(r#"on <span class="font-medium">May</span>"#);
    let page = Page::new(Mikui::new().child(button()).child(note)).await;
    let id = page.handle.inspect(|tree, _| {
        tree.nodes()
            .find(|node| matches!(node.kind, NodeKind::Text(_)))
            .unwrap()
            .id
    });
    let publish = page.handle.date_picker_binding(page.button, None, Some(id));
    publish(None, Some(r#"on <span class="font-medium">June</span>"#));
    let runs = page.handle.inspect(|tree, _| {
        let text = tree.rich_text(id).expect("inline text");
        text.runs()
            .map(|(run, style)| (run.to_owned(), style.medium))
            .collect::<Vec<_>>()
    });
    assert_eq!(runs, [("on ".into(), false), ("June".into(), true)]);
    page.drop_from_page();
}
