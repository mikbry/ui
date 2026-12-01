#![forbid(unsafe_code)]
//! # mikui-web — WebAssembly/DOM backend for mikui
//!
//! `mikui-web` is one of the *backend crates* of the mikui workspace. It
//! consumes the shared component contract defined in [`mikui_core`] and
//! turns it into a live DOM tree via `wasm-bindgen` and `web-sys`.
//!
//! ## Module layout (aligned with [`mikui_console`] / [`mikui_wgpu`])
//!
//! Every backend exposes the same five-module shape so the bridge crate
//! ([`mikui`]) can dispatch against a uniform surface and follow-up backends
//! have a template to copy:
//!
//! - [`app`] — backend app object ([`app::WebApp`]); long-lived state
//!   (theme mode + color theme, persisted to local storage).
//! - [`renderer`] — output surface ([`renderer::WebRenderer`]); the only
//!   place that owns the root DOM element and handles mounting/clearing.
//! - [`components`] — backend-specific projections of the
//!   [`mikui_core::components`] tree ([`components::WebButton`],
//!   [`components::WebToggle`]) that pair headless logic with concrete
//!   `web_sys::Element` wrappers.
//! - [`high_level`] — the [`Mikui`] entry point that composes the three
//!   above; this is what the bridge crate ([`mikui`]) re-exports.
//! - [`prelude`] — one-glob import for end users.
//!
//! The [`utils`] module contains tiny `window()` / `document()` helpers
//! shared by every layer.
//!
//! ## Extending the renderer
//!
//! Dispatch goes through the [`render::WebRendererRegistry`] in [`render`].
//! Downstream crates that ship their own components implement
//! [`render::CustomWebRenderable`] on their types and call
//! [`Mikui::register`](high_level::Mikui::register) at app construction; the
//! built-in [`mikui_core::components::View`] /
//! [`Text`](mikui_core::components::Text) /
//! [`Button`](mikui_core::components::Button) all flow through the same
//! path. See [`render`] for the full contract.
//!
//! ## What does *not* belong here
//!
//! Cross-platform component types, headless logic, theme primitives, layout
//! contracts, and input event shapes live in [`mikui_core`]. The web backend
//! depends on the contract crate — it never redefines those types.
//!
//! [`mikui`]: https://docs.rs/mikui
//! [`mikui_console`]: https://docs.rs/mikui-console
//! [`mikui_wgpu`]: https://docs.rs/mikui-wgpu

/// Opt-in default Card chrome and disabled Button styling, without a global
/// reset or theme mutation. Order `mikui-defaults` after reset/base layers and
/// before application override layers; CSS variables and consumer rules override
/// the defaults. See the crate README for Tailwind layer ordering.
pub const DEFAULT_COMPONENT_CSS: &str = include_str!("../styles.css");

pub mod app;
#[cfg(all(target_arch = "wasm32", feature = "webgpu"))]
pub mod canvas;
pub mod components;
pub mod high_level;
pub mod prelude;
pub mod render;
pub mod renderer;
pub mod utils;

pub use app::WebApp;
pub use components::{WebButton, WebToggle};
pub use high_level::Mikui;
// `ThemeSelector` was removed in Sprint 4 (issue #51) — the v0.4.x version
// implemented `WebRenderable` directly, which the runtime substrate
// rewrite obsoleted. Restoring it as a real component that lowers through
// `NodeKind::Custom` is Sprint 6+ scope alongside the shadcn theme picker.
// Downstream users depending on the type should pin to v0.4.1 or migrate
// to building their own theme-picker via `View` + `Button` + an action.
pub use render::{CustomWebRenderable, WebRendererRegistry};
pub use renderer::WebRenderer;

#[cfg(test)]
mod tests {
    use super::DEFAULT_COMPONENT_CSS;

    // #387: `.scroll-area` is natively keyboard-focusable (Chrome grants
    // focus to any `overflow-y: auto` container) but had no
    // `:focus-visible` rule of its own, so the browser's native blue
    // outline painted instead of the themed ring every other focusable
    // component gets. Pins the rule's presence and keeps it in lockstep
    // with `.text-field`'s established outline/offset/fallback recipe
    // (crates/web/styles.css) so the two can't silently drift apart.
    #[test]
    fn scroll_area_has_a_focus_visible_rule() {
        assert!(
            DEFAULT_COMPONENT_CSS.contains(":where(.scroll-area:focus-visible)"),
            "DEFAULT_COMPONENT_CSS is missing a `.scroll-area:focus-visible` rule"
        );
    }

    // #400: `.card`'s default box-shadow carried `shadow-xs`'s single-layer
    // value (`0 1px 2px 0 rgb(0 0 0 / 0.05)`) where real shadcn's `Card`
    // uses the two-layer `shadow-sm` value — confirmed against the pinned
    // Tailwind v4 fixture's own compiled `dist/shadcn.css`. Pins the
    // corrected value so it can't silently regress back to the lighter tier.
    #[test]
    fn card_has_shadcn_shadow_sm_value() {
        assert!(
            DEFAULT_COMPONENT_CSS.contains(
                "box-shadow: 0 1px 3px 0 rgb(0 0 0 / 0.1), 0 1px 2px -1px rgb(0 0 0 / 0.1);"
            ),
            "`.card`'s box-shadow isn't shadcn's `shadow-sm` value"
        );
    }

    #[test]
    fn scroll_area_focus_ring_matches_text_field_focus_ring() {
        let ring_rule =
            "{\n    outline: 2px solid var(--ring, #3b82f6);\n    outline-offset: 1px;\n  }";
        let scroll_area_rule = format!(":where(.scroll-area:focus-visible) {ring_rule}");
        let text_field_rule = format!(":where(.text-field:focus-visible) {ring_rule}");
        assert!(
            DEFAULT_COMPONENT_CSS.contains(&scroll_area_rule),
            "`.scroll-area:focus-visible` doesn't match `.text-field:focus-visible`'s outline/offset/fallback convention"
        );
        assert!(
            DEFAULT_COMPONENT_CSS.contains(&text_field_rule),
            "`.text-field:focus-visible` rule shape changed — update this test's expected CSS to match"
        );
    }
}
