use wasm_bindgen::JsCast;
use web_sys::{Document, Event, Node, Window};

pub(crate) fn event_path(event: &Event) -> impl Iterator<Item = Node> {
    event
        .composed_path()
        .into_iter()
        .filter_map(|target| target.dyn_into().ok())
}

pub fn window() -> Window {
    web_sys::window().expect("no global `window` exists")
}

pub fn document() -> Document {
    window()
        .document()
        .expect("should have a document on window")
}

pub fn set_panic_hook() {
    #[cfg(feature = "console_error_panic_hook")]
    console_error_panic_hook::set_once();
}
