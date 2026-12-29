//! Where the Date Picker's panel stands against its trigger.
#![cfg(target_arch = "wasm32")]

use mikui_core::headless::{Calendar, CalendarDate, CalendarRange};
use mikui_runtime::NodeId;
use mikui_web::date_picker::{DatePickerAlign, WebDatePicker, WebDatePickerLayer};
use wasm_bindgen_test::*;
use web_sys::wasm_bindgen::{JsCast, JsValue};
use web_sys::{DomRect, HtmlElement};

wasm_bindgen_test_configure!(run_in_browser);

fn document() -> web_sys::Document {
    mikui_web::utils::document()
}

fn window() -> web_sys::Window {
    web_sys::window().unwrap()
}

fn inner(value: Result<JsValue, JsValue>) -> f64 {
    value.unwrap().as_f64().unwrap()
}

fn element(style: &str) -> HtmlElement {
    let element: HtmlElement = document()
        .create_element("div")
        .unwrap()
        .dyn_into()
        .unwrap();
    element.set_attribute("style", style).unwrap();
    element
}

/// The browser sends a scroll event with the next frame, before the callbacks of
/// that frame, however late a busy machine draws it.
async fn settle() {
    for _ in 0..2 {
        let promise = js_sys::Promise::new(&mut |resolve, _| {
            window().request_animation_frame(&resolve).unwrap();
        });
        wasm_bindgen_futures::JsFuture::from(promise).await.unwrap();
    }
}

/// A picker whose panel has a size of the test's own.
struct Page {
    host: HtmlElement,
    picker: WebDatePicker,
}

impl Page {
    fn new(parent: &HtmlElement, style: &str, width: f64, height: f64) -> Self {
        let host = element(style);
        let layer = WebDatePickerLayer::new(&document(), Default::default()).unwrap();
        let day = |day| CalendarDate::new(2026, 12, day).unwrap();
        let calendar = Calendar::new(day(1), CalendarRange::new(day(1), day(31)).unwrap());
        let picker = WebDatePicker::new(&layer, NodeId::from_raw(1, 0), "Date", calendar).unwrap();
        picker
            .set_calendar_content(element(&format!("width:{width}px;height:{height}px")))
            .unwrap();
        host.append_child(&picker.element()).unwrap();
        parent.append_child(&host).unwrap();
        Self { host, picker }
    }

    fn rects(&self) -> (DomRect, DomRect) {
        (
            self.picker.trigger_element().get_bounding_client_rect(),
            self.picker.popup_element().get_bounding_client_rect(),
        )
    }

    fn assert_below(&self, gap: f64) {
        let (trigger, popup) = self.rects();
        assert!(
            (popup.top() - trigger.bottom() - gap).abs() < 0.5,
            "panel top {} under trigger bottom {}",
            popup.top(),
            trigger.bottom()
        );
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        self.host.remove();
    }
}

fn body() -> HtmlElement {
    document().body().unwrap()
}

#[wasm_bindgen_test]
fn with_no_room_above_or_below_the_panel_stands_beside_the_trigger() {
    let height = inner(window().inner_height());
    let panel = (height * 0.7).floor();
    let style = format!("position:fixed;left:20px;top:{}px", height / 2.0 - 10.0);
    let page = Page::new(&body(), &style, 200.0, panel);
    page.picker.open().unwrap();
    let (trigger, popup) = page.rects();
    assert!(
        popup.left() >= trigger.right() + 3.5,
        "panel left {} beside trigger right {}",
        popup.left(),
        trigger.right()
    );
    assert_eq!((popup.width(), popup.height()), (200.0, panel));
    assert!(popup.top() >= 0.0 && popup.bottom() <= height);
}

#[wasm_bindgen_test]
fn a_panel_taller_than_the_window_fills_it() {
    let height = inner(window().inner_height());
    let page = Page::new(
        &body(),
        "position:fixed;left:20px;top:100px",
        200.0,
        height * 2.0,
    );
    page.picker.open().unwrap();
    let popup = page.rects().1;
    assert!(popup.top().abs() < 0.5, "panel top {}", popup.top());
    assert!((popup.height() - height).abs() < 0.5);
}

#[wasm_bindgen_test]
fn the_align_offset_moves_an_end_aligned_panel() {
    let page = Page::new(&body(), "position:fixed;left:250px;top:20px", 200.0, 100.0);
    page.picker
        .set_placement(DatePickerAlign::End, 10.0)
        .unwrap();
    page.picker.open().unwrap();
    // Set while open: the panel moves at once.
    page.picker.set_align_offset(-8.0).unwrap();
    let (trigger, popup) = page.rects();
    assert!(
        (popup.right() - trigger.right() - 8.0).abs() < 0.5,
        "panel right {} against trigger right {}",
        popup.right(),
        trigger.right()
    );
    page.assert_below(10.0);
}

#[wasm_bindgen_test]
async fn the_panel_follows_the_trigger_while_the_page_scrolls() {
    let room = element("height:3000px");
    body().append_child(&room).unwrap();
    window().scroll_to_with_x_and_y(0.0, 0.0);
    let page = Page::new(&room, "padding-top:200px", 200.0, 100.0);
    page.picker.open().unwrap();
    let before = page.rects().0.top();
    window().scroll_by_with_x_and_y(0.0, 60.0);
    settle().await;
    assert!((before - page.rects().0.top() - 60.0).abs() < 0.5);
    page.assert_below(4.0);
    drop(page);
    window().scroll_to_with_x_and_y(0.0, 0.0);
    room.remove();
}

#[wasm_bindgen_test]
async fn the_panel_follows_the_trigger_while_a_scroll_area_scrolls() {
    let area = element("position:fixed;left:0;top:0;width:400px;height:200px;overflow:auto");
    body().append_child(&area).unwrap();
    let page = Page::new(&area, "padding:100px 0 400px", 200.0, 100.0);
    page.picker.open().unwrap();
    let before = page.rects().0.top();
    area.set_scroll_top(60);
    settle().await;
    assert!((before - page.rects().0.top() - 60.0).abs() < 0.5);
    page.assert_below(4.0);
    drop(page);
    area.remove();
}
