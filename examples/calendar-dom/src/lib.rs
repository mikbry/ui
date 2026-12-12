use mikui_core::headless::{Calendar, CalendarDate, CalendarRange};
use mikui_web::calendar::WebCalendar;
use std::cell::RefCell;
use wasm_bindgen::prelude::*;

thread_local! { static OWNER: RefCell<Option<WebCalendar>> = const { RefCell::new(None) }; }
fn date(month: u8, day: u8) -> CalendarDate {
    CalendarDate::new(2024, month, day).unwrap()
}
#[wasm_bindgen(start)]
pub fn start() -> Result<(), JsValue> {
    let document = web_sys::window().unwrap().document().unwrap();
    let model = Calendar::new(
        date(1, 31),
        CalendarRange::new(date(1, 15), date(3, 3)).unwrap(),
    );
    let owner = WebCalendar::new(&document, "Choose a date", model)?;
    document
        .get_element_by_id("calendar")
        .unwrap()
        .append_child(&owner.element())?;
    OWNER.with(|slot| *slot.borrow_mut() = Some(owner));
    Ok(())
}
#[wasm_bindgen]
pub fn selected() -> Option<String> {
    OWNER.with(|slot| {
        slot.borrow()
            .as_ref()
            .unwrap()
            .selected()
            .map(|d| d.to_string())
    })
}
#[wasm_bindgen]
pub fn select(month: u8, day: u8) -> Result<bool, JsValue> {
    let date =
        CalendarDate::new(2024, month, day).ok_or_else(|| JsValue::from_str("Invalid date"))?;
    OWNER.with(|slot| slot.borrow().as_ref().unwrap().select(date))
}
#[wasm_bindgen]
pub fn set_disabled(disabled: bool) -> Result<(), JsValue> {
    OWNER.with(|slot| slot.borrow().as_ref().unwrap().set_disabled(disabled))
}
#[wasm_bindgen]
pub fn narrow_range() -> Result<(), JsValue> {
    OWNER.with(|slot| {
        slot.borrow()
            .as_ref()
            .unwrap()
            .set_range(CalendarRange::new(date(2, 20), date(2, 22)).unwrap())
    })
}
#[wasm_bindgen]
pub fn unmount() {
    OWNER.with(|slot| *slot.borrow_mut() = None);
}
