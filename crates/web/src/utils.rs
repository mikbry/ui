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

pub(crate) fn after_delay(
    delay: std::time::Duration,
    callback: impl FnOnce(std::time::Duration) + 'static,
) {
    let clock = window().performance();
    let start = clock.as_ref().map(|clock| clock.now());
    let callback = wasm_bindgen::closure::Closure::once_into_js(move || {
        let elapsed = clock.zip(start).map_or(delay, |(clock, start)| {
            std::time::Duration::from_millis((clock.now() - start).round() as u64)
        });
        callback(elapsed);
    });
    let _ = window().set_timeout_with_callback_and_timeout_and_arguments_0(
        callback.unchecked_ref(),
        delay.as_millis().min(i32::MAX as u128) as i32,
    );
}

pub fn set_panic_hook() {
    #[cfg(feature = "console_error_panic_hook")]
    console_error_panic_hook::set_once();
}
