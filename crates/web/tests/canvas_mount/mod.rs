//! A canvas for a test that mounts more than one.

use mikui_core::components::Mikui;
use mikui_graphics::{WgpuRendererRegistry, WgpuTheme};
use mikui_web::canvas::CanvasHandle;
use wasm_bindgen_futures::JsFuture;
use web_sys::HtmlCanvasElement;

const TRIES: u32 = 5;
const WAIT_MS: i32 = 100;

/// Mounts what `build` gives, with what it says of it. Chrome on Linux with its
/// software adapter can lose the graphics of a canvas that has drawn, and then
/// gives no adapter to the next one that asks. Only that is asked again.
pub async fn mount<T>(
    canvas: &HtmlCanvasElement,
    build: impl Fn() -> (Mikui, T),
) -> (CanvasHandle, T) {
    let mut tried = 1;
    loop {
        let (app, known) = build();
        let mounted = mikui_web::canvas::mount(
            canvas.clone(),
            app,
            WgpuRendererRegistry::with_defaults(),
            WgpuTheme::default(),
            Box::new(mikui_text::BitmapTextSystem::new()),
            None,
            None,
            None,
        )
        .await;
        match mounted {
            Ok(handle) => return (handle, known),
            Err(error) if tried < TRIES && error.0.contains("no WebGPU adapter") => tried += 1,
            Err(error) => panic!("mount {tried} of {TRIES}: {error}"),
        }
        let wait = js_sys::Promise::new(&mut |done, _| {
            web_sys::window()
                .unwrap()
                .set_timeout_with_callback_and_timeout_and_arguments_0(&done, WAIT_MS)
                .unwrap();
        });
        JsFuture::from(wait).await.unwrap();
    }
}
