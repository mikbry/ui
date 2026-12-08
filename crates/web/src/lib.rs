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
    // with `.text-field`'s established ring/outline/fallback recipe
    // (crates/web/styles.css, switched from a solid `outline` to a
    // translucent box-shadow ring by #394) so the two can't silently
    // drift apart.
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

    // #395: the native scrollbar `.scroll-area` relies on (see #328) rendered
    // with no theming of its own — whatever the host OS/browser defaults to
    // — while real shadcn/Radix always paints a theme-matched thumb. Pins
    // the standard `scrollbar-color`/`scrollbar-width` rule plus the
    // `::-webkit-scrollbar*` fallback pair so the minimal CSS-only fix
    // (crates/web/styles.css) can't silently regress back to unstyled.
    #[test]
    fn scroll_area_has_themed_scrollbar_rules() {
        assert!(
            DEFAULT_COMPONENT_CSS.contains("scrollbar-color: var(--border, #e4e4e7) transparent;"),
            "DEFAULT_COMPONENT_CSS is missing a themed `scrollbar-color` rule on `.scroll-area`"
        );
        // `scrollbar-width: thin` must stay gated behind an `@supports
        // (scrollbar-color: ...)` feature query — Safari shipped
        // `scrollbar-width` (18.2) well before `scrollbar-color` (26.2),
        // and WebKit disables the `::-webkit-scrollbar*` legacy fallback
        // below as soon as `scrollbar-width` is recognized at all
        // (webkit.org/b/258773), regardless of `scrollbar-color` support.
        // An ungated `scrollbar-width: thin` would leave Safari
        // 18.2–26.1 with a thin, completely unthemed scrollbar — worse
        // than before this fix.
        assert!(
            DEFAULT_COMPONENT_CSS.contains("@supports (scrollbar-color:")
                && DEFAULT_COMPONENT_CSS.contains("scrollbar-width: thin;"),
            "DEFAULT_COMPONENT_CSS is missing a `scrollbar-width: thin` rule gated behind an `@supports (scrollbar-color: ...)` feature query"
        );
        assert!(
            DEFAULT_COMPONENT_CSS.contains(":where(.scroll-area)::-webkit-scrollbar-track"),
            "DEFAULT_COMPONENT_CSS is missing a `::-webkit-scrollbar-track` fallback for `.scroll-area`"
        );
        assert!(
            DEFAULT_COMPONENT_CSS.contains(":where(.scroll-area)::-webkit-scrollbar-thumb"),
            "DEFAULT_COMPONENT_CSS is missing a `::-webkit-scrollbar-thumb` fallback for `.scroll-area`"
        );
    }

    // #413: real shadcn/ui's `ScrollArea` scrollbar track is fully
    // transparent — only the thumb carries a background color. mikui-web's
    // track painted a visible `var(--muted)` gray band instead (both in the
    // standard `scrollbar-color` track slot and the `::-webkit-scrollbar-
    // track` fallback), confirmed by pixel-measuring shadcn-parity
    // screenshots against shadcn's reference. Pins both track declarations
    // to `transparent` so they can't silently regress back to a filled
    // track.
    #[test]
    fn scroll_area_scrollbar_track_is_transparent() {
        assert!(
            DEFAULT_COMPONENT_CSS.contains("scrollbar-color: var(--border, #e4e4e7) transparent;"),
            "`.scroll-area`'s `scrollbar-color` track value must be `transparent`, matching shadcn/ui's reference ScrollArea"
        );
        assert!(
            !DEFAULT_COMPONENT_CSS.contains("scrollbar-color: var(--border, #e4e4e7) var(--muted"),
            "`.scroll-area`'s `scrollbar-color` track value regressed back to a `var(--muted)` fill"
        );
        let webkit_track_rule =
            ":where(.scroll-area)::-webkit-scrollbar-track {\n    background-color: transparent;\n  }";
        assert!(
            DEFAULT_COMPONENT_CSS.contains(webkit_track_rule),
            "`::-webkit-scrollbar-track`'s `background-color` must be `transparent`, matching shadcn/ui's reference ScrollArea"
        );
    }

    #[test]
    fn scroll_area_focus_ring_matches_text_field_focus_ring() {
        let ring_rule = "{\n    border-color: var(--ring, #3b82f6);\n    outline: 2px solid transparent;\n    outline-offset: 2px;\n    box-shadow: 0 0 0 3px color-mix(in oklab, var(--ring, #3b82f6) 50%, transparent);\n  }";
        let scroll_area_rule = format!(":where(.scroll-area:focus-visible) {ring_rule}");
        let text_field_rule = format!(":where(.text-field:focus-visible) {ring_rule}");
        assert!(
            DEFAULT_COMPONENT_CSS.contains(&scroll_area_rule),
            "`.scroll-area:focus-visible` doesn't match `.text-field:focus-visible`'s ring/outline/fallback convention"
        );
        assert!(
            DEFAULT_COMPONENT_CSS.contains(&text_field_rule),
            "`.text-field:focus-visible` rule shape changed — update this test's expected CSS to match"
        );
    }

    // A real (if transparent) `outline` must survive on both rules above —
    // `outline: none` would make the focus ring invisible under Windows
    // High Contrast / `forced-colors: active`, which strips `box-shadow`
    // entirely. Separate from the lockstep test above so a regression here
    // fails with an accessibility-specific message, not a generic "shape
    // changed" one.
    #[test]
    fn focus_visible_rules_keep_a_real_outline_for_forced_colors_mode() {
        assert!(
            !DEFAULT_COMPONENT_CSS.contains("outline: none"),
            "a `:focus-visible` rule sets `outline: none` — this hides the focus ring entirely \
             under forced-colors mode (box-shadow is stripped there); use \
             `outline: 2px solid transparent` instead so forced-colors has a real outline to recolor"
        );
    }

    // #394: a field that is both invalid and focused must paint a
    // destructive-tinted ring (shadcn's `aria-invalid:ring-destructive/20`),
    // not the generic `--ring` tone the plain `:focus-visible` rule above
    // uses.
    #[test]
    fn text_field_focus_visible_invalid_uses_a_destructive_ring() {
        assert!(
            DEFAULT_COMPONENT_CSS.contains(":where(.text-field:focus-visible[aria-invalid=\"true\"])"),
            "DEFAULT_COMPONENT_CSS is missing a `.text-field:focus-visible[aria-invalid=\"true\"]` rule"
        );
        let invalid_focus_rule = ":where(.text-field:focus-visible[aria-invalid=\"true\"]) {\n    border-color: var(--destructive, #dc2626);\n    box-shadow: 0 0 0 3px color-mix(in oklab, var(--destructive, #dc2626) 20%, transparent);\n  }";
        assert!(
            DEFAULT_COMPONENT_CSS.contains(invalid_focus_rule),
            "`.text-field:focus-visible[aria-invalid=\"true\"]` rule shape changed — update this test's expected CSS to match"
        );
    }

    // #394: shadcn brightens the invalid-focus ring to 40% opacity under
    // `dark:aria-invalid:ring-destructive/40` (vs. 20% in light mode).
    #[test]
    fn text_field_focus_visible_invalid_ring_is_brighter_in_dark_mode() {
        let dark_invalid_focus_rule = ":where(.dark .text-field:focus-visible[aria-invalid=\"true\"]) {\n    box-shadow: 0 0 0 3px color-mix(in oklab, var(--destructive, #dc2626) 40%, transparent);\n  }";
        assert!(
            DEFAULT_COMPONENT_CSS.contains(dark_invalid_focus_rule),
            "DEFAULT_COMPONENT_CSS is missing (or has a differently-shaped) `.dark .text-field:focus-visible[aria-invalid=\"true\"]` rule"
        );
    }

    // #427: `.text-field`/`.scroll-area` had no `transition` at all, so the
    // focus-ring appearance, the invalid-state border-color switch, and the
    // disabled-state opacity change all snapped in instantly — unlike real
    // shadcn/ui, which fades every one of these over its global
    // `--default-transition-duration` (.15s), and unlike `.btn.parity-btn`
    // (examples/shadcn-parity/mikui.css), which already carries its own
    // `.15s` transition recipe.
    #[test]
    fn text_field_has_a_state_transition() {
        assert!(
            DEFAULT_COMPONENT_CSS
                .contains("transition: color 0.15s, border-color 0.15s, box-shadow 0.15s, opacity 0.15s;"),
            "`.text-field` is missing a `transition` covering focus-ring, aria-invalid border-color, and disabled opacity changes"
        );
    }

    #[test]
    fn scroll_area_has_a_state_transition() {
        assert!(
            DEFAULT_COMPONENT_CSS.contains("transition: border-color 0.15s, box-shadow 0.15s;"),
            "`.scroll-area` is missing a `transition` covering its `:focus-visible` border-color/box-shadow switch"
        );
    }

    #[test]
    fn text_field_padding_and_radius_match_shadcn_input() {
        // shadcn/ui's input.tsx: `px-3 py-1` (0.75rem/0.25rem) and
        // `rounded-md` (the `--radius-md` tier, not the flat `--radius`
        // token) — see #403. Asserted as one contiguous property run
        // (border-radius → padding), not standalone `contains` checks, so
        // this pins the declarations to `:where(.text-field)` itself
        // rather than their presence somewhere in the file.
        let text_field_rule =
            "border-radius: var(--radius-md, 8px);\n    padding: 0.25rem 0.75rem;";
        assert!(
            DEFAULT_COMPONENT_CSS.contains(text_field_rule),
            "`.text-field`'s padding/border-radius no longer match shadcn/ui input.tsx's `px-3 py-1`/`rounded-md` — update this test's expected CSS to match"
        );
    }
}
