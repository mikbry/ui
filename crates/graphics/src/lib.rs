// The macOS Metal presentation, AppKit text input, and native vibrancy
// bridges, Linux GIO bridge and Windows UIA subclass allow unsafe code locally and document
// their safety requirements at the call sites.
#![deny(unsafe_code)]
// The owned AppKit shell (no winit) does not drive the winit event routers
// (toast, resizable drag, menubar and sidebar keys, caret and spinner
// deadlines). They stay compiled for the compatibility shell, so the owned
// build leaves them unreferenced until they are wired to AppKit input (#605).
#![cfg_attr(all(native_shell, not(winit_shell)), allow(dead_code, unused_imports))]
//! WGPU backend for mikui.
//! Renders `mikui-runtime::AppTree` data and low-level `Scene` primitive streams
//! through a WGPU surface.
//!
//! The crate is domain-free — it depends on nothing above the standard
//! library and does not know about projects, timelines, tools, or any
//! product-specific concept. WGPU-facing shells and overlays compose from here.
//!
//! On native targets the default `winit` feature provides `WgpuApp`, `Mikui`,
//! the winit `Renderer` and event adapters. Enable it explicitly for a
//! bitmap-only standalone app with defaults disabled. The macOS `appkit`
//! entry uses the shared walker and surface renderer without that feature.
//!
//! ## Module layout (aligned with [`mikui_web`] / [`mikui_console`])
//!
//! Every backend in the workspace exposes the same five-module shape so the
//! bridge crate ([`mikui`]) can dispatch against a uniform surface and
//! follow-up backends have a template to copy. For the WGPU backend that
//! default shape is filled by `app` / [`renderer`] / [`components`] /
//! `high_level` / [`prelude`], with a few scene-specific extras
//! ([`theme`], [`types`]) layered on top.
//!
//! ## Layers
//!
//! - [`types`]        — primitives (Point / Rect / Color / Scene / Primitive),
//!   text & font handles, `HitRegion<T>`, `PanelLayout<T>`.
//! - [`theme`]        — [`WgpuTheme`], [`ButtonVariant`], [`ButtonSize`],
//!   [`ButtonState`], [`TextVariant`], and cva-style style resolvers.
//!   Mirrors shadcn's variant / size / state model.
//! - [`components`]   — scene builders organized one concern per file under
//!   `components/`: [`components::card`], [`components::button`],
//!   [`components::text_field`], [`components::slider`],
//!   [`components::toggle`], [`components::progress_bar`],
//!   [`components::chip_group`], [`components::counter_chip`],
//!   [`components::segmented_select`], [`components::scrollbar`],
//!   [`components::scroll_area`], [`components::swatch`],
//!   [`components::heading`], [`components::text`],
//!   [`components::toast_stack`], [`components::toast_history`],
//!   [`components::dialog`] (modal backdrop + panel, #188), plus the
//!   [`components::panel`] / [`components::titled_panel`] primitives the
//!   higher-level components are built from. Mirrors the component surface
//!   of [`miklabs/ui`] (`mikui-core::components`) — `View` / `Text` /
//!   `Button` / `Toggle` with variant + size.
//! - `app` / [`renderer`] / `high_level` — backend-oriented wrappers so
//!   the crate can evolve like `mikui-web` and `mikui-console`, rather than
//!   staying a loose pile of scene helpers.
//! - [`tooltip`]      — [`TooltipState`]: caller-owned hover/focus
//!   visibility state for the `Tooltip` atom (#192), the same
//!   per-frame-state pattern as [`pointer::PointerState`] /
//!   [`text_edit::TextEditState`].
//! - [`EmbeddedRenderer`] — the host-owned GPU and frame entry point (#175):
//!   no instance / surface / window of its own, built from a borrowed
//!   `wgpu::Device` + target format + an explicit [`EmbeddedColorSpace`],
//!   drawing into the host's own command encoder and texture view. Parallel
//!   to `app`/`render::Renderer`'s winit-owned "standalone" shell, not a
//!   replacement for it — see `docs/architecture/0012-host-owned-gpu-embedding.md`.
//! - [`prelude`]      — one-glob import for scene builders: components, theme
//!   variants, geometry. Target shape is `use mikui_graphics::prelude::*;`
//!   so scene-based hosts read like `mikui::prelude::*` consumers.
//! - `tessellation`   — private: `Scene` → triangles and the bitmap-glyph
//!   fallback used until the SDF atlas lands.
//!
//! [`miklabs/ui`]: https://github.com/mikbry/ui
//! [`mikui`]: https://docs.rs/mikui
//! [`mikui_web`]: https://docs.rs/mikui-web
//! [`mikui_console`]: https://docs.rs/mikui-console

#[cfg(any(native_shell, target_arch = "wasm32"))]
pub mod app;
#[cfg(target_os = "macos")]
pub mod appkit;
#[cfg(all(target_os = "macos", feature = "appkit-host"))]
pub mod appkit_host;
#[cfg(all(target_os = "macos", feature = "appkit-host"))]
pub use mikui_native::appkit_platform;
pub mod bridge;
pub mod components;
#[doc(hidden)]
pub mod device_rules;
#[cfg(any(uikit_shell, all(test, native_shell)))]
mod uikit_platform;
// A real, hand-rolled caller of `input_router::InputRouter`'s modal-stack
// contract (#385 PR review, expanding scope rather than deferring to a new
// issue — see that module's own doc comment for why) — unlike every other
// field in this crate, `InputRouter` itself had no production caller
// anywhere in the workspace before this. Backend-neutral like
// `input_router` itself, so `mikui-web`'s wasm32 canvas path can own one
// directly.
pub mod confirm_dialog;
// Headless parity/conformance snapshot builder (#577): attaches computed
// layout boxes + idle-state theme values to a `mikui_runtime` tree
// snapshot. See this module's own doc comment for the exact scope.
pub mod conformance;
#[cfg(any(native_shell, target_arch = "wasm32"))]
pub mod high_level;
// Backend-neutral on every target as of #385 (the window half of
// its own contract — `WindowEvent`, `PhysicalKey`, … — is gated inside the
// module itself, mirroring `pointer.rs`'s `update_cursor`/`update_cursor_raw`
// split), so a wasm32 host (`mikui-web`'s webgpu canvas path) can depend on
// `InputRouter` directly rather than re-deriving its modal-stack/Tab-trap
// contract from scratch.
pub mod input_router;
mod passive_hover;
#[cfg(native_shell)]
pub(crate) mod platform;
pub mod pointer;
pub mod prelude;
// `render::embedded::EmbeddedRenderer` (and the free pipeline helpers it
// shares with the native `render::Renderer`) carry no winit/pollster
// dependency and compile on `wasm32` too (#277) — the winit-owned `Renderer`
// shell itself stays native-only via its own per-item `cfg` inside the
// module. See `mikui_web`'s `webgpu` feature for the wasm32 host.
pub mod drawer;
pub mod dropdowns;
pub mod render;
mod render_defaults;
pub mod renderer;
pub mod scene;
#[doc(hidden)]
pub mod scene_rules;
pub mod scroll;
#[doc(hidden)]
pub mod scroll_input;
#[doc(hidden)]
pub mod select_host;
pub mod sheet;
pub mod sidebar;
pub mod slider_input;
#[doc(hidden)]
pub mod tab_place;
pub mod text_edit;
pub mod theme;
#[cfg(native_shell)]
pub mod toast;
pub mod toast_stack;
pub mod tooltip;
pub(crate) mod transitions;
pub mod types;
pub mod walker;

// #67 renderer-side glue: turn an outline (Slug-class) `LayoutRun` into placed
// GPU glyphs. `slug`-only — it names the Slug types of `mikui-vector`. #374:
// previously also excluded on wasm32 on the (unverified) assumption that the
// adapter was native-only; `mikui-wgpu` has no platform-specific
// dependencies, and `EmbeddedRenderer` (the wasm32/browser WebGPU host, see
// its own module docs) already names this module unconditionally under
// `feature = "slug"` — the exclusion only made that an uncompilable
// combination, it never reflected an actual platform limitation.
#[cfg(feature = "slug")]
pub mod slug_text;

#[cfg(feature = "opentype-shaping")]
pub mod latin_text;

#[cfg(feature = "opentype-shaping")]
pub mod bidi_text;
mod render_outcome;
#[cfg(feature = "opentype-shaping")]
pub mod retained_label;
#[cfg(not(target_arch = "wasm32"))]
pub mod window_renderer;
/// The loop of winit for a [`WgpuApp`] that asks for its window itself.
#[cfg(winit_shell)]
pub use mikui_native::winit_loop;
#[cfg(winit_shell)]
pub use mikui_native::winit_platform;

mod balance;
#[doc(hidden)]
pub mod editor_line;
mod fade;
#[cfg(test)]
mod focus_paint_tests;
#[cfg(all(test, feature = "slug"))]
mod modal_panel_tests;
mod rich_text;
#[doc(hidden)]
pub mod tessellation;
#[cfg(all(test, feature = "slug"))]
mod text_line_height_tests;
mod text_selection;

#[cfg(all(winit_shell, target_os = "macos"))]
#[doc(hidden)]
pub use app::__debug_apply_vibrancy;
#[cfg(all(winit_shell, target_os = "macos"))]
#[doc(hidden)]
pub use app::__debug_embedded_titlebar_window_attributes;
#[cfg(any(native_shell, target_arch = "wasm32"))]
pub use app::WgpuApp;
pub use bridge::{WgpuRenderCtx, WgpuRenderOutcome, WgpuRenderable, WgpuRendererRegistry};
#[doc(hidden)]
pub use components::accordion::paint_chevron as paint_disclosure_chevron;
pub use components::chart::point_at as chart_point_at;
/// Where a field's line starts, for a host that paints a field's text itself.
#[doc(hidden)]
pub use components::line_left;

/// The colour a shared [`mikui_style::element::Paint`] has in `theme`, for a
/// host that paints a part of a control itself.
#[doc(hidden)]
pub fn paint_color(paint: mikui_style::element::Paint, theme: &WgpuTheme) -> Color {
    walker::preformatted::color(paint, theme)
}

/// A translucent fill as a CSS browser composites it over `backdrop`, for the
/// same hosts.
#[doc(hidden)]
pub fn css_fill(fill: Color, backdrop: Color, space: BlendSpace) -> Color {
    theme::css_neutral_fill(fill, backdrop, space)
}

/// [`css_fill`] for text, whose shader blends as CSS does itself.
#[doc(hidden)]
pub fn css_text(text: Color, backdrop: Color, space: BlendSpace) -> Color {
    theme::text_for_backdrop(text, backdrop, space)
}
#[cfg(winit_shell)]
pub use app::shell::run_application_on;
#[cfg(winit_shell)]
#[doc(hidden)]
pub use app::shell::{
    __debug_backends_of_next_run, __debug_observe_next_run, __debug_run_application, DebugWindow,
};
#[cfg(all(target_os = "macos", feature = "appkit-host"))]
#[doc(hidden)]
pub use app::shell::{
    __debug_observe_next_appkit_run, __debug_run_application_on_appkit, DebugApp,
};
#[cfg(native_shell)]
pub use app::shell::{run_application, run_application_with_host};
#[cfg(not(any(native_shell, target_arch = "wasm32")))]
mod no_window;
#[cfg(any(native_shell, target_arch = "wasm32"))]
pub use high_level::Mikui;
#[cfg(native_shell)]
#[doc(hidden)]
pub use mikui_core::platform::frame_probe::FrameOutcome;
#[cfg(native_shell)]
#[doc(hidden)]
pub use mikui_native::loop_parts::measure::{__debug_measure_next_run, DebugInput, Delivered};
#[cfg(not(any(native_shell, target_arch = "wasm32")))]
pub use no_window::{run_application, run_application_with_host};
pub use pointer::{
    cursor_for_hit, dispatch_custom_click, hit_test, text_field_caret_hit,
    text_field_word_click_hit, textarea_caret_hit, textarea_caret_hit_for_viewport, ClickHit,
    PointerCursor, PointerState,
};
#[cfg(all(not(target_arch = "wasm32"), feature = "offscreen"))]
pub use render::capture::{capture_scene_rgba, capture_scene_rgba_with_slug_weights};
pub use render::embedded::{
    EmbeddedBackdropError, EmbeddedBackdropPolicy, EmbeddedBackdropTarget, EmbeddedColorSpace,
    EmbeddedFrameMemory, EmbeddedLayerError, EmbeddedRenderer,
};
#[cfg(all(not(target_arch = "wasm32"), feature = "offscreen"))]
pub use render::offscreen::{OffscreenError, OffscreenRenderer};
#[cfg(native_shell)]
#[doc(hidden)]
pub use render::DebugFrame;
#[cfg(native_shell)]
pub use render::Renderer;
#[cfg(not(target_arch = "wasm32"))]
pub use render_outcome::RenderOutcome;
pub use renderer::WgpuRenderer;
pub use scene::command::{build_render_commands, classify_primitive, RenderCommand, RenderLane};
pub use scroll::{ScrollState, WheelDelta};
pub use text_edit::TextEditState;
pub use toast_stack::{Toast, ToastId, ToastStack, ToastTarget};
pub use tooltip::TooltipState;
#[doc(hidden)]
pub use walker::arrow_moves_back;
#[doc(hidden)]
pub use walker::covered_field_style;
#[doc(hidden)]
pub use walker::debug_text_lines;

/// The alpha at which a text of `color` shows, where `linear` says how it is
/// blended. For browser checks.
#[doc(hidden)]
pub fn debug_text_shown_alpha(color: types::Color, linear: bool) -> f32 {
    let space = if linear {
        mikui_color::BlendSpace::Linear
    } else {
        mikui_color::BlendSpace::SrgbDirect
    };
    theme::text_alpha_shown(color, space)
}
pub use walker::icon::render_document as paint_icon_document;
#[doc(hidden)]
pub use walker::view_rounded_clip;
#[doc(hidden)]
pub use walker::FieldPaint;
pub use walker::{
    painted_rect, preformatted_text_viewport, walk_app_tree_windowed_in_viewport,
    walk_app_tree_windowed_with_focus, walk_app_tree_windowed_with_overlays,
    walk_app_tree_windowed_with_presentation, walk_app_tree_windowed_with_scroll_x,
    windowed_tab_gaps, Composing, TextViewport,
};

pub use walker::{
    natural_content_height, walk_app_tree, walk_app_tree_cached, walk_app_tree_windowed,
    HitTestEntry, NodeLayout, WalkCache, WalkOptions, WalkOutput, WalkStats,
};

// Slug adapter re-exports (#66), available only when the `slug` feature is
// enabled — on every target, including wasm32/browser WebGPU (#374; see
// `slug_text`'s own module doc above). The adapter crate owns the GPU packing
// + WGSL coverage pipeline; mikui-graphics re-exports its surface so consumers
// don't also name the adapter crate directly.
#[cfg(feature = "slug")]
pub use mikui_vector::PlacedSlugGlyph;
#[cfg(feature = "slug")]
pub use mikui_wgpu::{PreparedSlug, SlugAdapter};

// #67 renderer-side outline-text glue.
#[cfg(feature = "slug")]
pub use slug_text::place_slug_run;

// #311: declarative-bridge consumers select a Slug font for component text
// via `Mikui::with_slug_font`, which takes a `CompositeTextSystem` + the
// `FontId` registered on it. Re-exported here so a caller building that pair
// (e.g. `examples/native-showcase`) doesn't need its own direct `mikui-text`
// dependency just to name these two types.
#[cfg(feature = "slug")]
pub use mikui_text::{CompositeTextSystem, FontId};

// #1197: the default Lato face and the helper that builds it.
#[cfg(feature = "slug")]
pub mod default_fonts;

/// The language of the text system that every default app of the process
/// shares, for hosts that build those apps themselves. See
/// [`app::WgpuApp::language`].
#[doc(hidden)]
pub fn set_default_language(language: &str) {
    #[cfg(feature = "slug")]
    mikui_text::TextSystem::set_language(default_fonts::shared().0.as_ref(), Some(language));
    #[cfg(not(feature = "slug"))]
    let _ = language;
}
#[cfg(feature = "slug")]
pub use default_fonts::{default_fonts, DefaultFontIds, DefaultFonts};

// Fonts of the operating system, for characters the text system's lack.
#[cfg(not(target_arch = "wasm32"))]
mod system_fonts;
#[cfg(not(target_arch = "wasm32"))]
pub use system_fonts::attach_system_fonts;
#[cfg(all(test, feature = "slug"))]
mod badge_paint_tests;
#[cfg(test)]
mod button_motion_tests;
#[cfg(all(test, feature = "slug", not(target_arch = "wasm32")))]
pub(crate) mod editor_line_tests;
#[cfg(all(test, feature = "slug", not(target_arch = "wasm32")))]
mod system_text_tests;
#[cfg(test)]
mod transitions_cache_tests;

// Low-level types
pub use scene::{Backdrop, Icon, Primitive, Quad, Scene, Shadow, Stroke, Text};
pub use types::BaseDirection;
pub use types::{
    clamped_physical_size, growth_target, rect_contains, AtlasRect, Axis, Color, Constraints,
    CornerRadii, Element, FontFaceId, FontWeight, GlyphKey, GlyphPlacement, GuiTriangle, HitRegion,
    IconId, IconMask, Insets, PanelLayout, Point, RasterizedGlyph, Rect, Size, StackCursor,
    StackStyle, TextAlign, TextBuffer, TextStyle,
};

// #139: the scene-level VectorPath primitive's placement struct. Gated the
// same as the `Primitive::VectorPath` variant itself (it's the only
// consumer-facing way to construct one).
#[cfg(feature = "slug")]
pub use scene::PlacedVectorPath;

// Theme + cva-style variant system
pub use theme::{
    BadgeSize, BadgeStyle, BadgeVariant, ButtonSize, ButtonState, ButtonStyle, ButtonVariant,
    CardStyle, CounterChipStyle, DialogStyle, GlassMode, GlassStyle, InputStyle, PanelStyle,
    ProgressBarStyle, ScrollbarStyle, ShadowStyle, SliderStyle, SwatchStyle, TextVariant,
    ThemeTokens, ToastStyle, ToastVariant, TooltipStyle, WgpuTheme,
};

// Components (shadcn / miklabs-ui aligned)
pub use components::{BlendSpace, CounterChipRegions, SliderRegions, TooltipPlacement};

pub use tessellation::{tessellate_primitives, tessellate_scene, tessellate_scene_with_text};

/// Convenience alias: the flat `widgets` module lives on as a
/// re-export of `components`. New code should use `components::*` directly.
pub mod widgets {
    pub use super::components::*;
}
