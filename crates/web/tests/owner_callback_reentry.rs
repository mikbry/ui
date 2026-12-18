#![cfg(target_arch = "wasm32")]
//! #1181: change callbacks must run after the owner's state is committed and its
//! projection borrow is released, so a callback can read the owner back.
use mikui_core::{
    headless::{Calendar, CalendarDate, CalendarRange, Carousel, Sheet},
    overlay::OverlayStack,
};
use mikui_runtime::NodeId;
use mikui_web::{
    calendar::WebCalendar,
    carousel::WebCarousel,
    date_picker::{WebDatePicker, WebDatePickerLayer},
    sheet::WebSheet,
};
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    sync::{
        atomic::{AtomicU32, Ordering},
        Arc, Mutex,
    },
};
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;
use web_sys::{Document, Element, HtmlElement};

wasm_bindgen_test_configure!(run_in_browser);

fn document() -> Document {
    web_sys::window().unwrap().document().unwrap()
}
fn date(y: u16, m: u8, d: u8) -> CalendarDate {
    CalendarDate::new(y, m, d).unwrap()
}
fn range() -> CalendarRange {
    CalendarRange::new(date(2026, 12, 1), date(2026, 12, 31)).unwrap()
}
fn click(root: &Element, selector: &str) {
    root.query_selector(selector)
        .unwrap()
        .unwrap_or_else(|| panic!("missing {selector}"))
        .dyn_into::<HtmlElement>()
        .unwrap()
        .click();
}

/// Records what each callback saw while reading the owner back.
#[derive(Default)]
struct Seen<T> {
    calls: Cell<u32>,
    values: RefCell<Vec<T>>,
}
impl<T: Clone + PartialEq + std::fmt::Debug> Seen<T> {
    fn record(&self, value: T) {
        self.values.borrow_mut().push(value);
        self.calls.set(self.calls.get() + 1);
    }
    fn assert_calls(&self, calls: u32, last: T) {
        assert_eq!(self.calls.get(), calls, "callback count");
        assert_eq!(self.values.borrow().last(), Some(&last));
    }
}

#[wasm_bindgen_test]
fn calendar_change_can_read_selection_through_public_select() {
    let seen = Rc::new(Seen::<Option<CalendarDate>>::default());
    let sink = seen.clone();
    let calendar = Rc::new_cyclic(|weak: &Weak<WebCalendar>| {
        let weak = weak.clone();
        let model = Calendar::new(date(2026, 12, 1), range()).on_change(move |day| {
            let read = weak.upgrade().unwrap().selected();
            assert_eq!(read, day, "callback must see the committed selection");
            sink.record(read);
        });
        WebCalendar::new(&document(), "Date", model).unwrap()
    });
    assert!(calendar.select(date(2026, 12, 31)).unwrap());
    seen.assert_calls(1, Some(date(2026, 12, 31)));
    // Range repair clears the selection: still exactly one notification.
    calendar
        .set_range(CalendarRange::new(date(2026, 12, 1), date(2026, 12, 10)).unwrap())
        .unwrap();
    seen.assert_calls(2, None);
}

#[wasm_bindgen_test]
fn calendar_change_can_read_selection_through_day_click() {
    let seen = Rc::new(Seen::<Option<CalendarDate>>::default());
    let sink = seen.clone();
    let calendar = Rc::new_cyclic(|weak: &Weak<WebCalendar>| {
        let weak = weak.clone();
        let model = Calendar::new(date(2026, 12, 1), range()).on_change(move |day| {
            let read = weak.upgrade().unwrap().selected();
            sink.record(read);
            assert_eq!(read, day);
        });
        WebCalendar::new(&document(), "Date", model).unwrap()
    });
    document()
        .body()
        .unwrap()
        .append_child(&calendar.element())
        .unwrap();
    click(&calendar.element(), "[data-date=\"2026-12-15\"]");
    seen.assert_calls(1, Some(date(2026, 12, 15)));
    assert_eq!(calendar.selected(), Some(date(2026, 12, 15)));
    calendar.element().remove();
}

struct PickerMount {
    picker: Rc<WebDatePicker>,
    seen: Rc<Seen<Option<CalendarDate>>>,
}
fn picker() -> PickerMount {
    let doc = document();
    let layer = WebDatePickerLayer::new(&doc, Rc::new(RefCell::new(OverlayStack::new()))).unwrap();
    let seen = Rc::new(Seen::<Option<CalendarDate>>::default());
    let sink = seen.clone();
    let picker = Rc::new_cyclic(|weak: &Weak<WebDatePicker>| {
        let weak = weak.clone();
        let model = Calendar::new(date(2026, 12, 1), range()).on_change(move |day| {
            let owner = weak.upgrade().unwrap();
            let read = owner.selected();
            sink.record(read);
            assert_eq!(read, day, "callback must see the committed selection");
            // Selection and dismissal are committed before notifying.
            assert!(!owner.is_open(), "callback must see the dismissed popup");
            let label = owner
                .element()
                .query_selector(".date-picker-trigger")
                .unwrap()
                .unwrap()
                .text_content()
                .unwrap();
            let expected = day.map_or_else(|| "Choose date".into(), |d| d.to_string());
            assert_eq!(label, expected, "callback must see the updated trigger");
        });
        WebDatePicker::new(&layer, NodeId::from_raw(1, 0), "Date", model).unwrap()
    });
    doc.body().unwrap().append_child(&picker.element()).unwrap();
    // The layer must outlive the picker: its listeners are owned by the layer.
    std::mem::forget(layer);
    PickerMount { picker, seen }
}

#[wasm_bindgen_test]
fn date_picker_change_can_read_owner_through_public_methods() {
    let m = picker();
    assert!(m.picker.select(date(2026, 12, 9)).unwrap());
    m.seen.assert_calls(1, Some(date(2026, 12, 9)));
    assert!(m.picker.clear().unwrap());
    m.seen.assert_calls(2, None);
    assert!(m.picker.select(date(2026, 12, 10)).unwrap());
    m.picker
        .set_range(CalendarRange::new(date(2026, 12, 20), date(2026, 12, 31)).unwrap())
        .unwrap();
    m.seen.assert_calls(4, None);
    m.picker.element().remove();
}

#[wasm_bindgen_test]
fn date_picker_change_can_read_owner_through_dom_events() {
    let m = picker();
    let root = m.picker.element();
    click(&root, ".date-picker-trigger");
    assert!(m.picker.is_open());
    click(&root, "[data-date=\"2026-12-15\"]");
    m.seen.assert_calls(1, Some(date(2026, 12, 15)));
    assert_eq!(m.picker.selected(), Some(date(2026, 12, 15)));
    assert!(!m.picker.is_open(), "selecting still dismisses");
    click(&root, ".date-picker-trigger");
    click(&root, ".date-picker-clear");
    m.seen.assert_calls(2, None);
    assert_eq!(m.picker.selected(), None);
    m.picker.element().remove();
}

fn slides() -> Vec<Element> {
    (0..3)
        .map(|_| document().create_element("div").unwrap())
        .collect()
}

#[wasm_bindgen_test]
fn carousel_change_can_read_index_through_methods_and_clicks() {
    let seen = Rc::new(Seen::<Option<usize>>::default());
    let sink = seen.clone();
    let carousel = Rc::new_cyclic(|weak: &Weak<WebCarousel>| {
        let weak = weak.clone();
        let model = Carousel::builder()
            .slide_count(3)
            .on_change(move |index| {
                let read = weak.upgrade().unwrap().selected();
                sink.record(read);
                assert_eq!(read, index, "callback must see the committed index");
            })
            .build();
        WebCarousel::new(&document(), "Slides", model, slides()).unwrap()
    });
    let root = carousel.element();
    document().body().unwrap().append_child(&root).unwrap();
    carousel.select(2).unwrap();
    seen.assert_calls(1, Some(2));
    carousel.select(0).unwrap();
    seen.assert_calls(2, Some(0));
    let buttons = root.query_selector_all("button").unwrap();
    let next = buttons.item(1).unwrap().dyn_into::<HtmlElement>().unwrap();
    next.click();
    seen.assert_calls(3, Some(1));
    let previous = buttons.item(0).unwrap().dyn_into::<HtmlElement>().unwrap();
    previous.click();
    seen.assert_calls(4, Some(0));
    root.remove();
}

thread_local! {
    static SHEET: RefCell<Option<Rc<WebSheet>>> = const { RefCell::new(None) };
}

#[wasm_bindgen_test]
fn sheet_open_change_can_read_open_state_through_methods_and_clicks() {
    // `Sheet` callbacks are `Send + Sync`, so the owner is reached via a
    // thread-local and results are recorded in atomics.
    let calls = Arc::new(AtomicU32::new(0));
    let log = Arc::new(Mutex::new(Vec::<(bool, bool)>::new()));
    let (c, l) = (calls.clone(), log.clone());
    let model = Sheet::new().on_open_change(move |open| {
        let owner = SHEET.with(|s| s.borrow().clone());
        if let Some(owner) = owner {
            let read = owner.is_open();
            l.lock().unwrap().push((open, read));
            c.fetch_add(1, Ordering::SeqCst);
        }
    });
    let doc = document();
    let trigger = doc
        .create_element("button")
        .unwrap()
        .dyn_into::<HtmlElement>()
        .unwrap();
    trigger.set_text_content(Some("Open"));
    doc.body().unwrap().append_child(&trigger).unwrap();
    let sheet = Rc::new(
        WebSheet::new(
            &doc,
            "Sheet",
            model,
            doc.create_element("p").unwrap(),
            Some(trigger.clone()),
        )
        .unwrap(),
    );
    SHEET.with(|s| *s.borrow_mut() = Some(sheet.clone()));
    let check = |n: u32, open: bool| {
        assert_eq!(calls.load(Ordering::SeqCst), n, "callback count");
        assert_eq!(log.lock().unwrap().last(), Some(&(open, open)));
    };
    sheet.open().unwrap();
    check(1, true);
    sheet.close();
    check(2, false);
    trigger.click();
    check(3, true);
    click(&sheet.element(), "[data-sheet-close]");
    check(4, false);
    assert!(!sheet.is_open());
    SHEET.with(|s| *s.borrow_mut() = None);
    trigger.remove();
}
