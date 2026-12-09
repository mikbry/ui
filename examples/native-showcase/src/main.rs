//! Native showcase — drives `examples/showcase-common::create_showcase_ui`
//! through the mikui-wgpu declarative bridge (issue #56 §7, AC #1 + #4).
//!
//! The showcase function's *content* (every section's text and component
//! usage) is byte-unchanged from main (AC #3 — audit-grade preservation
//! per Codex round-7 Q6 ratification); this binary is the wgpu-side
//! consumer that proves the bridge runs the shared tree end-to-end.
//! #328 is the one exception to date — a purely structural, additive
//! swap of the page's outermost `View` for a `ScrollArea` so content
//! taller than the window scrolls instead of overlapping; no visible
//! section changed.
//!
//! `HEADLESS=1 cargo run -p native-showcase --release` exits
//! after a single walker pass — useful for CI smoke validation when
//! there is no display server.
//!
//! With the (default-on) `slug` feature, `main` below also selects a Slug
//! font before `.run()` (#311) — the declarative-bridge counterpart of
//! `examples/host-embed-wgpu`'s hand-wired `EmbeddedRenderer::set_slug_font`
//! call (#259). This can no longer go through the one-line `mikui::run!`
//! macro, since that macro only calls `.run()` with no seam to select a
//! font in between; `main` below is `run!`'s own `wgpu` arm, expanded by
//! hand with the Slug step inserted.

use showcase_common::create_showcase_ui;

/// Abel (Google Fonts, SIL Open Font License 1.1) — embedded for this
/// example only, mirroring `examples/host-embed-wgpu`'s own per-example
/// embed (#259); never bundled into the `mikui-wgpu` library itself (font
/// choice is a host/app decision, not a library one). Only referenced
/// under `slug`; an off-feature (`--no-default-features --features wgpu`)
/// build never decodes it and stays on the original bitmap lane.
#[cfg(feature = "slug")]
const ABEL_TTF: &[u8] = include_bytes!("../../../crates/text/tests/fixtures/abel/Abel-Regular.ttf");

/// Real-OS-clipboard [`mikui_core::platform::PlatformHost`] for this
/// showcase's `TextField`s (#447) — the `arboard`-backed demonstration
/// the issue asked for, so Ctrl/Cmd+C/X/V actually reaches the system
/// clipboard here instead of staying a pure in-memory `TextEditState`
/// operation. `arboard::Clipboard`'s own methods need `&mut self`; a
/// `RefCell` is the standard interior-mutability bridge to the trait's
/// `&self` methods, same role it plays in every other `PlatformHost` test
/// double in this codebase.
struct ArboardClipboardHost {
    clipboard: std::cell::RefCell<arboard::Clipboard>,
}

impl ArboardClipboardHost {
    fn new() -> Result<Self, arboard::Error> {
        Ok(Self {
            clipboard: std::cell::RefCell::new(arboard::Clipboard::new()?),
        })
    }
}

impl mikui_core::platform::PlatformHost for ArboardClipboardHost {
    fn copy_to_clipboard(&self, text: &str) -> Result<(), mikui_core::error::MikuiError> {
        self.clipboard.borrow_mut().set_text(text).map_err(|e| {
            mikui_core::error::MikuiError::generic(format!(
                "ArboardClipboardHost: copy_to_clipboard failed: {e}"
            ))
        })
    }

    fn share(
        &self,
        _request: mikui_core::platform::ShareRequest,
    ) -> Result<(), mikui_core::error::MikuiError> {
        Err(mikui_core::error::MikuiError::generic(
            "ArboardClipboardHost: share is not supported — arboard is clipboard-only",
        ))
    }

    fn paste_from_clipboard(
        &self,
        callback: Box<dyn FnOnce(Result<String, mikui_core::error::MikuiError>)>,
    ) {
        // Synchronous, unlike `mikui-web`'s `navigator.clipboard`-backed
        // host — `arboard::Clipboard::get_text` blocks on the OS call, so
        // `callback` always fires before this method returns. See
        // `PlatformHost::paste_from_clipboard`'s own doc for why the
        // trait is callback-based anyway (a web host can't make that
        // same guarantee).
        let result = self.clipboard.borrow_mut().get_text().map_err(|e| {
            mikui_core::error::MikuiError::generic(format!(
                "ArboardClipboardHost: paste_from_clipboard failed: {e}"
            ))
        });
        callback(result);
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let app = match create_showcase_ui() {
        Ok(app) => app,
        Err(e) => {
            eprintln!("Failed to create app: {}", e);
            return Err(Box::<dyn std::error::Error>::from(e.to_string()));
        }
    };

    #[cfg(feature = "slug")]
    let app = {
        let mut text_system = mikui::CompositeTextSystem::new();
        let font_id = text_system
            .register_sfnt_face(
                std::sync::Arc::from(ABEL_TTF.to_vec().into_boxed_slice()),
                0,
            )
            .expect("Abel registers");
        match app.with_slug_font(text_system, font_id) {
            Ok(app) => app,
            Err(e) => {
                eprintln!("Failed to select Slug font: {}", e);
                return Err(Box::<dyn std::error::Error>::from(e.to_string()));
            }
        }
    };

    // #447: a real OS clipboard for this showcase's `TextField`s. A
    // clipboard being unavailable (headless CI, no display server) is not
    // fatal to the showcase itself — fall back to `WgpuApp`'s own default
    // (`NoopPlatformHost`) rather than failing `main` outright, same
    // tolerance `HEADLESS=1` already gets elsewhere in this binary.
    let app = match ArboardClipboardHost::new() {
        Ok(host) => app.with_platform_host(std::rc::Rc::new(host)),
        Err(e) => {
            eprintln!("ArboardClipboardHost unavailable, clipboard shortcuts will no-op: {e}");
            app
        }
    };

    // #552: a live light/dark toggle, sourced from mikui-style's token
    // catalog (#548) via WgpuTheme::default()/::dark() (#549) — the same
    // toggle shape examples/shadcn-parity's own webgpu.html pane already
    // demonstrates on the web backend, here reached through F6 instead of
    // a DOM button (native-showcase has no host chrome of its own to put
    // one in).
    let app = app.with_theme_toggle(true);
    println!(
        "Press F6 (Fn+F6 on a Mac laptop keyboard, where the bare F-row sends media keys) \
         to toggle between the light and dark theme."
    );

    match app.run() {
        Ok(()) => Ok(()),
        Err(e) => {
            eprintln!("Failed to run app: {}", e);
            Err(Box::<dyn std::error::Error>::from(e.to_string()))
        }
    }
}
