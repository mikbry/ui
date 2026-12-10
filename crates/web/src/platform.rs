//! A `web_sys`-backed [`mikui_core::platform::PlatformHost`] implementation
//! for the default DOM backend (#220, parent tracker #173).
//!
//! [`mikui_core::platform::PlatformHost`]'s own module doc shows an
//! application wiring a host into `Button::on_press` by capturing an
//! `Rc<dyn PlatformHost>` in the closure — `mikui-core` ships only
//! [`mikui_core::platform::NoopPlatformHost`] (by design, see ADR 0009);
//! every real implementation lives in host/application code. [`WebPlatformHost`]
//! is this crate's real one: `navigator.clipboard` backs
//! [`copy_to_clipboard`](mikui_core::platform::PlatformHost::copy_to_clipboard)/
//! [`copy_to_clipboard_then`](mikui_core::platform::PlatformHost::copy_to_clipboard_then)/
//! [`paste_from_clipboard`](mikui_core::platform::PlatformHost::paste_from_clipboard),
//! `navigator.share` backs
//! [`share`](mikui_core::platform::PlatformHost::share).
//!
//! Not the same type as `crate::canvas`'s private `WebClipboardHost` (#447,
//! `webgpu`-feature-only, `wasm32`-only): that one exists purely to route
//! the opt-in WebGPU `<canvas>` path's hand-rolled `TextField` Ctrl/Cmd+
//! C/X/V through the shared `PlatformHost` seam instead of calling a
//! browser API inline, and deliberately never implemented `share` (out of
//! that issue's scope). Folding the two together would pull this module's
//! small feature-detection helpers into a module the default DOM path never
//! builds; a few lines of duplicated `Option`-returning feature detection
//! is the cheaper tradeoff kept here instead.
//!
//! ## Testing a real browser API
//!
//! Every method below that actually resolves/rejects a `Promise`
//! (`navigator.clipboard.writeText`/`readText`, `navigator.share`) needs a
//! real browser — the resolution timing, permission prompts, and (for
//! `share`) the transient-user-activation requirement aren't reproducible
//! under `wasm-pack test --node`, and CI's `wasm32` job only compile-checks
//! this crate's tests (`--no-run`; no job executes them in a real browser —
//! see that job's own comment in `.github/workflows/ci.yml`). What *is*
//! deterministic and tested below, without a browser, is the graceful-
//! fallback path every method takes when there's no global `window` at
//! all (true of the plain `wasm-pack test --node` environment these tests
//! actually run under) — the same `Option`-returning feature-detection
//! shape `crate::canvas`'s own `navigator_clipboard` helper uses, and the
//! one real-world case (an insecure origin, or a browser that never shipped
//! the Clipboard/Web Share API) this module can't avoid at runtime either.

use mikui_core::error::MikuiError;
use mikui_core::platform::{PlatformHost, ShareRequest};
use wasm_bindgen::JsValue;

/// Feature-detects `navigator.clipboard`: `Navigator::clipboard()` is a
/// non-nullable Web IDL attribute, so `web_sys` always returns some
/// handle — but on an insecure (non-HTTPS) origin, an older browser, or
/// (the case every test below actually exercises) no global `window` at
/// all, the underlying JS value is `undefined`/missing, and calling a
/// method on that handle would throw. `None` is this module's documented
/// graceful fallback for every one of those cases.
fn navigator_clipboard() -> Option<web_sys::Clipboard> {
    let clipboard = web_sys::window()?.navigator().clipboard();
    let value: &JsValue = clipboard.as_ref();
    if value.is_undefined() || value.is_null() {
        None
    } else {
        Some(clipboard)
    }
}

/// Feature-detects `navigator.share` (the Web Share API — secure contexts
/// only, and as of this writing still missing from Firefox desktop).
/// Unlike [`navigator_clipboard`]'s nullable-*attribute* check above,
/// `share` is a plain method: a browser (or environment, like the `window`-
/// less one these tests actually run under) that doesn't have it has no
/// `share` property on `Navigator` at all, so calling it directly would
/// throw a JS `TypeError` rather than return anything checkable.
/// `js_sys::Reflect::has` is the standard feature-detection idiom for a
/// method that may not exist, as opposed to a getter (like `clipboard`)
/// that never throws and just returns `undefined`.
fn navigator_share() -> Option<web_sys::Navigator> {
    let navigator = web_sys::window()?.navigator();
    let has_share = js_sys::Reflect::has(&navigator, &JsValue::from_str("share")).unwrap_or(false);
    has_share.then_some(navigator)
}

/// A [`PlatformHost`] implementation backed by real browser APIs (#220):
/// `navigator.clipboard` (`writeText`/`readText`) and `navigator.share`.
/// Unlike [`mikui_core::platform::NoopPlatformHost`], every method here can
/// genuinely fail — but not always through the same channel. "No such API
/// in this browser/context" is always a synchronous `Err` (or the
/// callback's `Err` branch, for the two methods that take one). A denied
/// permission or the user dismissing the share sheet, though, rejects the
/// real `Promise` *after* [`copy_to_clipboard`](Self::copy_to_clipboard)/
/// [`share`](Self::share) have already returned `Ok` (neither has a
/// callback to report that through) — those two only log the rejection to
/// the console; [`copy_to_clipboard_then`](Self::copy_to_clipboard_then)
/// and [`paste_from_clipboard`](Self::paste_from_clipboard) are the ones
/// whose callback actually reports it as `Err`. See each method's own doc
/// for which bucket it falls into.
///
/// Applications wire this in themselves, the same way
/// [`mikui_core::platform::PlatformHost`]'s own module doc shows:
///
/// ```ignore
/// use std::rc::Rc;
/// use mikui_core::platform::PlatformHost;
/// use mikui_web::prelude::*; // also re-exports `WebPlatformHost` itself
///
/// let host: Rc<dyn PlatformHost> = Rc::new(WebPlatformHost::new());
/// let button = Button::new("Copy link").on_press(move || {
///     let _ = host.copy_to_clipboard("https://example.com");
/// });
/// ```
#[derive(Clone, Copy, Debug, Default)]
pub struct WebPlatformHost;

impl WebPlatformHost {
    /// Equivalent to [`WebPlatformHost::default`], spelled out so call
    /// sites don't need a `Default::default()` turbofish — the same
    /// convention [`mikui_core::platform::ShareRequest::new`] follows.
    pub fn new() -> Self {
        Self
    }
}

impl PlatformHost for WebPlatformHost {
    /// Fire-and-forget: `navigator.clipboard.writeText()` is `Promise`-
    /// based, so `Ok(())` means only "a real clipboard exists and the
    /// write was requested", not "the write succeeded" — see
    /// [`copy_to_clipboard_then`](Self::copy_to_clipboard_then) for the
    /// stronger, callback-reported guarantee. A rejected `Promise` (denied
    /// permission, document not focused) is logged to the console rather
    /// than silently dropped — there is nowhere else for it to go once
    /// this method has already returned `Ok`.
    fn copy_to_clipboard(&self, text: &str) -> Result<(), MikuiError> {
        let Some(clipboard) = navigator_clipboard() else {
            return Err(MikuiError::generic(
                "WebPlatformHost::copy_to_clipboard: navigator.clipboard is unavailable",
            ));
        };
        // `write_text` itself (which creates the `Promise` and starts the
        // real OS-level write attempt) runs synchronously, in the same
        // call stack as the user gesture that triggered this — some
        // browsers only allow a clipboard write to start within that
        // synchronous window; only the `.await` below needs `spawn_local`.
        let promise = clipboard.write_text(text);
        wasm_bindgen_futures::spawn_local(async move {
            if let Err(err) = wasm_bindgen_futures::JsFuture::from(promise).await {
                web_sys::console::warn_2(
                    &JsValue::from_str("mikui: navigator.clipboard.writeText rejected"),
                    &err,
                );
            }
        });
        Ok(())
    }

    /// The callback-reported counterpart to
    /// [`copy_to_clipboard`](Self::copy_to_clipboard): `callback` fires
    /// only once the real `writeText()` `Promise` actually settles,
    /// reporting whether the write succeeded or was rejected — see
    /// [`PlatformHost::copy_to_clipboard_then`]'s own doc for why a caller
    /// might need that stronger guarantee instead.
    fn copy_to_clipboard_then(
        &self,
        text: &str,
        callback: Box<dyn FnOnce(Result<(), MikuiError>)>,
    ) {
        let Some(clipboard) = navigator_clipboard() else {
            callback(Err(MikuiError::generic(
                "WebPlatformHost::copy_to_clipboard_then: navigator.clipboard is unavailable",
            )));
            return;
        };
        let promise = clipboard.write_text(text);
        wasm_bindgen_futures::spawn_local(async move {
            match wasm_bindgen_futures::JsFuture::from(promise).await {
                Ok(_) => callback(Ok(())),
                Err(err) => {
                    web_sys::console::warn_2(
                        &JsValue::from_str("mikui: navigator.clipboard.writeText rejected"),
                        &err,
                    );
                    callback(Err(MikuiError::generic(
                        "WebPlatformHost::copy_to_clipboard_then: writeText rejected (denied permission?)",
                    )));
                }
            }
        });
    }

    /// Reads `navigator.clipboard.readText()`, a `Promise`, hence the
    /// callback rather than a direct return — see
    /// [`PlatformHost::paste_from_clipboard`]'s own doc for the contract.
    fn paste_from_clipboard(&self, callback: Box<dyn FnOnce(Result<String, MikuiError>)>) {
        let Some(clipboard) = navigator_clipboard() else {
            callback(Err(MikuiError::generic(
                "WebPlatformHost::paste_from_clipboard: navigator.clipboard is unavailable",
            )));
            return;
        };
        let promise = clipboard.read_text();
        wasm_bindgen_futures::spawn_local(async move {
            match wasm_bindgen_futures::JsFuture::from(promise).await {
                Ok(value) => match value.as_string() {
                    Some(text) => callback(Ok(text)),
                    None => callback(Err(MikuiError::generic(
                        "WebPlatformHost::paste_from_clipboard: readText resolved to a non-string value",
                    ))),
                },
                Err(err) => {
                    web_sys::console::warn_2(
                        &JsValue::from_str("mikui: navigator.clipboard.readText rejected"),
                        &err,
                    );
                    callback(Err(MikuiError::generic(
                        "WebPlatformHost::paste_from_clipboard: readText rejected (denied permission?)",
                    )));
                }
            }
        });
    }

    /// `navigator.share()` (the Web Share API) for `request`: builds a
    /// `web_sys::ShareData` from whichever of `title`/`text`/`url` is
    /// populated and calls `Navigator::share_with_data`. Fire-and-forget,
    /// same `Ok` contract as [`copy_to_clipboard`](Self::copy_to_clipboard)
    /// above — `PlatformHost::share`'s signature has no callback to report
    /// the real share-sheet `Promise`'s eventual resolution through, and
    /// that `Promise` only settles once the user actually picks a target
    /// (or cancels/the browser rejects for missing transient activation).
    /// A rejected `Promise` is logged to the console, same as a rejected
    /// clipboard write.
    fn share(&self, request: ShareRequest) -> Result<(), MikuiError> {
        let Some(navigator) = navigator_share() else {
            return Err(MikuiError::generic(
                "WebPlatformHost::share: navigator.share is unavailable",
            ));
        };
        let data = web_sys::ShareData::new();
        if let Some(title) = request.title {
            data.set_title(&title);
        }
        if let Some(text) = request.text {
            data.set_text(&text);
        }
        if let Some(url) = request.url {
            data.set_url(&url);
        }
        let promise = navigator.share_with_data(&data);
        wasm_bindgen_futures::spawn_local(async move {
            if let Err(err) = wasm_bindgen_futures::JsFuture::from(promise).await {
                web_sys::console::warn_2(
                    &JsValue::from_str("mikui: navigator.share rejected"),
                    &err,
                );
            }
        });
        Ok(())
    }
}

// `target_arch = "wasm32"`, not just `cfg(test)`: `wasm-bindgen-test` (the
// dev-dependency every test below needs) is only declared for that target
// (`crates/web/Cargo.toml`'s `[target.'cfg(target_arch = "wasm32")'.dev-
// dependencies]`) — on a native `cargo test`, this whole module is skipped
// rather than failing to resolve the crate.
#[cfg(all(test, target_arch = "wasm32"))]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    // `wasm_bindgen_test` (not plain `#[test]`) because `web_sys`/
    // `wasm_bindgen` calls panic on a native target outside a wasm32 JS
    // host — this module's own module doc explains why these specific
    // tests, rather than the real browser-API success paths, are what's
    // deterministic here. No `wasm_bindgen_test_configure!(run_in_browser)`:
    // every test below depends on running *without* a `window` global,
    // which is exactly what plain `wasm-pack test --node` (CI's
    // compile-only `--no-run` check's local equivalent) provides.

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn copy_to_clipboard_reports_unavailable_with_no_window() {
        let host = WebPlatformHost::new();
        let err = host
            .copy_to_clipboard("hello")
            .expect_err("no `window` global exists under `wasm-pack test --node`");
        assert!(err
            .to_string()
            .contains("navigator.clipboard is unavailable"));
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn copy_to_clipboard_then_reports_unavailable_with_no_window() {
        let host = WebPlatformHost;
        let result = Rc::new(RefCell::new(None));
        let result_in = Rc::clone(&result);
        host.copy_to_clipboard_then(
            "hello",
            Box::new(move |r| *result_in.borrow_mut() = Some(r)),
        );
        let err = result
            .borrow_mut()
            .take()
            .expect("callback must fire synchronously with no window")
            .expect_err("no `window` global exists under `wasm-pack test --node`");
        assert!(err
            .to_string()
            .contains("navigator.clipboard is unavailable"));
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn paste_from_clipboard_reports_unavailable_with_no_window() {
        let host = WebPlatformHost::new();
        let result = Rc::new(RefCell::new(None));
        let result_in = Rc::clone(&result);
        host.paste_from_clipboard(Box::new(move |r| *result_in.borrow_mut() = Some(r)));
        let err = result
            .borrow_mut()
            .take()
            .expect("callback must fire synchronously with no window")
            .expect_err("no `window` global exists under `wasm-pack test --node`");
        assert!(err
            .to_string()
            .contains("navigator.clipboard is unavailable"));
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn share_reports_unavailable_with_no_window() {
        let host = WebPlatformHost::new();
        let err = host
            .share(ShareRequest::new().url("https://example.com"))
            .expect_err("no `window` global exists under `wasm-pack test --node`");
        assert!(err.to_string().contains("navigator.share is unavailable"));
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn web_platform_host_is_usable_through_the_trait_object_the_module_doc_shows() {
        use mikui_core::components::{Button, Mikui};

        let host: Rc<dyn PlatformHost> = Rc::new(WebPlatformHost::new());
        let app = Mikui::new().child(Button::new("Copy link").on_press(move || {
            // Even though there's no `window` here, the point of this test
            // is that `WebPlatformHost` satisfies `dyn PlatformHost` and
            // round-trips through an action the same way
            // `mikui_core::platform`'s own `RecordingPlatformHost` test
            // does — not that the call succeeds.
            let _ = host.copy_to_clipboard("https://example.com/post/42");
        }));

        let root = app.tree().get(app.tree().root()).unwrap();
        let mikui_runtime::NodeKind::Button(button) =
            &app.tree().get(root.children[0]).unwrap().kind
        else {
            panic!("expected Button");
        };
        let action = button.on_press.expect("handler should be registered");
        // Must not panic — `copy_to_clipboard`'s `Err` path on a
        // window-less environment is exactly as graceful as a real
        // browser's "no Clipboard API" case.
        app.tree().actions().fire(action);
    }
}
