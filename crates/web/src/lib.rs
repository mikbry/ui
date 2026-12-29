#![forbid(unsafe_code)]
//! # mikui-web — WebAssembly/DOM backend for mikui
//!
//! `mikui-web` is one of the *backend crates* of the mikui workspace. It
//! consumes the shared component contract defined in [`mikui_core`] and
//! turns it into a live DOM tree via `wasm-bindgen` and `web-sys`.
//!
//! ## Module layout (aligned with [`mikui_console`] / [`mikui_graphics`])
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
//! [`Text`] /
//! [`Button`] all flow through the same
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
//! [`mikui_graphics`]: https://docs.rs/mikui-graphics

/// Opt-in default Card chrome and disabled Button styling, without a global
/// reset or theme mutation. Order `mikui-defaults` after reset/base layers and
/// before application override layers; CSS variables and consumer rules override
/// the defaults. See the crate README for Tailwind layer ordering.
pub const DEFAULT_COMPONENT_CSS: &str = include_str!("../styles.css");

/// Opt-in DOM contrast palette and state recipes. Install after component and
/// application theme CSS, then select [`app::ContrastMode::High`] on [`WebApp`].
/// No rules apply until that preference is selected.
pub const HIGH_CONTRAST_CSS: &str = include_str!("../high-contrast.css");

/// Optional font-role recipe. Only opted-in decorative leaves inside an
/// application font scope change when [`FontMode::Plain`] is selected.
pub const PLAIN_FONT_CSS: &str = include_str!("../plain-font.css");

pub mod app;
pub mod calendar;
#[cfg(all(target_arch = "wasm32", feature = "webgpu"))]
pub mod canvas;
pub mod carousel;
pub mod components;
pub mod date_picker;
mod deferred;
pub mod dialog;
pub mod drawer;
pub mod dropdown;
#[cfg(any(test, all(target_arch = "wasm32", feature = "webgpu")))]
mod font_notice;
pub mod high_level;
pub mod live_update;
mod long_press;
pub mod measure;
mod modal_focus;
pub mod navigation_menu;
// Shared overlay contract (#271) key mapping + sync glue — not one of the
// five modules above; see this module's own doc for why. Deliberately
// not gated on wasm32/webgpu, unlike `canvas`, so its tests run under
// CI's native `test` leg.
pub mod overlay;
pub mod platform;
pub mod prelude;
pub mod render;
pub mod renderer;
pub mod resizable;
pub mod sheet;
pub mod sidebar;
pub mod toast;
pub mod tooltip;
pub mod utils;

pub use app::{ContrastMode, FontMode, WebApp};
pub use components::{WebButton, WebToggle};
pub use high_level::Mikui;
pub use live_update::{DomKeyedChildren, DomMount, DomReorderLevel, DomUpdateError};
// A real `mikui_core::platform::PlatformHost` backed by `navigator.clipboard`
// / `navigator.share` (#220) — see `platform`'s own module doc. Not part of
// the "five-module shape" list above: it's a standalone, application-wired
// type (same role `platform`'s own doc shows), not a per-component backend
// projection.
pub use platform::WebPlatformHost;
// `ThemeSelector` was removed in Sprint 4 (issue #51) — the v0.4.x version
// implemented `WebRenderable` directly, which the runtime substrate
// rewrite obsoleted. Restoring it as a real component that lowers through
// `NodeKind::Custom` is Sprint 6+ scope alongside the shadcn theme picker.
// Downstream users depending on the type should pin to v0.4.1 or migrate
// to building their own theme-picker via `View` + `Button` + an action.
pub use render::{CustomWebRenderable, WebRendererRegistry};
pub use renderer::WebRenderer;
pub use utils::*;

// Mirrors `prelude::*` at the crate root (#565) so `use mikui_web::*;` and
// `use mikui_web::prelude::*;` resolve to the same set of names. `Mikui`
// above (explicit) shadows `mikui_core::prelude`'s own `Mikui` component
// type, the same way `prelude` shadows it with its own explicit
// `pub use crate::high_level::Mikui;`.
pub use mikui_core::prelude::*;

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
            DEFAULT_COMPONENT_CSS.contains(":where(.scroll-area:not(.scroll-area-framed):focus-visible, .scroll-area-viewport:focus-visible)"),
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
    // #274: `Table` promoted into the shared contract (ADR 0015) — pins
    // the row-separator rule and the shadcn `[&_tr:last-child]:border-0`
    // equivalent on `<tbody>`, so the CSS-only fix can't silently regress.
    #[test]
    fn table_has_row_borders_and_drops_the_last_body_rows_border() {
        assert!(
            DEFAULT_COMPONENT_CSS.contains(":where(.table-row) {"),
            "DEFAULT_COMPONENT_CSS is missing a `.table-row` border rule"
        );
        assert!(
            DEFAULT_COMPONENT_CSS.contains(":where(.table tbody tr:last-child)"),
            "DEFAULT_COMPONENT_CSS is missing the last-body-row border-drop rule"
        );
    }

    // A framed area draws its bars, so the browser's own must not show too.
    #[test]
    fn a_framed_scroll_area_hides_the_browser_bar() {
        assert!(DEFAULT_COMPONENT_CSS.contains("scrollbar-width: none;\n    transition:"));
        assert!(DEFAULT_COMPONENT_CSS
            .contains(":where(.scroll-area-viewport)::-webkit-scrollbar {\n    display: none;"));
    }

    #[test]
    fn scroll_area_has_themed_scrollbar_rules() {
        assert!(
            DEFAULT_COMPONENT_CSS
                .contains("scrollbar-color: var(--border, oklch(0.922 0 0)) transparent;"),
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
            DEFAULT_COMPONENT_CSS.contains(":where(.scroll-area:not(.scroll-area-framed))::-webkit-scrollbar-track"),
            "DEFAULT_COMPONENT_CSS is missing a `::-webkit-scrollbar-track` fallback for `.scroll-area`"
        );
        assert!(
            DEFAULT_COMPONENT_CSS.contains(":where(.scroll-area:not(.scroll-area-framed))::-webkit-scrollbar-thumb"),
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
            DEFAULT_COMPONENT_CSS
                .contains("scrollbar-color: var(--border, oklch(0.922 0 0)) transparent;"),
            "`.scroll-area`'s `scrollbar-color` track value must be `transparent`, matching shadcn/ui's reference ScrollArea"
        );
        assert!(
            !DEFAULT_COMPONENT_CSS
                .contains("scrollbar-color: var(--border, oklch(0.922 0 0)) var(--muted"),
            "`.scroll-area`'s `scrollbar-color` track value regressed back to a `var(--muted)` fill"
        );
        let webkit_track_rule =
            ":where(.scroll-area:not(.scroll-area-framed))::-webkit-scrollbar-track {\n    background-color: transparent;\n  }";
        assert!(
            DEFAULT_COMPONENT_CSS.contains(webkit_track_rule),
            "`::-webkit-scrollbar-track`'s `background-color` must be `transparent`, matching shadcn/ui's reference ScrollArea"
        );
    }

    #[test]
    fn scroll_area_focus_ring_matches_text_field_focus_ring() {
        let field_prefix = "{\n    border-color: var(--ring, oklch(0.708 0 0));\n    outline: 2px solid transparent;\n    outline-offset: 2px;\n";
        // The reference's Scroll Area only adds the ring; its border colour stays.
        let scroll_prefix = "{\n    outline: 2px solid transparent;\n    outline-offset: 2px;\n";
        let scroll_area_rule = format!(
            ":where(.scroll-area:not(.scroll-area-framed):focus-visible, .scroll-area-viewport:focus-visible) {scroll_prefix}    box-shadow: 0 0 0 3px color-mix(in oklab, var(--ring, oklch(0.708 0 0)) 50%, transparent);\n  }}"
        );
        // #647: `.text-field:focus-visible` additionally layers input.tsx's
        // own `shadow-xs` behind the ring (`--tw-ring-shadow` before
        // `--tw-shadow` in Tailwind's own composite, confirmed via
        // dist/shadcn.css) — `.scroll-area` has no `shadow-xs` equivalent in
        // real shadcn/ui, so the two rules' otherwise-shared
        // outline/outline-offset convention diverges on `box-shadow` as well.
        let text_field_rule = format!(
            ":where(.text-field:focus-visible) {field_prefix}    box-shadow:\n      0 0 0 3px color-mix(in oklab, var(--ring, oklch(0.708 0 0)) 50%, transparent),\n      0 1px 2px 0 rgb(0 0 0 / 0.05);\n  }}"
        );
        assert!(
            DEFAULT_COMPONENT_CSS.contains(&scroll_area_rule),
            "`.scroll-area:focus-visible` doesn't match its own expected ring/outline/fallback convention"
        );
        assert!(
            DEFAULT_COMPONENT_CSS.contains(&text_field_rule),
            "`.text-field:focus-visible` rule shape changed — update this test's expected CSS to match"
        );
    }

    // #580/#598 review follow-up: `render_segmented_select`'s buttons have
    // no native "checked" appearance (unlike `.toggle`'s `<input
    // type="checkbox">`), so `aria-checked` alone painted nothing — the
    // selected option looked identical to the rest despite the attribute
    // itself being correct. Pins the opt-in rule that actually makes the
    // selection visible, so it can't silently regress back to invisible.
    #[test]
    fn segmented_select_has_a_visible_selected_state_rule() {
        assert!(
            DEFAULT_COMPONENT_CSS
                .contains(":where(.segmented-select-option[aria-checked=\"true\"])"),
            "DEFAULT_COMPONENT_CSS is missing a `.segmented-select-option[aria-checked=\"true\"]` \
             rule — without it, `aria-checked` alone paints nothing on a plain <button>"
        );
    }

    // A real (if transparent) `outline` must survive on both rules above —
    // `outline: none` would make the focus ring invisible under Windows
    // High Contrast / `forced-colors: active`, which strips `box-shadow`
    // entirely. Separate from the lockstep test above so a regression here
    // fails with an accessibility-specific message, not a generic "shape
    // changed" one.
    // A `.dark` host that defines no `--destructive` must still get a
    // visible keyboard ring on an invalid Input Group: an undefined token in
    // `--group-ring` would otherwise invalidate the focused `box-shadow`.
    #[test]
    fn dark_invalid_input_group_ring_survives_an_undefined_destructive_token() {
        let selector = ":where(.dark .input-group:has([aria-invalid=\"true\"]))";
        let start = DEFAULT_COMPONENT_CSS
            .find(selector)
            .expect("dark invalid Input Group rule");
        let rule = &DEFAULT_COMPONENT_CSS[start..];
        let rule = &rule[..rule.find('}').expect("rule end")];
        assert!(
            rule.contains("var(--destructive, oklch("),
            "dark invalid ring needs a destructive fallback: {rule}"
        );
        let focus = DEFAULT_COMPONENT_CSS
            .find(":where(.input-group:has([data-slot=\"input-group-control\"]:focus-visible))")
            .expect("focus rule");
        assert!(DEFAULT_COMPONENT_CSS[focus..].contains("box-shadow: 0 0 0 3px var(--group-ring)"));
    }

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
        let invalid_focus_rule = ":where(.text-field:focus-visible[aria-invalid=\"true\"]) {\n    border-color: var(--destructive, oklch(0.577 0.245 27.325));\n    box-shadow:\n      0 0 0 3px color-mix(in oklab, var(--destructive, oklch(0.577 0.245 27.325)) 20%, transparent),\n      0 1px 2px 0 rgb(0 0 0 / 0.05);\n  }";
        assert!(
            DEFAULT_COMPONENT_CSS.contains(invalid_focus_rule),
            "`.text-field:focus-visible[aria-invalid=\"true\"]` rule shape changed — update this test's expected CSS to match"
        );
    }

    // #394: shadcn brightens the invalid-focus ring to 40% opacity under
    // `dark:aria-invalid:ring-destructive/40` (vs. 20% in light mode).
    #[test]
    fn text_field_focus_visible_invalid_ring_is_brighter_in_dark_mode() {
        let dark_invalid_focus_rule = ":where(.dark .text-field:focus-visible[aria-invalid=\"true\"]) {\n    box-shadow:\n      0 0 0 3px color-mix(in oklab, var(--destructive, oklch(0.577 0.245 27.325)) 40%, transparent),\n      0 1px 2px 0 rgb(0 0 0 / 0.05);\n  }";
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

    // --- Drift test (issue #550) --------------------------------------
    //
    // `styles.css`'s baked-in `var(--token, fallback)` literals used to be
    // independently hand-picked hex approximations (e.g. `--ring`'s
    // fallback was Tailwind's blue-500, `#3b82f6` — not even the same hue
    // as shadcn's actual neutral-gray `--ring`). They're now the literal
    // `oklch(...)` values `mikui_style::ColorTokens::light()` carries for
    // the same tokens, so this DOM backend's unstyled appearance can't
    // drift from `mikui-graphics`'s `mikui-style`-sourced default (or from
    // shadcn's own pinned `tokens.css`) independently again. Mirrors
    // `mikui-style`'s own drift test (`crates/style/src/tokens.rs`): parse
    // the real fallback text out of `DEFAULT_COMPONENT_CSS` and compare the
    // parsed oklch triple against `ColorTokens::light()` component-wise,
    // rather than comparing formatted strings — this still catches drift
    // even if a future edit changes how a value's text is written (extra
    // trailing zero, reordered components) without changing its number.
    mod style_drift {
        use super::DEFAULT_COMPONENT_CSS;
        use mikui_style::{ColorTokens, Oklch, COLOR_TOKEN_FIELDS};

        /// Parses a CSS `oklch(L C H)` value — no alpha branch: every
        /// fallback this crate ships today is fully opaque. Panics (rather
        /// than returning `None`) on anything past the `oklch(` prefix
        /// check, since a caller only reaches this once it already knows
        /// the text starts with `oklch(` — a malformed *inside* (bad
        /// component count/parse) is still a real bug worth a loud
        /// failure, not a silent skip.
        fn parse_oklch(value: &str) -> Oklch {
            let inner = value
                .strip_prefix("oklch(")
                .and_then(|rest| rest.strip_suffix(')'))
                .unwrap_or_else(|| panic!("not an oklch() value: {value:?}"));
            let mut components = inner.split_whitespace().map(|n| {
                n.parse::<f32>()
                    .unwrap_or_else(|_| panic!("bad oklch component {n:?} in {value:?}"))
            });
            let l = components
                .next()
                .unwrap_or_else(|| panic!("missing L in {value:?}"));
            let c = components
                .next()
                .unwrap_or_else(|| panic!("missing C in {value:?}"));
            let h = components
                .next()
                .unwrap_or_else(|| panic!("missing H in {value:?}"));
            Oklch::new(l, c, h)
        }

        /// Every `var(--name, ...)` occurrence in `css`, as `(name,
        /// fallback)` pairs in source order (duplicates included — a token
        /// used by several rules appears once per use). `fallback` is
        /// `None` for a bare `var(--name)` with no fallback at all (e.g.
        /// inside a comment's `calc(var(--radius) * .8)`); otherwise it's
        /// the literal fallback text, untouched — could be `oklch(...)`,
        /// a plain length like `8px`, a stray hex, or anything else a
        /// future edit might write there. Scanning is comment-agnostic (it
        /// doesn't strip `/* ... */` first) but that's harmless: a `var(`
        /// *mention* inside a comment either has no comma before its own
        /// closing paren (yields `None`, same as the real `var(--radius)`
        /// call it's describing) or names something that was never a real
        /// custom property to begin with, so it can never collide with a
        /// real [`COLOR_TOKEN_FIELDS`] entry — see
        /// `var_occurrences_skip_a_var_mention_inside_a_comment` below.
        ///
        /// Uses balanced-paren scanning to find each `var(...)` call's own
        /// closing paren (not just the first `)` after the comma), so a
        /// fallback that is itself a nested function call (`oklch(...)`,
        /// and anything else with the same shape) is captured whole.
        fn var_occurrences(css: &str) -> Vec<(&str, Option<&str>)> {
            let mut out = Vec::new();
            let mut rest = css;
            while let Some(start) = rest.find("var(--") {
                rest = &rest[start + "var(--".len()..];
                let name_len = rest
                    .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
                    .unwrap_or(rest.len());
                let name = &rest[..name_len];
                let after_name = rest[name_len..].trim_start();
                if let Some(after_paren) = after_name.strip_prefix(')') {
                    // `var(--name)` with no fallback at all.
                    out.push((name, None));
                    rest = after_paren;
                    continue;
                }
                let Some(after_comma) = after_name.strip_prefix(',') else {
                    // Not a real `var(...)` call (e.g. `var(--name` cut off
                    // by something that's neither `,` nor `)`) — nothing
                    // sane to resume from; stop rather than risk a garbage
                    // match spanning unrelated text later in the file.
                    break;
                };
                let after_comma = after_comma.trim_start();
                // Balanced-paren scan for the `)` that closes THIS var(...)
                // call, not just the first `)` anywhere ahead — a fallback
                // like `oklch(0.708 0 0)` has its own closing paren before
                // var(...)'s own, so naively taking the first `)` would
                // either truncate a plain fallback's text (if it had no
                // nested call) or include a nested call's closer (which is
                // actually wanted) inconsistently depending on shape.
                let mut depth: i32 = 0;
                let mut close = None;
                for (i, ch) in after_comma.char_indices() {
                    match ch {
                        '(' => depth += 1,
                        ')' if depth == 0 => {
                            close = Some(i);
                            break;
                        }
                        ')' => depth -= 1,
                        _ => {}
                    }
                }
                let Some(close) = close else { break };
                out.push((name, Some(after_comma[..close].trim())));
                rest = &after_comma[close + 1..];
            }
            out
        }

        /// Whether `css_var` is one of `mikui_style`'s real color-token
        /// custom-property names (`"background"`, `"ring"`, …) — anything
        /// else (`"radius"`, `"radius-md"`, a comment's stray mention) is
        /// out of this drift test's scope by construction, not silently
        /// ignored: it was never a color token to begin with.
        fn is_known_color_token(css_var: &str) -> bool {
            COLOR_TOKEN_FIELDS.iter().any(|(_, name)| *name == css_var)
        }

        /// Looks up the `ColorTokens` field matching a `tokens.css`
        /// custom-property name. Exhaustive over every
        /// [`COLOR_TOKEN_FIELDS`] entry (not just the subset `styles.css`
        /// happens to fall back to today) — the
        /// `light_field_covers_every_known_color_token` test below pins
        /// that, so a new `ColorTokens` field with no matching arm here
        /// fails loudly even before `styles.css` ever references it.
        fn light_field(tokens: &ColorTokens, css_var: &str) -> Oklch {
            match css_var {
                "background" => tokens.background,
                "foreground" => tokens.foreground,
                "card" => tokens.card,
                "card-foreground" => tokens.card_foreground,
                "primary" => tokens.primary,
                "primary-foreground" => tokens.primary_foreground,
                "secondary" => tokens.secondary,
                "secondary-foreground" => tokens.secondary_foreground,
                "muted" => tokens.muted,
                "muted-foreground" => tokens.muted_foreground,
                "accent" => tokens.accent,
                "accent-foreground" => tokens.accent_foreground,
                "destructive" => tokens.destructive,
                "border" => tokens.border,
                "input" => tokens.input,
                "ring" => tokens.ring,
                other => panic!(
                    "{other:?} isn't a recognized mikui_style color-token css var — add an arm \
                     here (this function should stay exhaustive over ColorTokens::COLOR_TOKEN_FIELDS)"
                ),
            }
        }

        /// Every `var(--token, fallback)` fallback in `DEFAULT_COMPONENT_CSS`
        /// whose `name` is a real color token, as `(name, raw fallback
        /// text)` — i.e. [`var_occurrences`] filtered down to the subset
        /// this drift test actually has an opinion about. A color token
        /// with *no* fallback (`var(--ring)`, no comma) is excluded too:
        /// there's no literal text to check against the palette.
        fn color_token_fallbacks(css: &str) -> Vec<(&str, &str)> {
            var_occurrences(css)
                .into_iter()
                .filter(|(name, _)| is_known_color_token(name))
                .filter_map(|(name, fallback)| fallback.map(|value| (name, value)))
                .collect()
        }

        #[test]
        fn light_field_covers_every_known_color_token() {
            let light = ColorTokens::light();
            for (_, css_var) in COLOR_TOKEN_FIELDS {
                // Panics (via `light_field`'s own `other` arm) if a real
                // token is missing an arm — this is the assertion.
                light_field(&light, css_var);
            }
        }

        #[test]
        fn var_occurrences_skip_a_var_mention_inside_a_comment() {
            // `styles.css`'s own `.text-field` comment block: `calc(var(
            // --radius) * .8)` — no fallback, and `radius` isn't a color
            // token either way, but this pins that scanning a bare
            // `var(--name)` (no comma) doesn't run off into unrelated
            // later text looking for a comma that was never there.
            let css = "/* tier (`calc(var(--radius) * .8)`), not the flat */\n\
                       border-radius: var(--radius-md, 8px);";
            assert_eq!(
                var_occurrences(css),
                vec![("radius", None), ("radius-md", Some("8px"))]
            );
        }

        #[test]
        fn styles_css_fallbacks_match_mikui_style_light() {
            let light = ColorTokens::light();
            let fallbacks = color_token_fallbacks(DEFAULT_COMPONENT_CSS);
            assert!(
                !fallbacks.is_empty(),
                "found no color-token `var(--token, ...)` fallbacks in DEFAULT_COMPONENT_CSS — \
                 did styles.css regress back to having none at all?"
            );
            for (name, fallback) in fallbacks {
                if !fallback.starts_with("oklch(") {
                    panic!(
                        "DEFAULT_COMPONENT_CSS's var(--{name}, {fallback}) fallback isn't an \
                         oklch(...) value — every color-token fallback must be the literal \
                         oklch(...) text mikui_style::ColorTokens::light() carries for that \
                         token, not a hand-picked hex/rgb/named-color approximation"
                    );
                }
                let value = parse_oklch(fallback);
                let expected = light_field(&light, name);
                assert_eq!(
                    value, expected,
                    "DEFAULT_COMPONENT_CSS's var(--{name}, {fallback}) fallback drifted from \
                     mikui_style::ColorTokens::light()'s matching field"
                );
            }
        }

        // Default flips to light (#550, mirroring #549's `mikui-graphics`
        // flip): every fallback must be the *light* palette's own value,
        // never `dark()`'s — distinct on every token `styles.css` falls
        // back for, so this can't pass by coincidence.
        #[test]
        fn styles_css_fallbacks_are_not_the_dark_palette() {
            let dark = ColorTokens::dark();
            for (name, fallback) in color_token_fallbacks(DEFAULT_COMPONENT_CSS) {
                if !fallback.starts_with("oklch(") {
                    // Already failed loudly in the test above; don't also
                    // panic here on the same malformed fallback.
                    continue;
                }
                let value = parse_oklch(fallback);
                let dark_value = light_field(&dark, name);
                assert_ne!(
                    value, dark_value,
                    "DEFAULT_COMPONENT_CSS's var(--{name}, {fallback}) fallback equals \
                     ColorTokens::dark()'s value — the default must be light()'s"
                );
            }
        }
    }

    // #534: `color-scheme` was never declared anywhere in this file, so a
    // page rendering the dark theme (`.dark` on `<body>`, `WebApp`'s own
    // toggle) still got the browser's default *light* assumption for
    // native UI chrome it doesn't paint itself (text-selection highlight,
    // scrollbars, form-control chrome) — confirmed end to end against a
    // real browser's default selection-highlight pixel color by
    // `examples/shadcn-parity/verify-color-scheme.mjs`. Pins the rule's
    // presence here the same way every other rule in this file is pinned.
    #[test]
    fn dark_scope_declares_color_scheme() {
        assert!(
            DEFAULT_COMPONENT_CSS.contains(":where(.dark) {\n    color-scheme: dark;\n  }"),
            "DEFAULT_COMPONENT_CSS is missing a `:where(.dark) {{ color-scheme: dark; }}` rule"
        );
    }

    // #534 review: `:where(.dark)` alone never reaches `<html>`'s own used
    // color-scheme (the CSS Color Adjustment spec resolves the viewport's
    // own scrollbar/UA chrome from the *root* element, not `<body>`), and
    // `WebApp::apply_theme` (`crates/web/src/app.rs`) only ever toggles
    // `.dark` on `<body>` — `<html>` only ever gets an unrelated
    // `ColorTheme` class. Pins the `:has()`-based rule that reaches the
    // root from that body-only convention without changing it.
    #[test]
    fn root_reaches_color_scheme_from_body_dark_via_has() {
        assert!(
            DEFAULT_COMPONENT_CSS.contains(":where(html:has(body.dark)) {\n    color-scheme: dark;\n  }"),
            "DEFAULT_COMPONENT_CSS is missing a `:where(html:has(body.dark)) {{ color-scheme: dark; }}` rule"
        );
    }
}
