//! Browser fixture for issues #278 and #353 — a side-by-side comparison of
//! the production `mikui-web` DOM renderer against a pinned, hand-vendored
//! shadcn/ui reference (`index.html` + `shadcn.html`, see README.md).
//!
//! `card()`, `buttons()`, `inputs()`, and `scroll_area()` build the shared
//! `mikui-core` component tree used by both the host-side contract test
//! below (`cargo test --workspace`, no browser) and the
//! `#[wasm_bindgen(start)]` mount further down. Keeping the fixture as
//! plain functions over `mikui_core::prelude::Mikui` lets the host test
//! assert node kinds/variants/disabled flags without a wasm runtime, while
//! `start()` feeds the identical shape into `mikui_web::Mikui` to produce the
//! actual DOM `shadcn.html`'s hand-written markup is compared against.
#[cfg(any(test, target_arch = "wasm32", feature = "native-screenshot"))]
use mikui_core::prelude::*;

/// Card: header (title + description), content, and a two-button footer —
/// the shadcn `Card`/`CardHeader`/`CardTitle`/`CardDescription`/
/// `CardContent`/`CardFooter` slots, mirrored in `shadcn.html`.
#[cfg(any(test, target_arch = "wasm32", feature = "native-screenshot"))]
// #374: every semantic `parity-*` class below also carries `mikui-layout`'s
// own Tailwind-shaped utility tokens (`flex`, `gap-*`, `items-center`, …) —
// pixel-matched to this same class's rule in `mikui.css` (e.g. `gap-6` here
// is that file's `.parity-card { gap: 1.5rem }`, since `mikui-layout` reads
// `gap-N` as `N * 4px`). `mikui-web`'s DOM pane only ever forwards
// `node.class.raw()` straight into `set_class_name` (`crates/web/src/
// render.rs`) and `mikui.css`/`mikui_web::DEFAULT_COMPONENT_CSS` have no
// `.flex`/`.gap-*`/`.h-*` selectors of their own, so the extra tokens are
// inert there — only `mikui-wgpu`'s canvas-pane walker (`crates/wgpu/src/
// walker.rs`, driven by `mikui_runtime::style::StyleClass::parse`) actually
// lays out against them. Without these, the canvas pane block-stacks every
// node top to bottom in raw tree order regardless of what the semantic
// class *means* on the DOM/CSS side — mikui-wgpu has no stylesheet concept.
pub fn card() -> Card {
    Card::new()
        // `py-6` = `mikui.css`'s `padding-block: 1.5rem` (top/bottom only —
        // the card's own left/right inset comes from each child row's own
        // `px-6` below, matching `padding-inline` on those same rows, not
        // the card itself).
        // `max-w-96` = 384px = `mikui.css`'s `.card.parity-card { max-width:
        // 24rem }` (#380 — mikui-runtime/mikui-layout had no `max-w-*` scale
        // beyond the single `max-w-4xl` literal until now).
        .class("parity-card flex flex-col gap-6 py-6 max-w-96")
        .child(
            // `px-6` = that same file's `.parity-card-header`'s
            // `padding-inline: 1.5rem`.
            View::new()
                .class("parity-card-header flex flex-col gap-2 px-6")
                // #431: `parity-card-title`/`parity-card-description` were
                // marker-only classes with no real typography tokens, so
                // the canvas pane rendered both at the same weight/size/
                // color — `font-semibold` and `text-sm text-muted-
                // foreground` below are `mikui.css`'s own `font-weight:
                // 600` and `font-size: 0.875rem; color: var(--muted-
                // foreground)` for these same two selectors, both already
                // supported by the style parser (`crates/runtime/src/
                // style.rs`).
                //
                // #434: parsing `font-semibold` alone wasn't enough — the
                // wgpu canvas pane's walker/renderer never consumed
                // `ResolvedStyle::font_semibold` either, so even after #431
                // the title still painted at the same (regular) weight as
                // the body text. This is the fixture that now exercises the
                // Slug-lane Bold face registered below.
                // #528: shadcn's real CardTitle carries no explicit text-size
                // utility class — in the DOM it inherits the page's `body {
                // font-size: 14px }` (tokens.css) via ordinary CSS cascade.
                // The canvas pane has no such inheritance fallback, so
                // `text-sm` is added here to match the *effective* 14px
                // shadcn actually renders, rather than changing
                // `text_font_size_px`'s shared `TextVariant::Body` default
                // (16px), which other non-parity-fixture consumers may rely
                // on. `leading-none` (shadcn's real CardTitle *does* carry
                // this one explicitly, not via inheritance) is added too —
                // without it the canvas's generic `font_size * 1.25`
                // line-height ratio makes the title row taller than
                // shadcn's exact 1:1 `leading-none`, shifting the
                // description/footer rows below it down relative to
                // shadcn's layout even once the glyph size itself matches.
                .child(
                    Text::new("Team members")
                        .class("parity-card-title font-semibold text-sm leading-none"),
                )
                .child(
                    Text::new("Invite teammates to collaborate.")
                        .class("parity-card-description text-sm text-muted-foreground"),
                ),
        )
        // #432: `px-6` = `.parity-card-content`'s own `padding-inline:
        // 1.5rem` — previously had no canvas-pane equivalent (`mikui-layout`
        // only resolved padding on a container, not a bare `Text` leaf), so
        // this line's text sat flush against the card's own edge instead of
        // inset like the header/footer rows either side of it. `Text` now
        // resolves its own `px-*`/`py-*` directly (`leaf_padding_px`),
        // closing that gap without wrapping this leaf in an extra `View`.
        // #528: same inherited-size gap as the title above — shadcn's
        // CardContent also carries no explicit text-size utility, so it
        // inherits the page's 14px body size rather than falling back to
        // `TextVariant::Body`'s 16px default.
        .child(Text::new("3 members · 2 pending invites").class("parity-card-content px-6 text-sm"))
        .child(
            // `px-6` = `.parity-card-footer`'s `padding-inline: 1.5rem`.
            View::new()
                .class("parity-card-footer flex items-center gap-2 px-6")
                .child(
                    Button::new("Cancel")
                        .variant(ButtonVariant::Outline)
                        .class("parity-btn"),
                )
                .child(
                    Button::new("Invite")
                        .variant(ButtonVariant::Primary)
                        .class("parity-btn"),
                ),
        )
}

/// Button row covering the four states #278 asks for: default, outline,
/// disabled, and a fourth button both `mikui.html` and `shadcn.html` give
/// programmatic keyboard focus on load so every screenshot already shows
/// the `:focus-visible` ring (see README.md's screenshot workflow).
#[cfg(any(test, target_arch = "wasm32", feature = "native-screenshot"))]
pub fn buttons() -> View {
    // `mt-6` = `mikui.css`'s `.parity-button-row { margin-top: 1.5rem }` —
    // read off this node's own style regardless of container kind (see
    // `crates/layout/src/flex.rs`'s column-children margin handling), so
    // it applies to this top-level sibling the same as any nested one.
    View::new()
        .class("parity-button-row flex flex-wrap gap-3 mt-6")
        .child(
            Button::new("Default")
                .variant(ButtonVariant::Primary)
                .class("parity-btn"),
        )
        .child(
            Button::new("Outline")
                .variant(ButtonVariant::Outline)
                .class("parity-btn"),
        )
        .child(
            Button::new("Disabled")
                .variant(ButtonVariant::Primary)
                .disabled(true)
                .class("parity-btn"),
        )
        .child(
            Button::new("Keyboard focus")
                .variant(ButtonVariant::Primary)
                .class("parity-btn parity-btn-focus-target"),
        )
}

/// Input row: the default/disabled/invalid matrix `examples/showcase-common`
/// already exercises for `TextField`, plus a fourth field both `mikui.html`
/// and `shadcn.html` give programmatic keyboard focus when loaded with
/// `?focus=input` — the #353 "focused" state, mirroring exactly how the
/// button row's fourth button already covers `?focus=button` (the default,
/// see `buttons()` above and README.md's screenshot workflow).
#[cfg(any(test, target_arch = "wasm32", feature = "native-screenshot"))]
pub fn inputs() -> View {
    // `mt-6` = `mikui.css`'s `.parity-input-row { margin-top: 1.5rem }`.
    // `max-w-80` = 320px = that same rule's `max-width: 20rem` (#380).
    View::new()
        .class("parity-input-row flex flex-col gap-3 mt-6 max-w-80")
        .child(
            TextField::new("")
                .placeholder("Email")
                .class("parity-input parity-input-default"),
        )
        .child(
            TextField::new("disabled@example.com")
                .disabled(true)
                .class("parity-input parity-input-disabled"),
        )
        .child(
            TextField::new("not-an-email")
                .placeholder("Email")
                .invalid(true)
                .class("parity-input parity-input-invalid"),
        )
        .child(
            TextField::new("")
                .placeholder("Keyboard focus")
                .class("parity-input parity-input-focus-target"),
        )
}

/// Scroll area: a fixed-height box holding ten rows, deliberately taller
/// than the box, so both panes must actually clip/scroll instead of
/// overflowing visibly — the #328 "bounded height" case #353 asks for.
/// `capture.mjs` passes Chrome `--hide-scrollbars`, so neither pane's
/// scrollbar paints in a screenshot either way; the in-page self-check
/// instead asserts `scrollHeight > clientHeight`, which is what actually
/// proves the box is bounded (see README.md's comparison table for the
/// scrollbar-chrome gap this leaves undocumented-by-screenshot).
#[cfg(any(test, target_arch = "wasm32", feature = "native-screenshot"))]
pub fn scroll_area() -> ScrollArea {
    // `h-48` = 192px = `mikui.css`'s `.scroll-area.parity-scroll { height:
    // 12rem }` — without a bounded height the canvas pane's `ScrollArea`
    // has nothing to clip against, so all 10 rows render unclipped (#374).
    // `mt-6` = that file's `margin-top: 1.5rem`. `flex flex-col` (no `gap-*`
    // — #432 removed the `gap-4` stand-in this fixture used before `Text`
    // could carry its own padding) is now a true row-density match for
    // `.parity-scroll-item { padding: 0.5rem 0.75rem; border-bottom: 1px
    // solid var(--border) }`: each row below carries that same `py-2 px-3`
    // directly, plus `border-b` (except the last row, mirroring that same
    // rule's own `:last-child { border-bottom: none }`), instead of an
    // inter-row gap approximating the padding from outside.
    //
    // `shrink-0` (#374 review round 2): `mikui-layout`'s `ScrollArea`
    // shrink-to-zero floor (#328) means that once the card + button row +
    // input row above it (now with real padding/margin/gaps matching
    // mikui.css) demand more height than a short canvas has, this area —
    // the only shrinkable sibling — absorbs the *whole* deficit, up to and
    // including being squeezed to a literal zero-height, completely
    // unreachable box (confirmed empirically at a 1265x413 canvas: without
    // `shrink-0` this collapses to 0px; the pre-#374 fixture's own lack of
    // any explicit height accidentally avoided this by giving the area a
    // huge natural-height shrink budget to absorb the deficit from
    // instead of hitting zero outright — not a safety net worth losing).
    // `shrink-0` keeps the area at its full explicit 192px regardless, so
    // it never degenerates to zero even in a transient layout pass at a
    // too-short viewport (#374 review round 5: `canvas_demo`'s own
    // `CanvasApp::rebuild_and_render` now grows the `<canvas>` element
    // itself to this fixture's natural content height — see that method's
    // doc comment — rather than making that overflow independently
    // scrollable the way rounds 2-4 tried to, but the very first layout
    // pass still runs against whatever height the canvas starts at before
    // that growth takes effect, so this floor stays load-bearing).
    // `w-80` = 320px = `mikui.css`'s `.scroll-area.parity-scroll { width:
    // 20rem }` (#380). Without it, this flex-column child has no cross-axis
    // width of its own, so `layout_container`'s default stretch alignment
    // grows it to the *column's* full width (the whole canvas, in this
    // fixture) instead of the DOM pane's 320px box — the scrollbar track
    // `render_scroll_area` paints follows the box, so it lands at the
    // canvas's far-right edge instead of right after the rows' own content
    // (#414, found via this issue, fixed by #380's `w-80` landing here).
    // Confirmed by walking this fixture at the issue's own reported canvas
    // size (1265x1113 — see this module's own
    // `scroll_area_box_and_scrollbar_track_are_320px_wide_*` test) and by a
    // real before/after screenshot (headless Chrome's `--screenshot`, not
    // `canvas.toDataURL()`, which this fixture's own history already found
    // unreliable here) — see
    // `screenshots/webgpu-scroll-area-414-{before,after}.png`.
    let mut area = ScrollArea::new().class("parity-scroll h-48 w-80 mt-6 flex flex-col shrink-0");
    for n in 1..=10 {
        // #431 audit: `parity-scroll-item` had the same marker-only-class
        // gap as the card title/description above — `mikui.css`'s rule
        // sets `font-size: 0.875rem` with no canvas-side equivalent; `text-
        // sm` restores it.
        //
        // #432: `py-2 px-3` = `.parity-scroll-item`'s own `padding: 0.5rem
        // 0.75rem`; `border-b` on every row but the last matches that same
        // class's `border-bottom: 1px solid var(--border)` /
        // `:last-child { border-bottom: none }` pair — previously a bare
        // `Text` leaf couldn't resolve either, so the canvas pane's rows
        // ran together with no divider at all.
        let class = if n < 10 {
            "parity-scroll-item text-sm py-2 px-3 border-b"
        } else {
            "parity-scroll-item text-sm py-2 px-3"
        };
        area = area.child(Text::new(format!("Item {n:02}")).class(class));
    }
    area
}

/// #483: the DOM pane (`mikui.html`/`shadcn.html`) gets its uniform page
/// margin for free from `body { padding: 24px }` in each page's own CSS —
/// it applies identically to the Card and to every sibling below it since
/// they're all direct children of the same padded `<body>`. The canvas
/// pane has no DOM box of its own to inherit that rule from: without this
/// wrapper, `mikui-wgpu`'s walker lays every root sibling out flush
/// against the canvas's own (0, 0) origin, which happens to *look*
/// consistent in isolation but gives the whole pane none of the reference
/// page's margin, not just the Card. `p-6` = 1.5rem = 24px on every edge,
/// matching `body`'s own `padding: 24px` exactly. Only the canvas path
/// (`canvas_demo::canvas_start` below and the host-side tests that mirror
/// its exact tree) wraps the fixture this way — the DOM pane keeps mounting
/// `card()`/`buttons()`/`inputs()`/`scroll_area()` directly, since it
/// already has its own equivalent inset from CSS and `mikui.css` has no
/// `.flex`/`.p-*` selectors for this wrapper's utility classes to collide
/// with (see `card()`'s own doc comment above on these tokens being inert
/// on the DOM side). Gated on `webgpu-canvas` (not bare `target_arch =
/// "wasm32"`, unlike `card()`/`buttons()`/`inputs()`/`scroll_area()`
/// above): its only production caller is `canvas_demo::canvas_start`,
/// itself behind that same feature, so the plain DOM wasm build (no
/// `webgpu-canvas`) would otherwise compile this with no caller and fail
/// `cargo clippy --target wasm32-unknown-unknown -p shadcn-parity --lib
/// --locked -- -D warnings`'s `-D warnings` on "never used" (review round
/// 1). #542: also compiled `pub` for a native target under
/// `native-screenshot`, so `examples/wgpu-screenshot`'s native-GPU capture
/// binary can build this exact tree, `canvas_demo::canvas_start`'s own
/// `#[wasm_bindgen(start)]` shape included.
#[cfg(any(
    test,
    all(target_arch = "wasm32", feature = "webgpu-canvas"),
    feature = "native-screenshot"
))]
pub fn canvas_root() -> View {
    View::new()
        .class("flex flex-col p-6")
        .child(card())
        .child(buttons())
        .child(inputs())
        .child(scroll_area())
}

// Mutually exclusive with `canvas_demo`'s own `canvas_start` entry point
// below: `#[wasm_bindgen(start)]` runs unconditionally on module init, so
// building this crate with `webgpu-canvas` must not also compile this DOM
// `start()` in — the canvas pane's `pkg-canvas/` build has no `#app`
// mount target for it to find (#277).
#[cfg(all(target_arch = "wasm32", not(feature = "webgpu-canvas")))]
mod web {
    use super::{buttons, card, inputs, scroll_area};
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen(start)]
    pub fn start() -> Result<(), JsValue> {
        let document = web_sys::window().unwrap().document().unwrap();
        let style = document.create_element("style")?;
        style.set_text_content(Some(mikui_web::DEFAULT_COMPONENT_CSS));
        document.head().unwrap().append_child(&style)?;
        mikui_web::Mikui::new()?
            .child(card())
            .child(buttons())
            .child(inputs())
            .child(scroll_area())
            .run()
    }
}

// `mikui-wgpu`'s own types, needed by `light_theme()`/`dark_theme()`/
// `theme_for()` below — also compiled under `cfg(test)` (not just the real
// `webgpu-canvas` wasm pane) so `mod tests` further down can pin these
// functions' exact resolved colors on the host, without a browser/WebGPU.
// `[dev-dependencies]`'s own unconditional `mikui-wgpu` (Cargo.toml) is what
// makes this crate available in test builds even when `webgpu-canvas` (the
// *real*, optional, feature-gated dependency these same functions ship
// behind) is off. #542: `native-screenshot` is a third way to pull in that
// same optional `dep:mikui-wgpu` (Cargo.toml), for a native (non-wasm32)
// target this time.
#[cfg(any(
    test,
    all(target_arch = "wasm32", feature = "webgpu-canvas"),
    feature = "native-screenshot"
))]
use mikui_wgpu::{Color, WgpuTheme};

/// `mikui-wgpu` ships no built-in light theme (`WgpuTheme::default()` is
/// a dark palette) — most of this is a plausible, hand-picked light
/// palette so the "Light" toggle visibly changes the canvas pane in real
/// time, same as the other two panes, not a field-by-field pixel-parity
/// pass against shadcn's own light tokens (#278's DOM-path concern, not
/// this pane's). `primary`/`primary_foreground` (#504) and
/// `primary_ring`/`destructive` (#517) are the exception: user-reported,
/// pixel-verified mismatches against shadcn's actual computed colors, not
/// a stylistic choice, so those four are derived from shadcn's real
/// `tokens.css` values below rather than hand-picked.
#[cfg(any(
    test,
    all(target_arch = "wasm32", feature = "webgpu-canvas"),
    feature = "native-screenshot"
))]
pub fn light_theme() -> WgpuTheme {
    let mut theme = WgpuTheme::default();
    let t = &mut theme.tokens;
    // Pure white, matching both `tokens.css`'s `--background: oklch(1 0
    // 0)` (the DOM/shadcn panes' own page background) and this theme's
    // own `card_fill` just below — the original near-white approximation
    // here created a visible two-tone seam between the canvas's page
    // background and its card that the other two panes don't have, even
    // though full pixel parity with shadcn's tokens was never this
    // pane's goal (see this function's own doc comment).
    t.surface = Color::rgba(1.0, 1.0, 1.0, 1.0);
    t.surface_foreground = Color::rgba(0.09, 0.09, 0.10, 1.0);
    // #504: `WgpuTheme::default()`'s `primary`/`primary_foreground` are
    // shadcn's *dark*-mode pair (near-white / near-black, `tokens.css`'s
    // `.dark` block) — this function never overrode them, so every
    // direct consumer (progress/slider fill, switch "on" state,
    // checkbox fill, segmented-control active label, link label, and
    // the text-selection highlight resolved via `primary_foreground`
    // below) silently inherited that near-white `primary`, reading as
    // an all-but-invisible highlight against this palette's own
    // near-white surfaces instead of shadcn's real light-mode pair
    // (`tokens.css`'s `:root` block: `--primary: oklch(0.205 0 0)`,
    // `--primary-foreground: oklch(0.985 0 0)` — inverted from dark
    // mode, same near-black/near-white magnitudes already used above
    // for `surface_foreground`/`input_selection_fill` below).
    t.primary = Color::rgba(0.0905, 0.0905, 0.0905, 1.0);
    t.primary_foreground = Color::rgba(0.9803, 0.9803, 0.9803, 1.0);
    t.card_fill = Color::rgba(1.0, 1.0, 1.0, 1.0);
    t.card_border = Color::rgba(0.0, 0.0, 0.0, 0.12);
    t.border = Color::rgba(0.0, 0.0, 0.0, 0.12);
    // #517: shadcn's light-mode `--ring: oklch(0.708 0 0)` (tokens.css's
    // `:root` block) — without this override, `WgpuTheme::default()`'s
    // dark-mode `primary_ring` (`oklch(0.556 0 0)`, a visibly darker
    // gray) leaked into this light palette, which is why the focused
    // Input's border/ring and the focused ScrollArea's ring both read
    // too dark against this pane's near-white surfaces (user: "gray
    // focus too dark", #517). `0.6302` is the same gamma-encoded sRGB
    // gray `crates/wgpu/src/theme.rs`'s `WgpuTheme::default()` already
    // uses for the *dark* theme's own `muted_foreground`
    // (`--muted-foreground: oklch(0.708 0 0)`, the same achromatic
    // lightness as this light theme's `--ring`, so the same channel
    // value) — see that field's own conversion there.
    // `input_focus_stroke` just below reuses this corrected value, same
    // as `WgpuTheme::default()`'s dark palette does for its own ring.
    t.primary_ring = Color::rgba(0.6302, 0.6302, 0.6302, 1.0);
    // shadcn's light-mode `--input` equals its `--border`
    // (`oklch(0.922 0 0)` both — see tokens.css:29-30), unlike dark
    // mode where they diverge (10% vs 15% white alpha); without this
    // override `WgpuTheme::input`'s idle stroke stayed the dark
    // palette's translucent-white `tokens.input` even in light mode,
    // nearly invisible against this near-white `surface` (#433 review
    // follow-up).
    t.input = Color::rgba(0.0, 0.0, 0.0, 0.12);
    // shadcn's `Input` recipe is `bg-transparent dark:bg-input/30` —
    // the tint is dark-mode-*only*; light mode's idle background is
    // fully transparent, not a lighter version of the same tint.
    // Without this override `WgpuTheme::input`'s idle fill stayed
    // tinted (now from this light `t.input`, itself meant for the
    // stroke) even in light mode (#433 review follow-up).
    t.input_idle_fill_opacity = 0.0;
    // #480: shadcn's light-mode `aria-invalid:ring-destructive/20` —
    // `WgpuTheme::default()`'s dark-mode `0.4` would be too strong
    // against this light palette's near-white surfaces, mirroring
    // `input_idle_fill_opacity`'s own light/dark split just above.
    t.input_invalid_focus_ring_alpha = 0.2;
    // #517: shadcn's light-mode `--destructive: oklch(0.577 0.245
    // 27.325)` (tokens.css's `:root` block) — without this override,
    // `WgpuTheme::default()`'s dark-mode `destructive` (`oklch(0.704
    // 0.191 22.216)`, a lighter and less saturated red) leaked into
    // this light palette, which is why the invalid Input's border and
    // invalid-focus ring both rendered as a salmon/light-red instead of
    // shadcn's actual, more saturated light-mode red (user screenshot
    // report, #517 — a prior ground-truth pass had incorrectly marked
    // this "match: yes" from the token *name* alone, never comparing
    // the rendered pixel color). `(0.9065, 0.0, 0.0422)` is this oklch
    // value's gamma-encoded sRGB conversion (Björn Ottosson's OKLab
    // matrices, matching this struct's other shadcn-derived literals —
    // see `WgpuTheme::default()`'s own `#366` conversion note).
    t.destructive = Color::rgba(0.9065, 0.0, 0.0422, 1.0);
    t.body_foreground = Color::rgba(0.09, 0.09, 0.10, 1.0);
    t.muted = Color::rgba(0.93, 0.93, 0.92, 1.0);
    t.muted_foreground = Color::rgba(0.40, 0.40, 0.42, 1.0);
    // #509: `WgpuTheme::default()`'s `accent`/`accent_foreground` are
    // shadcn's *dark*-mode pair (this function never overrode them,
    // the same #504 gap this function already fixes for `primary`/
    // `primary_foreground` just above) — every direct consumer
    // (`Outline` button hover fill/label) silently inherited the dark
    // near-black `accent`, reading as a near-invisible hover against
    // this palette's own near-white surfaces. `tokens.css`'s pinned
    // light block gives `--accent: oklch(0.97 0 0)` — the *same* L as
    // `--muted`'s own light value, hence `t.muted`'s literal reused
    // verbatim — and `--accent-foreground: oklch(0.205 0 0)` — the
    // same L as `--primary`'s own light value, hence `t.primary`'s.
    t.accent = Color::rgba(0.93, 0.93, 0.92, 1.0);
    t.accent_foreground = Color::rgba(0.0905, 0.0905, 0.0905, 1.0);
    t.button_secondary_idle_fill = Color::rgba(0.93, 0.93, 0.92, 1.0);
    t.button_ghost_idle_fill = Color::rgba(0.93, 0.93, 0.92, 0.0);
    t.button_ghost_active_fill = Color::rgba(0.88, 0.88, 0.87, 1.0);
    // #522: `WgpuTheme::default()`'s `button_default_idle_fill`/
    // `_idle_label` now equal `primary`/`primary_foreground` — but those
    // two fields stay dark-mode-pinned even on this light palette (this
    // function never overrides them; see `input_selection_fill`'s own
    // doc comment for the same pre-existing, separately-tracked gap), so
    // copying them here would hand this light pane shadcn's *dark*-mode
    // `bg-primary` (near-white) against this pane's own near-white
    // `surface`/`card_fill` — an invisible button. Real shadcn's
    // *light*-mode `--primary`/`--primary-foreground` are the mode-
    // swapped values instead: a near-black fill with a near-white label
    // (the literal conversions `WgpuTheme::default()` already uses for
    // `primary_foreground`/`body_foreground`'s own `oklch(0.205 0 0)`/
    // `oklch(0.985 0 0)` — see that function's doc comments).
    t.button_default_idle_fill = Color::rgba(0.0905, 0.0905, 0.0905, 1.0); // light-mode --primary: oklch(0.205 0 0)
    t.button_default_idle_label = Color::rgba(0.9803, 0.9803, 0.9803, 1.0); // light-mode --primary-foreground: oklch(0.985 0 0)

    // shadcn's real `hover:bg-primary/90` recipe — the *same* color as the
    // idle fill, just more translucent. Deriving from `idle_fill` (set
    // just above) rather than hardcoding a second literal keeps this in
    // sync with it automatically. `button_default_idle_label` is reused
    // unchanged for the active label — hover never recolors the label.
    t.button_default_active_fill = t.button_default_idle_fill.multiply_alpha(0.9);
    t.button_default_active_label = t.button_default_idle_label;
    // #424/#520: `WgpuTheme::default()`'s own `input_focus_stroke` is now
    // `primary_ring` too (#520), but this light palette still needs its
    // own override here — this function sets `primary_ring` (just above,
    // #517) to a *lighter* gray than the dark default's, and this field
    // doesn't re-derive from `primary_ring` automatically, so without this
    // line the focused Input would inherit the dark default's literal
    // `primary_ring` value instead of this palette's own. `primary_ring`
    // is this palette's existing focus-ring color everywhere else
    // (`Button`'s `focus_ring_color`, `InputStyle::caret_color`) and reads
    // with real contrast here, so reuse it rather than hand-picking a
    // third gray.
    t.input_focus_stroke = t.primary_ring;
    // #471/#504: `WgpuTheme::default()`'s `input_selection_fill` mirrors
    // `primary` (a near-white light-gray, fine as a highlight against
    // the dark palette's own dark `card_fill`); against this light
    // palette's own near-white `surface`/`card_fill` (shown through the
    // Input's transparent `bg-transparent` fill, #540), that same
    // near-white tint stayed invisible even mid-selection — the same
    // symptom #424 fixed for the focus-stroke border. Unlike #424's
    // fix, this does *not* reuse `primary_ring`: real shadcn's
    // light-mode selection recipe (`selection:bg-primary`, see
    // shadcn.html's pinned `Input`/`TextField` class list) is light
    // mode's own `--primary`, a near-black `oklch(0.205 0 0)` — not a
    // mid-gray ring color. Set to `t.primary`'s own (now-correct, #504)
    // value explicitly rather than left to track it, matching #471's
    // split: a theme can still override just the selection color
    // without recoloring `primary`'s many other, non-selection
    // consumers. `WgpuTheme::input` resolves this fill *solid* (#504
    // removed its old `multiply_alpha(0.4)` dampening) and separately
    // recolors the selected glyphs to `primary_foreground` — shadcn's
    // real `::selection` pairs a solid block background with inverted
    // text, not a translucent tint over unchanged text.
    t.input_selection_fill = t.primary;
    t.surface_sunken = Color::rgba(0.95, 0.95, 0.94, 1.0);
    // #485: this light-mode override pre-dates #426, which made
    // `WgpuTheme::default()`'s own `scrollbar_track` fully transparent
    // (shadcn's real track wrapper carries no background class at
    // all) — but this pane's light palette kept re-overriding it back
    // to a visible 8%-alpha black, undoing that fix for the "Light"
    // toggle. Worse than just a visible track: `render_scroll_area`
    // paints the track quad *underneath* the thumb quad at the same
    // x-span, so the thumb's own translucent `border` fill (`t.border`
    // above, 12%-alpha black) was compositing on top of this track's
    // 8%-alpha black instead of the page background directly,
    // stacking to a visibly darker/heavier thumb than shadcn's own
    // (measured: rgb(202,202,200) here vs shadcn's rgb(229,229,229) —
    // see `/examples/shadcn-parity/webgpu.html` vs `shadcn.html`).
    // `Color::TRANSPARENT` matches `WgpuTheme::default()`'s dark-theme
    // value (`dark_theme()` below never overrides this field) and
    // shadcn's reference `ScrollArea`.
    t.scrollbar_track = Color::TRANSPARENT;
    t.card_selected_fill = Color::rgba(0.90, 0.90, 0.89, 1.0);
    theme
}

#[cfg(any(
    test,
    all(target_arch = "wasm32", feature = "webgpu-canvas"),
    feature = "native-screenshot"
))]
pub fn dark_theme() -> WgpuTheme {
    WgpuTheme::default()
}

#[cfg(any(
    test,
    all(target_arch = "wasm32", feature = "webgpu-canvas"),
    feature = "native-screenshot"
))]
pub fn theme_for(value: Option<&str>) -> WgpuTheme {
    match value {
        Some("dark") => dark_theme(),
        _ => light_theme(),
    }
}

/// WebGPU canvas pane (#277, third pane alongside `mikui.html`/`shadcn.html`
/// in `index.html`). Separate `#[wasm_bindgen]` entry point from `web::start`
/// above, built into its own `pkg-canvas/` artifact (`build.sh`) so the DOM
/// pane's own `pkg/` stays free of `mikui-wgpu`/`wgpu`. Renders the *same*
/// `card()`/`buttons()`/`inputs()`/`scroll_area()` fixture the DOM and
/// shadcn/ui reference panes show (wrapped in `canvas_root()`'s #483 page
/// margin — see that function's doc comment), through `mikui-wgpu`'s
/// pipeline via `mikui_web::canvas::mount` (ADR 0012's host-owned-GPU path).
#[cfg(all(target_arch = "wasm32", feature = "webgpu-canvas"))]
mod canvas_demo {
    use super::{canvas_root, theme_for};
    use mikui_text::CompositeTextSystem;
    use mikui_wgpu::WgpuRendererRegistry;
    use std::cell::RefCell;
    use wasm_bindgen::prelude::*;
    use wasm_bindgen::JsCast;

    /// Lato (Google Fonts, SIL Open Font License 1.1) — #374 first wired
    /// this pane's own `mikui_web::canvas::mount` through a
    /// `CompositeTextSystem` + registered-face pattern instead of the bare
    /// bitmap default, using the same condensed-display Abel face
    /// `examples/host-embed-wgpu`/`native-showcase`/`component-gallery`
    /// register for the native Slug lane; that cleared the "blocky bitmap
    /// glyph, garbled characters" bug, but Abel didn't match shadcn/ui's
    /// own sans-serif typeface shape — a tracked divergence (#381). Lato is
    /// a non-condensed, general-purpose sans that's a much closer shape
    /// match, and — unlike the issue's suggested Inter/Geist, whose `i`,
    /// `j`, and `·` are composite `glyf` glyphs — decodes entirely through
    /// `mikui-text`'s narrow, composite-glyph-rejecting SFNT decoder (see
    /// `fixtures/lato/PROVENANCE.md`'s "Why Lato, not Inter/Geist" and
    /// `sfnt_lato.rs`). See README.md's "Layout + fonts (#374, #381)"
    /// section.
    const LATO_TTF: &[u8] =
        include_bytes!("../../../crates/text/tests/fixtures/lato/Lato-Regular.ttf");
    /// Bold weight of the same family (#434): registered as its own
    /// `FontId` so `mikui-wgpu`'s walker can route a `font-semibold`/
    /// `font-bold` class (e.g. the Card title's `.parity-card-title`) to
    /// it instead of `LATO_TTF`'s regular face — see
    /// `fixtures/lato/PROVENANCE.md` for why this build decodes cleanly
    /// through the same narrow SFNT decoder.
    const LATO_BOLD_TTF: &[u8] =
        include_bytes!("../../../crates/text/tests/fixtures/lato/Lato-Bold.ttf");
    /// Medium weight of the same family (#434): shadcn renders every Button
    /// label at `font-weight: 500` unconditionally (`.btn.parity-btn` in
    /// `mikui.css`), not via a class — registered as its own `FontId` so
    /// `WgpuTheme::button_style`'s label (always `FontWeight::Medium`) has
    /// a real face to route through instead of falling back to regular.
    const LATO_MEDIUM_TTF: &[u8] =
        include_bytes!("../../../crates/text/tests/fixtures/lato/Lato-Medium.ttf");

    thread_local! {
        /// Test/debug introspection only (#277, `webgpu-smoke.mjs`) — holds
        /// the mounted pane's handle so [`debug_is_armed`] can read it from a
        /// standalone exported function, since `canvas_start` returns no
        /// value of its own for a browser test to hold onto.
        static CANVAS_HANDLE: RefCell<Option<mikui_web::canvas::CanvasHandle>> =
            const { RefCell::new(None) };
    }

    /// Test/debug introspection only — see [`mikui_web::canvas::CanvasHandle::debug_is_armed`].
    /// `false` (rather than a panic) before `canvas_start` has mounted.
    #[wasm_bindgen]
    pub fn debug_is_armed() -> bool {
        CANVAS_HANDLE.with(|cell| cell.borrow().as_ref().is_some_and(|h| h.debug_is_armed()))
    }

    /// Test/debug introspection only — see
    /// [`mikui_web::canvas::CanvasHandle::debug_scroll_offset_sum`].
    #[wasm_bindgen]
    pub fn debug_scroll_offset_sum() -> f32 {
        CANVAS_HANDLE.with(|cell| {
            cell.borrow()
                .as_ref()
                .map(|h| h.debug_scroll_offset_sum())
                .unwrap_or(0.0)
        })
    }

    /// Test/debug introspection only — see
    /// [`mikui_web::canvas::CanvasHandle::debug_has_slug_font`]. `false`
    /// (rather than a panic) before `canvas_start` has mounted — same
    /// convention as [`debug_is_armed`].
    #[wasm_bindgen]
    pub fn debug_has_slug_font() -> bool {
        CANVAS_HANDLE.with(|cell| {
            cell.borrow()
                .as_ref()
                .is_some_and(|h| h.debug_has_slug_font())
        })
    }

    /// Test/debug introspection only — see
    /// [`mikui_web::canvas::CanvasHandle::debug_last_frame_slug_bytes`].
    /// `0` (rather than a panic) before `canvas_start` has mounted.
    #[wasm_bindgen]
    pub fn debug_last_frame_slug_bytes() -> usize {
        CANVAS_HANDLE.with(|cell| {
            cell.borrow()
                .as_ref()
                .map(|h| h.debug_last_frame_slug_bytes())
                .unwrap_or(0)
        })
    }

    /// Test/debug introspection only (#391) — see
    /// [`mikui_web::canvas::CanvasHandle::debug_focused_node_is_some`].
    /// `false` (rather than a panic) before `canvas_start` has mounted,
    /// same convention as [`debug_is_armed`].
    #[wasm_bindgen]
    pub fn debug_focused_node_is_some() -> bool {
        CANVAS_HANDLE.with(|cell| {
            cell.borrow()
                .as_ref()
                .is_some_and(|h| h.debug_focused_node_is_some())
        })
    }

    /// Reconcile the canvas's active theme to `value` (#484 review round 4)
    /// — called once, directly, by `webgpu.html` right after `canvas_start`
    /// (below) resolves. Deliberately a plain function call, **not**
    /// another `postMessage` through the `window` 'message' channel
    /// `canvas_start`'s own listener (below) already uses for every other
    /// theme change: a correction step that re-enters that channel is
    /// itself just another queued message, which a genuinely newer,
    /// already-in-flight real toggle message can be ordered *after* —
    /// silently reverting it (#484 review round 4's own repro: a toggle
    /// sent right as `canvas_start` resolves, still queued-but-undelivered
    /// the instant a `postMessage`-based replay reads the "last requested"
    /// value, so the replay's own re-send — timed *after* the real one —
    /// becomes the last write instead). A direct call can't: it either
    /// applies the exact value `canvas_start`'s own initial
    /// `theme_for(query_param("theme"))` already set (a harmless redundant
    /// redraw — the common case, nothing arrived during the load at all),
    /// or a stale value that a newer, already-in-flight real message then
    /// naturally overwrites moments later via this module's own listener
    /// (now registered) — either way, nothing here can end up as the
    /// *last* write once a newer message exists, because it was never a
    /// competing entry in that message queue to begin with. A no-op
    /// (rather than a panic) before `canvas_start` has mounted, same
    /// convention as [`debug_is_armed`].
    #[wasm_bindgen]
    pub fn set_canvas_theme(value: Option<String>) {
        CANVAS_HANDLE.with(|cell| {
            if let Some(handle) = cell.borrow().as_ref() {
                handle.set_theme(theme_for(value.as_deref()));
            }
        });
    }

    /// Test/debug introspection only (#484 review round 3) — see
    /// [`mikui_web::canvas::CanvasHandle::debug_background_color`]. Empty
    /// string (rather than a panic) before `canvas_start` has mounted,
    /// same convention as [`debug_is_armed`].
    #[wasm_bindgen]
    pub fn debug_background_color() -> String {
        CANVAS_HANDLE.with(|cell| {
            cell.borrow()
                .as_ref()
                .map(|h| h.debug_background_color())
                .unwrap_or_default()
        })
    }

    /// Reads `?<name>=` from the page's own URL — same `?theme=` query
    /// param `mikui.html`/`shadcn.html` read on load (see `index.html`'s
    /// `src="./mikui.html?theme=light"`). This pane's own initial theme
    /// comes from this, not a default, so a page load straight into
    /// `?theme=dark` (or a test harness navigating directly to
    /// `webgpu.html?theme=dark`) matches the other two panes immediately.
    fn query_param(name: &str) -> Option<String> {
        let search = web_sys::window()?.location().search().ok()?;
        let search = search.strip_prefix('?').unwrap_or(&search);
        search.split('&').find_map(|pair| {
            let (key, value) = pair.split_once('=')?;
            (key == name).then(|| value.to_string())
        })
    }

    /// Mounted by `webgpu.html` as `await init(); await canvas_start();` —
    /// an `async fn` under `#[wasm_bindgen]` returns a JS `Promise`, so a
    /// `CanvasError` (no WebGPU adapter/device — ADR 0013's Rust-side
    /// unsupported-WebGPU contract) surfaces to JS as a rejected promise
    /// `webgpu.html` catches and shows its fallback message for. The JS-side
    /// half of that contract — never calling this at all when
    /// `navigator.gpu` doesn't exist — lives in `webgpu.html` itself.
    #[wasm_bindgen]
    pub async fn canvas_start() -> Result<(), JsValue> {
        let window = web_sys::window().ok_or_else(|| JsValue::from_str("no window"))?;
        let document = window
            .document()
            .ok_or_else(|| JsValue::from_str("no document"))?;
        let canvas: web_sys::HtmlCanvasElement = document
            .get_element_by_id("mikui-canvas")
            .ok_or_else(|| JsValue::from_str("missing #mikui-canvas"))?
            .dyn_into()?;

        // #374 review round 5: `mikui_web::canvas::CanvasApp::rebuild_and_
        // render` grows this element's own height to match this tree's
        // natural content height, so this pane needs no page-level scroll
        // chrome of its own any more than the DOM pane does. #483:
        // `canvas_root()` is the one real difference from `web::start`'s
        // own `card()`/`buttons()`/`inputs()`/`scroll_area()` chain — see
        // its doc comment for why the canvas pane alone needs an explicit
        // page-margin wrapper.
        let core = mikui_core::components::Mikui::new().child(canvas_root());
        let registry = WgpuRendererRegistry::with_defaults();

        // #374: real anti-aliased glyphs via the Slug lane instead of
        // `mikui-web`'s pre-#374 bare `BitmapTextSystem` default — same
        // `CompositeTextSystem` + `register_sfnt_face` pattern
        // `examples/host-embed-wgpu`'s own `resumed` uses for the native
        // Slug lane. #381 swapped the registered face from Abel to Lato —
        // see `LATO_TTF`'s doc comment above.
        let mut text_system = CompositeTextSystem::new();
        let lato_font_id = text_system
            .register_sfnt_face(
                std::sync::Arc::from(LATO_TTF.to_vec().into_boxed_slice()),
                0,
            )
            .expect("Lato registers");
        let lato_bold_font_id = text_system
            .register_sfnt_face(
                std::sync::Arc::from(LATO_BOLD_TTF.to_vec().into_boxed_slice()),
                0,
            )
            .expect("Lato-Bold registers");
        let lato_medium_font_id = text_system
            .register_sfnt_face(
                std::sync::Arc::from(LATO_MEDIUM_TTF.to_vec().into_boxed_slice()),
                0,
            )
            .expect("Lato-Medium registers");

        let initial_theme = theme_for(query_param("theme").as_deref());
        let handle = mikui_web::canvas::mount(
            canvas,
            core,
            registry,
            initial_theme,
            Box::new(text_system),
            Some(lato_font_id),
            Some(lato_bold_font_id),
            Some(lato_medium_font_id),
        )
        .await
        .map_err(JsValue::from)?;

        CANVAS_HANDLE.with(|cell| *cell.borrow_mut() = Some(handle.clone()));

        let message_handle = handle;
        let onmessage = Closure::wrap(Box::new(move |event: web_sys::MessageEvent| {
            let data = event.data();
            let msg_type = js_sys::Reflect::get(&data, &JsValue::from_str("type"))
                .ok()
                .and_then(|v| v.as_string());
            if msg_type.as_deref() != Some("theme") {
                return;
            }
            let value = js_sys::Reflect::get(&data, &JsValue::from_str("value"))
                .ok()
                .and_then(|v| v.as_string());
            message_handle.set_theme(theme_for(value.as_deref()));
        }) as Box<dyn FnMut(web_sys::MessageEvent)>);
        window.add_event_listener_with_callback("message", onmessage.as_ref().unchecked_ref())?;
        onmessage.forget();

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_runtime::{NodeId, NodeKind};
    use mikui_wgpu::WgpuTheme;

    /// #504 regression: `light_theme()` must set its own `primary`/
    /// `primary_foreground` rather than silently inheriting
    /// `WgpuTheme::default()`'s dark-theme pair (near-white/near-black) —
    /// the root cause of the wrong-color selection highlight this issue
    /// fixes (every direct `primary`/`primary_foreground` consumer,
    /// selection included, was reading the dark palette's values even in
    /// light mode).
    #[test]
    fn light_theme_overrides_primary_pair_away_from_dark_default() {
        let default_tokens = WgpuTheme::default().tokens;
        let light_tokens = light_theme().tokens;
        assert_ne!(
            light_tokens.primary, default_tokens.primary,
            "light_theme() must not inherit the dark default's `primary`"
        );
        assert_ne!(
            light_tokens.primary_foreground, default_tokens.primary_foreground,
            "light_theme() must not inherit the dark default's `primary_foreground`"
        );
        // shadcn's light-mode pair is the *inverse* of dark mode's: a
        // near-black `primary` or`primary-foreground` reads `r < 0.15`,
        // same bound #366's own `default_theme_primary_matches_shadcn_
        // near_white` test (in `mikui_wgpu::theme`) uses for the dark
        // pair's near-white half.
        assert!(
            light_tokens.primary.r < 0.15,
            "light theme's primary must be near-black like shadcn's \
             light-mode oklch(0.205 0 0), got {}",
            light_tokens.primary.r
        );
        assert!(
            light_tokens.primary_foreground.r > 0.85,
            "light theme's primary_foreground must be near-white like \
             shadcn's light-mode oklch(0.985 0 0), got {}",
            light_tokens.primary_foreground.r
        );
    }

    /// #509 (follow-up to #504's own light-theme gap): `light_theme()`
    /// must set its own `accent`/`accent_foreground` too, not silently
    /// inherit `WgpuTheme::default()`'s dark pair — the real-shadcn
    /// hover fill/label `ButtonVariant::Outline` resolves to
    /// (`mikui_wgpu::theme::WgpuTheme::button_style`), same shape as
    /// the `primary` test just above.
    #[test]
    fn light_theme_overrides_accent_pair_away_from_dark_default() {
        let default_tokens = WgpuTheme::default().tokens;
        let light_tokens = light_theme().tokens;
        assert_ne!(
            light_tokens.accent, default_tokens.accent,
            "light_theme() must not inherit the dark default's `accent`"
        );
        assert_ne!(
            light_tokens.accent_foreground, default_tokens.accent_foreground,
            "light_theme() must not inherit the dark default's \
             `accent_foreground`"
        );
        // shadcn's light-mode `--accent`/`--accent-foreground` share
        // `--muted`'s/`--primary`'s own light-mode lightness
        // respectively (near-white / near-black) — same bound the
        // `primary` test above uses.
        assert!(
            light_tokens.accent.r > 0.85,
            "light theme's accent must be near-white like shadcn's \
             light-mode oklch(0.97 0 0), got {}",
            light_tokens.accent.r
        );
        assert!(
            light_tokens.accent_foreground.r < 0.15,
            "light theme's accent_foreground must be near-black like \
             shadcn's light-mode oklch(0.205 0 0), got {}",
            light_tokens.accent_foreground.r
        );
    }

    /// #509 review follow-up (caught in review): `ButtonVariant::Secondary`'s
    /// hover (`active_fill`) must dim `button_secondary_idle_fill` — the
    /// token `light_theme()` actually overrides just above, and the one
    /// `idle_fill` itself paints — not the raw `tokens.secondary` token
    /// directly. `light_theme()` never overrides `tokens.secondary` at
    /// all (confirmed: only `accent`/`accent_foreground`/
    /// `button_secondary_idle_fill`/`primary`/`primary_foreground` are
    /// overridden above), so dimming `tokens.secondary` directly would
    /// have silently repainted this hover in the *dark* theme's own
    /// `--secondary` gray even here in light theme — the exact shape of
    /// bug #504 fixed for `primary`, just caught one token family over
    /// before it shipped. Asserts the real end-to-end call through
    /// `WgpuTheme::button_style` on `light_theme()` itself, not just the
    /// token values in isolation.
    #[test]
    fn light_theme_secondary_button_hover_tracks_its_own_idle_fill_not_the_raw_secondary_token() {
        use mikui_wgpu::theme::{ButtonSize, ButtonVariant};

        let theme = light_theme();
        assert_ne!(
            theme.tokens.button_secondary_idle_fill, theme.tokens.secondary,
            "fixture must actually distinguish idle_fill from the raw \
             (unoverridden, still-dark) token for this test to mean \
             anything"
        );
        let secondary = theme.button_style(ButtonVariant::Secondary, ButtonSize::Default);
        assert_eq!(
            secondary.active_fill,
            theme.tokens.button_secondary_idle_fill.multiply_alpha(0.8),
            "active_fill must dim idle_fill, not tokens.secondary directly \
             — the latter would paint a dark-theme gray hover in light \
             theme"
        );
        assert!(
            secondary.active_fill.r > 0.5,
            "a light-theme Secondary button's hover fill must stay light, \
             not flip to the dark theme's own near-black secondary, got {}",
            secondary.active_fill.r
        );
    }

    /// #504: `dark_theme()` is `WgpuTheme::default()` verbatim — confirms
    /// the light-theme fix above doesn't regress dark mode's own
    /// (already-correct) `primary`/`primary_foreground` pair.
    #[test]
    fn dark_theme_primary_pair_is_unchanged_from_default() {
        let default_tokens = WgpuTheme::default().tokens;
        let dark_tokens = dark_theme().tokens;
        assert_eq!(dark_tokens.primary, default_tokens.primary);
        assert_eq!(
            dark_tokens.primary_foreground,
            default_tokens.primary_foreground
        );
    }

    /// #509, same shape as the `primary` test just above: `dark_theme()`
    /// must leave `accent`/`accent_foreground` unchanged from
    /// `WgpuTheme::default()` too.
    #[test]
    fn dark_theme_accent_pair_is_unchanged_from_default() {
        let default_tokens = WgpuTheme::default().tokens;
        let dark_tokens = dark_theme().tokens;
        assert_eq!(dark_tokens.accent, default_tokens.accent);
        assert_eq!(
            dark_tokens.accent_foreground,
            default_tokens.accent_foreground
        );
    }

    /// `theme_for` dispatches on the same `?theme=` query-param values
    /// `canvas_start`/`set_canvas_theme` forward it (`"dark"` vs anything
    /// else, including the no-param default) — covered here since
    /// `canvas_demo` itself (where those wasm-only callers live) never
    /// builds for this host test target.
    #[test]
    fn theme_for_dispatches_dark_vs_light() {
        assert_eq!(
            theme_for(Some("dark")).tokens.primary,
            dark_theme().tokens.primary
        );
        assert_eq!(
            theme_for(Some("light")).tokens.primary,
            light_theme().tokens.primary
        );
        assert_eq!(theme_for(None).tokens.primary, light_theme().tokens.primary);
    }

    /// #374 review round 5 / #483: also the exact shape `canvas_demo::
    /// canvas_start` mounts — `canvas_root()`'s `p-6` page-margin wrapper
    /// included, so this host-side harness walks the same tree the real
    /// canvas pane does. `mikui_web::canvas::CanvasApp::rebuild_and_render`
    /// still grows the `<canvas>` element itself to match this tree's
    /// natural content height, so this pane needs no page-level *scroll*
    /// chrome of its own any more than the DOM pane does — #483's wrapper
    /// is a margin, not a scroll container.
    fn fixture() -> Mikui {
        Mikui::new().child(canvas_root())
    }

    /// #517 regression: pins `light_theme()`'s corrected `--ring`/
    /// `--destructive` resolutions against their exact shadcn light-mode
    /// oklch conversions, so a future edit can't silently reintroduce the
    /// dark-mode values this issue found leaking into the light palette
    /// (salmon/light-red invalid borders, a too-dark focus ring — see that
    /// function's own `#517` doc comments for the full conversion math).
    /// `crates/wgpu/src/walker.rs`'s own tests (e.g.
    /// `text_field_focus_ring_tints_destructive_when_invalid`,
    /// `invalid_text_field_uses_the_destructive_stroke_color`) already
    /// cover that `primary_ring`/`destructive` correctly *propagate* to the
    /// focus ring/invalid border for any theme; this test only pins that
    /// `light_theme()` feeds them the *right* colors.
    #[test]
    fn light_theme_ring_and_destructive_match_shadcns_light_mode_tokens() {
        let theme = light_theme();
        assert_eq!(
            theme.tokens.primary_ring,
            Color::rgba(0.6302, 0.6302, 0.6302, 1.0),
            "--ring: oklch(0.708 0 0), not WgpuTheme::default()'s darker \
             dark-mode oklch(0.556 0 0)"
        );
        assert_eq!(
            theme.tokens.destructive,
            Color::rgba(0.9065, 0.0, 0.0422, 1.0),
            "--destructive: oklch(0.577 0.245 27.325), not WgpuTheme::\
             default()'s lighter/less-saturated dark-mode oklch(0.704 \
             0.191 22.216)"
        );
        // #424: the focused Input border is documented to reuse
        // `primary_ring` directly (see `light_theme()`'s own comment) — a
        // regression that only overrides `primary_ring` itself without
        // keeping this derived field in sync would still fail here.
        assert_eq!(
            theme.tokens.input_focus_stroke, theme.tokens.primary_ring,
            "input_focus_stroke must track the corrected primary_ring"
        );
    }

    /// #522 regression: pins `light_theme()`'s `ButtonVariant::Default`
    /// idle/hover resolution against shadcn's real *light*-mode
    /// `--primary`/`--primary-foreground` — near-black fill, near-white
    /// label, the mode-swapped counterpart of `WgpuTheme::default()`'s own
    /// dark-mode `primary`/`primary_foreground` (that pane's inherited
    /// `primary`/`primary_foreground` fields stay dark-mode-pinned, so
    /// aren't the right values to assert against here — see
    /// `light_theme()`'s own `#522` doc comment).
    #[test]
    fn light_theme_button_default_idle_matches_shadcns_light_mode_primary() {
        let theme = light_theme();
        assert_eq!(
            theme.tokens.button_default_idle_fill,
            Color::rgba(0.0905, 0.0905, 0.0905, 1.0),
            "light-mode --primary: oklch(0.205 0 0), not WgpuTheme::\
             default()'s near-white dark-mode oklch(0.922 0 0)"
        );
        assert_eq!(
            theme.tokens.button_default_idle_label,
            Color::rgba(0.9803, 0.9803, 0.9803, 1.0),
            "light-mode --primary-foreground: oklch(0.985 0 0), not \
             WgpuTheme::default()'s near-black dark-mode oklch(0.205 0 0)"
        );
        // Regression guard against reordering `light_theme()`'s overrides:
        // the active/hover pair must derive from *this* function's own
        // idle_fill, not the dark-mode value it would still hold if the
        // active-derivation line ran before the idle override above.
        assert_eq!(
            theme.tokens.button_default_active_fill,
            theme.tokens.button_default_idle_fill.multiply_alpha(0.9),
            "button_default_active_fill must be this theme's own idle_fill \
             at 90% alpha"
        );
        assert_eq!(
            theme.tokens.button_default_active_label, theme.tokens.button_default_idle_label,
            "hover must not recolor the label, only fade the fill"
        );
    }

    /// #517 sanity check: `dark_theme()` is `WgpuTheme::default()` verbatim
    /// (see its own one-line body) — the light-mode fix above must never
    /// touch the dark palette's own, already-correct `--ring`/
    /// `--destructive` resolutions. #520 extends this: `dark_theme()`'s
    /// focused-input border must also track `WgpuTheme::default()`'s own
    /// (now shadcn-matching) `input_focus_stroke`.
    #[test]
    fn dark_theme_ring_and_destructive_are_unaffected_by_the_light_mode_fix() {
        let dark = dark_theme();
        let default = WgpuTheme::default();
        assert_eq!(dark.tokens.primary_ring, default.tokens.primary_ring);
        assert_eq!(dark.tokens.destructive, default.tokens.destructive);
        assert_eq!(dark.tokens.input_focus_stroke, default.tokens.primary_ring);
    }

    /// #506 review round 7/8/10: real-Chrome-measured ground truth for a
    /// disabled `Default` button sitting directly on the page surface (no
    /// `Card` behind it) in `shadcn.html` itself, light theme only — fill
    /// ≈ rgb(138, 138, 138), label ≈ rgb(252, 252, 252). Walked through
    /// the real embedded/browser path (`root_backdrop: None`,
    /// `BlendSpace::SrgbDirect` — CSS/browser alpha compositing never
    /// linearizes, the one half of round 7's claim round 8 did NOT
    /// retract; see `BlendSpace`'s own doc for the native half that was
    /// wrong) — not `crates/wgpu`'s own unit tests, which exercise
    /// `WgpuApp`'s native `BlendSpace::Linear` path instead.
    ///
    /// These numbers are only reachable with shadcn's real, opaque
    /// `primary`/`primary-foreground` as the fill/label inputs. Rounds
    /// 7-9 carried a local theme-clone override for these two tokens here,
    /// since `WgpuTheme::default()`'s own `button_default_idle_fill`/
    /// `_idle_label` were #522's territory, actively changing in parallel —
    /// #522 (#531) has since merged with `light_theme()` itself carrying
    /// the identical override, so this test now uses the shared fixture
    /// directly, no local override needed. Dark theme gets a separate,
    /// formula-relative check below instead of a second hardcoded literal
    /// pair, since that stays correct regardless of what either PR's
    /// tokens end up being. Because these inputs are fully opaque, this
    /// test cannot by itself prove `composite_over` picks the right
    /// `BlendSpace` for a genuinely translucent input — see `mikui_wgpu`'s
    /// own `composite_over_respects_the_requested_blend_space` for a
    /// dedicated discriminator.
    #[test]
    fn disabled_default_button_on_the_page_surface_matches_shadcns_measured_pixels_in_light_theme()
    {
        use mikui_text::BitmapTextSystem;
        use mikui_wgpu::{
            walk_app_tree, BlendSpace, Primitive, Size, WalkOptions, WgpuRendererRegistry,
        };
        use std::collections::HashMap;

        let text_system = BitmapTextSystem::new();
        let registry = WgpuRendererRegistry::with_defaults();
        let tolerance_bytes = 2.0_f32;

        let theme = light_theme();

        let app = Mikui::new().child(
            Button::new("Save")
                .variant(ButtonVariant::Primary)
                .disabled(true),
        );
        let options = WalkOptions {
            viewport: Size::new(400.0, 200.0),
            theme,
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &HashMap::new(),
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::SrgbDirect,
        };
        let out = walk_app_tree(app.tree(), &registry, &options).expect("walk");

        let painted_fill = out
            .scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) => Some(q.fill),
                _ => None,
            })
            .expect("disabled Default must paint a fill");
        let painted_label = out
            .scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Text(t) => Some(t.style.color),
                _ => None,
            })
            .expect("disabled Default must paint a label");

        assert_eq!(
            painted_fill.a, 1.0,
            "disabled_dim always returns a fully opaque color"
        );
        assert!(
            (painted_fill.r * 255.0 - 139.0).abs() < tolerance_bytes,
            "fill must land near shadcn's real measured 139/255, got {} ({:?})",
            painted_fill.r * 255.0,
            painted_fill
        );
        assert_eq!(painted_label.a, 1.0, "label must be fully opaque");
        assert!(
            (painted_label.r * 255.0 - 252.0).abs() < tolerance_bytes,
            "label must land near shadcn's real measured 252/255, got {} ({:?})",
            painted_label.r * 255.0,
            painted_label
        );
    }

    /// #506 review round 10: with an OPAQUE backdrop and OPAQUE layers (no
    /// translucency anywhere), there's no blend-space ambiguity at all —
    /// `BlendSpace::Linear` and `BlendSpace::SrgbDirect` must bake
    /// byte-identical disabled colors, since `disabled_dim`'s only
    /// per-pipeline step (`composite_over`'s resolution of the real,
    /// enabled appearance) is a no-op when every input is already fully
    /// opaque, and its final group-opacity lerp is always direct sRGB on
    /// every pipeline regardless. Uses `light_theme()` directly (#522/#531
    /// merged, no local override needed — see the test above's own doc
    /// comment) — this test's own invariant isn't a #531 concern either
    /// way, since it holds for any opaque fill/label pair, not specifically
    /// shadcn's real colors.
    #[test]
    fn disabled_default_button_bakes_byte_identical_on_native_and_browser_when_everything_is_opaque(
    ) {
        use mikui_text::BitmapTextSystem;
        use mikui_wgpu::{
            walk_app_tree, BlendSpace, Primitive, Size, WalkOptions, WgpuRendererRegistry,
        };
        use std::collections::HashMap;

        let text_system = BitmapTextSystem::new();
        let registry = WgpuRendererRegistry::with_defaults();
        let tolerance_bytes = 2.0_f32;

        let theme = light_theme();

        let app = Mikui::new().child(
            Button::new("Save")
                .variant(ButtonVariant::Primary)
                .disabled(true),
        );
        let base_options = WalkOptions {
            viewport: Size::new(400.0, 200.0),
            theme,
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &HashMap::new(),
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::SrgbDirect,
        };

        let find_colors = |space: BlendSpace| -> (u8, u8) {
            let options = WalkOptions {
                blend_space: space,
                ..base_options
            };
            let out = walk_app_tree(app.tree(), &registry, &options).expect("walk");
            let fill = out
                .scene
                .primitives
                .iter()
                .find_map(|p| match p {
                    Primitive::Quad(q) => Some(q.fill),
                    _ => None,
                })
                .expect("disabled Default must paint a fill");
            let label = out
                .scene
                .primitives
                .iter()
                .find_map(|p| match p {
                    Primitive::Text(t) => Some(t.style.color),
                    _ => None,
                })
                .expect("disabled Default must paint a label");
            (
                (fill.r * 255.0).round() as u8,
                (label.r * 255.0).round() as u8,
            )
        };

        let (browser_fill, browser_label) = find_colors(BlendSpace::SrgbDirect);
        let (native_fill, native_label) = find_colors(BlendSpace::Linear);

        assert_eq!(
            browser_fill, native_fill,
            "an opaque Default button's disabled fill must bake byte-identical on the \
             browser/EncodedUnorm path and this crate's own native Linear path — no \
             translucency anywhere means no blend-space ambiguity"
        );
        assert_eq!(
            browser_label, native_label,
            "an opaque Default button's disabled label must bake byte-identical on both \
             paths, for the same reason as the fill above"
        );
        assert!(
            (browser_fill as f32 - 139.0).abs() < tolerance_bytes,
            "both paths must still land near shadcn's real measured 139/255, got {browser_fill}"
        );
        assert!(
            (browser_label as f32 - 252.0).abs() < tolerance_bytes,
            "both paths must still land near shadcn's real measured 252/255, got {browser_label}"
        );
    }

    /// #506 review round 8/10: the dark-theme counterpart of the
    /// light-theme literal-byte check above, but formula-relative rather
    /// than a second hardcoded byte pair — kept that way even after #522
    /// (#531) merged, so this stays correct regardless of what either PR's
    /// tokens end up being, not a specific pair of bytes. `dark_theme()` is
    /// `WgpuTheme::default()` verbatim (unchanged by this fixture, round
    /// 7's dark-theme override reverted at round 8), so this independently
    /// recomputes `disabled_dim`'s exact group-opacity shape (fill
    /// composited over the page backdrop; label composited over the
    /// fill's own real, visible appearance; both then lerped toward the
    /// backdrop by 50%) in `BlendSpace::SrgbDirect` — the real embedded/
    /// browser path's own space for every step, same as the light-theme
    /// test above (unaffected by round 10's native/browser split, since
    /// the browser path was already direct sRGB at every step).
    #[test]
    fn disabled_default_button_dimming_matches_the_group_opacity_formula_in_dark_theme() {
        use mikui_text::BitmapTextSystem;
        use mikui_wgpu::{
            walk_app_tree, BlendSpace, Primitive, Size, WalkOptions, WgpuRendererRegistry,
        };
        use std::collections::HashMap;

        let text_system = BitmapTextSystem::new();
        let registry = WgpuRendererRegistry::with_defaults();
        let theme = dark_theme();
        let backdrop = Color {
            a: 1.0,
            ..theme.tokens.surface
        };
        let fill = theme.tokens.button_default_idle_fill;
        let label = theme.tokens.button_default_idle_label;
        let k = 0.5_f32;

        // Direct sRGB-space blend: fg_c * fg_a + bg_c * (1 - fg_a) — the
        // same primitive `mikui_wgpu::components::blend_channel` applies
        // internally, independently re-derived here since that helper
        // isn't exported.
        let blend = |fg_c: f32, fg_a: f32, bg_c: f32| -> f32 { fg_c * fg_a + bg_c * (1.0 - fg_a) };

        let visible_fill = blend(fill.r, fill.a, backdrop.r);
        let expected_fill = blend(visible_fill, k, backdrop.r);
        let visible_label = blend(label.r, label.a, visible_fill);
        let expected_label = blend(visible_label, k, backdrop.r);

        let app = Mikui::new().child(
            Button::new("Save")
                .variant(ButtonVariant::Primary)
                .disabled(true),
        );
        let options = WalkOptions {
            viewport: Size::new(400.0, 200.0),
            theme,
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &HashMap::new(),
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::SrgbDirect,
        };
        let out = walk_app_tree(app.tree(), &registry, &options).expect("walk");

        let painted_fill = out
            .scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) => Some(q.fill),
                _ => None,
            })
            .expect("disabled Default must paint a fill");
        let painted_label = out
            .scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Text(t) => Some(t.style.color),
                _ => None,
            })
            .expect("disabled Default must paint a label");

        assert!(
            (painted_fill.r - expected_fill).abs() < 1.0 / 255.0,
            "painted fill ({:?}) must match the independently-derived group-opacity \
             target ({expected_fill})",
            painted_fill
        );
        assert!(
            (painted_label.r - expected_label).abs() < 1.0 / 255.0,
            "painted label ({:?}) must match the independently-derived group-opacity \
             target ({expected_label})",
            painted_label
        );
    }

    /// #517: `theme_for` is what `canvas_start`/`set_canvas_theme` actually
    /// call (`?theme=` query param / `postMessage` toggle) — this pins that
    /// routing itself, not just the two theme functions it dispatches to.
    #[test]
    fn theme_for_dispatches_light_by_default_and_dark_on_request() {
        assert_eq!(
            theme_for(None).tokens.primary_ring,
            light_theme().tokens.primary_ring
        );
        assert_eq!(
            theme_for(Some("light")).tokens.primary_ring,
            light_theme().tokens.primary_ring
        );
        assert_eq!(
            theme_for(Some("dark")).tokens.primary_ring,
            dark_theme().tokens.primary_ring
        );
    }

    #[test]
    fn fixture_has_one_card_and_six_buttons() {
        let app = fixture();
        let mut cards = 0;
        let mut button_count = 0;
        for node in app.tree().nodes() {
            match &node.kind {
                NodeKind::Card(_) => cards += 1,
                NodeKind::Button(_) => button_count += 1,
                _ => {}
            }
        }
        assert_eq!(cards, 1, "exactly one Card node");
        assert_eq!(button_count, 6, "card footer (2) + button row (4)");
    }

    #[test]
    fn exactly_one_button_is_disabled() {
        let app = fixture();
        let disabled_count = app
            .tree()
            .nodes()
            .filter(|node| matches!(&node.kind, NodeKind::Button(b) if b.disabled))
            .count();
        assert_eq!(disabled_count, 1, "only the 'Disabled' button is disabled");
    }

    #[test]
    fn button_row_covers_default_outline_disabled_and_focus_states() {
        let app = fixture();
        let labels: Vec<(&str, ButtonVariant, bool)> = app
            .tree()
            .nodes()
            .filter_map(|node| match &node.kind {
                NodeKind::Button(b) => Some((b.label.as_str(), b.variant, b.disabled)),
                _ => None,
            })
            .collect();
        assert!(labels.contains(&("Default", ButtonVariant::Primary, false)));
        assert!(labels.contains(&("Outline", ButtonVariant::Outline, false)));
        assert!(labels.contains(&("Disabled", ButtonVariant::Primary, true)));
        assert!(labels.contains(&("Keyboard focus", ButtonVariant::Primary, false)));
    }

    #[test]
    fn card_footer_has_an_outline_cancel_and_primary_invite_action() {
        let app = fixture();
        let labels: Vec<(&str, ButtonVariant)> = app
            .tree()
            .nodes()
            .filter_map(|node| match &node.kind {
                NodeKind::Button(b) => Some((b.label.as_str(), b.variant)),
                _ => None,
            })
            .collect();
        assert!(labels.contains(&("Cancel", ButtonVariant::Outline)));
        assert!(labels.contains(&("Invite", ButtonVariant::Primary)));
    }

    #[test]
    fn fixture_has_four_text_fields_covering_default_disabled_invalid_and_focus() {
        let app = fixture();
        let fields: Vec<(&str, &str, bool, bool)> = app
            .tree()
            .nodes()
            .filter_map(|node| match &node.kind {
                NodeKind::TextField(f) => Some((
                    f.value.as_str(),
                    f.placeholder.as_str(),
                    f.disabled,
                    f.invalid,
                )),
                _ => None,
            })
            .collect();
        assert_eq!(
            fields.len(),
            4,
            "default + disabled + invalid + focus-target text fields"
        );
        assert!(
            fields.contains(&("", "Email", false, false)),
            "default field is empty, enabled, and valid"
        );
        assert!(
            fields.contains(&("disabled@example.com", "", true, false)),
            "disabled field carries a value but is not invalid"
        );
        assert!(
            fields.contains(&("not-an-email", "Email", false, true)),
            "invalid field is enabled but flagged invalid"
        );
        assert!(
            fields.contains(&("", "Keyboard focus", false, false)),
            "focus-target field is empty, enabled, and valid"
        );
    }

    /// #431 regression: `parity-card-title`/`parity-card-description` were
    /// marker-only classes with no real typography utility tokens, so the
    /// canvas-pane walker (which resolves `font-semibold`/`text-sm`/
    /// `text-muted-foreground` via `mikui_runtime::style::StyleClass::
    /// parse`, unlike `mikui-web`'s DOM pane, which only ever needs the
    /// marker class plus its matching `mikui.css` selector) had nothing to
    /// style the title bold or the description small/muted with.
    #[test]
    fn card_title_and_description_carry_real_typography_utility_classes() {
        let app = fixture();
        let text_class = |content: &str| -> String {
            app.tree()
                .nodes()
                .find(|node| matches!(&node.kind, NodeKind::Text(t) if t.content == content))
                .map(|node| node.class.raw().to_string())
                .unwrap_or_else(|| panic!("no Text node with content {content:?}"))
        };

        let title_class = text_class("Team members");
        assert!(
            title_class.split_whitespace().any(|c| c == "font-semibold"),
            "card title must carry `font-semibold`, got {title_class:?}"
        );

        let description_class = text_class("Invite teammates to collaborate.");
        let description_tokens: Vec<&str> = description_class.split_whitespace().collect();
        assert!(
            description_tokens.contains(&"text-sm"),
            "card description must carry `text-sm`, got {description_class:?}"
        );
        assert!(
            description_tokens.contains(&"text-muted-foreground"),
            "card description must carry `text-muted-foreground`, got {description_class:?}"
        );
    }

    /// #528 regression: the title/content rows had no explicit `text-sm`,
    /// so `mikui-wgpu::walker::text_font_size_px` fell back to
    /// `TextVariant::Body`'s 16px default instead of the 14px shadcn's real
    /// `CardTitle`/`CardContent` actually render (inherited from the page's
    /// `body { font-size: 14px }`, which the canvas has no equivalent of).
    /// The title also needs `leading-none` — shadcn's real `CardTitle`
    /// carries that one explicitly (not via inheritance) — or the canvas's
    /// generic line-height ratio grows the title row and shifts the
    /// description/footer below it down relative to shadcn's layout even
    /// once the font-size itself matches (see `walker.rs`'s
    /// `leading_none_class_resolves_line_height_to_exactly_the_font_size`
    /// for the line-height-specific coverage this fixture-level test can't
    /// reach, since it never runs the wgpu walker).
    #[test]
    fn card_title_and_content_carry_the_small_text_size_utility_class() {
        let app = fixture();
        let text_class = |content: &str| -> String {
            app.tree()
                .nodes()
                .find(|node| matches!(&node.kind, NodeKind::Text(t) if t.content == content))
                .map(|node| node.class.raw().to_string())
                .unwrap_or_else(|| panic!("no Text node with content {content:?}"))
        };

        let title_class = text_class("Team members");
        let title_tokens: Vec<&str> = title_class.split_whitespace().collect();
        assert!(
            title_tokens.contains(&"text-sm"),
            "card title must carry `text-sm`, got {title_class:?}"
        );
        assert!(
            title_tokens.contains(&"leading-none"),
            "card title must carry `leading-none`, got {title_class:?}"
        );

        let content_class = text_class("3 members · 2 pending invites");
        assert!(
            content_class.split_whitespace().any(|c| c == "text-sm"),
            "card content must carry `text-sm`, got {content_class:?}"
        );
    }

    /// #431 audit: `parity-scroll-item` had the same marker-only-class gap
    /// as the card title/description above.
    #[test]
    fn scroll_item_text_carries_the_small_text_size_utility_class() {
        let app = fixture();
        let item_class = app
            .tree()
            .nodes()
            .find(|node| matches!(&node.kind, NodeKind::Text(t) if t.content == "Item 01"))
            .map(|node| node.class.raw().to_string())
            .expect("no Text node for 'Item 01'");
        assert!(
            item_class.split_whitespace().any(|c| c == "text-sm"),
            "scroll item text must carry `text-sm`, got {item_class:?}"
        );
    }

    #[test]
    fn fixture_has_one_scroll_area_with_ten_rows() {
        let app = fixture();
        let scroll_areas = app
            .tree()
            .nodes()
            .filter(|node| matches!(&node.kind, NodeKind::ScrollArea(_)))
            .count();
        assert_eq!(scroll_areas, 1, "exactly one ScrollArea node");

        let rows = app
            .tree()
            .nodes()
            .filter(|node| node.class.raw().contains("parity-scroll-item"))
            .count();
        assert_eq!(rows, 10, "ten rows, taller than the bounded box");
    }

    /// #374 host-side (no browser/WebGPU needed) regression coverage for
    /// the canvas-pane layout fix, the real-font fix, and the `shrink-0`
    /// fix (review round 2): walks the exact same `fixture()` shape
    /// `canvas_demo::canvas_start` mounts through `mikui-wgpu`'s real
    /// walker, with a `CompositeTextSystem` + registered face standing in
    /// for what that module builds in the browser — Lato as of #381, so
    /// this harness measures against the same font metrics the real pane
    /// now paints with.
    /// `webgpu-smoke.mjs` covers the actual WebGPU-canvas runtime end to
    /// end (and is what caught the stale pointer-test coordinates this same
    /// layout fix shifted — see its own `?testInput=1` case), but it can't
    /// assert on any of the specifics below: a WebGPU canvas's pixels
    /// aren't reliably readable from outside the page (see that file's own
    /// notes), so there's no way to check "are the footer buttons actually
    /// side by side" or "did this come out as a real glyph, not a bitmap
    /// one" from there.
    #[test]
    fn canvas_walker_lays_out_the_footer_buttons_side_by_side_with_a_bounded_scroll_area() {
        use mikui_text::{CompositeTextSystem, FontId};
        use mikui_vector2d::{SlugBlobCache, SlugConfig};
        use mikui_wgpu::{
            rect_contains, walk_app_tree, NodeLayout, Point, Primitive, Rect, Size, WalkOptions,
            WalkOutput, WgpuRendererRegistry, WgpuTheme,
        };
        use std::collections::HashMap;

        // Lato (Google Fonts, SIL Open Font License 1.1) — the same
        // real SFNT face `canvas_demo::canvas_start` registers (#381);
        // test-only here, never bundled into this crate's shipped
        // (non-test) code outside the `canvas_demo` module's own copy.
        const LATO: &[u8] =
            include_bytes!("../../../crates/text/tests/fixtures/lato/Lato-Regular.ttf");
        // #434: the bold/medium counterparts `canvas_demo::canvas_start`
        // also registers now.
        const LATO_BOLD: &[u8] =
            include_bytes!("../../../crates/text/tests/fixtures/lato/Lato-Bold.ttf");
        const LATO_MEDIUM: &[u8] =
            include_bytes!("../../../crates/text/tests/fixtures/lato/Lato-Medium.ttf");

        let mut text_system = CompositeTextSystem::new();
        let font_id = text_system
            .register_sfnt_face(std::sync::Arc::from(LATO.to_vec().into_boxed_slice()), 0)
            .expect("Lato registers");
        let bold_font_id = text_system
            .register_sfnt_face(
                std::sync::Arc::from(LATO_BOLD.to_vec().into_boxed_slice()),
                0,
            )
            .expect("Lato-Bold registers");
        let medium_font_id = text_system
            .register_sfnt_face(
                std::sync::Arc::from(LATO_MEDIUM.to_vec().into_boxed_slice()),
                0,
            )
            .expect("Lato-Medium registers");

        // Helper: a fresh `fixture()`, walked at `viewport_height` with
        // `scroll_offsets` (empty for an unscrolled walk).
        fn walk_at(
            text_system: &CompositeTextSystem,
            font_id: FontId,
            bold_font_id: FontId,
            medium_font_id: FontId,
            viewport_height: f32,
            scroll_offsets: &HashMap<NodeId, f32>,
        ) -> (Mikui, WalkOutput) {
            let app = fixture();
            let registry = WgpuRendererRegistry::with_defaults();
            let options = WalkOptions {
                viewport: Size::new(1265.0, viewport_height),
                theme: WgpuTheme::default(),
                text_system,
                slug_font_id: Some(font_id),
                slug_font_id_bold: Some(bold_font_id),
                slug_font_id_medium: Some(medium_font_id),
                caret_visible: true,
                focus_ring_fade_delta: 1.0,
                scroll_offsets,
                hovered_node: None,
                armed_node: None,
                focused_node: None,
                root_backdrop: None,
                blend_space: mikui_wgpu::BlendSpace::SrgbDirect,
            };
            let output = walk_app_tree(app.tree(), &registry, &options).expect("walk (walk_at)");
            (app, output)
        }

        // Helper: this fixture's one and only `ScrollArea`.
        fn scroll_rect(app: &Mikui, output: &WalkOutput) -> (NodeId, Rect, f32) {
            let (node, rect) = output
                .layouts
                .iter()
                .find_map(|NodeLayout { node, rect }| {
                    let n = app.tree().get(*node)?;
                    matches!(n.kind, NodeKind::ScrollArea(_)).then_some((*node, *rect))
                })
                .expect("scroll area has a layout rect");
            let content_len = output
                .scroll_content_lens
                .get(&node)
                .copied()
                .expect("scroll area has a content length entry");
            (node, rect, content_len)
        }

        // #374 review round 2 regression: card + button row + input row
        // above the `ScrollArea` in this column (now with real `py-*`/
        // `px-*`/`mt-*` spacing pixel-matched to `mikui.css`) have no
        // shrink floor (`layout_container`'s doc: a plain `View`/`Card`
        // child's floor is its own natural height) — only a `ScrollArea`
        // shrinks toward zero to absorb a shortfall (#328, CSS's
        // `min-height: auto` for a scroll container). Without `shrink-0`
        // (`scroll_area()`'s own class), a canvas shorter than this
        // column's full natural height (empirically ~424px for everything
        // above the `ScrollArea`, before it even starts) squeezed the
        // explicit-`h-48` `ScrollArea` to a literal *zero*-height rect —
        // not just unreachable, a degenerate size other code (scrollbar
        // geometry, hit-testing) doesn't expect either. 413px (this
        // fixture's own `webgpu-smoke.mjs`'s *original* `--window-size=
        // 1280,500`) is comfortably inside that squeeze: this asserts the
        // `ScrollArea` still reports its full, non-degenerate explicit
        // height there, never a collapsed one — `shrink-0`'s whole point.
        //
        // This 413px viewport is also exactly the transient, too-short
        // state `CanvasApp::rebuild_and_render` (#374 review round 5) sees
        // on the very first layout pass, before it grows the `<canvas>`
        // element to this fixture's natural content height, via
        // `mikui_wgpu::natural_content_height` (shared between that method
        // and this test, so this coverage guards the real code path, not
        // a copy of it) — the sanity assertion below confirms that growth
        // is actually necessary here (the natural content height really
        // does exceed this viewport), not a no-op.
        {
            let (app, output) = walk_at(
                &text_system,
                font_id,
                bold_font_id,
                medium_font_id,
                413.0,
                &HashMap::new(),
            );
            let (_, too_short_rect, _) = scroll_rect(&app, &output);
            assert!(
                (too_short_rect.size.height - 192.0).abs() < 0.5,
                "`shrink-0` must keep the ScrollArea at its full explicit \
                 h-48 (192px) even when the column above it alone exceeds \
                 the viewport — got {too_short_rect:?} (a collapsed/\
                 degenerate height here is the #374 review round 2 \
                 regression)"
            );
            let natural_height = mikui_wgpu::natural_content_height(app.tree(), &output.layouts);
            assert!(
                natural_height > 413.0 + 0.5,
                "sanity: this fixture's natural content height ({natural_height}) \
                 must actually exceed a 413px viewport, or `CanvasApp::\
                 rebuild_and_render`'s grow-the-canvas fix (#374 review \
                 round 5) has nothing to prove itself against"
            );
            // The ScrollArea is this fixture's bottommost top-level
            // sibling, and nothing clips *it* — so the correct natural
            // content height is exactly its own box's bottom edge plus
            // `canvas_root()`'s own #483 `p-6` bottom padding (24px), not
            // anything past *that*. A natural height noticeably taller
            // than this (as opposed to merely "> 413") is exactly the
            // symptom of accidentally counting the ScrollArea's own
            // unclamped children instead of stopping at its clipped box.
            const PAGE_MARGIN_PX: f32 = 24.0;
            let scroll_area_bottom =
                too_short_rect.origin.y + too_short_rect.size.height + PAGE_MARGIN_PX;
            assert!(
                (natural_height - scroll_area_bottom).abs() < 0.5,
                "natural content height ({natural_height}) must equal the \
                 ScrollArea's own box's bottom edge plus the #483 page \
                 margin ({scroll_area_bottom}), not reach past it into its \
                 clipped, independently-scrollable children"
            );
        }

        // 1265x603 (`--window-size=1280,690`) is the shortest *viewport*
        // this pure-Rust walk (no DOM, no `CanvasApp::rebuild_and_render`
        // grow-the-canvas step) can hand `compute_layout` and still have
        // the `ScrollArea`'s own origin fall inside it, confirmed
        // empirically — this fixture's real geometric floor now that it's
        // correctly styled (the DOM reference pane needs comparably as
        // much space before reaching its own `.scroll-area` — verified via
        // a manual screenshot at the same window size), not a workaround
        // for the round 2 regression above. In the real browser this same
        // 690px window's canvas still grows a little further, from 603px
        // to this fixture's ~616px natural height (#374 review round 5) —
        // `webgpu-smoke.mjs`'s own `?testWheel=…` check computes its
        // dispatch point from the canvas's own rect height at dispatch
        // time (post-growth), so it still lands inside the box either
        // way; that small extra growth doesn't change what it's asserting.
        {
            let (app, output) = walk_at(
                &text_system,
                font_id,
                bold_font_id,
                medium_font_id,
                603.0,
                &HashMap::new(),
            );
            let (node, rect, content_len) = scroll_rect(&app, &output);
            assert!(
                rect.size.height > 0.0,
                "the ScrollArea must be reachable (nonzero height) at the \
                 webgpu-smoke.mjs wheel-test canvas size, got {rect:?}"
            );
            assert!(
                content_len > rect.size.height,
                "ten rows must still overflow this box (box height={}, \
                 content length={content_len})",
                rect.size.height,
            );
            // Pins `webgpu-smoke.mjs`'s own `const x = rect.left + 100, y =
            // rect.top + rect.height - 50` wheel-dispatch point (at this
            // same 1265x603 canvas) to actually land inside the box.
            let click = Point {
                x: 100.0,
                y: 603.0 - 50.0,
            };
            assert!(
                rect_contains(rect, click),
                "webgpu-smoke.mjs's hardcoded wheel-dispatch point \
                 {click:?} must land inside the ScrollArea's rect {rect:?} \
                 (node {node:?})"
            );
        }

        // 1265x713: the exact logical canvas size `webgpu-smoke.mjs`'s
        // default `--window-size=1280,800` headless Chrome run reports for
        // this fixture — keeps this test's numbers checkable against a real
        // browser run rather than an arbitrary viewport.
        let (app, output) = walk_at(
            &text_system,
            font_id,
            bold_font_id,
            medium_font_id,
            713.0,
            &HashMap::new(),
        );

        let rect_for_button = |label: &str| -> Rect {
            output
                .layouts
                .iter()
                .find_map(|NodeLayout { node, rect }| {
                    match app.tree().get(*node).map(|n| &n.kind) {
                        Some(NodeKind::Button(b)) if b.label == label => Some(*rect),
                        _ => None,
                    }
                })
                .unwrap_or_else(|| panic!("no layout rect for button {label:?}"))
        };

        // Card footer: Cancel/Invite must sit on one row, Invite to the
        // right — not stacked full-width top to bottom (#374 root cause #1).
        let cancel = rect_for_button("Cancel");
        let invite = rect_for_button("Invite");
        assert!(
            (cancel.origin.y - invite.origin.y).abs() < 0.5,
            "card footer's Cancel/Invite buttons must share a row \
             (cancel={cancel:?}, invite={invite:?})"
        );
        assert!(
            invite.origin.x > cancel.origin.x,
            "Invite must sit to the right of Cancel, matching source order \
             (cancel={cancel:?}, invite={invite:?})"
        );
        // Pins `webgpu-smoke.mjs`/`webgpu.html`'s own hardcoded
        // `?testInput=1` click point (clientX/Y 30,134 relative to the
        // canvas, at this same 1265x713 logical size) to actually land
        // inside Cancel — that smoke test isn't wired into CI yet (see
        // README.md's follow-ups), so nothing else catches this fixture's
        // layout drifting out from under its hand-picked coordinates. If
        // this assertion ever fails, update both: the point here (to
        // whatever Cancel's new rect calls for) and the matching constant
        // in `webgpu.html`.
        const SMOKE_TEST_CLICK: Point = Point { x: 64.0, y: 179.0 };
        assert!(
            rect_contains(cancel, SMOKE_TEST_CLICK),
            "webgpu-smoke.mjs's hardcoded ?testInput=1 click point {SMOKE_TEST_CLICK:?} \
             must land inside the Cancel button's rect {cancel:?} — update both \
             this constant and webgpu.html's matching `x`/`y` if the layout moved it"
        );

        // Standalone button row: all four buttons on one row.
        let default_btn = rect_for_button("Default");
        for (name, rect) in [
            ("Outline", rect_for_button("Outline")),
            ("Disabled", rect_for_button("Disabled")),
            ("Keyboard focus", rect_for_button("Keyboard focus")),
        ] {
            assert!(
                (rect.origin.y - default_btn.origin.y).abs() < 0.5,
                "every button-row button must share 'Default''s row — \
                 {name} did not (default={default_btn:?}, {name}={rect:?})"
            );
        }

        // Scroll area: bounded to `h-48` (192px), not auto-sized to its
        // ten-row content (#374 root cause #1's "no clipped/bounded scroll
        // area").
        let (_, scroll_area_rect, content_len) = scroll_rect(&app, &output);
        assert!(
            (scroll_area_rect.size.height - 192.0).abs() < 0.5,
            "scroll area must be bounded to h-48 (192px), got {scroll_area_rect:?}"
        );
        // Bounded to `w-80` (320px) too, matching the DOM pane's `width:
        // 20rem` — not stretched to the column's full width (#414: without
        // its own width, the default stretch cross-alignment grew this box
        // — and the scrollbar track `render_scroll_area` paints at its
        // right edge — to the whole canvas instead).
        assert!(
            (scroll_area_rect.size.width - 320.0).abs() < 0.5,
            "scroll area must be bounded to w-80 (320px), got {scroll_area_rect:?}"
        );
        // The box must actually have somewhere to scroll *to* — a box
        // whose content fits inside it isn't meaningfully "bounded", it's
        // just the auto-sized case with an incidentally-matching height.
        // 1.5x the box height keeps this from passing on a near-miss (#335
        // `WalkOutput::scroll_content_lens` is the same value
        // `render_scroll_area`'s scrollbar chrome sizes itself from).
        assert!(
            content_len >= scroll_area_rect.size.height * 1.5,
            "ten rows must overflow the bounded box by a comfortable \
             margin, not just barely — box height={}, content length={content_len}",
            scroll_area_rect.size.height,
        );
        // #505 review round 1 fix: each row's own spec is
        // `.parity-scroll-item`'s `py-2 px-3` (0.5rem = 8px top/bottom
        // padding) around 14px content with *no* explicit line-height of
        // its own — it inherits `tokens.css`'s `body { font-size: 14px;
        // line-height: 1.5 }` baseline (a unitless ratio CSS recomputes
        // per descendant, landing at `14.0 * 1.5 = 21.0`), not shadcn's
        // Tailwind `text-sm` recipe's `20.0` (`--text-sm--line-height:
        // calc(1.25 / 0.875)`, which only governs `WgpuTheme::
        // input_text_style_for_width`'s own distinct `.text-field.parity-
        // input` rule) nor the flat `font_size * 1.25` catch-all's `17.5`.
        // A row's own box also carries its `border-b` hairline as *extra*
        // height (CSS always grows an auto-height box by its border
        // thickness — `text_border_insets_px`), so 9 of these 10 rows
        // (every one but the last, which has no `border-b`) are taller
        // than a plain `21.0 + 8.0 * 2.0 = 37.0`: `37.0 + 1.0 = 38.0`.
        // content_len is 9 bordered rows + 1 unbordered one back to back:
        // `9.0 * 38.0 + 37.0 = 379.0` — matching the reference's own
        // measured total for this exact row count, not just a per-row
        // formula checked in isolation. #505's own regression (both round
        // 1's first attempt and the original bug) landed short of this:
        // the original bug's flat 33.5px/row (17.5 + 16, no border
        // contribution) totalled 335px; round 1's `20.0`-ratio fix without
        // the border contribution totalled 360px.
        const EXPECTED_CONTENT_LEN_PX: f32 = 379.0;
        assert!(
            (content_len - EXPECTED_CONTENT_LEN_PX).abs() < 0.5,
            "row pitch must match the fixture's own spec (9 × 38px \
             bordered rows + 1 × 37px unbordered last row = \
             {EXPECTED_CONTENT_LEN_PX}px total), got {content_len}px"
        );

        // Font (#374 root cause #2): every button label must survive as a
        // real Slug glyph once a font is registered, mirroring
        // `crates/wgpu/src/walker.rs`'s own #311 guard — a fallback to
        // bitmap here would mean `slug_font_id` is being ignored somewhere
        // in the canvas path, exactly the bug this issue reports.
        // #434: the Card title (`font-semibold` added to `card()`'s class
        // string above) must resolve to the bold weight by the time
        // `render_text` builds its `Text` primitive — the structural gap
        // this issue reports is exactly a Card title whose resolved
        // `font_semibold` never reached the primitive the renderer actually
        // draws.
        let card_title_weight = output
            .scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Text(t) if t.content == "Team members" => Some(t.style.weight),
                _ => None,
            })
            .expect("the Card title's Text primitive must be present");
        assert_eq!(
            card_title_weight,
            mikui_wgpu::FontWeight::Bold,
            "the Card title's `font-semibold` class must resolve to \
             FontWeight::Bold on its Text primitive"
        );

        // #434: the footer's "Cancel"/"Invite" button labels must resolve
        // to the themed Medium weight — shadcn renders Button labels at
        // `font-weight: 500` unconditionally, not via a class the walker
        // reads from the node.
        let cancel_button_weight = output
            .scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Text(t) if t.content == "Cancel" => Some(t.style.weight),
                _ => None,
            })
            .expect("the Cancel button's Text primitive must be present");
        assert_eq!(
            cancel_button_weight,
            mikui_wgpu::FontWeight::Medium,
            "a themed Button's label must resolve to FontWeight::Medium"
        );

        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let expanded = mikui_wgpu::slug_text::expand_slug_text(
            &output.scene.primitives,
            Some(font_id),
            Some(bold_font_id),
            Some(medium_font_id),
            &text_system,
            &mut cache,
        );
        let slug_glyphs = expanded
            .iter()
            .filter(|p| matches!(p, Primitive::SlugGlyph(_)))
            .count();
        assert!(
            slug_glyphs > 0,
            "expand_slug_text must produce at least one real Slug glyph \
             once a font is registered"
        );
        // Blank/whitespace-only `Text` primitives (an empty `TextField`
        // value, a caret placeholder, …) legitimately have no Slug run to
        // expand into and pass through unchanged — only a leftover
        // non-blank one would mean `slug_font_id` silently got ignored for
        // real fixture content.
        let leftover_non_blank_text: Vec<&str> = expanded
            .iter()
            .filter_map(|p| match p {
                Primitive::Text(t) if !t.content.trim().is_empty() => Some(t.content.as_str()),
                _ => None,
            })
            .collect();
        assert!(
            leftover_non_blank_text.is_empty(),
            "every non-blank Text primitive should have expanded into Slug/ \
             bitmap-fallback glyphs, not stayed raw Text — a leftover one \
             here means `slug_font_id` was silently ignored for: \
             {leftover_non_blank_text:?}"
        );
    }

    /// #414 regression: the canvas pane's `ScrollArea` previously had no
    /// cross-axis width of its own, so the pre-existing default stretch
    /// alignment grew it (and the scrollbar track painted at its right
    /// edge) to the *column's* full width — the whole canvas — instead of
    /// the DOM pane's 320px (`w-80`/`20rem`) box. Walks the real fixture at
    /// the issue's own reported canvas size (1265x1113) and checks the
    /// scrollbar track `render_scroll_area` actually painted, not just the
    /// geometry function in isolation — a real before/after screenshot
    /// (headless Chrome's `--screenshot`, not `canvas.toDataURL()`, which
    /// this fixture's own history already found unreliable here) separately
    /// confirms the same move visually, in
    /// `screenshots/webgpu-scroll-area-414-{before,after}.png`.
    #[test]
    fn scroll_area_box_and_scrollbar_track_are_320px_wide_not_full_canvas_width() {
        use mikui_text::CompositeTextSystem;
        use mikui_wgpu::{
            walk_app_tree, BlendSpace, NodeLayout, Primitive, Size, WalkOptions,
            WgpuRendererRegistry, WgpuTheme,
        };
        use std::collections::HashMap;

        const ABEL: &[u8] =
            include_bytes!("../../../crates/text/tests/fixtures/abel/Abel-Regular.ttf");
        let mut text_system = CompositeTextSystem::new();
        let font_id = text_system
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .expect("Abel registers");

        let app = fixture();
        let registry = WgpuRendererRegistry::with_defaults();
        let scroll_offsets: HashMap<NodeId, f32> = HashMap::new();
        let options = WalkOptions {
            viewport: Size::new(1265.0, 1113.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: Some(font_id),
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &scroll_offsets,
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::SrgbDirect,
        };
        let output = walk_app_tree(app.tree(), &registry, &options).expect("walk");

        let scroll_rect = output
            .layouts
            .iter()
            .find_map(|NodeLayout { node, rect }| {
                let n = app.tree().get(*node)?;
                matches!(n.kind, NodeKind::ScrollArea(_)).then_some(*rect)
            })
            .expect("scroll area rect");
        assert!(
            (scroll_rect.size.width - 320.0).abs() < 0.5,
            "ScrollArea box must be bounded to w-80 (320px), matching the \
             DOM pane's `width: 20rem`, not stretched to the column's full \
             width — got {scroll_rect:?}"
        );

        // `render_scroll_area` paints the track as an 8px-wide
        // (`SCROLLBAR_TRACK_WIDTH_PX`, crate-private) Quad at the box's own
        // right edge — found by its width rather than imported, since that
        // constant isn't part of this crate's public API.
        const SCROLLBAR_TRACK_WIDTH_PX: f32 = 8.0;
        let track = output
            .scene
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Quad(q)
                    if (q.rect.size.width - SCROLLBAR_TRACK_WIDTH_PX).abs() < 0.01 =>
                {
                    Some(q.rect)
                }
                _ => None,
            })
            .next()
            .expect("scrollbar track quad painted");
        // #513 review round 8: the track is now derived from the
        // border-inset content viewport (`ScrollAreaViewport`), not the
        // outer box directly, so its right edge sits one border width in
        // from the box's own — not flush with it.
        let hairline = WgpuTheme::default().tokens.spacing.stroke_width_hairline;
        let track_right_edge = track.origin.x + track.size.width;
        let box_right_edge = scroll_rect.origin.x + scroll_rect.size.width - hairline;
        assert!(
            (track_right_edge - box_right_edge).abs() < 0.5,
            "scrollbar track must sit at the ScrollArea box's own \
             border-inset right edge ({box_right_edge}), not the full \
             canvas's — got track {track:?}"
        );
    }
}
