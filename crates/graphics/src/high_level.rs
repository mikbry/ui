//! High-level `Mikui` entry point for the wgpu backend.
//! Provides the declarative AppTree path plus `with_scene` as a retained
//! low-level raw-scene escape hatch.
//!
//! Sprint 5 (issue #56): the entry point now mirrors the web + console
//! backends — `Mikui::new()?.child(...).run()` — built on the
//! `mikui_runtime::AppTree` substrate via [`mikui_core::components::Mikui`].
//! The scene is rebuilt from the tree on every render (eager rebuild on
//! dirty signal, per ADR 0006 + Codex round-7 Q3).
//!
//! [`Mikui::with_scene`] is the **retained low-level escape hatch** for
//! renderer tests, custom HUDs, headless tessellation demos, and future
//! direct-GPU work (Slug glyph rendering, mikui-vector primitives).
//! Both surfaces — declarative `Mikui::new` and low-level `with_scene` —
//! coexist as documented public API. See ADR 0006 §"`with_scene` as
//! the retained low-level escape hatch".

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use mikui_core::components::Component;
use mikui_core::error::MikuiError;
use mikui_text::TextSystem;
#[cfg(feature = "slug")]
use mikui_text::{CompositeTextSystem, FontId, TextRenderClass};

use crate::bridge::{WgpuRenderable, WgpuRendererRegistry};
use crate::{Scene, Size, WgpuApp};

#[cfg(not(target_arch = "wasm32"))]
type GraphicsLost = Box<dyn FnMut(&str)>;

/// High-level mikui-graphics entry point. Wraps the [`WgpuApp`] event-loop
/// shell so downstream consumers can hand the bridge crate a single
/// type and let it decide whether to drive a winit event loop, a
/// headless tessellation pass, or (later) a web canvas.
///
/// Two construction paths, both supported as documented public API:
///
/// - **Declarative (recommended for app code)** — `Mikui::new()?.child(...).run()`.
///   Builds an `mikui_runtime::AppTree` via `mikui_core`'s lowering
///   registry; the walker projects it into a scene per frame. This is
///   the cross-binding identity the web and console backends also expose.
/// - **Low-level escape hatch** — `Mikui::with_scene(scene).run()`. Hands
///   a pre-built `Scene` to the renderer unchanged. The right surface
///   for renderer tests, custom HUDs, headless tessellation demos, and
///   future direct-GPU work (Slug glyph rendering, mikui-vector
///   primitives). See ADR 0006.
pub struct Mikui {
    app: WgpuApp,
    /// Stored alongside `app` so `.child()` can lower into the runtime
    /// tree without unwrapping the `Option`. Moved into the app on
    /// `.run()`.
    core: Option<mikui_core::components::Mikui>,
    registry: Option<WgpuRendererRegistry>,
    #[cfg(not(target_arch = "wasm32"))]
    graphics_lost: Option<GraphicsLost>,
    /// What [`Mikui::into_app`] sets; without it the app is light.
    #[cfg(not(target_arch = "wasm32"))]
    theme_mode: Option<mikui_core::theme::ThemeMode>,
    /// Optional explicitly-supplied text system (#66). When `Some`, it is
    /// threaded into the `WgpuApp` on `.run()` so the declarative path renders
    /// against a custom/composite text system instead of the bitmap default,
    /// and is **never** replaced during `run` or a per-frame rebuild.
    ///
    /// Read only by [`Mikui::into_app`], which is native-only (`Mikui::run`'s
    /// winit event loop) — a wasm32 host (#277) drives its own canvas loop
    /// directly against `walk_app_tree`/`EmbeddedRenderer` instead of
    /// `Mikui::run`, so this field is legitimately write-only there today.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    text_system: Option<Arc<dyn TextSystem>>,
    /// Given to the app by [`Mikui::into_app`].
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    language: Option<String>,
    /// Optional `FontId` component text should route through the Slug lane
    /// against (#311), set via [`Mikui::with_slug_font`]. Threaded into the
    /// `WgpuApp` on `.run()` alongside `text_system` — the two travel
    /// together because a `FontId` is only meaningful against the text
    /// system it was registered on.
    #[cfg(feature = "slug")]
    slug_font_id: Option<FontId>,
    /// Optional bold-weight counterpart of `slug_font_id` (#434), set via
    /// [`Mikui::with_slug_font_weights`]. Threaded into the `WgpuApp` on
    /// `.run()` via [`WgpuApp::set_slug_font_id_bold`], alongside
    /// `slug_font_id`/`text_system` — same reasoning as `slug_font_id`.
    #[cfg(feature = "slug")]
    slug_font_id_bold: Option<FontId>,
    /// Optional medium-weight counterpart of `slug_font_id` (#434), set via
    /// [`Mikui::with_slug_font_weights`]. Threaded into the `WgpuApp` on
    /// `.run()` via [`WgpuApp::set_slug_font_id_medium`], same reasoning as
    /// `slug_font_id_bold`.
    #[cfg(feature = "slug")]
    slug_font_id_medium: Option<FontId>,
    /// Optional real-OS-clipboard seam (#447), set via
    /// [`Mikui::with_platform_host`]. Threaded into the `WgpuApp` on
    /// `.run()` via [`WgpuApp::set_platform_host`] — `None` keeps
    /// `WgpuApp`'s own default ([`mikui_core::platform::NoopPlatformHost`]).
    platform_host: Option<Rc<dyn mikui_core::platform::PlatformHost>>,
    /// Opt-in F6 light/dark theme-toggle keybinding (#552), set via
    /// [`Mikui::with_theme_toggle`]. Threaded into the `WgpuApp` on
    /// `.run()` via [`WgpuApp::set_theme_toggle_enabled`] — `false` keeps
    /// `WgpuApp`'s own default (no keybinding armed). Stored as its own
    /// field rather than set directly on `self.app`, same reasoning as
    /// `platform_host`/`text_system`/`slug_font_id` above: the
    /// declarative construction path's `into_app` builds a *fresh*
    /// `WgpuApp` via `WgpuApp::with_app_tree[_and_text_system]`,
    /// discarding `self.app` entirely, so a flag set directly on it
    /// would silently not survive `run` on that path.
    ///
    /// Read only by [`Mikui::into_app`], which (like `text_system` above)
    /// is native-only — a wasm32 host drives its own canvas loop instead
    /// of `Mikui::run`, so this field is legitimately write-only there.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    theme_toggle_enabled: bool,
    /// Shared flag for a showcase's own visible theme-toggle button
    /// (#569), handed out via [`Mikui::theme_toggle_flag`] so a button
    /// built through the declarative `.child(...)` path — before any
    /// `WgpuApp` exists — can still ask the eventual live app to
    /// [`WgpuApp::toggle_theme`]. Allocated once here (not on `self.app`)
    /// because `into_app`'s declarative branch discards `self.app` and
    /// builds a *fresh* `WgpuApp` via `WgpuApp::with_app_tree` — same
    /// "stored on the wrapper, threaded in on `run`" shape as
    /// `theme_toggle_enabled` above, just for a value `WgpuApp` needs to
    /// keep mutating afterwards rather than copy once.
    theme_toggle_flag: Rc<Cell<bool>>,
    /// Opt-in "modern Mac app" window chrome (#557), set via
    /// [`Mikui::with_embedded_titlebar`]. Threaded into the `WgpuApp` on
    /// `.run()` via [`WgpuApp::set_embedded_titlebar`] — `false` keeps
    /// `WgpuApp`'s own default (the window's ordinary opaque titlebar
    /// bar), same "host decides" shape as `platform_host`/
    /// `theme_toggle_enabled` above. Read only by [`Mikui::into_app`],
    /// which (like `text_system`/`theme_toggle_enabled` above) is
    /// native-only — a wasm32 host drives its own canvas loop instead of
    /// `Mikui::run`, so this field is legitimately write-only there.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    embedded_titlebar: bool,
    /// Opt-in macOS window vibrancy (#558), set via
    /// [`Mikui::with_vibrancy`]. Threaded into the `WgpuApp` on `.run()`
    /// via [`WgpuApp::set_vibrancy`] — `false` keeps `WgpuApp`'s own
    /// default (the window's ordinary opaque background), same "host
    /// decides" shape as `embedded_titlebar` above. Read only by
    /// [`Mikui::into_app`], which (like `embedded_titlebar`) is
    /// native-only.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    vibrancy: bool,
    /// Window title set with [`Mikui::with_window_title`]; `None` keeps the
    /// `WgpuApp`'s own.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    window_title: Option<String>,
    /// Window size set with [`Mikui::with_window_size`]; `None` keeps the
    /// scene's viewport.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    window_size: Option<Size>,
}

impl Mikui {
    pub fn new() -> Result<Self, MikuiError> {
        Ok(Self {
            app: WgpuApp::new(Scene::new(Size::new(1280.0, 720.0))),
            core: Some(mikui_core::components::Mikui::new()),
            registry: Some(WgpuRendererRegistry::with_defaults()),
            text_system: None,
            language: None,
            #[cfg(feature = "slug")]
            slug_font_id: None,
            #[cfg(feature = "slug")]
            slug_font_id_bold: None,
            #[cfg(feature = "slug")]
            slug_font_id_medium: None,
            platform_host: None,
            theme_toggle_enabled: false,
            theme_toggle_flag: Rc::new(Cell::new(false)),
            embedded_titlebar: false,
            vibrancy: false,
            window_title: None,
            window_size: None,
            #[cfg(not(target_arch = "wasm32"))]
            graphics_lost: None,
            #[cfg(not(target_arch = "wasm32"))]
            theme_mode: None,
        })
    }

    /// Wrap a pre-built [`mikui_core::components::Mikui`] (and its
    /// `AppTree`) so the wgpu backend can run it. Used by examples and
    /// FFI bindings that build the tree directly via `tree.push_custom`
    /// for `NodeKind::Custom` nodes (the `examples/atoms-on-wgpu`
    /// showcase routes through this).
    pub fn from_core(core: mikui_core::components::Mikui) -> Result<Self, MikuiError> {
        Ok(Self {
            app: WgpuApp::new(Scene::new(Size::new(1280.0, 720.0))),
            core: Some(core),
            registry: Some(WgpuRendererRegistry::with_defaults()),
            text_system: None,
            language: None,
            #[cfg(feature = "slug")]
            slug_font_id: None,
            #[cfg(feature = "slug")]
            slug_font_id_bold: None,
            #[cfg(feature = "slug")]
            slug_font_id_medium: None,
            platform_host: None,
            theme_toggle_enabled: false,
            theme_toggle_flag: Rc::new(Cell::new(false)),
            embedded_titlebar: false,
            vibrancy: false,
            window_title: None,
            window_size: None,
            #[cfg(not(target_arch = "wasm32"))]
            graphics_lost: None,
            #[cfg(not(target_arch = "wasm32"))]
            theme_mode: None,
        })
    }

    /// Wrap a pre-built [`mikui_core::components::Mikui`] **and an explicitly
    /// supplied text system** (#66).
    ///
    /// This is the declarative path's seam for a custom/composite text system:
    /// the bitmap + Slug (+ outline, from #67) [`CompositeTextSystem`] is handed
    /// in here and retained for the lifetime of the app. `run` threads it into
    /// the live [`WgpuApp`] via [`WgpuApp::with_app_tree_and_text_system`]
    /// instead of falling back to the bitmap default, and it is never replaced
    /// during a per-frame scene rebuild.
    ///
    /// [`CompositeTextSystem`]: mikui_text::CompositeTextSystem
    pub fn from_core_with_text_system(
        core: mikui_core::components::Mikui,
        text_system: Arc<dyn TextSystem>,
    ) -> Result<Self, MikuiError> {
        Ok(Self {
            app: WgpuApp::new(Scene::new(Size::new(1280.0, 720.0))),
            core: Some(core),
            registry: Some(WgpuRendererRegistry::with_defaults()),
            text_system: Some(text_system),
            language: None,
            #[cfg(feature = "slug")]
            slug_font_id: None,
            #[cfg(feature = "slug")]
            slug_font_id_bold: None,
            #[cfg(feature = "slug")]
            slug_font_id_medium: None,
            platform_host: None,
            theme_toggle_enabled: false,
            theme_toggle_flag: Rc::new(Cell::new(false)),
            embedded_titlebar: false,
            vibrancy: false,
            window_title: None,
            window_size: None,
            #[cfg(not(target_arch = "wasm32"))]
            graphics_lost: None,
            #[cfg(not(target_arch = "wasm32"))]
            theme_mode: None,
        })
    }

    /// Pair a Slug-registered [`CompositeTextSystem`] with the [`FontId`]
    /// component text should route through the Slug lane against (#311) —
    /// the declarative-bridge counterpart of `examples/host-embed-wgpu`'s
    /// hand-wired `EmbeddedRenderer::set_slug_font` call (#259), reached
    /// here instead of by bypassing the bridge.
    ///
    /// Rejects `font_id` if it isn't actually registered as a
    /// [`TextRenderClass::Slug`] provider on `text_system` — pairing a
    /// `FontId` with the wrong (or no) text system is exactly the silent
    /// "feature flag flipped, runtime behavior didn't" failure #311 exists
    /// to close, so this constructor refuses to build a mismatched pair
    /// rather than let it degrade to bitmap unnoticed.
    ///
    /// `run` threads both `text_system` and `font_id` into the live
    /// [`WgpuApp`] (via [`WgpuApp::with_app_tree_and_text_system`] +
    /// [`WgpuApp::set_slug_font_id`]), and neither is replaced during a
    /// per-frame rebuild — same retention contract as
    /// [`Mikui::from_core_with_text_system`].
    #[cfg(feature = "slug")]
    pub fn with_slug_font(
        mut self,
        text_system: CompositeTextSystem,
        font_id: FontId,
    ) -> Result<Self, MikuiError> {
        if text_system.render_class(font_id) != Some(TextRenderClass::Slug) {
            return Err(MikuiError::initialization(
                "Mikui::with_slug_font: font_id is not registered as a Slug-class face on the supplied text system",
            ));
        }
        self.text_system = Some(Arc::new(text_system));
        self.slug_font_id = Some(font_id);
        // A prior `with_slug_font_weights` call may have left bold/medium
        // ids pointing at a now-replaced text system — clear them so a
        // bold/medium run doesn't resolve a stale `FontId` that's absent
        // from `text_system` and silently fall back to bitmap.
        self.slug_font_id_bold = None;
        self.slug_font_id_medium = None;
        Ok(self)
    }

    /// Bold/medium-aware sibling of [`Mikui::with_slug_font`] (#434) — pairs
    /// a Slug-registered [`CompositeTextSystem`] with up to three
    /// [`FontId`]s at once: `font_id` (regular), plus the optional bold and
    /// medium counterparts a `font-semibold`/`font-bold`-resolving
    /// [`crate::types::FontWeight::Bold`] run, or a themed `Button`'s
    /// always-[`crate::types::FontWeight::Medium`] label, should route
    /// through instead of falling back to `font_id`'s own metrics/glyphs.
    /// Use this instead of `with_slug_font` when the native render path
    /// should also close that gap — the same three-face pattern
    /// `mikui_web::canvas::mount` (the browser WebGPU canvas pane) already
    /// wires through on the web side.
    ///
    /// Rejects `bold_font_id`/`medium_font_id` (same as `font_id`) if
    /// either is `Some` but not actually registered as a
    /// [`TextRenderClass::Slug`] provider on `text_system` — same
    /// "feature flag flipped, runtime behavior didn't" guard
    /// `with_slug_font` already applies to the regular face.
    ///
    /// `run` threads all three into the live [`WgpuApp`] (via
    /// [`WgpuApp::with_app_tree_and_text_system`] + [`WgpuApp::
    /// set_slug_font_id`]/[`WgpuApp::set_slug_font_id_bold`]/[`WgpuApp::
    /// set_slug_font_id_medium`]), and none are replaced during a
    /// per-frame rebuild — same retention contract as
    /// [`Mikui::with_slug_font`].
    #[cfg(feature = "slug")]
    pub fn with_slug_font_weights(
        mut self,
        text_system: CompositeTextSystem,
        font_id: FontId,
        bold_font_id: Option<FontId>,
        medium_font_id: Option<FontId>,
    ) -> Result<Self, MikuiError> {
        if text_system.render_class(font_id) != Some(TextRenderClass::Slug) {
            return Err(MikuiError::initialization(
                "Mikui::with_slug_font_weights: font_id is not registered as a Slug-class face on the supplied text system",
            ));
        }
        if let Some(bold_font_id) = bold_font_id {
            if text_system.render_class(bold_font_id) != Some(TextRenderClass::Slug) {
                return Err(MikuiError::initialization(
                    "Mikui::with_slug_font_weights: bold_font_id is not registered as a Slug-class face on the supplied text system",
                ));
            }
        }
        if let Some(medium_font_id) = medium_font_id {
            if text_system.render_class(medium_font_id) != Some(TextRenderClass::Slug) {
                return Err(MikuiError::initialization(
                    "Mikui::with_slug_font_weights: medium_font_id is not registered as a Slug-class face on the supplied text system",
                ));
            }
        }
        self.text_system = Some(Arc::new(text_system));
        self.slug_font_id = Some(font_id);
        self.slug_font_id_bold = bold_font_id;
        self.slug_font_id_medium = medium_font_id;
        Ok(self)
    }

    /// The application's language (BCP 47, such as `"ja"`); see
    /// [`WgpuApp::language`]. With the default fonts it is one setting for the
    /// process.
    pub fn language(mut self, language: impl Into<String>) -> Self {
        self.language = Some(language.into());
        self
    }

    /// Start on the built-in 5×7 bitmap face instead of the default Lato
    /// (#1197). The explicit counterpart of the default: layout and paint use
    /// [`mikui_text::FontId::BITMAP`] with no Slug lane. This is also what every default
    /// app does when the `slug` feature is off (ADR 0002 fallback), and what
    /// pixel-exact bitmap goldens want.
    pub fn with_bitmap_text(mut self) -> Self {
        self.text_system = Some(Arc::new(mikui_text::BitmapTextSystem::new()));
        #[cfg(feature = "slug")]
        {
            self.slug_font_id = None;
            self.slug_font_id_bold = None;
            self.slug_font_id_medium = None;
        }
        self
    }

    /// Supply the embedding host's own
    /// [`mikui_core::platform::PlatformHost`] implementation (#447) — e.g.
    /// an `arboard`-backed one — so a focused `TextField`'s Ctrl/Cmd+C/X/V
    /// reaches a real OS clipboard. `run` threads it into the live
    /// [`WgpuApp`] via [`WgpuApp::set_platform_host`]; leaving it unset
    /// keeps `WgpuApp`'s own default
    /// ([`mikui_core::platform::NoopPlatformHost`]).
    pub fn with_platform_host(mut self, host: Rc<dyn mikui_core::platform::PlatformHost>) -> Self {
        self.platform_host = Some(host);
        self
    }

    /// Light, dark or the system's choice, for `mikui::Application`.
    #[cfg(not(target_arch = "wasm32"))]
    #[doc(hidden)]
    pub fn with_theme_mode(mut self, mode: mikui_core::theme::ThemeMode) -> Self {
        self.theme_mode = Some(mode);
        self
    }

    /// Arm the F6 light/dark theme-toggle keybinding (#552). `run` threads
    /// it into the live [`WgpuApp`] via
    /// [`WgpuApp::set_theme_toggle_enabled`]; leaving it unset (`false`,
    /// the default) keeps `WgpuApp`'s own no-keybinding-armed default —
    /// same "host decides" shape as [`Mikui::with_platform_host`]. When
    /// armed, pressing F6 swaps the active theme between
    /// [`crate::theme::WgpuTheme::default`] (light, #549) and
    /// [`crate::theme::WgpuTheme::dark`] via [`WgpuApp::toggle_theme`] —
    /// the native equivalent of `examples/shadcn-parity`'s own
    /// `set_canvas_theme` toggle.
    pub fn with_theme_toggle(mut self, enabled: bool) -> Self {
        self.theme_toggle_enabled = enabled;
        self
    }

    /// Opt into the "modern Mac app" embedded-traffic-lights window
    /// chrome (#557): the window's titlebar bar disappears and its
    /// close/minimize/zoom buttons sit directly in the content view
    /// instead. `run` threads it into the live [`WgpuApp`] via
    /// [`WgpuApp::set_embedded_titlebar`]; leaving it unset (`false`, the
    /// default) keeps `WgpuApp`'s own ordinary-titlebar default — same
    /// "host decides" shape as [`Mikui::with_platform_host`]/
    /// [`Mikui::with_theme_toggle`]. A no-op on every non-macOS target —
    /// see [`WgpuApp::set_embedded_titlebar`]'s own doc.
    pub fn with_embedded_titlebar(mut self, enabled: bool) -> Self {
        self.embedded_titlebar = enabled;
        self
    }

    /// Opt into macOS window vibrancy (#558): a real `NSVisualEffectView`
    /// installed as the window's content-view backing, so its background
    /// becomes a translucent, frosted-glass layer that samples and
    /// blurs whatever is behind it. `run` threads it into the live
    /// [`WgpuApp`] via [`WgpuApp::set_vibrancy`]; leaving it unset
    /// (`false`, the default) keeps `WgpuApp`'s own ordinary opaque
    /// background — same "host decides" shape as
    /// [`Mikui::with_embedded_titlebar`]. A no-op on every non-macOS
    /// target — see [`WgpuApp::set_vibrancy`]'s own doc.
    pub fn with_vibrancy(mut self, enabled: bool) -> Self {
        self.vibrancy = enabled;
        self
    }

    /// Set the window's title. Without it the title is "mikui".
    pub fn with_window_title(mut self, title: impl Into<String>) -> Self {
        self.window_title = Some(title.into());
        self
    }

    /// Be told when the graphics device was lost and no other can be had. See
    /// [`WgpuApp::on_graphics_lost`].
    #[cfg(not(target_arch = "wasm32"))]
    pub fn on_graphics_lost(mut self, handler: impl FnMut(&str) + 'static) -> Self {
        self.graphics_lost = Some(Box::new(handler));
        self
    }

    /// Set the window's content size in logical pixels.
    pub fn with_window_size(mut self, size: Size) -> Self {
        self.window_size = Some(size);
        self
    }

    /// Shared handle for a showcase's own visible theme-toggle button
    /// (#569) — give the clone to that button's `Button::on_press`
    /// handler (`move || flag.set(true)`; a plain `Fn()` has no
    /// `RuntimeCtx` to signal through any other way) built via
    /// [`Mikui::child`]. `run`/`into_app` installs this exact `Rc` on the
    /// live [`WgpuApp`] via [`WgpuApp::set_theme_toggle_flag`] regardless
    /// of which construction path builds it — including the fresh
    /// instance the declarative path's `WgpuApp::with_app_tree` builds,
    /// discarding `self.app` — so the handle a caller takes before
    /// `.run()` is still the one `WgpuApp::fire_action` (private — the
    /// mouse-click dispatch path) drains on a real click. Call it before
    /// `.run()` consumes `self`.
    pub fn theme_toggle_flag(&self) -> Rc<Cell<bool>> {
        Rc::clone(&self.theme_toggle_flag)
    }

    /// Build a `Mikui` from a pre-built [`Scene`] of raw render primitives.
    ///
    /// This is the **low-level escape hatch** for renderer tests, custom
    /// HUDs, headless tessellation demos, and future direct-GPU
    /// experiments (Slug glyph rendering, mikui-vector primitives).
    /// For typical declarative UI, use [`Mikui::new`] and build a runtime
    /// tree via [`Component`]s instead.
    ///
    /// `with_scene` is a **permanent** low-level surface, not a
    /// deprecated path. The declarative `Mikui::new` API is the cross-
    /// binding public identity; `with_scene` continues to exist as a
    /// documented direct-to-renderer entry point. See ADR 0006
    /// §"`with_scene` as the retained low-level escape hatch".
    pub fn with_scene(scene: Scene) -> Self {
        Self {
            app: WgpuApp::new(scene),
            core: None,
            registry: None,
            text_system: None,
            language: None,
            #[cfg(feature = "slug")]
            slug_font_id: None,
            #[cfg(feature = "slug")]
            slug_font_id_bold: None,
            #[cfg(feature = "slug")]
            slug_font_id_medium: None,
            platform_host: None,
            theme_toggle_enabled: false,
            theme_toggle_flag: Rc::new(Cell::new(false)),
            embedded_titlebar: false,
            vibrancy: false,
            window_title: None,
            window_size: None,
            #[cfg(not(target_arch = "wasm32"))]
            graphics_lost: None,
            #[cfg(not(target_arch = "wasm32"))]
            theme_mode: None,
        }
    }

    /// Append a child to the runtime tree. Panics on a class-parse error
    /// to match the v0.4.x infallible builder surface (`mikui-core`'s
    /// `Mikui::child` does the same — `Mikui::try_child` is the fallible
    /// variant when callers need to surface the error).
    pub fn child(mut self, child: impl Component + 'static) -> Self {
        if let Some(core) = self.core.take() {
            self.core = Some(core.child(child));
        }
        self
    }

    /// Mount responsive navigation and main content in a native window.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn with_sidebar(mut self, sidebar: crate::sidebar::WgpuSidebar) -> Self {
        if let Some(core) = self.core.take() {
            self.core = Some(
                core.register::<crate::sidebar::WgpuSidebar>()
                    .child(sidebar),
            );
        }
        self
    }

    /// Register a custom-component renderer with the wgpu registry.
    pub fn register<T: WgpuRenderable>(mut self, component: T) -> Self {
        if let Some(registry) = self.registry.as_mut() {
            registry.register(component);
        }
        self
    }

    /// Install a fallback renderer for unregistered custom node types.
    /// The fallback's own `type_name` return value is ignored — the
    /// registry routes unknown-`type_name` lookups to it directly.
    pub fn fallback<T: WgpuRenderable>(mut self, fallback: T) -> Self {
        if let Some(registry) = self.registry.as_mut() {
            registry.set_fallback(fallback);
        }
        self
    }

    pub fn scene(&self) -> &Scene {
        self.app.scene()
    }

    pub fn set_scene(&mut self, scene: Scene) {
        self.app.set_scene(scene);
    }

    /// Native entry point: builds a winit event loop, hands the wrapped
    /// `WgpuApp` to it, and runs until the window is closed.
    ///
    /// Calling `run` consumes the `Mikui` because winit's event loop
    /// expects exclusive ownership of the application handler.
    ///
    /// When `HEADLESS=1` is set, project one frame without initializing
    /// the window system.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn run(self) -> Result<(), MikuiError> {
        let mut app = self.into_app();
        if std::env::var_os("HEADLESS").is_some() {
            app.rebuild_scene_from_tree();
            return Ok(());
        }

        // macOS runs the owned AppKit host unless the winit compatibility
        // route was compiled in and selected with `MIKUI_APPKIT=0|winit`.
        #[cfg(all(target_os = "macos", feature = "appkit-host"))]
        if appkit_selected(std::env::var("MIKUI_APPKIT").ok().as_deref())
            .map_err(MikuiError::initialization)?
        {
            let options = appkit_options(&app);
            return crate::appkit_host::run(app, options);
        }

        #[cfg(winit_shell)]
        {
            let event_loop = winit::event_loop::EventLoop::new()
                .map_err(|e| MikuiError::initialization(format!("event loop init failed: {e}")))?;
            event_loop
                .run_app(&mut app)
                .map_err(|e| MikuiError::rendering(format!("event loop run failed: {e}")))
        }
        #[cfg(not(winit_shell))]
        Err(MikuiError::initialization(
            "this build has only the AppKit host; rebuild with the `winit` feature for MIKUI_APPKIT=winit",
        ))
    }

    /// Resolve `self` into the live [`WgpuApp`] `run` hands to the event
    /// loop — factored out of `run` so the text-system / `slug_font_id`
    /// resolution logic is unit-testable without starting a real winit
    /// event loop.
    ///
    /// Both construction paths apply an explicitly-supplied text system
    /// and/or `slug_font_id` (#311 review follow-up): before this fix, the
    /// `with_scene` escape-hatch path (the `else` arm below) took `self.app`
    /// as-is, discarding whatever `with_slug_font` / a custom text system
    /// had set on `self` — so `Mikui::with_scene(scene).with_slug_font(...)`
    /// silently had no effect, even though [`Renderer::render`] draws
    /// `WgpuApp::scene`/`WgpuApp::text_system` identically regardless of
    /// which constructor built the app. There is no reason `with_scene`
    /// should support less than the declarative path here, so both arms
    /// now apply the same selection instead of only the `core`-tree one.
    ///
    /// [`Renderer::render`]: crate::render::Renderer::render
    ///
    /// `pub` so a host that must own the winit event loop itself (to run
    /// its own per-frame code — e.g. polling a gamepad, see
    /// `examples/gamepad-scroll`) can take the fully configured
    /// [`WgpuApp`] instead of calling [`Mikui::run`]. Generic: nothing
    /// here is specific to any input device.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn into_app(mut self) -> WgpuApp {
        let graphics_lost = self.graphics_lost.take();
        #[cfg(not(target_arch = "wasm32"))]
        let theme_mode = self.theme_mode;
        #[allow(unused_mut)]
        let mut app = self.build_app();
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(mode) = theme_mode {
            app.set_theme_mode(mode);
        }
        match graphics_lost {
            Some(handler) => app.on_graphics_lost(handler),
            None => app,
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn build_app(mut self) -> WgpuApp {
        if let (Some(core), Some(registry)) = (self.core.take(), self.registry.take()) {
            // Retain an explicitly-supplied text system across `run` (#66) —
            // the declarative path must not silently swap in the bitmap default
            // when a custom/composite text system was provided.
            // #1197: with no explicit text system the app keeps its own
            // default (Lato under `slug`), ids included.
            #[cfg(feature = "slug")]
            let explicit_text = self.text_system.is_some();
            let app = match self.text_system.take() {
                Some(text_system) => {
                    WgpuApp::with_app_tree_and_text_system(core, registry, text_system)
                }
                None => WgpuApp::with_app_tree(core, registry),
            };
            // #311: thread the selected Slug `FontId` (if any — `None` keeps
            // the bitmap lane) alongside the text system it was registered
            // on. Must happen after the text-system swap above so the font
            // id is set on the same `WgpuApp` instance that will carry it
            // into `resumed`'s `Renderer::set_slug_font` call.
            #[cfg(feature = "slug")]
            let app = {
                let mut app = app;
                if explicit_text {
                    app.set_slug_font_id(self.slug_font_id.take());
                    // #434: thread the bold/medium counterparts (if any)
                    // alongside the regular face above — same
                    // timing/ordering requirement.
                    app.set_slug_font_id_bold(self.slug_font_id_bold.take());
                    app.set_slug_font_id_medium(self.slug_font_id_medium.take());
                }
                app
            };
            let mut app = app;
            if let Some(host) = self.platform_host.take() {
                app.set_platform_host(host);
            }
            app.set_theme_toggle_enabled(self.theme_toggle_enabled);
            app.set_theme_toggle_flag(Rc::clone(&self.theme_toggle_flag));
            app.set_embedded_titlebar(self.embedded_titlebar);
            app.set_vibrancy(self.vibrancy);
            if let Some(language) = self.language.take() {
                app.set_language(Some(&language));
            }
            apply_window(app, self.window_title.take(), self.window_size)
        } else {
            let mut app = self.app;
            if let Some(text_system) = self.text_system.take() {
                app.set_text_system(text_system);
                #[cfg(feature = "slug")]
                app.set_slug_font_id(self.slug_font_id.take());
                #[cfg(feature = "slug")]
                app.set_slug_font_id_bold(self.slug_font_id_bold.take());
                #[cfg(feature = "slug")]
                app.set_slug_font_id_medium(self.slug_font_id_medium.take());
            }
            if let Some(host) = self.platform_host.take() {
                app.set_platform_host(host);
            }
            app.set_theme_toggle_enabled(self.theme_toggle_enabled);
            app.set_theme_toggle_flag(Rc::clone(&self.theme_toggle_flag));
            app.set_embedded_titlebar(self.embedded_titlebar);
            app.set_vibrancy(self.vibrancy);
            if let Some(language) = self.language.take() {
                app.set_language(Some(&language));
            }
            apply_window(app, self.window_title.take(), self.window_size)
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn apply_window(mut app: WgpuApp, title: Option<String>, size: Option<Size>) -> WgpuApp {
    if let Some(size) = size {
        app.set_initial_viewport(size);
    }
    match title {
        Some(title) => app.with_window_title(title),
        None => app,
    }
}

/// Whether a core application runs on winit here, rather than on the AppKit
/// host that [`Mikui::run`] opens. The choice is that of [`Mikui::run`].
///
/// # Errors
///
/// `MIKUI_APPKIT` has a value that names no host.
#[cfg(native_shell)]
#[doc(hidden)]
pub fn runs_on_winit() -> Result<bool, MikuiError> {
    // A test that waits for the run takes it through `run_application`.
    #[cfg(all(target_os = "macos", feature = "appkit-host"))]
    if crate::app::shell::appkit_run_observed() {
        return Ok(true);
    }
    #[cfg(all(winit_shell, target_os = "macos", feature = "appkit-host"))]
    if std::env::var_os("HEADLESS").is_none() {
        return appkit_selected(std::env::var("MIKUI_APPKIT").ok().as_deref())
            .map(|appkit| !appkit)
            .map_err(MikuiError::initialization);
    }
    // Without winit, `Mikui::run` reports a `MIKUI_APPKIT` that asks for it.
    Ok(cfg!(winit_shell))
}

/// Stands in where winit is not built: [`runs_on_winit`] is `false` there.
#[cfg(all(native_shell, not(winit_shell)))]
#[doc(hidden)]
pub fn run_application(
    application: mikui_core::application::Application,
) -> Result<(), MikuiError> {
    #[cfg(all(target_os = "macos", feature = "appkit-host"))]
    if crate::app::shell::appkit_run_observed() {
        return crate::app::shell::run_observed(application);
    }
    drop(application);
    Err(MikuiError::initialization("this build has no winit"))
}

/// The AppKit window `app` asks for.
#[cfg(all(target_os = "macos", feature = "appkit-host"))]
fn appkit_options(app: &WgpuApp) -> crate::appkit_host::AppKitHostOptions {
    let chrome = if app.embedded_titlebar() {
        mikui_native::appkit::AppKitWindowChrome::Compact
    } else {
        mikui_native::appkit::AppKitWindowChrome::Standard
    };
    let size = app.scene().viewport;
    crate::appkit_host::AppKitHostOptions {
        title: app.window_title().to_string(),
        chrome,
        content_size: [f64::from(size.width), f64::from(size.height)],
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::{Button, Text, View};
    use mikui_runtime::{ButtonVariant, TextVariant};

    #[test]
    fn new_starts_with_a_declarative_core() {
        let mikui = Mikui::new().expect("Mikui::new");
        // Internals are private, but children_len through the bridge is
        // observable through the test build of the rebuild path.
        assert!(mikui.core.is_some());
        assert!(mikui.registry.is_some());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn into_app_applies_the_window_title_and_size() {
        let app = Mikui::new()
            .expect("Mikui::new")
            .with_window_title("Hello")
            .with_window_size(Size::new(320.0, 200.0))
            .into_app();
        assert_eq!(app.window_title(), "Hello");
        assert_eq!(app.scene().viewport, Size::new(320.0, 200.0));

        let app = Mikui::with_scene(Scene::new(Size::new(640.0, 480.0)))
            .with_window_title("Scene")
            .with_window_size(Size::new(320.0, 200.0))
            .into_app();
        assert_eq!(app.window_title(), "Scene");
        assert_eq!(app.scene().viewport, Size::new(320.0, 200.0));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn into_app_without_title_or_size_keeps_the_defaults() {
        let app = Mikui::new().expect("Mikui::new").into_app();
        assert_eq!(app.window_title(), "mikui");
        assert_eq!(app.scene().viewport, Size::new(1280.0, 720.0));

        let app = Mikui::with_scene(Scene::new(Size::new(640.0, 480.0))).into_app();
        assert_eq!(app.window_title(), "mikui");
        assert_eq!(app.scene().viewport, Size::new(640.0, 480.0));
    }

    #[cfg(all(target_os = "macos", feature = "appkit-host"))]
    #[test]
    fn appkit_options_carry_the_apps_title_and_size() {
        let app = Mikui::new()
            .expect("Mikui::new")
            .with_window_title("Hello")
            .with_window_size(Size::new(320.0, 200.0))
            .into_app();
        let options = appkit_options(&app);
        assert_eq!(options.title, "Hello");
        assert_eq!(options.content_size, [320.0, 200.0]);

        let options = appkit_options(&WgpuApp::new(Scene::new(Size::new(10.0, 20.0))));
        assert_eq!(options.title, "mikui");
        let options = appkit_options(
            &WgpuApp::new(Scene::new(Size::new(10.0, 20.0))).with_window_title("Direct"),
        );
        assert_eq!(options.title, "Direct");
    }

    #[test]
    fn child_appends_to_the_runtime_tree() {
        let mikui = Mikui::new()
            .expect("Mikui::new")
            .child(View::new().child(Text::new("hello").variant(TextVariant::Heading1)));
        let core = mikui.core.as_ref().expect("core present");
        assert_eq!(core.children_len(), 1, "one top-level child under root");
    }

    #[test]
    fn child_chains_multiple_builders() {
        let mikui = Mikui::new()
            .expect("Mikui::new")
            .child(Text::new("title").variant(TextVariant::Heading1))
            .child(
                Button::new("Press")
                    .variant(ButtonVariant::Primary)
                    .on_press(|| {}),
            );
        let core = mikui.core.as_ref().expect("core present");
        assert_eq!(core.children_len(), 2);
    }

    #[test]
    fn from_core_with_text_system_stores_the_supplied_system() {
        use mikui_text::CompositeTextSystem;
        // #66: the declarative seam for a custom/composite text system retains
        // it for `run` to thread into the live `WgpuApp`.
        let core = mikui_core::components::Mikui::new();
        let ts: Arc<dyn TextSystem> = Arc::new(CompositeTextSystem::new());
        let mikui = Mikui::from_core_with_text_system(core, Arc::clone(&ts)).expect("ctor");
        assert!(mikui.core.is_some(), "declarative core present");
        let stored = mikui.text_system.as_ref().expect("text system retained");
        assert!(
            Arc::ptr_eq(stored, &ts),
            "the exact supplied text system is retained, not a bitmap default"
        );
    }

    // Abel (Google Fonts, SIL Open Font License 1.1) — test-only fixture,
    // never bundled into this crate's shipped (non-test) code; mirrors the
    // same fixture `crate::slug_text`'s own tests already embed.
    #[cfg(feature = "slug")]
    const TEST_ABEL_TTF: &[u8] = include_bytes!("../../text/tests/fixtures/abel/Abel-Regular.ttf");

    #[cfg(feature = "slug")]
    #[test]
    fn with_slug_font_stores_the_pair_when_font_id_is_slug_class() {
        let mut text_system = CompositeTextSystem::new();
        let font_id = text_system
            .register_sfnt_face(
                std::sync::Arc::from(TEST_ABEL_TTF.to_vec().into_boxed_slice()),
                0,
            )
            .expect("Abel registers");

        let mikui = Mikui::new()
            .expect("Mikui::new")
            .with_slug_font(text_system, font_id)
            .expect("a Slug-class font_id on its own text system must be accepted");

        assert_eq!(
            mikui.slug_font_id,
            Some(font_id),
            "the supplied font_id is retained for `run` to thread into `WgpuApp`"
        );
        assert!(
            mikui.text_system.is_some(),
            "with_slug_font must also install the text system it registered font_id on"
        );
    }

    /// #311: a `FontId` that isn't actually a `TextRenderClass::Slug` face on
    /// the supplied text system must be rejected at construction, not
    /// silently accepted and left to degrade to bitmap at render time — the
    /// exact "feature flag flipped, runtime behavior didn't" failure mode
    /// this issue exists to close for mismatched inputs too, not just the
    /// missing `set_slug_font` call.
    #[cfg(feature = "slug")]
    #[test]
    fn with_slug_font_rejects_a_font_id_not_registered_as_slug() {
        let text_system = CompositeTextSystem::new();
        let result = Mikui::new()
            .expect("Mikui::new")
            .with_slug_font(text_system, FontId::BITMAP);
        let message = match result {
            Ok(_) => panic!("FontId::BITMAP is never a Slug-class face"),
            Err(e) => e.to_string(),
        };
        assert!(
            message.contains("with_slug_font"),
            "error should name the call site that rejected the pair: {message}"
        );
    }

    /// #434 regression guard, mirrors
    /// `with_slug_font_stores_the_pair_when_font_id_is_slug_class`: all
    /// three `FontId`s — regular, bold, medium — must be retained for
    /// `run` to thread into `WgpuApp`.
    #[cfg(feature = "slug")]
    #[test]
    fn with_slug_font_weights_stores_all_three_when_slug_class() {
        let mut text_system = CompositeTextSystem::new();
        let font_id = text_system
            .register_sfnt_face(
                std::sync::Arc::from(TEST_ABEL_TTF.to_vec().into_boxed_slice()),
                0,
            )
            .expect("Abel registers");
        let bold_font_id = text_system
            .register_sfnt_face(
                std::sync::Arc::from(TEST_ABEL_TTF.to_vec().into_boxed_slice()),
                0,
            )
            .expect("Abel registers a second time under a distinct FontId");
        let medium_font_id = text_system
            .register_sfnt_face(
                std::sync::Arc::from(TEST_ABEL_TTF.to_vec().into_boxed_slice()),
                0,
            )
            .expect("Abel registers a third time under a distinct FontId");

        let mikui = Mikui::new()
            .expect("Mikui::new")
            .with_slug_font_weights(
                text_system,
                font_id,
                Some(bold_font_id),
                Some(medium_font_id),
            )
            .expect("three Slug-class font_ids on their own text system must be accepted");

        assert_eq!(mikui.slug_font_id, Some(font_id));
        assert_eq!(mikui.slug_font_id_bold, Some(bold_font_id));
        assert_eq!(mikui.slug_font_id_medium, Some(medium_font_id));
        assert!(
            mikui.text_system.is_some(),
            "with_slug_font_weights must also install the text system it registered the ids on"
        );
    }

    /// #434: a bold/medium `FontId` that isn't actually a
    /// `TextRenderClass::Slug` face on the supplied text system must be
    /// rejected too, not just the regular `font_id` — same guard
    /// `with_slug_font_rejects_a_font_id_not_registered_as_slug` already
    /// covers for the single-weight builder.
    #[cfg(feature = "slug")]
    #[test]
    fn with_slug_font_weights_rejects_a_bold_font_id_not_registered_as_slug() {
        let mut text_system = CompositeTextSystem::new();
        let font_id = text_system
            .register_sfnt_face(
                std::sync::Arc::from(TEST_ABEL_TTF.to_vec().into_boxed_slice()),
                0,
            )
            .expect("Abel registers");

        let result = Mikui::new().expect("Mikui::new").with_slug_font_weights(
            text_system,
            font_id,
            Some(FontId::BITMAP),
            None,
        );
        let message = match result {
            Ok(_) => panic!("FontId::BITMAP is never a Slug-class face"),
            Err(e) => e.to_string(),
        };
        assert!(
            message.contains("with_slug_font_weights") && message.contains("bold_font_id"),
            "error should name the call site and field that rejected the pair: {message}"
        );
    }

    /// Regression guard: calling `with_slug_font_weights` and then
    /// `with_slug_font` must not leave the earlier call's bold/medium
    /// `FontId`s active against the new text system — those ids are absent
    /// from it, so a bold/medium run would resolve a stale `FontId` and
    /// silently fall back to bitmap instead of the newly supplied regular
    /// face.
    #[cfg(feature = "slug")]
    #[test]
    fn with_slug_font_clears_stale_bold_medium_from_a_prior_weights_call() {
        let mut first_text_system = CompositeTextSystem::new();
        let first_font_id = first_text_system
            .register_sfnt_face(
                std::sync::Arc::from(TEST_ABEL_TTF.to_vec().into_boxed_slice()),
                0,
            )
            .expect("Abel registers");
        let first_bold_font_id = first_text_system
            .register_sfnt_face(
                std::sync::Arc::from(TEST_ABEL_TTF.to_vec().into_boxed_slice()),
                0,
            )
            .expect("Abel registers a second time under a distinct FontId");
        let first_medium_font_id = first_text_system
            .register_sfnt_face(
                std::sync::Arc::from(TEST_ABEL_TTF.to_vec().into_boxed_slice()),
                0,
            )
            .expect("Abel registers a third time under a distinct FontId");

        let mikui = Mikui::new()
            .expect("Mikui::new")
            .with_slug_font_weights(
                first_text_system,
                first_font_id,
                Some(first_bold_font_id),
                Some(first_medium_font_id),
            )
            .expect("three Slug-class font_ids on their own text system must be accepted");

        let mut second_text_system = CompositeTextSystem::new();
        let second_font_id = second_text_system
            .register_sfnt_face(
                std::sync::Arc::from(TEST_ABEL_TTF.to_vec().into_boxed_slice()),
                0,
            )
            .expect("Abel registers on the replacement text system");

        let mikui = mikui
            .with_slug_font(second_text_system, second_font_id)
            .expect("a Slug-class font_id on its own text system must be accepted");

        assert_eq!(mikui.slug_font_id, Some(second_font_id));
        assert_eq!(
            mikui.slug_font_id_bold, None,
            "with_slug_font must clear a stale bold FontId left by an earlier \
             with_slug_font_weights call, not pair it with the new text system"
        );
        assert_eq!(
            mikui.slug_font_id_medium, None,
            "with_slug_font must clear a stale medium FontId left by an earlier \
             with_slug_font_weights call, not pair it with the new text system"
        );
    }

    #[test]
    fn default_constructors_carry_no_custom_text_system() {
        // `new` / `from_core` / `with_scene` leave the text system unset so the
        // renderer keeps the bitmap default — only the explicit constructor opts
        // in (#66).
        assert!(Mikui::new().expect("new").text_system.is_none());
        assert!(Mikui::with_scene(Scene::new(Size::new(1.0, 1.0)))
            .text_system
            .is_none());
    }

    #[test]
    fn with_scene_skips_the_runtime_path() {
        let scene = Scene::new(Size::new(640.0, 480.0));
        let mikui = Mikui::with_scene(scene);
        assert!(
            mikui.core.is_none(),
            "with_scene must not allocate a runtime core; it's the raw-scene escape hatch"
        );
    }

    /// #311 review follow-up regression. Before this fix, `into_app`'s
    /// `with_scene` branch (`run`'s `else { self.app }` arm) took
    /// `self.app` as-is, discarding whatever `with_slug_font` had set on
    /// `self` — so `Mikui::with_scene(scene).with_slug_font(ts, font_id)`
    /// compiled, ran, and silently stayed on the bitmap lane. `Renderer`
    /// draws `WgpuApp::scene`/`WgpuApp::text_system` the same way
    /// regardless of which `Mikui` constructor built the app, so there is
    /// no reason `with_scene` should support less than the declarative
    /// path here.
    #[cfg(feature = "slug")]
    #[test]
    fn with_scene_applies_with_slug_font_through_into_app() {
        use mikui_text::{LayoutSpec, TextRenderClass};

        let mut text_system = CompositeTextSystem::new();
        let font_id = text_system
            .register_sfnt_face(
                std::sync::Arc::from(TEST_ABEL_TTF.to_vec().into_boxed_slice()),
                0,
            )
            .expect("Abel registers");

        let scene = Scene::new(Size::new(640.0, 480.0));
        let app = Mikui::with_scene(scene)
            .with_slug_font(text_system, font_id)
            .expect("Abel is Slug-class")
            .into_app();

        assert_eq!(
            app.slug_font_id(),
            Some(font_id),
            "with_scene().with_slug_font(...) must still select the font — \
             the with_scene escape hatch must not silently drop it"
        );

        let spec = LayoutSpec {
            font_id,
            ..LayoutSpec::default()
        };
        let runs = app.text_system().layout("W", &spec, None);
        assert!(
            runs.iter().any(|r| r.render_class == TextRenderClass::Slug),
            "with_scene().with_slug_font(...) must install the exact text \
             system the font was registered on, not leave the bitmap \
             default text system in place"
        );
    }

    /// #447: `with_platform_host` must thread through `into_app` on both
    /// the declarative (`Mikui::new`) and `with_scene` construction paths
    /// — mirroring `with_scene_applies_with_slug_font_through_into_app`'s
    /// own "the escape hatch must not silently drop it" concern.
    #[test]
    fn with_platform_host_threads_through_into_app_on_both_construction_paths() {
        use mikui_core::platform::PlatformHost;
        use std::cell::RefCell;

        #[derive(Default)]
        struct RecordingHost {
            calls: RefCell<Vec<String>>,
        }
        impl PlatformHost for RecordingHost {
            fn copy_to_clipboard(&self, text: &str) -> Result<(), MikuiError> {
                self.calls.borrow_mut().push(text.to_string());
                Ok(())
            }
            fn share(
                &self,
                _request: mikui_core::platform::ShareRequest,
            ) -> Result<(), MikuiError> {
                Ok(())
            }
        }

        let declarative_host = Rc::new(RecordingHost::default());
        let declarative_app = Mikui::new()
            .expect("Mikui::new")
            .with_platform_host(Rc::clone(&declarative_host) as Rc<dyn PlatformHost>)
            .into_app();
        let _ = declarative_app
            .platform_host()
            .expect("with_platform_host must thread through into_app")
            .copy_to_clipboard("via declarative");
        assert_eq!(
            *declarative_host.calls.borrow(),
            vec!["via declarative".to_string()]
        );

        let scene_host = Rc::new(RecordingHost::default());
        let scene_app = Mikui::with_scene(Scene::new(Size::new(640.0, 480.0)))
            .with_platform_host(Rc::clone(&scene_host) as Rc<dyn PlatformHost>)
            .into_app();
        let _ = scene_app
            .platform_host()
            .expect("with_platform_host must thread through into_app")
            .copy_to_clipboard("via with_scene");
        assert_eq!(
            *scene_host.calls.borrow(),
            vec!["via with_scene".to_string()]
        );
    }

    /// #552: `with_theme_toggle` must thread through `into_app` on both
    /// construction paths, same "the escape hatch must not silently drop
    /// it" concern as `with_platform_host_threads_through_into_app_on_both_construction_paths`
    /// above — the declarative path's `into_app` builds a fresh `WgpuApp`
    /// that discards `self.app` entirely, so a flag set directly on
    /// `self.app` (instead of its own `Mikui` field) would silently not
    /// survive `run` on that path.
    #[test]
    fn with_theme_toggle_threads_through_into_app_on_both_construction_paths() {
        let declarative_app = Mikui::new()
            .expect("Mikui::new")
            .with_theme_toggle(true)
            .into_app();
        assert!(declarative_app.theme_toggle_enabled());

        let scene_app = Mikui::with_scene(Scene::new(Size::new(640.0, 480.0)))
            .with_theme_toggle(true)
            .into_app();
        assert!(scene_app.theme_toggle_enabled());
    }

    /// #557: `with_embedded_titlebar` must thread through `into_app` on
    /// both construction paths — same "the escape hatch must not
    /// silently drop it" concern `with_theme_toggle`'s own test above
    /// documents.
    #[test]
    fn with_embedded_titlebar_threads_through_into_app_on_both_construction_paths() {
        let declarative_app = Mikui::new()
            .expect("Mikui::new")
            .with_embedded_titlebar(true)
            .into_app();
        assert!(declarative_app.embedded_titlebar());

        let scene_app = Mikui::with_scene(Scene::new(Size::new(640.0, 480.0)))
            .with_embedded_titlebar(true)
            .into_app();
        assert!(scene_app.embedded_titlebar());
    }

    /// #558: `with_vibrancy` must thread through `into_app` on both
    /// construction paths — same "the escape hatch must not silently
    /// drop it" concern as `with_embedded_titlebar`'s own test above.
    #[test]
    fn with_vibrancy_threads_through_into_app_on_both_construction_paths() {
        let declarative_app = Mikui::new()
            .expect("Mikui::new")
            .with_vibrancy(true)
            .into_app();
        assert!(declarative_app.vibrancy());

        let scene_app = Mikui::with_scene(Scene::new(Size::new(640.0, 480.0)))
            .with_vibrancy(true)
            .into_app();
        assert!(scene_app.vibrancy());
    }

    /// #569: `theme_toggle_flag` must hand out the exact `Rc` `into_app`
    /// later installs on the live `WgpuApp` — same "the escape hatch must
    /// not silently drop it" concern as the two tests above, and for the
    /// same underlying reason `with_theme_toggle`'s own test documents:
    /// the declarative path's `into_app` discards `self.app` and builds a
    /// fresh `WgpuApp`. A caller that grabs the flag before `.into_app()`
    /// (as a real button's `on_press` handler must, since it's built
    /// before any `WgpuApp` exists) would otherwise end up pointing at a
    /// cell nobody ever drains.
    #[test]
    fn theme_toggle_flag_threads_through_into_app_on_both_construction_paths() {
        let declarative = Mikui::new().expect("Mikui::new");
        let declarative_flag = declarative.theme_toggle_flag();
        declarative_flag.set(true);
        let declarative_app = declarative.into_app();
        assert!(
            declarative_app.theme_toggle_requested(),
            "the flag grabbed before into_app must be the same cell the live app reads"
        );

        let scene = Mikui::with_scene(Scene::new(Size::new(640.0, 480.0)));
        let scene_flag = scene.theme_toggle_flag();
        scene_flag.set(true);
        let scene_app = scene.into_app();
        assert!(
            scene_app.theme_toggle_requested(),
            "the flag grabbed before into_app must be the same cell the live app reads"
        );
    }
}

/// Whether the owned AppKit host runs. It is the macOS default; only an
/// explicit `0` or `winit` selects the compatibility loop. Asking for it
/// from a build without winit is an error, never a silent AppKit launch.
#[cfg(all(
    target_os = "macos",
    feature = "appkit-host",
    not(target_arch = "wasm32")
))]
fn appkit_selected(value: Option<&str>) -> Result<bool, &'static str> {
    if !matches!(value, Some("0" | "winit")) {
        return Ok(true);
    }
    if cfg!(feature = "winit") {
        Ok(false)
    } else {
        Err("MIKUI_APPKIT=0 or winit needs a build with the winit fallback (mikui feature `macos-winit`); unset it to use the owned AppKit window")
    }
}

#[cfg(all(test, target_os = "macos", feature = "appkit-host"))]
mod appkit_selection_tests {
    use super::appkit_selected;

    #[test]
    fn appkit_is_default_and_winit_needs_explicit_opt_out() {
        assert_eq!(appkit_selected(None), Ok(true));
        assert_eq!(appkit_selected(Some("1")), Ok(true));
        for value in ["0", "winit"] {
            let selected = appkit_selected(Some(value));
            if cfg!(feature = "winit") {
                assert_eq!(selected, Ok(false));
            } else {
                assert!(
                    selected.is_err(),
                    "an unavailable fallback must not launch AppKit"
                );
            }
        }
    }
}
