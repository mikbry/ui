use mikui_core::{
    geometry::{Point, Rect, Size},
    headless::{Calendar, CalendarDate, CalendarRange},
    overlay::{DismissOn, OverlayEntry, OverlayStack},
};
use mikui_runtime::NodeId;
use mikui_web::date_picker::{WebDatePicker, WebDatePickerLayer};
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::prelude::*;

struct Recipe {
    owners: Vec<WebDatePicker>,
    stack: Rc<RefCell<OverlayStack>>,
    changes: Rc<RefCell<Vec<Option<CalendarDate>>>>,
}
thread_local! { static OWNER: RefCell<Option<Recipe>> = const { RefCell::new(None) }; }
fn date(month: u8, day: u8) -> CalendarDate {
    CalendarDate::new(2024, month, day).unwrap()
}
#[wasm_bindgen(start)]
pub fn start() -> Result<(), JsValue> {
    let document = web_sys::window().unwrap().document().unwrap();
    let stack = Rc::new(RefCell::new(OverlayStack::new()));
    let layer = WebDatePickerLayer::new(&document, stack.clone())?;
    let changes = Rc::new(RefCell::new(Vec::new()));
    let mut owners = Vec::new();
    for i in 0..2 {
        let output = changes.clone();
        let calendar = Calendar::new(
            date(1, 31),
            CalendarRange::new(date(1, 15), date(3, 3)).unwrap(),
        )
        .on_change(move |date| output.borrow_mut().push(date));
        let owner = WebDatePicker::new(
            &layer,
            NodeId::from_raw(100 + i, 0),
            &format!("Date {}", i + 1),
            calendar,
        )?;
        document
            .get_element_by_id(&format!("picker-{i}"))
            .unwrap()
            .append_child(&owner.element())?;
        owners.push(owner);
    }
    OWNER.with(|slot| {
        *slot.borrow_mut() = Some(Recipe {
            owners,
            stack,
            changes,
        })
    });
    Ok(())
}
fn with<R>(f: impl FnOnce(&Recipe) -> R) -> R {
    OWNER.with(|s| f(s.borrow().as_ref().unwrap()))
}
#[wasm_bindgen]
pub fn selected(index: usize) -> Option<String> {
    with(|r| r.owners[index].selected().map(|d| d.to_string()))
}
#[wasm_bindgen]
pub fn is_open(index: usize) -> bool {
    with(|r| r.owners[index].is_open())
}
#[wasm_bindgen]
pub fn open(index: usize) -> Result<bool, JsValue> {
    with(|r| r.owners[index].open())
}
#[wasm_bindgen]
pub fn close(index: usize) -> Result<(), JsValue> {
    with(|r| r.owners[index].close())
}
#[wasm_bindgen]
pub fn select(index: usize, month: u8, day: u8) -> Result<bool, JsValue> {
    let date =
        CalendarDate::new(2024, month, day).ok_or_else(|| JsValue::from_str("Invalid date"))?;
    with(|r| r.owners[index].select(date))
}
#[wasm_bindgen]
pub fn clear(index: usize) -> Result<bool, JsValue> {
    with(|r| r.owners[index].clear())
}
#[wasm_bindgen]
pub fn set_disabled(index: usize, disabled: bool) -> Result<(), JsValue> {
    with(|r| r.owners[index].set_disabled(disabled))
}
#[wasm_bindgen]
pub fn narrow_range(index: usize) -> Result<(), JsValue> {
    with(|r| r.owners[index].set_range(CalendarRange::new(date(2, 20), date(2, 22)).unwrap()))
}
#[wasm_bindgen]
pub fn change_count() -> usize {
    with(|r| r.changes.borrow().len())
}
#[wasm_bindgen]
pub fn stack_len() -> usize {
    with(|r| r.stack.borrow().len())
}
// A foreign overlay suspends the picker. Its host handles/removes this entry.
#[wasm_bindgen]
pub fn foreign(open: bool) {
    with(|r| {
        let node = NodeId::from_raw(500, 0);
        if open {
            r.stack.borrow_mut().push(OverlayEntry {
                node,
                trigger: None,
                rect: Rect::new(Point::ZERO, Size::ZERO),
                owned: vec![],
                modal: false,
                dismiss: DismissOn::popover(),
            });
        } else {
            r.stack.borrow_mut().remove(node);
        }
    });
}
#[wasm_bindgen]
pub fn dispose_last() {
    OWNER.with(|s| {
        s.borrow_mut().as_mut().unwrap().owners.pop();
    });
}
#[wasm_bindgen]
pub fn unmount() {
    OWNER.with(|s| *s.borrow_mut() = None);
}
