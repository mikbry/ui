#![cfg(target_arch = "wasm32")]

use mikui_web::prelude::*;
use wasm_bindgen::{prelude::*, JsCast};
use wasm_bindgen_futures::JsFuture;
use wasm_bindgen_test::*;
use web_sys::HtmlElement;

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen(inline_js = "export function mock_clipboard() {
    let write;
    const previous = Object.getOwnPropertyDescriptor(navigator, 'clipboard');
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: {
        writeText: text => new Promise((resolve, reject) => { write = { text, resolve, reject }; })
    }});
    return {
        text: () => write?.text ?? '',
        fulfill: () => write.resolve(),
        reject: () => write.reject(new DOMException('Denied', 'NotAllowedError')),
        restore: () => previous ? Object.defineProperty(navigator, 'clipboard', previous) : delete navigator.clipboard
    };
}")]
extern "C" {
    type ClipboardMock;
    fn mock_clipboard() -> ClipboardMock;
    #[wasm_bindgen(method)]
    fn text(this: &ClipboardMock) -> String;
    #[wasm_bindgen(method)]
    fn fulfill(this: &ClipboardMock);
    #[wasm_bindgen(method)]
    fn reject(this: &ClipboardMock);
    #[wasm_bindgen(method)]
    fn restore(this: &ClipboardMock);
}

async fn sleep(ms: i32) {
    let timer = js_sys::Promise::new(&mut |resolve, _| {
        web_sys::window()
            .unwrap()
            .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms)
            .unwrap();
    });
    JsFuture::from(timer).await.unwrap();
}

#[wasm_bindgen_test]
async fn ordinary_buttons_project_toggle_and_async_copy_feedback() {
    let host = document().create_element("div").unwrap();
    host.set_id("app");
    document().body().unwrap().append_child(&host).unwrap();
    let app = Mikui::new().unwrap();
    host.remove_attribute("id").unwrap();
    let mount = app
        .child(Button::new("Favorite").toggle_pressed(false))
        .child(Button::new("Copy").copy_text("https://example.com"))
        .mount()
        .unwrap();
    let button = |selector| -> HtmlElement {
        mount
            .root()
            .query_selector(selector)
            .unwrap()
            .unwrap()
            .dyn_into()
            .unwrap()
    };
    let favorite = button("button[aria-pressed]");
    let copy = button("button[data-copied]");
    favorite.focus().unwrap();
    favorite.click();
    assert_eq!(
        favorite.get_attribute("aria-pressed").as_deref(),
        Some("true")
    );
    assert!(favorite.matches(":focus").unwrap());
    favorite.click();
    assert_eq!(
        favorite.get_attribute("aria-pressed").as_deref(),
        Some("false")
    );
    assert_eq!(favorite.text_content().as_deref(), Some("Favorite"));

    let clipboard = mock_clipboard();
    let copied = || copy.get_attribute("data-copied").as_deref() == Some("true");
    copy.click();
    assert_eq!(clipboard.text(), "https://example.com");
    assert!(!copied());
    clipboard.reject();
    sleep(20).await;
    assert!(!copied());
    copy.click();
    assert!(!copied());
    clipboard.fulfill();
    sleep(20).await;
    assert!(copied());
    sleep(2050).await;
    assert!(!copied());
    clipboard.restore();
    drop(mount);
    host.remove();
}
