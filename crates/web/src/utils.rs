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

/// `clientX` and `clientY` with their fraction, which the typed getters drop:
/// a Slider's value and a Scroll Area's bar follow the pointer by less than a
/// pixel.
pub(crate) fn client_position(event: &web_sys::MouseEvent) -> (f64, f64) {
    let read = |name: &str, whole: i32| {
        js_sys::Reflect::get(event, &wasm_bindgen::JsValue::from_str(name))
            .ok()
            .and_then(|value| value.as_f64())
            .unwrap_or_else(|| f64::from(whole))
    };
    (
        read("clientX", event.client_x()),
        read("clientY", event.client_y()),
    )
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
