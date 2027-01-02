//! Platform services, and the platform an application runs on.
//!
//! [`Platform`] is the contract of ADR 0022: windows, the event loop, the
//! cross-thread wake ([`WakeHandle`]), clipboard, IME, cursor, timers, menus
//! and share. [`TestPlatform`] implements it without a window system, and
//! [`cut_focused_selection`] is the Cut rule on top of it.
//!
//! # `PlatformHost`
//!
//! [`PlatformHost`] is a compatibility contract. [`Platform`] replaces it.
//! Today's hosts use it until each is ported, and it is removed when the last
//! host is ported.
//!
//! The OS clipboard and the native share sheet are host/platform
//! capabilities — `mikui-core` cannot reach them directly today, and once a
//! deployment target is sandboxed (issue #173's wgpu-host-embedding effort)
//! it must not try. [`PlatformHost`] is the contract: the embedding
//! application implements it against whatever OS API it has access to
//! (`web_sys::Clipboard` / `navigator.share` on web, `NSPasteboard` /
//! `UIActivityViewController` on Apple platforms, `arboard` + a custom share
//! sheet on desktop, …) and hands mikui a handle to it. mikui-core ships no
//! OS-touching implementation — only [`NoopPlatformHost`], a safe default
//! for headless targets and tests.
//!
//! There is no dedicated action-registry plumbing for this — none is
//! needed. `Button::on_press` already accepts an arbitrary `Fn()`, so an
//! application wires platform services by capturing a host handle in the
//! closure it passes to `on_press`:
//!
//! ```ignore
//! use std::rc::Rc;
//! use mikui_core::prelude::*;
//! use mikui_core::platform::{NoopPlatformHost, PlatformHost};
//!
//! let host: Rc<dyn PlatformHost> = Rc::new(NoopPlatformHost);
//! let button = Button::new("Copy link").on_press(move || {
//!     let _ = host.copy_to_clipboard("https://example.com");
//! });
//! ```
//!
//! mikui never sees the concrete host type and never calls an OS API itself —
//! the call happens inside application-authored code when the action fires.

use crate::error::MikuiError;

mod clipboard;
mod composition;
mod contract;
pub mod frame_probe;
mod host_window;
pub mod test_platform;
mod wake;
pub mod window_event;

pub use clipboard::{cut_focused_selection, CutOutcome};
pub use composition::apply_composition;
pub use contract::{
    ApplicationState, CompositionEvent, CursorKind, Menu, MenuItem, MenuItemId, Platform,
    PlatformError, PlatformEvent, TimerToken, WindowId, WindowOptions, WindowReport,
};
pub use host_window::HostWindow;
pub use test_platform::{ClipboardCompletion, TestHostWindow, TestPlatform, TestWindow};
pub use wake::{WakeClosed, WakeHandle, WakeReceiver, WakeSender, WakeSource};

/// A native-share request. Every field is optional; a [`PlatformHost`]
/// implementation decides how to honor whichever subset is populated (for
/// example, a web host might build a `web_sys::ShareData`, ignoring fields
/// the share sheet doesn't support).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShareRequest {
    pub title: Option<String>,
    pub text: Option<String>,
    pub url: Option<String>,
}

impl ShareRequest {
    /// An empty share request. Prefer chaining [`title`](Self::title()),
    /// [`text`](Self::text()), and/or [`url`](Self::url()).
    pub fn new() -> Self {
        Self::default()
    }

    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    pub fn url(mut self, url: impl Into<String>) -> Self {
        self.url = Some(url.into());
        self
    }
}

/// Platform services an mikui host implements on behalf of the UI.
///
/// A compatibility contract: [`Platform`] replaces it. Today's hosts use it
/// until each is ported, and it is removed when the last host is ported.
///
/// `mikui-core` deliberately ships no implementation of this trait beyond
/// [`NoopPlatformHost`] — per the crate's own contract-crate rule (no
/// `wasm-bindgen`, `web-sys`, or OS-facing dependencies), every real
/// implementation lives in host/application code. An action reaches the
/// clipboard or the share sheet only by calling through a `PlatformHost` the
/// host supplied; `mikui-core` makes no filesystem or network calls as part
/// of this contract.
pub trait PlatformHost {
    /// Copy `text` to the system clipboard.
    fn copy_to_clipboard(&self, text: &str) -> Result<(), MikuiError>;

    /// Open the OS-native share sheet for `request`.
    fn share(&self, request: ShareRequest) -> Result<(), MikuiError>;

    /// Read the system clipboard, invoking `callback` exactly once with
    /// the result (#447).
    ///
    /// Callback-based rather than a direct `Result<String, MikuiError>`
    /// return (as [`copy_to_clipboard`](Self::copy_to_clipboard) uses)
    /// because not every real implementation can answer synchronously —
    /// a web host's `navigator.clipboard.readText()` is `Promise`-based,
    /// with no way to block the calling thread on it (wasm32 is single-
    /// threaded). A synchronous host (e.g. a native `arboard`-backed
    /// implementation) is free to call `callback` immediately, before
    /// this method returns; an inherently async host calls it later,
    /// once its own future/Promise resolves. Either way, the caller
    /// (`mkui-wgpu`'s `WgpuApp` or `mkui-web`'s canvas — never
    /// `mikui-core` itself) must not assume synchronous completion.
    ///
    /// Has a default implementation — rather than being required
    /// alongside [`copy_to_clipboard`](Self::copy_to_clipboard) and
    /// [`share`](Self::share) — so existing [`PlatformHost`]
    /// implementations that predate this method (added after #206's
    /// original two-method contract shipped) keep compiling unchanged;
    /// the default reports "unsupported" via `callback`, same as a host
    /// that genuinely cannot read the clipboard would.
    fn paste_from_clipboard(&self, callback: Box<dyn FnOnce(Result<String, MikuiError>)>) {
        callback(Err(MikuiError::generic(
            "paste_from_clipboard: not supported by this PlatformHost",
        )));
    }

    /// Copy `text` to the system clipboard, invoking `callback` exactly
    /// once with the result (#447 review follow-up) — the write-side
    /// counterpart to [`paste_from_clipboard`](Self::paste_from_clipboard)'s
    /// callback shape, for callers whose own mutation must wait on
    /// whether the write actually succeeded. [`copy_to_clipboard`](Self::copy_to_clipboard)
    /// alone can't answer that on a host whose real write is
    /// `Promise`-based: a web host can only report "the write was
    /// requested", not "the write succeeded" or "was denied" — see
    /// `mikui-web`'s `canvas` module (its `WebClipboardHost`, not
    /// reachable from this crate) for the concrete case this exists to
    /// fix: Ctrl+X there must only delete the selection once the
    /// clipboard write it depends on has actually gone through, not
    /// merely been dispatched.
    ///
    /// Has a default implementation that calls
    /// [`copy_to_clipboard`](Self::copy_to_clipboard) synchronously and
    /// invokes `callback` immediately with its result — correct for
    /// every synchronous host this crate's own callers ship
    /// (native/`arboard`), and for any existing implementation that
    /// predates this method.
    fn copy_to_clipboard_then(
        &self,
        text: &str,
        callback: Box<dyn FnOnce(Result<(), MikuiError>)>,
    ) {
        callback(self.copy_to_clipboard(text));
    }
}

/// A [`PlatformHost`] that performs no OS work and always succeeds.
///
/// This is the only [`PlatformHost`] `mikui-core` ships. It is the right
/// default for headless targets (CI, server-side rendering) and the natural
/// double for unit tests that exercise an action without a real clipboard or
/// share sheet.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopPlatformHost;

impl PlatformHost for NoopPlatformHost {
    fn copy_to_clipboard(&self, _text: &str) -> Result<(), MikuiError> {
        Ok(())
    }

    fn share(&self, _request: ShareRequest) -> Result<(), MikuiError> {
        Ok(())
    }

    /// Always succeeds with an empty string — consistent with this
    /// host's documented role (a safe, always-succeeding default for
    /// headless targets and tests), rather than the trait's own default
    /// "unsupported" error.
    fn paste_from_clipboard(&self, callback: Box<dyn FnOnce(Result<String, MikuiError>)>) {
        callback(Ok(String::new()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[test]
    fn noop_platform_host_copy_to_clipboard_succeeds() {
        let host = NoopPlatformHost;
        assert!(host.copy_to_clipboard("hello").is_ok());
    }

    #[test]
    fn noop_platform_host_paste_from_clipboard_succeeds_with_an_empty_string() {
        let host = NoopPlatformHost;
        let result = Rc::new(RefCell::new(None));
        let result_in = Rc::clone(&result);
        host.paste_from_clipboard(Box::new(move |r| *result_in.borrow_mut() = Some(r)));
        assert_eq!(result.borrow_mut().take().unwrap().unwrap(), "");
    }

    /// The trait's own default `paste_from_clipboard` — exercised via a
    /// minimal host that implements only the two pre-#447 methods, same
    /// as any real-world implementation that predates this one would —
    /// must report "unsupported" rather than silently doing nothing.
    #[test]
    fn a_host_with_no_paste_override_reports_unsupported() {
        struct CopyOnlyHost;
        impl PlatformHost for CopyOnlyHost {
            fn copy_to_clipboard(&self, _text: &str) -> Result<(), MikuiError> {
                Ok(())
            }
            fn share(&self, _request: ShareRequest) -> Result<(), MikuiError> {
                Ok(())
            }
        }

        let host = CopyOnlyHost;
        let result = Rc::new(RefCell::new(None));
        let result_in = Rc::clone(&result);
        host.paste_from_clipboard(Box::new(move |r| *result_in.borrow_mut() = Some(r)));
        assert!(result.borrow_mut().take().unwrap().is_err());
    }

    /// The trait's own default `copy_to_clipboard_then` must call
    /// through to `copy_to_clipboard` synchronously and report its exact
    /// result — the correct behavior for a host (every one this crate's
    /// own callers ship) whose real write isn't `Promise`-based.
    #[test]
    fn a_host_with_no_copy_to_clipboard_then_override_calls_through_synchronously() {
        let host = NoopPlatformHost;
        let result = Rc::new(RefCell::new(None));
        let result_in = Rc::clone(&result);
        host.copy_to_clipboard_then(
            "hello",
            Box::new(move |r| *result_in.borrow_mut() = Some(r)),
        );
        assert!(result.borrow_mut().take().unwrap().is_ok());
    }

    #[test]
    fn noop_platform_host_share_succeeds() {
        let host = NoopPlatformHost;
        assert!(host
            .share(ShareRequest::new().url("https://example.com"))
            .is_ok());
    }

    #[test]
    fn share_request_builder_retains_every_field() {
        let request = ShareRequest::new()
            .title("Check this out")
            .text("Found this useful")
            .url("https://example.com");

        assert_eq!(request.title.as_deref(), Some("Check this out"));
        assert_eq!(request.text.as_deref(), Some("Found this useful"));
        assert_eq!(request.url.as_deref(), Some("https://example.com"));
    }

    /// A test-only `PlatformHost` that records every call instead of
    /// touching the OS. Demonstrates acceptance criterion #2 (an interface
    /// usable in unit tests, no real clipboard/share sheet involved) and
    /// backs the round-trip test below.
    #[derive(Default)]
    struct RecordingPlatformHost {
        clipboard_calls: RefCell<Vec<String>>,
        share_calls: RefCell<Vec<ShareRequest>>,
    }

    impl PlatformHost for RecordingPlatformHost {
        fn copy_to_clipboard(&self, text: &str) -> Result<(), MikuiError> {
            self.clipboard_calls.borrow_mut().push(text.to_string());
            Ok(())
        }

        fn share(&self, request: ShareRequest) -> Result<(), MikuiError> {
            self.share_calls.borrow_mut().push(request);
            Ok(())
        }
    }

    #[test]
    fn ui_action_round_trips_through_a_host_provided_implementation() {
        use crate::components::{Button, Mikui};

        let host = Rc::new(RecordingPlatformHost::default());
        let host_in = Rc::clone(&host);

        let app = Mikui::new().child(Button::new("Copy link").on_press(move || {
            host_in
                .copy_to_clipboard("https://example.com/post/42")
                .expect("noop/test host must not fail");
        }));

        let root = app.tree().get(app.tree().root()).unwrap();
        let mikui_runtime::NodeKind::Button(button) =
            &app.tree().get(root.children[0]).unwrap().kind
        else {
            panic!("expected Button");
        };
        let action = button.on_press.expect("handler should be registered");
        app.tree().actions().fire(action);

        assert_eq!(
            *host.clipboard_calls.borrow(),
            vec!["https://example.com/post/42".to_string()],
            "the action must reach the host through `PlatformHost`, not an OS API"
        );
        assert!(host.share_calls.borrow().is_empty());
    }
}
