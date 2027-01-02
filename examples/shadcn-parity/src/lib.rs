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
//!
//! `menu_triggers()` (#271) is the one exception to "every row here is a
//! live, pixel-compared `NodeKind`" — see its own doc comment for why
//! `Dropdown`/`Select`/`Combobox` are decorative-only here.
#[cfg(any(test, all(target_arch = "wasm32", feature = "webgpu-canvas")))]
mod checkbox_paint;

#[cfg(any(test, target_arch = "wasm32"))]
mod viewer;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_accordion;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_alert;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_alert_dialog;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_aspect_ratio;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_attachment;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_avatar;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_badge;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_badge_specimens;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_breadcrumb;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_browser_widths;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_bubble;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_button;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_button_examples;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_button_specimens;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_calendar;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_card;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_card_specimens;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_carousel;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_chart;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_checkbox;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_code_block;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_collapsible;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_combobox;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_command;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_context_menu;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_data_table;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_date_picker;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_dialog;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_direction;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_drawer;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_dropdown_menu;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_empty;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_empty_icons;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_field;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_hover_card;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_icons;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_input;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_input_group;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_input_otp;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_item;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_kbd;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_label;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_marker;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_marker_icons;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_menubar;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_menubar_icons;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_message;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_message_scroller;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_native_select;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_navigation_menu;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_pagination;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_popover;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_progress;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_questionnaire;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_radio_group;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_resizable;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_rows;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_rtl;
#[cfg(all(test, not(target_arch = "wasm32"), feature = "webgpu-canvas"))]
mod viewer_script_labels_tests;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_scroll_area;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_scroll_area_specimens;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_select;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_select_specimens;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_separator;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_separator_specimens;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_sheet;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_sidebar;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_skeleton;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_slider;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_slider_specimens;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_spinner;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_spinner_specimens;
#[cfg(test)]
mod viewer_stand_ins;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_switch;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_switch_specimens;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_table;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_table_specimens;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_tabs;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_tabs_specimens;
#[cfg(target_arch = "wasm32")]
mod viewer_text_input;
// The canvas focus check.
#[cfg(target_arch = "wasm32")]
mod viewer_canvas_focus;
#[cfg(any(test, target_arch = "wasm32"))]
mod viewer_toast;

// The grouped showcases share the recipe without linking their mutually
// exclusive backend features into this fixture.
#[cfg(feature = "native-screenshot")]
#[path = "../../showcase-common/src/progress.rs"]
mod progress_recipe;

#[cfg(feature = "native-screenshot")]
pub fn progress(_harness: bool) -> View {
    progress_recipe::rows(false)
}

mod button_group;

/// Native catalogue preview, kept outside the measured parity fixture.
pub fn button_groups(_harness: bool) -> mikui_core::components::View {
    button_group::preview(|name| println!("Button Group: {name}"))
}

#[cfg(any(test, target_arch = "wasm32", feature = "native-screenshot"))]
use mikui_core::prelude::*;

/// #590: this directory's shadcn/ui browser oracle (`compare-computed-
/// styles.mjs`'s `--export`, committed at `oracle/web-report.json`) and
/// `mikui-graphics`'s `conformance_snapshot` (#577) extraction primitive,
/// diffed and checked through the shared `mikui_conformance` harness
/// (#591) — see that module's own doc comment for what it covers.
#[cfg(test)]
mod conformance;

/// #587: drops every `parity-*` token from `classes` unless `harness` is
/// set — the single place that decides whether a node carries the
/// fixture-only comparison hooks `shadcn.html`'s own CSS pairs against
/// (see `canvas_root()`'s own doc comment for which consumers need
/// `harness: true`). The non-`parity-*` tokens in `classes` (the real
/// `mikui-layout` utility classes `mikui-graphics`'s canvas-pane walker lays
/// out against) survive either way — only the marker-only tokens are
/// conditional.
#[cfg(any(test, target_arch = "wasm32", feature = "native-screenshot"))]
fn harness_class(classes: &str, harness: bool) -> String {
    if harness {
        return classes.to_string();
    }
    classes
        .split_whitespace()
        .filter(|token| !token.starts_with("parity-"))
        .collect::<Vec<_>>()
        .join(" ")
}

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
// inert there — only `mikui-graphics`'s canvas-pane walker (`crates/graphics/src/
// walker.rs`, driven by `mikui_runtime::style::StyleClass::parse`) actually
// lays out against them. Without these, the canvas pane block-stacks every
// node top to bottom in raw tree order regardless of what the semantic
// class *means* on the DOM/CSS side — mikui-graphics has no stylesheet concept.
pub fn card(harness: bool) -> Card {
    Card::new()
        // `py-6` = `mikui.css`'s `padding-block: 1.5rem` (top/bottom only —
        // the card's own left/right inset comes from each child row's own
        // `px-6` below, matching `padding-inline` on those same rows, not
        // the card itself).
        // `max-w-96` = 384px = `mikui.css`'s `.card.parity-card { max-width:
        // 24rem }` (#380 — mikui-runtime/mikui-layout had no `max-w-*` scale
        // beyond the single `max-w-4xl` literal until now).
        .class(harness_class(
            "parity-card flex flex-col gap-6 py-6 max-w-96",
            harness,
        ))
        .child(
            // `px-6` = that same file's `.parity-card-header`'s
            // `padding-inline: 1.5rem`.
            View::new()
                .class(harness_class(
                    "parity-card-header flex flex-col gap-2 px-6",
                    harness,
                ))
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
                // on. `leading-none` (shadcn's real CardTitle carries it
                // explicitly) is added too, so the title's line is its
                // font size.
                .child(Text::new("Team members").class(harness_class(
                    "parity-card-title font-semibold text-sm leading-none",
                    harness,
                )))
                .child(
                    Text::new("Invite teammates to collaborate.").class(harness_class(
                        "parity-card-description text-sm text-muted-foreground",
                        harness,
                    )),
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
        .child(
            Text::new("3 members · 2 pending invites").class(harness_class(
                "parity-card-content px-6 text-sm leading-normal",
                harness,
            )),
        )
        .child(
            // `px-6` = `.parity-card-footer`'s `padding-inline: 1.5rem`.
            View::new()
                .class(harness_class(
                    "parity-card-footer flex items-center gap-2 px-6",
                    harness,
                ))
                .child(
                    Button::new("Cancel")
                        .variant(ButtonVariant::Outline)
                        .class(harness_class("parity-btn", harness)),
                )
                .child(
                    Button::new("Invite")
                        .variant(ButtonVariant::Primary)
                        .class(harness_class("parity-btn", harness)),
                ),
        )
}

/// Button row covering the four states #278 asks for: default, outline,
/// disabled, and a fourth button both `mikui.html` and `shadcn.html` give
/// programmatic keyboard focus on load so every screenshot already shows
/// the `:focus-visible` ring (see README.md's screenshot workflow).
/// The fourth button is also the first WebGPU Tab stop and reports its
/// activation count in the browser fixture's status.
#[cfg(any(test, target_arch = "wasm32", feature = "native-screenshot"))]
pub fn buttons(harness: bool) -> View {
    // `mt-6` = `mikui.css`'s `.parity-button-row { margin-top: 1.5rem }` —
    // read off this node's own style regardless of container kind (see
    // `crates/layout/src/flex.rs`'s column-children margin handling), so
    // it applies to this top-level sibling the same as any nested one.
    View::new()
        .class(harness_class(
            "parity-button-row flex flex-wrap gap-3 mt-6",
            harness,
        ))
        .child(
            Button::new("Default")
                .variant(ButtonVariant::Primary)
                .class(harness_class("parity-btn", harness)),
        )
        .child(
            Button::new("Outline")
                .variant(ButtonVariant::Outline)
                .class(harness_class("parity-btn", harness)),
        )
        .child(
            Button::new("Disabled")
                .variant(ButtonVariant::Primary)
                .disabled(true)
                .class(harness_class("parity-btn", harness)),
        )
        .child(
            Button::new("Keyboard focus")
                .variant(ButtonVariant::Primary)
                .on_press(|| {
                    #[cfg(target_arch = "wasm32")]
                    if let Some(result) = web_sys::window()
                        .and_then(|window| window.document())
                        .and_then(|document| document.get_element_by_id("result"))
                    {
                        let count = result
                            .get_attribute("data-button-activations")
                            .and_then(|value| value.parse::<u32>().ok())
                            .unwrap_or(0)
                            + 1;
                        let _ = result.set_attribute("data-button-activations", &count.to_string());
                        result
                            .set_text_content(Some(&format!("Keyboard focus activated ({count})")));
                    }
                })
                .class(harness_class("parity-btn parity-btn-focus-target", harness)),
        )
}

/// Input row: the default/disabled/invalid matrix `examples/showcase-common`
/// already exercises for `TextField`, plus a fourth field both `mikui.html`
/// and `shadcn.html` give programmatic keyboard focus when loaded with
/// `?focus=input` — the #353 "focused" state, mirroring exactly how the
/// button row's fourth button already covers `?focus=button` (the default,
/// see `buttons()` above and README.md's screenshot workflow).
#[cfg(any(test, target_arch = "wasm32", feature = "native-screenshot"))]
pub fn inputs(harness: bool) -> View {
    // `mt-6` = `mikui.css`'s `.parity-input-row { margin-top: 1.5rem }`.
    // `max-w-80` = 320px = that same rule's `max-width: 20rem` (#380).
    View::new()
        .class(harness_class(
            "parity-input-row flex flex-col gap-3 mt-6 max-w-80",
            harness,
        ))
        .child(
            TextField::new("")
                .placeholder("Email")
                .class(harness_class("parity-input parity-input-default", harness)),
        )
        .child(
            TextField::new("disabled@example.com")
                .disabled(true)
                .class(harness_class("parity-input parity-input-disabled", harness)),
        )
        .child(
            TextField::new("not-an-email")
                .placeholder("Email")
                .invalid(true)
                .class(harness_class("parity-input parity-input-invalid", harness)),
        )
        .child(
            TextField::new("")
                .placeholder("Keyboard focus")
                .class(harness_class(
                    "parity-input parity-input-focus-target",
                    harness,
                )),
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
pub fn scroll_area(harness: bool) -> ScrollArea {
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
    let mut area = ScrollArea::new().class(harness_class(
        "parity-scroll h-48 w-80 mt-6 flex flex-col shrink-0",
        harness,
    ));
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
            "parity-scroll-item text-sm leading-normal py-2 px-3 border-b"
        } else {
            "parity-scroll-item text-sm leading-normal py-2 px-3"
        };
        area = area.child(Text::new(format!("Item {n:02}")).class(harness_class(class, harness)));
    }
    area
}

/// Badge row (#580): all six variants the pinned `badge.tsx`
/// (`shadcn-ui/ui@0e5b2e6…`, `apps/v4/registry/new-york-v4/ui/badge.tsx`)
/// defines — `default`/`secondary`/`destructive`/`outline`/`ghost`/`link` —
/// in that file's own declaration order. That pinned revision carries no
/// size variant at all (no `size` prop, no `cva` `size` axis), unlike
/// `mikui_core::components::BadgeSize`'s own `Default`/`Sm`; every badge
/// below stays at `BadgeSize::default()` so this row has a real pinned-file
/// counterpart for every state it shows, rather than inventing a "small
/// badge" demo state the reference page has no equivalent for.
///
/// Labels are short, generic status words rather than the variant names
/// themselves (unlike `buttons()`'s "Default"/"Outline") — a style choice,
/// not a workaround: `"badge"`'s `NodeKind::Custom` wgpu renderer used to
/// reserve a fixed 80px box regardless of label length, which both
/// under-sized a short label's pill and overran a long one ("Destructive",
/// "Secondary") into the renderer's ellipsis-truncation fallback. #654
/// fixed that — `measure_custom`'s `"badge"` arm
/// (`crates/graphics/src/walker.rs`) now reserves each badge's own real-glyph-
/// measured content box, same shape as `"toggle"`'s own label sizing — see
/// `measure_custom_sizes_a_badge_to_its_own_real_label_width` there, and
/// this crate's own `badges_row_fits_on_one_line_narrower_than_the_old_
/// fixed_width_total` end-to-end regression below.
#[cfg(any(test, target_arch = "wasm32", feature = "native-screenshot"))]
pub fn badges(harness: bool) -> View {
    // `mt-6` = `mikui.css`'s `.parity-badge-row { margin-top: 1.5rem }`.
    View::new()
        .class(harness_class(
            "parity-badge-row flex flex-wrap gap-2 mt-6",
            harness,
        ))
        .child(
            Badge::new("New")
                .variant(BadgeVariant::Default)
                .class(harness_class("parity-badge", harness)),
        )
        .child(
            Badge::new("Beta")
                .variant(BadgeVariant::Secondary)
                .class(harness_class("parity-badge", harness)),
        )
        .child(
            Badge::new("Error")
                .variant(BadgeVariant::Destructive)
                .class(harness_class("parity-badge", harness)),
        )
        .child(
            Badge::new("Draft")
                .variant(BadgeVariant::Outline)
                .class(harness_class("parity-badge", harness)),
        )
        .child(
            Badge::new("Muted")
                .variant(BadgeVariant::Ghost)
                .class(harness_class("parity-badge", harness)),
        )
        .child(
            Badge::new("Link")
                .variant(BadgeVariant::Link)
                .class(harness_class("parity-badge", harness)),
        )
}

/// Switch/Toggle row (#580): off, on, and disabled — the pinned
/// `switch.tsx`'s `data-state="unchecked"|"checked"` pair plus Radix's
/// `disabled`/`data-disabled` attribute, the same three-state matrix
/// `inputs()` above covers for `TextField` minus the "invalid" axis (a
/// `Switch` has no aria-invalid equivalent in the pinned source). shadcn's
/// own `Switch` carries no visible label (it pairs with a sibling
/// `<Label>`, `label.tsx`, in `shadcn.html` — see that file); `mikui_core::
/// components::Toggle`'s own optional label is still set here so
/// `mikui-console`'s flat `[x] label` rendering has something to show.
///
/// Uses the plain "On" (#580/#598 review follow-up): `measure_custom`'s `"toggle"` arm
/// and `components::toggle_with_label` both now reserve/paint this label
/// against its real, glyph-measured width (`components::
/// measure_label_width`) rather than a flat per-glyph average that used
/// to undershoot Lato's actual advance width for short strings like this
/// one — this row exercises that fix end to end instead of dodging it
/// with a longer label.
#[cfg(any(test, target_arch = "wasm32", feature = "native-screenshot"))]
pub fn toggles(harness: bool, size: &str) -> View {
    // `mt-6` = `mikui.css`'s `.parity-toggle-row { margin-top: 1.5rem }`.
    View::new()
        .class(harness_class(
            &format!("parity-toggle-row flex flex-wrap items-center gap-4 mt-6 {size}"),
            harness,
        ))
        .child(
            Toggle::new()
                .label("Off")
                .checked(false)
                .class(harness_class("parity-toggle", harness)),
        )
        .child(
            Toggle::new()
                .label("On")
                .checked(true)
                .class(harness_class("parity-toggle", harness)),
        )
        .child(
            Toggle::new()
                .label("Disabled")
                .checked(false)
                .disabled(true)
                .class(harness_class("parity-toggle", harness)),
        )
}

/// Slider row (#580): a mid-value default and a disabled slider, single-thumb
/// on the reference's 0 to 100 scale.
#[cfg(any(test, target_arch = "wasm32", feature = "native-screenshot"))]
pub fn sliders(harness: bool) -> View {
    // `mt-6` = `mikui.css`'s `.parity-slider-row { margin-top: 1.5rem }`.
    // `max-w-80` = 320px, the same row-width cap `inputs()`/`scroll_area()`
    // use above, so the DOM pane's `w-full` slider (shadcn's own
    // `slider.tsx` class) has a real bound to stretch to instead of the
    // page's full width.
    View::new()
        .class(harness_class(
            "parity-slider-row flex flex-col gap-4 mt-6 max-w-80",
            harness,
        ))
        .child(
            Slider::new()
                .min(0.0)
                .max(100.0)
                .step(1.0)
                .value(60.0)
                .class(harness_class("parity-slider", harness)),
        )
        .child(
            Slider::new()
                .min(0.0)
                .max(100.0)
                .step(1.0)
                .value(30.0)
                .disabled(true)
                .class(harness_class("parity-slider", harness)),
        )
}

/// Toggle Group / segmented-select row (#580): a single-select group with
/// one option active, and the same group disabled — the pinned
/// `toggle-group.tsx`'s `type="single"` shape (`role="radiogroup"` wrapper,
/// `role="radio"`/`data-state="on"|"off"` items), matching `mikui_core::
/// components::SegmentedSelect`'s own single-`selected(index)` builder (no
/// multi-select counterpart exists on either side). Labels are a plain
/// view-switcher ("List"/"Board"/"Table") rather than the pinned source's
/// own icon-toolbar demo convention — `SegmentedSelect::option` only takes
/// text labels, no icon slot, so an icon-only demo has no builder-level
/// equivalent to show.
#[cfg(any(test, target_arch = "wasm32", feature = "native-screenshot"))]
pub fn toggle_groups(harness: bool) -> View {
    // `mt-6` = `mikui.css`'s `.parity-toggle-group-row { margin-top: 1.5rem }`.
    View::new()
        .class(harness_class(
            "parity-toggle-group-row flex flex-wrap items-center gap-4 mt-6",
            harness,
        ))
        .child(
            SegmentedSelect::new()
                .option("List")
                .option("Board")
                .option("Table")
                .selected(0)
                .class(harness_class("parity-toggle-group", harness)),
        )
        .child(
            SegmentedSelect::new()
                .option("List")
                .option("Board")
                .option("Table")
                .selected(1)
                .disabled(true)
                .class(harness_class("parity-toggle-group-disabled", harness)),
        )
}

/// Alert row (#582): a default and a destructive alert, each with a title
/// and description.
#[cfg(any(test, target_arch = "wasm32", feature = "native-screenshot"))]
pub fn alerts(harness: bool) -> View {
    View::new()
        .class(harness_class(
            "parity-alert-row flex flex-col gap-4 mt-6",
            harness,
        ))
        .child(
            Alert::new("Heads up!")
                .description("You can add components to your app using the cli.")
                .class(harness_class("parity-alert", harness)),
        )
        .child(
            Alert::new("Error")
                .description("Your session has expired. Please log in again.")
                .variant(AlertVariant::Destructive)
                .class(harness_class("parity-alert-destructive", harness)),
        )
}

/// Standalone Feedback preview for the native catalogue.
#[cfg(any(test, target_arch = "wasm32", feature = "native-screenshot"))]
pub fn spinners(_harness: bool) -> View {
    View::new()
        .class("flex items-center gap-4")
        .child(Spinner::new())
        .child(
            Spinner::new()
                .label("Saving changes")
                .class("w-6 h-6 text-muted-foreground"),
        )
        .child(Text::new("Saving changes"))
}

/// Skeleton row (#582): a couple of placeholder bars of different widths.
#[cfg(any(test, target_arch = "wasm32", feature = "native-screenshot"))]
pub fn skeletons(harness: bool) -> View {
    View::new()
        .class(harness_class(
            "parity-skeleton-row flex flex-col gap-2 mt-6",
            harness,
        ))
        .child(
            Skeleton::new()
                .width(250.0)
                .height(20.0)
                .class(harness_class("parity-skeleton", harness)),
        )
        .child(
            Skeleton::new()
                .width(200.0)
                .height(16.0)
                .class(harness_class("parity-skeleton", harness)),
        )
}

/// Breadcrumb row (#582): a three-item trail with the last item as the
/// current page.
#[cfg(any(test, target_arch = "wasm32", feature = "native-screenshot"))]
pub fn breadcrumbs(harness: bool) -> View {
    View::new()
        .class(harness_class("parity-breadcrumb-row mt-6", harness))
        .child(
            Breadcrumb::new()
                .item("Home")
                .item("Components")
                .item("Breadcrumb")
                .class(harness_class("parity-breadcrumb", harness)),
        )
}

/// The pinned fixture compares two text fallbacks (#582). The shared
/// catalogue preview also exercises an encoded image (#276).
#[cfg(any(test, target_arch = "wasm32", feature = "native-screenshot"))]
pub fn avatars(harness: bool) -> View {
    View::new()
        .class(harness_class(
            "parity-avatar-row flex items-center gap-4 mt-6",
            harness,
        ))
        .child(Avatar::new("CN").class(harness_class("parity-avatar", harness)))
        .child(Avatar::new("JD").class(harness_class("parity-avatar", harness)))
}

/// Collapsible row (#582): one open, one closed trigger.
#[cfg(any(test, target_arch = "wasm32", feature = "native-screenshot"))]
pub fn collapsibles(harness: bool) -> View {
    View::new()
        .class(harness_class(
            "parity-collapsible-row flex flex-col gap-2 mt-6",
            harness,
        ))
        .child(
            Collapsible::new("Can I use this in my project?")
                .default_open(true)
                .child(Text::new(
                    "Yes. Free to use for personal and commercial projects.",
                ))
                .class(harness_class("parity-collapsible", harness)),
        )
        .child(
            Collapsible::new("Is it accessible?")
                .default_open(false)
                .child(Text::new("Yes, keyboard and focus semantics follow Radix."))
                .class(harness_class("parity-collapsible-closed", harness)),
        )
}

/// Accordion row (#582): single-mode, three items, the first one open.
#[cfg(any(test, target_arch = "wasm32", feature = "native-screenshot"))]
pub fn accordions(harness: bool) -> View {
    View::new()
        .class(harness_class("parity-accordion-row mt-6", harness))
        .child(
            Accordion::new()
                .item(
                    AccordionItem::new("Is it styled?")
                        .default_open(true)
                        .child(Text::new("Yes, it comes with default styles.")),
                )
                .item(
                    AccordionItem::new("Is it animated?")
                        .child(Text::new("Yes, with a subtle expand animation.")),
                )
                .class(harness_class("parity-accordion", harness)),
        )
}

/// Pagination row (#582): page 5 of 20, so both ellipses show.
#[cfg(any(test, target_arch = "wasm32", feature = "native-screenshot"))]
pub fn paginations(harness: bool) -> View {
    View::new()
        .class(harness_class("parity-pagination-row mt-6", harness))
        .child(Pagination::new(5, 20).class(harness_class("parity-pagination", harness)))
}

/// Input OTP row (#582): a 6-slot code, partially filled, so both filled
/// and empty slots render.
#[cfg(any(test, target_arch = "wasm32", feature = "native-screenshot"))]
pub fn input_otps(harness: bool) -> View {
    View::new()
        .class(harness_class("parity-input-otp-row mt-6", harness))
        .child(
            InputOtp::new(6)
                .value("12")
                .class(harness_class("parity-input-otp", harness)),
        )
}

/// Command row (#582): three items, unfiltered.
#[cfg(any(test, target_arch = "wasm32", feature = "native-screenshot"))]
pub fn commands(harness: bool) -> View {
    View::new()
        .class(harness_class("parity-command-row mt-6", harness))
        .child(
            Command::new()
                .item("Apple")
                .item("Banana")
                .item("Cherry")
                .class(harness_class("parity-command", harness)),
        )
}

/// Context Menu row (#582): closed by default — right-click (or the
/// focused trigger's own `ArrowDown`/`Enter`/`ContextMenu` key, see
/// `mikui_core::components::ContextMenu`'s own doc) opens it.
#[cfg(any(test, target_arch = "wasm32", feature = "native-screenshot"))]
pub fn context_menus(harness: bool) -> View {
    let menu = ContextMenu::new("Right-click here")
        .item("Copy")
        .item("Paste")
        .item("Delete")
        .class(harness_class("parity-context-menu", harness));
    #[cfg(all(target_arch = "wasm32", feature = "webgpu-canvas"))]
    let menu = menu.on_select(canvas_demo::record_context_menu_selection);
    View::new()
        .class(harness_class("parity-context-menu-row mt-6", harness))
        .child(menu)
}

/// Alert Dialog row (#672 round 2, review finding #1: the component
/// didn't exist on any backend). Closed by default — click (or Enter)
/// on the trigger opens it; Cancel and Action are both wired to a
/// no-op so the row has something to click through without the whole
/// fixture needing a destructive action behind it.
#[cfg(any(test, target_arch = "wasm32", feature = "native-screenshot"))]
pub fn alert_dialogs(harness: bool) -> View {
    View::new()
        .class(harness_class("parity-alert-dialog-row mt-6", harness))
        .child(
            AlertDialog::new("Delete account")
                .title("Are you absolutely sure?")
                .description(
                    "This action cannot be undone. This will permanently delete your account.",
                )
                .on_cancel(|| {})
                .on_action(|| {})
                .class(harness_class("parity-alert-dialog", harness)),
        )
}

/// Input Group (#276): the production `InputGroup` recipe, unmodified, in
/// the three shapes the pinned `input-group.tsx` documents — inline
/// add-ons plus an action, a textarea with block add-ons plus an action,
/// and a disabled group. Used only by the DOM pane (`parity-input-groups`
/// wrapper, targeted by `parity-targets.mjs`); the canvas pane keeps its
/// own row list. No fixture-only styling is applied to the group itself:
/// any difference from `shadcn.html`'s pinned markup is a real finding.
#[cfg(any(test, target_arch = "wasm32", feature = "native-screenshot"))]
pub fn input_groups(harness: bool) -> View {
    input_groups_with_max_w(harness, 80)
}

/// `input_groups` with the wrapper capped at `max-w-<step>` (Tailwind
/// scale: 40 = 160px, 60 = 240px, 80 = 320px, the control) so native
/// captures can exercise narrow groups.
#[cfg(any(test, target_arch = "wasm32", feature = "native-screenshot"))]
pub fn input_groups_with_max_w(harness: bool, step: u32) -> View {
    use mikui_core::components::InputGroupAlign::*;
    use mikui_core::headless::ButtonVariant;
    let action = |label: &'static str| Button::new(label).variant(ButtonVariant::Ghost);
    View::new()
        .class(harness_class(
            &format!("parity-input-groups flex flex-col gap-3 mt-6 max-w-{step}"),
            harness,
        ))
        .child(
            InputGroup::new(TextField::new("").placeholder("Project name"))
                .addon(InlineStart, "https://")
                .addon(InlineEnd, ".dev")
                .action(InlineEnd, action("Check")),
        )
        .child(
            InputGroup::textarea(Textarea::new("").placeholder("Message").rows(3))
                .addon(BlockStart, "Draft")
                .addon(BlockEnd, "Plain text")
                .action(BlockEnd, action("Send")),
        )
        .child(
            InputGroup::new(TextField::new("archive").placeholder("Archived project"))
                .addon(InlineStart, "@")
                .action(InlineEnd, action("Edit"))
                .disabled(true),
        )
}

/// #276: the page-margin wrapper for one native per-component capture
/// (`wgpu-screenshot`'s `shadcn-parity-screenshot --component <id>`),
/// built from the same shared recipe builders the DOM pane and the
/// aggregate canvas use. Wired: `input-group` and the six compared families
/// of #1214 (`card`, `button`, `input`, `badge`, `scroll`/`scroll-area`,
/// `toggle`/`toggle-group`); any other id returns `None` so the caller can
/// report it as unsupported instead of silently rendering something else.
#[cfg(any(test, feature = "native-screenshot"))]
pub fn native_component_root(
    component: &str,
    harness: bool,
    direction: mikui_core::layout::Direction,
    max_w_step: u32,
) -> Option<View> {
    // The shared `DirectionProvider` scopes the recipe for the requested
    // direction, exactly as normal components do; the screenshot manifest
    // reads the direction back from the tree rather than echoing the flag.
    let scoped = mikui_core::components::DirectionProvider::new().direction(direction);
    let scoped = match component {
        "card" => scoped.child(card(harness)),
        "button" => scoped.child(buttons(harness)),
        "input" => scoped.child(inputs(harness)),
        "input-group" => scoped.child(input_groups_with_max_w(harness, max_w_step)),
        "badge" => scoped.child(badges(harness)),
        "scroll" | "scroll-area" => scoped.child(scroll_area(harness)),
        "toggle" | "toggle-group" => scoped.child(toggle_groups(harness)),
        _ => return None,
    };
    Some(View::new().class("flex flex-col p-6").child(scoped))
}

/// Checkbox row (#581): unchecked, checked, indeterminate, and disabled —
/// the pinned `checkbox.tsx`'s `data-state="unchecked"|"checked"` pair
/// plus the tri-state `indeterminate` visual (`[~]` on the console
/// backend) `mikui_core::components::Checkbox` adds on top of what
/// `checkbox.tsx` itself exposes.
#[cfg(any(test, target_arch = "wasm32", feature = "native-screenshot"))]
pub fn checkboxes(harness: bool) -> View {
    checkbox_row(harness, false)
}

#[cfg(any(test, target_arch = "wasm32", feature = "native-screenshot"))]
fn checkbox_row(harness: bool, measured_geometry: bool) -> View {
    let class = |marker: &str| {
        let classes = if measured_geometry {
            format!("{marker} w-4 h-4")
        } else {
            marker.to_string()
        };
        harness_class(&classes, harness)
    };
    // `mt-6` = `mikui.css`'s `.parity-checkbox-row { margin-top: 1.5rem }`.
    View::new()
        .class(harness_class(
            "parity-checkbox-row flex flex-wrap items-center gap-4 mt-6",
            harness,
        ))
        .child(
            Checkbox::new()
                .default_checked(false)
                .class(class("parity-checkbox")),
        )
        .child(
            Checkbox::new()
                .default_checked(true)
                .class(class("parity-checkbox")),
        )
        .child(
            Checkbox::new()
                .indeterminate(true)
                .class(class("parity-checkbox")),
        )
        .child(
            Checkbox::new()
                .default_checked(false)
                .disabled(true)
                .class(class("parity-checkbox-disabled")),
        )
}

/// RadioGroup row (#581): one group with a selection, and the same group
/// disabled — the pinned `radio-group.tsx`'s `role="radiogroup"` wrapper
/// with `role="radio"`/`data-state="checked"|"unchecked"` items, matching
/// `mikui_core::components::RadioGroup`'s own `Option<usize>` selection
/// (no option selected at all is also representable, unlike
/// `SegmentedSelect`'s always-clamped-to-0 shape — not exercised in this
/// row since shadcn's own demo always starts with one option picked).
#[cfg(any(test, target_arch = "wasm32", feature = "native-screenshot"))]
pub fn radio_groups(harness: bool) -> View {
    // `mt-6` = `mikui.css`'s `.parity-radio-group-row { margin-top: 1.5rem }`.
    View::new()
        .class(harness_class(
            "parity-radio-group-row flex flex-wrap gap-8 mt-6",
            harness,
        ))
        .child(
            RadioGroup::new()
                .option("Default")
                .option("Comfortable")
                .option("Compact")
                .selected(0)
                .class(harness_class("parity-radio-group", harness)),
        )
        .child(
            RadioGroup::new()
                .option("Default")
                .option("Comfortable")
                .option("Compact")
                .selected(1)
                .disabled(true)
                .class(harness_class("parity-radio-group-disabled", harness)),
        )
}

/// Separator row (#581): a single horizontal rule — the pinned
/// `separator.tsx`'s `role="none"` (decorative) `<div>`. Orientation has
/// no second pinned reference pane to diff a vertical rule against here
/// (same "console may only meaningfully support a subset" gap
/// `mikui-console`'s own `Line::Separator` doc documents), so only the
/// default horizontal orientation is exercised.
#[cfg(any(test, target_arch = "wasm32", feature = "native-screenshot"))]
pub fn separators(harness: bool) -> View {
    // `mt-6` = `mikui.css`'s `.parity-separator-row { margin-top: 1.5rem }`.
    View::new()
        .class(harness_class("parity-separator-row mt-6", harness))
        .child(Separator::new().class(harness_class("parity-separator", harness)))
}

/// Label row (#581): two plain caption labels — the pinned `label.tsx`'s
/// `<label>` element, reused here via `mikui_core::components::Label`'s
/// thin wrap over the existing `TextVariant::Label` primitive rather than
/// a new node schema (see that component's own doc). No `for`/`id`
/// association is wired to a sibling control yet — a documented gap, not
/// an oversight (see `Label`'s own doc comment).
#[cfg(any(test, target_arch = "wasm32", feature = "native-screenshot"))]
pub fn labels(harness: bool) -> View {
    // `mt-6` = `mikui.css`'s `.parity-label-row { margin-top: 1.5rem }`.
    View::new()
        .class(harness_class(
            "parity-label-row flex flex-col gap-2 mt-6",
            harness,
        ))
        .child(Label::new("Email").class(harness_class("parity-label", harness)))
        .child(Label::new("Username").class(harness_class("parity-label", harness)))
}

/// Textarea row (#581): a filled multi-line value, a placeholder-only
/// empty field, and a disabled field — the pinned `textarea.tsx`'s
/// `data-slot="textarea"` element. `rows(3)` matches that element's own
/// unset-`rows` browser default of 2 closely enough for this comparison
/// (`mikui_core::components::Textarea`'s own default is 3, shadcn's own
/// demo markup sets no explicit `rows` at all) — see
/// `mikui_core::components::Textarea`'s own doc for why `rows` exists as
/// a fixed box-height hint every backend reads instead of auto-growing.
#[cfg(any(test, target_arch = "wasm32", feature = "native-screenshot"))]
pub fn textareas(harness: bool) -> View {
    // `mt-6` = `mikui.css`'s `.parity-textarea-row { margin-top: 1.5rem }`.
    View::new()
        .class(harness_class(
            "parity-textarea-row flex flex-col gap-4 mt-6 max-w-80",
            harness,
        ))
        .child(
            Textarea::new("Type your message here.")
                .class(harness_class("parity-textarea", harness)),
        )
        .child(
            Textarea::new("")
                .placeholder("Type your message here.")
                .class(harness_class("parity-textarea", harness)),
        )
        .child(
            Textarea::new("Disabled")
                .disabled(true)
                .class(harness_class("parity-textarea-disabled", harness)),
        )
}

/// Tabs row (#581): one default bar with its first panel visible, and a
/// disabled bar — the pinned `tabs.tsx`'s `role="tablist"`/`role="tab"`
/// pair, matching `mikui_core::components::Tabs`' own "`View` wrapper
/// plus one panel per tab, toggled by the bare `hidden` utility class"
/// shape (see that component's own doc).
#[cfg(any(test, target_arch = "wasm32", feature = "native-screenshot"))]
pub fn tabs(harness: bool) -> View {
    // `mt-6` = `mikui.css`'s `.parity-tabs-row { margin-top: 1.5rem }`.
    View::new()
        .class(harness_class(
            "parity-tabs-row flex flex-col gap-4 mt-6",
            harness,
        ))
        .child(
            Tabs::new()
                .tab("Account", Text::new("Make changes to your account here."))
                .tab("Password", Text::new("Change your password here."))
                .class(harness_class("parity-tabs", harness)),
        )
        .child(
            Tabs::new()
                .tab("Account", Text::new("Make changes to your account here."))
                .tab("Password", Text::new("Change your password here."))
                .disabled(true)
                .class(harness_class("parity-tabs-disabled", harness)),
        )
}

/// Select row (#581): one default-selected trigger, and a disabled
/// trigger — the pinned `select.tsx`'s `role="combobox"` trigger,
/// matching `mikui_core::components::Select`'s own single `Custom` leaf
/// shape. The fixture shows both triggers closed.
#[cfg(any(test, target_arch = "wasm32", feature = "native-screenshot"))]
pub fn selects(harness: bool) -> View {
    // `mt-6` = `mikui.css`'s `.parity-select-row { margin-top: 1.5rem }`.
    View::new()
        .class(harness_class(
            "parity-select-row flex flex-wrap gap-4 mt-6",
            harness,
        ))
        .child(
            Select::new()
                .option("Light")
                .option("Dark")
                .option("System")
                .selected(0)
                .class(harness_class("parity-select", harness)),
        )
        .child(
            Select::new()
                .option("Light")
                .option("Dark")
                .option("System")
                .selected(1)
                .disabled(true)
                .class(harness_class("parity-select-disabled", harness)),
        )
}

/// Table (#274): a header row, three data rows, and a footer total row —
/// the pinned `table.tsx`'s real markup/classes (`shadcn-ui/ui@0e5b2e6…`,
/// `apps/v4/registry/new-york-v4/ui/table.tsx`), mirrored in `shadcn.html`.
/// `mikui-web`'s own `.table`/`.table-row`/`.table-head`/`.table-cell`
/// recipe (`DEFAULT_COMPONENT_CSS`, applied per `NodeKind` by
/// `crates/web/src/render.rs`) already reproduces every one of those
/// classes' rules automatically, so this fixture needs no Tailwind utility
/// classes of its own on the row/cell nodes for `mikui-web` (a real
/// `<table>` auto-aligns columns from the browser's own table-layout
/// algorithm) — only the `parity-table*` marker classes `shadcn.html`'s
/// CSS pairs against (same `harness_class` convention every other row
/// above uses).
///
/// Review round 2: `mikui-graphics`/`mikui-console` have no such native table
/// layout, so the matching cell in every row still needs the same width
/// class for its column to mean anything (`Table`'s own doc comment). An
/// earlier cut of this fixture skipped that discipline entirely, so every
/// row's "Status"/"Role" columns landed at a different x position on
/// those two backends (reproduced directly: "Status" at x=32 in one row,
/// x=96 in the next). `NAME_COL`/`STATUS_COL`/`ROLE_COL` are applied to
/// the matching cell in **every** row below — header, every body row, and
/// the footer — so every backend's layout agrees column-for-column, not
/// just `mikui-web`.
///
/// Review round 3: this discipline alone turned out not to be enough —
/// even with matching classes, `mikui-graphics`/`mikui-console` still
/// diverged across rows once a column had to grow or shrink, because each
/// row resolved its own cells independently of every other row's. Fixed
/// at the `mikui-layout` level (`flex::layout_table` now negotiates every
/// column's width once, across every row, before any row is laid out),
/// not by asking this fixture to work around it — this doc comment (and
/// the author discipline it describes) still holds, since the shared
/// width class is now the *input* to that negotiation rather than a
/// workaround for its absence.
#[cfg(any(test, target_arch = "wasm32", feature = "native-screenshot"))]
pub fn table(harness: bool) -> Table {
    const NAME_COL: &str = "w-40";
    const STATUS_COL: &str = "w-24";
    const ROLE_COL: &str = "flex-1";

    // `mt-6` = `mikui.css`'s `.parity-table-row { margin-top: 1.5rem }`
    // (named after the fixture row, not `NodeKind::TableRow` — no relation).
    Table::new()
        .class(harness_class("parity-table mt-6", harness))
        .header(
            TableRow::new()
                .cell(TableCell::header_text("Name").class(format!(
                    "{NAME_COL} {}",
                    harness_class("parity-table-head", harness)
                )))
                .cell(TableCell::header_text("Status").class(format!(
                    "{STATUS_COL} {}",
                    harness_class("parity-table-head", harness)
                )))
                .cell(TableCell::header_text("Role").class(format!(
                    "{ROLE_COL} {}",
                    harness_class("parity-table-head", harness)
                ))),
        )
        .row(
            TableRow::new()
                .cell(TableCell::text("Ada Lovelace").class(NAME_COL))
                .cell(TableCell::text("Active").class(STATUS_COL))
                .cell(TableCell::text("Admin").class(ROLE_COL)),
        )
        .row(
            TableRow::new()
                .cell(TableCell::text("Grace Hopper").class(NAME_COL))
                .cell(TableCell::text("Invited").class(STATUS_COL))
                .cell(TableCell::text("Member").class(ROLE_COL)),
        )
        .row(
            TableRow::new()
                .cell(TableCell::text("Alan Turing").class(NAME_COL))
                .cell(TableCell::text("Active").class(STATUS_COL))
                .cell(TableCell::text("Member").class(ROLE_COL)),
        )
        .footer_row(
            TableRow::new()
                .cell(TableCell::text("Total").class(NAME_COL))
                .cell(TableCell::text("").class(STATUS_COL))
                .cell(TableCell::text("3 members").class(ROLE_COL)),
        )
}

/// Closed trigger visuals for the composed menus from #271. The interactive
/// overlay examples live in the host-embedded wgpu showcase.
#[cfg(any(test, target_arch = "wasm32", feature = "native-screenshot"))]
pub fn menu_triggers(harness: bool) -> View {
    View::new()
        .class(harness_class("flex flex-wrap gap-3 mt-6", harness))
        .child(Button::new("Dropdown").variant(ButtonVariant::Outline))
        .child(Button::new("Select an option").variant(ButtonVariant::Outline))
        .child(Button::new("Search options").variant(ButtonVariant::Outline))
}

/// #483: the DOM pane (`mikui.html`/`shadcn.html`) gets its uniform page
/// margin for free from `body { padding: 24px }` in each page's own CSS —
/// it applies identically to the Card and to every sibling below it since
/// they're all direct children of the same padded `<body>`. The canvas
/// pane has no DOM box of its own to inherit that rule from: without this
/// wrapper, `mikui-graphics`'s walker lays every root sibling out flush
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
/// `#[wasm_bindgen(start)]` shape included. #570: `examples/native-showcase`
/// builds its interactive window's app from this same tree under that same
/// feature, so its window, the real WebGPU canvas pane, and the native-GPU
/// screenshot binary share the fixture inventory. The browser canvas now
/// derives a 16px Checkbox candidate; this native-facing root retains 18px.
///
/// #587: `harness` gates whether `card()`/`buttons()`/`inputs()`/
/// `scroll_area()` apply their fixture-only `parity-*` marker classes
/// (the ones that exist solely to pair with `shadcn.html`'s own CSS for
/// the side-by-side comparison, and that `mikui-runtime`'s utility-class
/// parser otherwise logs as unrecognized once per frame — see
/// `crates/runtime/src/style.rs`'s `apply_class_token`). `true` is for the
/// two consumers actually diffing against `shadcn.html` pixel-for-pixel:
/// `examples/wgpu-screenshot/src/bin/shadcn-parity-screenshot.rs` and this
/// crate's own `canvas_demo::canvas_start` (the browser canvas pane
/// `webgpu.html` mounts, paired with `shadcn.html` in the same page).
/// `false` is for `examples/native-showcase`, a general demo window with
/// no `shadcn.html` counterpart to pair with — same tree shape, no
/// comparison-only classes, no log spam. The tree's node kinds/variants/
/// disabled flags (and every non-`parity-*` layout utility class) are
/// identical either way; only the marker tokens differ.
#[cfg(any(
    test,
    all(target_arch = "wasm32", feature = "webgpu-canvas"),
    feature = "native-screenshot"
))]
pub fn canvas_root(harness: bool) -> View {
    canvas_root_with_checkbox_geometry(harness, false)
}

// Only the opt-in browser canvas fixture requests the measured 16px box.
// The shared theme, DOM recipe and native fixture retain their defaults.
#[cfg(any(
    test,
    all(target_arch = "wasm32", feature = "webgpu-canvas"),
    feature = "native-screenshot"
))]
fn canvas_root_with_checkbox_geometry(harness: bool, measured_geometry: bool) -> View {
    View::new()
        .class("flex flex-col p-6")
        .child(card(harness))
        .child(buttons(harness))
        .child(inputs(harness))
        .child(scroll_area(harness))
        // #580: appended after every pre-existing row rather than
        // interleaved, so the Card/button-row/input-row/scroll-area
        // rects every pre-#580 test already pins stay exactly where they
        // were — only the stack's total height (and everything measured
        // relative to it) shifts, by exactly these four rows' own height.
        .child(badges(harness))
        // A whole-pixel height: a Switch alone is 18.4 px high, and Graphics
        // would draw the rows below between pixels.
        .child(toggles(harness, "h-6"))
        .child(sliders(harness))
        .child(toggle_groups(harness))
        // Append #271's menu triggers and #274's Table in that order.
        .child(menu_triggers(harness))
        .child(table(harness))
        // Append #581's rows after the existing #580, #271, and #274 rows.
        .child(checkbox_row(harness, measured_geometry))
        .child(radio_groups(harness))
        .child(separators(harness))
        .child(labels(harness))
        .child(textareas(harness))
        .child(tabs(harness))
        .child(selects(harness))
        // #582: appended after every pre-existing row, same convention
        // #580 established above.
        .child(alerts(harness))
        .child(skeletons(harness))
        .child(breadcrumbs(harness))
        .child(avatars(harness))
        .child(collapsibles(harness))
        .child(accordions(harness))
        .child(paginations(harness))
        .child(input_otps(harness))
        .child(commands(harness))
        .child(context_menus(harness))
        .child(alert_dialogs(harness))
}

// Both hosts can mount real browser controls, including the native file chooser.
#[cfg(target_arch = "wasm32")]
fn install_component_styles(document: &web_sys::Document) -> Result<(), wasm_bindgen::JsValue> {
    let style = document.create_element("style")?;
    style.set_text_content(Some(mikui_web::DEFAULT_COMPONENT_CSS));
    document
        .head()
        .ok_or_else(|| wasm_bindgen::JsValue::from_str("missing document head"))?
        .append_child(&style)?;
    Ok(())
}

// Mutually exclusive with `canvas_demo`'s own `canvas_start` entry point
// below: `#[wasm_bindgen(start)]` runs unconditionally on module init, so
// building this crate with `webgpu-canvas` must not also compile this DOM
// `start()` in — the canvas pane's `pkg-canvas/` build has no `#app`
// mount target for it to find (#277).
#[cfg(all(target_arch = "wasm32", not(feature = "webgpu-canvas")))]
mod web {
    use super::{
        accordions, alert_dialogs, alerts, avatars, badges, breadcrumbs, buttons, card, checkboxes,
        collapsibles, commands, context_menus, input_groups, input_otps, inputs, labels,
        menu_triggers, paginations, radio_groups, scroll_area, selects, separators, skeletons,
        sliders, table, tabs, textareas, toggle_groups, toggles,
    };
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen(start)]
    pub fn start() -> Result<(), JsValue> {
        super::read_motion_preference();
        let document = web_sys::window().unwrap().document().unwrap();
        super::install_component_styles(&document)?;
        if let Some(id) = super::viewer::selected() {
            if matches!(
                id.as_str(),
                "attachment"
                    | "bubble"
                    | "code-block"
                    | "drawer"
                    | "marker"
                    | "message"
                    | "message-scroller"
            ) {
                document
                    .get_element_by_id("app")
                    .ok_or_else(|| JsValue::from_str("Missing viewer mount"))?
                    .set_attribute("data-mikui-accent", "blue")?;
            }
            if id == "combobox" {
                super::viewer_browser_widths::publish(&document)?;
            }
            let app = mikui_web::Mikui::new()?;
            let app = if id == "button-specimens" {
                // These specimens lower a type of their own.
                let core = mikui_core::components::Mikui::new()
                    .register::<super::viewer_button_specimens::Marked>()
                    .child(super::viewer::scene(&id));
                mikui_web::Mikui::from_core(core)?
            } else if id == "table-specimens" {
                let core = mikui_core::components::Mikui::new()
                    .register::<super::viewer_table_specimens::Rows>()
                    .child(super::viewer::scene(&id));
                mikui_web::Mikui::from_core(core)?
            } else {
                app.child(super::viewer::scene(&id))
            };
            if id == "select" {
                // The Align Item switch changes a mounted Select.
                super::viewer_select::host::keep(app.mount()?);
            } else {
                app.run()?;
            }
            if matches!(
                id.as_str(),
                "bubble" | "drawer" | "marker" | "questionnaire"
            ) {
                super::viewer_toast::mount()?;
            } else if id == "attachment" {
                super::viewer_attachment::mount_preview()?;
            } else if id == "command" {
                super::viewer_command::mount_dialogs()?;
            } else if id == "date-picker" {
                super::viewer_date_picker::mount_pickers()?;
            } else if id == "avatar" {
                super::viewer_avatar::mount_menu()?;
            } else if id == "data-table" {
                super::viewer_data_table::mount_menus()?;
            } else if id == "resizable" {
                super::viewer_resizable::mount_splits()?;
            } else if id == "sheet" {
                super::viewer_sheet::mount_sheets()?;
            } else if id == "sidebar" {
                super::viewer_sidebar::mount_sidebar()?;
            } else if id == "select-specimens" {
                super::viewer_select_specimens::mount(false)?;
            } else if id == "select-placed" {
                super::viewer_select_specimens::mount(true)?;
            } else if id == "card-specimens" {
                super::viewer_card_specimens::mount(false)?;
            } else if id == "card-placed" {
                super::viewer_card_specimens::mount(true)?;
            } else if id == "table-specimens" {
                super::viewer_table_specimens::mount(false)?;
            } else if id == "table-placed" {
                super::viewer_table_specimens::mount(true)?;
            } else if id == "slider-specimens" {
                super::viewer_slider_specimens::mount(false)?;
            } else if id == "slider-placed" {
                super::viewer_slider_specimens::mount(true)?;
            } else if id == "tabs-specimens" {
                super::viewer_tabs_specimens::mount(false)?;
            } else if id == "tabs-placed" {
                super::viewer_tabs_specimens::mount(true)?;
            } else if id == "button-specimens" {
                super::viewer_button_specimens::mount()?;
            } else if id == "badge-specimens" {
                super::viewer_badge_specimens::mount()?;
            } else if id == "spinner-specimens" {
                super::viewer_spinner_specimens::mount()?;
            } else if id == "switch-specimens" {
                super::viewer_switch_specimens::mount()?;
            } else if id == "breadcrumb" {
                super::viewer_breadcrumb::mount_menus()?;
            }
            return Ok(());
        }
        // #587: always harness mode — this DOM pane pairs with
        // `shadcn.html`'s own CSS (see `card()`'s own doc comment), so it
        // always needs the `parity-*` marker classes those selectors key
        // off of, unlike `canvas_root()`'s own non-DOM consumers.
        //
        // Keep the same row order as `canvas_root()` above.
        //
        // #271: `menu_triggers(true)` carries no `parity-*` markers of its
        // own (see its own doc comment) — included here anyway, after
        // #580's rows too, so `Dropdown`/`Select`/`Combobox` are at least
        // visually present in this pane too, not just the canvas one.
        mikui_web::Mikui::new()?
            .child(card(true))
            .child(buttons(true))
            .child(inputs(true))
            .child(scroll_area(true))
            .child(badges(true))
            .child(toggles(true, ""))
            .child(sliders(true))
            .child(toggle_groups(true))
            .child(menu_triggers(true))
            .child(table(true))
            .child(checkboxes(true))
            .child(radio_groups(true))
            .child(separators(true))
            .child(labels(true))
            .child(textareas(true))
            .child(tabs(true))
            .child(selects(true))
            .child(alerts(true))
            .child(skeletons(true))
            .child(breadcrumbs(true))
            .child(avatars(true))
            .child(collapsibles(true))
            .child(accordions(true))
            .child(paginations(true))
            .child(input_otps(true))
            .child(commands(true))
            .child(context_menus(true))
            // #672 round 2: appended last, same order as `canvas_root()`
            // above, so both panes stay in lockstep.
            .child(alert_dialogs(true))
            // #276: Input Group is DOM-pane-only (canvas rows unchanged).
            .child(input_groups(true))
            .run()
    }
}

// `mikui-graphics`'s own types, needed by `light_theme()`/`dark_theme()`/
// `theme_for()` below — also compiled under `cfg(test)` (not just the real
// `webgpu-canvas` wasm pane) so `mod tests` further down can pin these
// functions' exact resolved colors on the host, without a browser/WebGPU.
// `[dev-dependencies]`'s own unconditional `mikui-graphics` (Cargo.toml) is what
// makes this crate available in test builds even when `webgpu-canvas` (the
// *real*, optional, feature-gated dependency these same functions ship
// behind) is off. #542: `native-screenshot` is a third way to pull in that
// same optional `dep:mikui-graphics` (Cargo.toml), for a native (non-wasm32)
// target this time.
#[cfg(any(
    test,
    all(target_arch = "wasm32", feature = "webgpu-canvas"),
    feature = "native-screenshot"
))]
use mikui_graphics::WgpuTheme;

/// shadcn/ui's real light-mode palette — `WgpuTheme::light()` itself as of
/// #549 (the library default), which folded this function's own pre-#549
/// hand-picked overrides (built on top of what was then a dark-only
/// `WgpuTheme::default()`) directly into the core crate, properly sourced
/// from `mikui-style`'s oklch catalog rather than approximated here.
#[cfg(any(
    test,
    all(target_arch = "wasm32", feature = "webgpu-canvas"),
    feature = "native-screenshot"
))]
pub fn light_theme() -> WgpuTheme {
    WgpuTheme::light()
}

/// shadcn/ui's real dark-mode palette — `WgpuTheme::dark()` itself as of
/// #549, now that `WgpuTheme::default()` is [`light_theme`]'s light
/// palette rather than this one.
#[cfg(any(
    test,
    all(target_arch = "wasm32", feature = "webgpu-canvas"),
    feature = "native-screenshot"
))]
pub fn dark_theme() -> WgpuTheme {
    WgpuTheme::dark()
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

#[cfg(any(test, all(target_arch = "wasm32", feature = "webgpu-canvas")))]
fn canvas_theme(value: Option<&str>) -> WgpuTheme {
    let mut theme = theme_for(value);
    #[cfg(target_arch = "wasm32")]
    if matches!(
        viewer::selected().as_deref(),
        Some(
            "attachment"
                | "bubble"
                | "code-block"
                | "drawer"
                | "marker"
                | "message"
                | "message-scroller"
        )
    ) {
        theme = theme.with_blue_accent(value == Some("dark"));
    }
    // The specimens compare drawing under the reference's tokens, whose
    // destructive colour is opaque.
    #[cfg(target_arch = "wasm32")]
    if matches!(
        viewer::selected().as_deref(),
        Some(
            "badge-specimens"
                | "button-specimens"
                | "switch-specimens"
                | "select-specimens"
                | "select-placed"
        )
    ) {
        theme.tokens.destructive = theme.tokens.destructive.with_alpha(1.0);
    }
    // The reference's popover and border tokens, from the catalog: this
    // fixture's own dark ones only approximate them.
    #[cfg(target_arch = "wasm32")]
    if matches!(
        viewer::selected().as_deref(),
        Some("badge-specimens" | "button-specimens" | "select-specimens" | "select-placed")
    ) {
        let catalog = match value {
            Some("dark") => mikui_style::ColorTokens::dark(),
            _ => mikui_style::ColorTokens::light(),
        };
        if viewer::selected().as_deref() == Some("button-specimens") {
            // An outline Button's dark border and fill.
            theme.tokens.input = catalog.input.to_srgb().into();
        } else if viewer::selected().as_deref() != Some("badge-specimens") {
            // A popover has the card's colours.
            theme.tokens.popover_colors = Some((
                catalog.card.to_srgb().into(),
                catalog.card_foreground.to_srgb().into(),
            ));
        }
        theme.tokens.border = catalog.border.to_srgb().into();
    }
    // The parity pane owns an opaque page. Keep opacity on the Card
    // and its children, and normalize only the page clear color.
    theme.tokens.surface = theme.tokens.surface.with_alpha(1.0);
    theme
}

/// WebGPU canvas pane (#277, third pane alongside `mikui.html`/`shadcn.html`
/// in `index.html`). Separate `#[wasm_bindgen]` entry point from `web::start`
/// above, built into its own `pkg-canvas/` artifact (`build.sh`) so the DOM
/// pane's own `pkg/` stays free of `mikui-graphics`/`wgpu`. Renders the *same*
/// `card()`/`buttons()`/`inputs()`/`scroll_area()` fixture the DOM and
/// shadcn/ui reference panes show (wrapped in `canvas_root()`'s #483 page
/// margin — see that function's doc comment), through `mikui-graphics`'s
/// pipeline via `mikui_web::canvas::mount_with_render_mode`.
#[cfg(all(target_arch = "wasm32", feature = "webgpu-canvas"))]
mod canvas_demo {
    use super::canvas_theme;
    use mikui_graphics::WgpuRendererRegistry;
    use mikui_text::CompositeTextSystem;
    use mikui_web::canvas::{mount_with_render_mode, CanvasRenderMode};
    use std::cell::RefCell;
    use wasm_bindgen::prelude::*;
    use wasm_bindgen::JsCast;

    /// Lato (Google Fonts, SIL Open Font License 1.1) — #374 first wired
    /// this pane's own `mikui_web::canvas::mount` through a
    /// `CompositeTextSystem` + registered-face pattern instead of the bare
    /// bitmap default, using the same condensed-display Abel face
    /// `examples/host-embed-wgpu`/`component-gallery` register for the
    /// native Slug lane (`native-showcase` has since switched to Lato too,
    /// #568); that cleared the "blocky bitmap glyph, garbled characters"
    /// bug, but Abel didn't match shadcn/ui's own sans-serif typeface
    /// shape — a tracked divergence (#381). Lato is
    /// a non-condensed, general-purpose sans that's a much closer shape
    /// match (the deciding factor over Inter/Geist either way — see
    /// `fixtures/lato/PROVENANCE.md`'s "Why Lato, not Inter/Geist" and
    /// `sfnt_lato.rs`). An earlier version of this comment claimed Lato
    /// decoded entirely through `mikui-text`'s SFNT decoder unlike
    /// Inter/Geist's composite `i`/`j`/`·`; #660 found that false —
    /// Lato's own `:`/`;`/most accented letters/`…` are *also*
    /// composite `glyf` glyphs, and silently degraded to the
    /// bitmap-fallback lane until #660 added composite-glyph decoding.
    /// See README.md's "Layout + fonts (#374, #381)" section.
    const LATO_TTF: &[u8] =
        include_bytes!("../../../crates/text/tests/fixtures/lato/Lato-Regular.ttf");
    /// Bold weight of the same family (#434): registered as its own
    /// `FontId` so `mikui-graphics`'s walker can route a `font-semibold`/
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
        static CONTEXT_MENU_SELECTIONS: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
        /// The layouts that the pane's text system keeps (#1424).
        static KEPT_LAYOUTS: RefCell<Option<std::sync::Arc<mikui_text::LayoutStore>>> =
            const { RefCell::new(None) };
    }

    /// Runs `act` with the mounted pane, once it is there.
    pub(crate) fn with_canvas(act: impl FnOnce(&mikui_web::canvas::CanvasHandle)) {
        CANVAS_HANDLE.with_borrow(|slot| {
            if let Some(canvas) = slot.as_ref() {
                act(canvas);
            }
        });
    }

    /// Test/debug introspection only — see [`mikui_web::canvas::CanvasHandle::debug_is_armed`].
    /// `false` (rather than a panic) before `canvas_start` has mounted.
    #[wasm_bindgen]
    pub fn debug_is_armed() -> bool {
        CANVAS_HANDLE.with(|cell| cell.borrow().as_ref().is_some_and(|h| h.debug_is_armed()))
    }

    /// Test-only state for the WebGPU Context Menu interaction smoke.
    #[wasm_bindgen]
    pub fn debug_context_menu() -> String {
        CANVAS_HANDLE.with(|cell| {
            cell.borrow()
                .as_ref()
                .map_or_else(|| "null".into(), |handle| handle.debug_context_menu())
        })
    }

    pub(super) fn record_context_menu_selection(index: usize) {
        CONTEXT_MENU_SELECTIONS.with_borrow_mut(|selections| selections.push(index as u32));
    }

    /// Callback history for the WebGPU Context Menu interaction smoke.
    #[wasm_bindgen]
    pub fn debug_context_menu_selections() -> Vec<u32> {
        CONTEXT_MENU_SELECTIONS.with_borrow(Clone::clone)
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

    /// Every scrollbar as the canvas painted it, for browser checks.
    #[wasm_bindgen]
    pub fn debug_scrollbars() -> String {
        CANVAS_HANDLE.with_borrow(|slot| {
            slot.as_ref().map_or_else(
                || "[]".into(),
                mikui_web::canvas::CanvasHandle::debug_scrollbars,
            )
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

    /// Test only (#1424): draws the pane twice, with laid out text kept or
    /// not, and returns the layouts of the second time and the different texts
    /// among them. Empty before `canvas_start` has mounted.
    #[wasm_bindgen]
    pub fn debug_layouts_of_a_redraw(keep: bool) -> Vec<u32> {
        let Some(store) = KEPT_LAYOUTS.with_borrow(Clone::clone) else {
            return Vec::new();
        };
        store.set_enabled(keep);
        set_animation_time(None);
        store.count_layouts();
        set_animation_time(None);
        let (layouts, texts) = store.counted();
        store.set_enabled(true);
        vec![layouts as u32, texts as u32]
    }

    /// Fixture-only control for #461's normal/reduced-motion recapture.
    /// Returns the shared preference read back after setting it. The next
    /// canvas animation sample uses it; no library defaults are changed.
    #[wasm_bindgen]
    pub fn set_focus_capture_reduced_motion(enabled: bool) -> bool {
        mikui_core::animation::set_reduced_motion(enabled);
        mikui_core::animation::reduced_motion()
    }

    /// Test/debug identity of the control reached by keyboard focus.
    #[wasm_bindgen]
    pub fn debug_focused_control() -> String {
        CANVAS_HANDLE.with(|cell| {
            cell.borrow().as_ref().map_or_else(
                String::new,
                mikui_web::canvas::CanvasHandle::debug_focused_control,
            )
        })
    }

    /// Actual canvas text, actions and fields, with post-layout hit coordinates.
    #[wasm_bindgen]
    pub fn debug_example_elements() -> String {
        use mikui_runtime::NodeKind;
        CANVAS_HANDLE.with_borrow(|slot| {
            let Some(canvas) = slot.as_ref() else {
                return "[]".into();
            };
            canvas.inspect(|tree, layouts| {
                let elements = layouts.iter().filter_map(|layout| {
                    let node = tree.get(layout.node)?;
                    let (kind, text) = match &node.kind {
                        NodeKind::Text(t) => ("text", t.content.as_str()),
                        NodeKind::TextField(f) => ("input", if matches!(f.kind,mikui_runtime::TextFieldKind::Password|mikui_runtime::TextFieldKind::File) { "" } else { f.value.as_str() }),
                        NodeKind::Button(b) => ("button", b.label.as_str()),
                        NodeKind::Image(_) => ("image", ""),
                        _ => return None,
                    };
                    let r = layout.rect;
                    Some(serde_json::json!({"kind":kind,"text":text,"x":r.origin.x,"y":r.origin.y,
                        "width":r.size.width,"height":r.size.height}))
                }).collect::<Vec<_>>();
                serde_json::Value::Array(elements).to_string()
            })
        })
    }

    /// The text and place of every editor with an id, for the text input check.
    #[wasm_bindgen]
    pub fn debug_text_inputs() -> String {
        use mikui_runtime::NodeKind;
        CANVAS_HANDLE.with_borrow(|slot| {
            let Some(canvas) = slot.as_ref() else {
                return "[]".into();
            };
            canvas.inspect(|tree, layouts| {
                let editors = layouts.iter().filter_map(|layout| {
                    let (id, text, caret) = match &tree.get(layout.node)?.kind {
                        // A password's text stays out of the page.
                        NodeKind::TextField(f)
                            if f.kind == mikui_runtime::TextFieldKind::Password =>
                        {
                            (f.id.as_deref()?, "", 0)
                        }
                        NodeKind::TextField(f) => (f.id.as_deref()?, f.value.as_str(), f.caret),
                        NodeKind::Custom { type_name, props } if type_name == "textarea" => (
                            props["id"].as_str()?,
                            props["value"].as_str()?,
                            props["caret"].as_u64().unwrap_or(0) as usize,
                        ),
                        _ => return None,
                    };
                    let r = layout.rect;
                    Some(serde_json::json!({"id":id,"text":text,"caret":caret,
                        "composing":tree.is_composing(layout.node),
                        "x":r.origin.x,"y":r.origin.y,"width":r.size.width,"height":r.size.height}))
                });
                serde_json::Value::Array(editors.collect()).to_string()
            })
        })
    }

    /// Gives the field `id` another kind, as a program does: the text check reads
    /// the direction of each kind.
    #[wasm_bindgen]
    pub fn debug_set_field_kind(id: &str, kind: &str) {
        use mikui_runtime::NodeKind;
        let Ok(kind) = serde_json::from_value(kind.into()) else {
            return;
        };
        CANVAS_HANDLE.with_borrow(|slot| {
            let Some(canvas) = slot.as_ref() else { return };
            canvas.debug_edit_tree(|tree| {
                let field = tree.nodes().find(|node| {
                    matches!(&node.kind, NodeKind::TextField(f) if f.id.as_deref() == Some(id))
                });
                let field = field.map(|node| node.id);
                if let Some(NodeKind::TextField(f)) = field
                    .and_then(|id| tree.get_mut(id))
                    .map(|node| &mut node.kind)
                {
                    f.kind = kind;
                }
            });
        });
    }

    /// Ends the composition of the editor `id`, as a program does.
    #[wasm_bindgen]
    pub fn debug_confirm_composition(id: &str) {
        use mikui_runtime::NodeKind;
        CANVAS_HANDLE.with_borrow(|slot| {
            let Some(canvas) = slot.as_ref() else { return };
            canvas.debug_edit_tree(|tree| {
                let editor = tree.nodes().find(|node| match &node.kind {
                    NodeKind::TextField(f) => f.id.as_deref() == Some(id),
                    NodeKind::Custom { props, .. } => props["id"] == id,
                    _ => false,
                });
                if let Some(editor) = editor.map(|node| node.id) {
                    tree.confirm_text_composition(editor);
                }
            });
        });
    }

    thread_local!(static FIELD_TEXT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });

    /// Adds what the editors were painted with to `debug_example_controls`. It
    /// draws a frame on every call, so only the text check asks for it.
    #[wasm_bindgen]
    pub fn debug_with_field_text() {
        FIELD_TEXT.set(true);
    }

    /// Live control state and measured hit targets for WebGPU input tests.
    /// Keep password values out of the inspection output.
    #[wasm_bindgen]
    pub fn debug_example_controls() -> String {
        use mikui_runtime::{view_geometry::ElementAttributes, NodeKind};
        use serde_json::json;
        fn text_length(tree: &mikui_runtime::AppTree, id: mikui_runtime::NodeId) -> usize {
            let Some(node) = tree.get(id) else { return 0 };
            if node.resolved.hidden {
                return 0;
            }
            if let NodeKind::Text(text) = &node.kind {
                return text.content.chars().count();
            }
            node.children.iter().map(|&id| text_length(tree, id)).sum()
        }
        fn text_of(tree: &mikui_runtime::AppTree, id: mikui_runtime::NodeId) -> String {
            match tree.get(id) {
                Some(node) => match &node.kind {
                    NodeKind::Text(text) => text.content.clone(),
                    _ => node.children.iter().map(|&id| text_of(tree, id)).collect(),
                },
                None => String::new(),
            }
        }
        CANVAS_HANDLE.with_borrow(|slot| {
            let Some(canvas)=slot.as_ref() else { return "[]".into() };
            let focused = canvas.debug_focused_control_center();
            let painted: std::collections::HashMap<_, _> = if FIELD_TEXT.get() {
                canvas.debug_field_paint().into_iter().collect()
            } else {
                Default::default()
            };
            canvas.inspect(|tree,layouts|{
                let items=layouts.iter().filter_map(|layout|{
                    let node=tree.get(layout.node)?;
                    let (kind,mut data)=match &node.kind {
                        NodeKind::Icon(_)=>("icon",json!({})),
                        // `offsetX`: from the inline start, `null` for a `Frameless` area.
                        NodeKind::ScrollArea(_)=>("scroll-area",json!({"offset":canvas.debug_scroll_offset(node.id),"offsetX":tree.presentation::<mikui_runtime::view_geometry::Frameless>(node.id).is_none().then(||canvas.debug_scroll_offset_x(node.id))})),
                        NodeKind::Image(image)=>("image",json!({"label":image.alt})),
                        NodeKind::TextField(f)=>("input",json!({"id":f.id,"placeholder":f.placeholder,"type":f.kind,"disabled":f.disabled,"required":f.required,"invalid":f.invalid,"focused":tree.focused_text_field()==Some(node.id),"direction":if tree.direction(node.id)==mikui_runtime::Direction::Rtl {"rtl"}else{"ltr"}})),
                        NodeKind::Button(b)=>("button",json!({
                            "label":b.details.as_ref().and_then(|d|d.accessible_name.as_deref()).unwrap_or(&b.label),
                            "disabled":b.disabled,
                            "copied":tree.presentation::<mikui_core::components::element_command::CopyState>(node.id).map(|s|s.copied),
                            "pressed":tree.presentation::<mikui_core::components::element_command::ButtonState>(node.id).and_then(|s|s.pressed),
                        })),
                        NodeKind::Custom{type_name,props} if type_name=="select" => {
                            use mikui_core::components::select::{self, Row};
                            let options = select::rows(props).filter_map(|row| match row {
                                Row::Group(_) => None,
                                Row::Option{index,label,disabled}=>{
                                    let meta=&props["option_meta"][index];
                                    Some(json!({"label":label,"disabled":disabled,"value":meta["value"],"group":meta["group"]}))
                                }
                            }).collect::<Vec<_>>();
                            let mut rows = vec![];
                            if let (Some([x,top,width,height]),Some(field))=(canvas.debug_value_bounds(node.id),tree.presentation::<mikui_style::element::ChoiceField>(node.id)) {
                                let step=field.row_height;
                                let choices=select::popup_rows(tree,node.id,props,(height/step).round() as usize);
                                for (i,row) in choices.enumerate() {
                                    let (label,index,disabled)=match row{
                                        Row::Group(label)=>(label,None,true),
                                        Row::Option{label,index,disabled}=>(label,Some(index),disabled)
                                    };
                                    rows.push(json!({"label":label,"index":index,"disabled":disabled,"x":x,
                                        "y":top+i as f32*step,"width":width,"height":step}));
                                }
                            }
                            ("select",json!({"id":props["id"],"open":props["open"],"label":props["label"],
                                "selected":select::selected_index(props),"value":select::selected_value(props),
                                "highlighted":props["highlighted"],"disabled":props["disabled"],"options":options,"rows":rows,
                                "name":mikui_runtime::tree_access_semantics(tree,node).name,
                                "invalid":select::is_invalid(tree,node.id),"direction":if tree.direction(node.id)==mikui_runtime::Direction::Rtl {"rtl"}else{"ltr"}}))
                        }
                        NodeKind::Custom{type_name,props} =>(type_name.as_str(),json!({
                            "id":props["id"],"disabled":props["disabled"],"checked":props["checked"],
                            "invalid":props["invalid"],"name":mikui_runtime::tree_access_semantics(tree,node).name,
                            "selected":props["selected"],"placeholder":props["placeholder"],"open":props["open"],"label":props["label"],
                            "value":props["value"],
                        })),
                        NodeKind::View(_) | NodeKind::Text(_)=>{
                            let attributes=&tree.presentation::<ElementAttributes>(node.id)?.0;
                            let attr=|name|attributes.iter().find(|(k,_)|*k==name).map(|(_,v)|v.as_str());
                            let access = tree.presentation::<mikui_runtime::AccessSemantics>(node.id);
                            let role = attr("role").or_else(||access.and_then(|s|match s.role {
                                mikui_runtime::AccessRole::Link=>Some("link"),
                                mikui_runtime::AccessRole::Status=>Some("status"),
                                mikui_runtime::AccessRole::Button=>Some("button"),
                                _=>None,
                            }));
                            (attr("role").or_else(||attr("data-slot"))?,json!({"slot":attr("data-slot"),"align":attr("data-align"),"role":role,"variant":attr("data-variant"),"hidden":attr("aria-hidden")==Some("true"),"shimmer":tree.presentation::<mikui_style::element::Shimmer>(node.id).is_some(),"label":attr("aria-label").or_else(||access.and_then(|s|s.name.as_deref())),"value":attr("aria-valuenow").or_else(||attr("data-value")),"invalid":attr("aria-invalid").map(|v|v=="true"),"checked":attr("aria-checked"),"pressed":attr("aria-pressed").map(|v|v=="true"),"selected":attr("aria-selected").map(|v|v=="true"),"active":attr("data-active")}))
                        }
                        _=>return None,
                    };
                    let r=layout.rect;
                    // Layouts are in paint order, where the thumb used last is last.
                    if data["slot"]=="slider-thumb" {
                        data["index"]=json!(node.parent.and_then(|id|tree.get(id)).and_then(|p|p.children.iter().position(|&id|id==node.id)));
                    }
                    if let Some(attrs) = tree.presentation::<ElementAttributes>(node.id) {
                        for (key,field) in [("data-slot","slot"),("data-active","active"),("data-message-id","id"),("data-current","current"),("aria-current","current"),("data-scroll-anchor","anchor"),("aria-busy","busy"),("aria-relevant","relevant"),("aria-disabled","disabledState"),("aria-valuemax","max"),("aria-keyshortcuts","shortcut"),("data-status","status")] {
                            if let Some((_,value))=attrs.0.iter().find(|(k,_)|*k==key){data[field]=json!(value);}
                        }
                        if attrs.0.iter().any(|(key,_)|*key=="data-message-id") {
                            data["textLength"]=json!(text_length(tree,node.id));
                            if let Some(preset)=tree.presentation::<mikui_core::headless::message_scroller::motion::Preset>(node.id) {
                                use mikui_core::headless::message_scroller::motion::Preset;
                                data["preset"]=json!(Preset::OPTIONS.iter().find(|p|&p.0==preset).map(|p|p.1));
                            }
                            if let Some(frame)=node.children.first().and_then(|id|tree.presentation::<mikui_style::element::PaintMotion>(*id)){
                                data["opacity"]=json!(frame.opacity);
                                data["translateX"]=json!(frame.x);
                                data["translateY"]=json!(frame.y);
                                data["scale"]=json!(frame.scale);
                                data["blur"]=json!(frame.blur);
                            }
                        }
                        if let Some(frame)=tree.presentation::<mikui_style::element::PaintMotion>(node.id) {
                            data["opacity"]=json!(frame.opacity);
                            data["translateY"]=json!(frame.y);
                        }
                        if let NodeKind::Text(text)=&node.kind{data["text"]=json!(text.content);}
                        if let Some((_,value)) = attrs.0.iter().find(|(k,_)| *k=="title") {
                            data["title"] = json!(value);
                        }
                    }
                    if let Some(link)=tree.binding::<mikui_core::headless::link::Link>(node.id) {
                        data["href"]=json!(link.href);
                        data["label"]=json!(link.name);
                        data["direction"]=json!(if tree.direction(node.id)==mikui_runtime::Direction::Rtl {"rtl"}else{"ltr"});
                        data["focused"]=json!(focused==Some([r.origin.x+r.size.width/2.,r.origin.y+r.size.height/2.]));
                    }
                    if let NodeKind::Button(b)=&node.kind{data["text"]=json!(b.label);}
                    // A tab and its panel are named by their text, as the DOM names them.
                    if matches!(kind,"tab"|"tabpanel") && data["label"].is_null() {data["label"]=json!(text_of(tree,node.id));}
                    if matches!(node.kind,NodeKind::View(_)) {
                        data["direction"]=json!(if tree.direction(node.id)==mikui_runtime::Direction::Rtl {"rtl"}else{"ltr"});
                        data["focused"]=json!(focused==Some([r.origin.x+r.size.width/2.,r.origin.y+r.size.height/2.]));
                    }
                    if kind=="slider" && !data["disabledState"].is_null() {data["disabled"]=json!(data["disabledState"]=="true");}
                    let mut parent=node.parent;
                    while let Some(ancestor)=parent.and_then(|id|tree.get(id)){
                        if let Some(example)=ancestor.class.raw().split_whitespace().find_map(|s|s.strip_prefix("sample-id-")){
                            data["example"]=json!(example);
                            break;
                        }
                        parent=ancestor.parent;
                    }
                    // A one-time code slot has its character in a child.
                    if let Some(paint)=painted.get(&node.id).or_else(||node.children.iter().find_map(|id|painted.get(id))) {
                        let mut text=paint.clone();
                        for key in ["textRect","caretX"] { data[key]=text[key].take(); }
                        if let Some(text)=text.as_object_mut() { text.remove("textRect"); text.remove("caretX"); }
                        data["text"]=text;
                        // What the node and its ancestors fade it by.
                        data["fade"]=json!(std::iter::successors(Some(node.id),|&id|tree.get(id).and_then(|n|n.parent))
                            .filter_map(|id|tree.get(id))
                            .map(|n|n.transform.opacity*tree.presentation::<mikui_style::element::PaintMotion>(n.id).map_or(1.,|m|m.opacity))
                            .product::<f32>());
                    }
                    // A popup Combobox keeps its editor under the closed trigger.
                    if matches!(&node.kind, NodeKind::Custom{props,..} if props["popup"]==true) {
                        data["popup"]=json!(true);
                    }
                    data["kind"]=json!(kind);
                    data["x"]=json!(r.origin.x);
                    data["y"]=json!(r.origin.y);
                    data["width"]=json!(r.size.width);
                    data["height"]=json!(r.size.height);
                    Some(data)
                }).collect::<Vec<_>>();
                json!(items).to_string()
            })
        })
    }

    /// Boxes of the viewer example rows, in canvas CSS pixels (#1303).
    #[wasm_bindgen]
    pub fn debug_example_rows() -> String {
        CANVAS_HANDLE.with_borrow(|slot| {
            let Some(canvas) = slot.as_ref() else {
                return "[]".into();
            };
            canvas.inspect(|tree, layouts| {
                let rows = layouts.iter().filter_map(|layout| {
                    let node = tree.get(layout.node)?;
                    let mut classes = node.class.raw().split_whitespace();
                    let button_row = classes.clone().any(|class| class == "button-sample-row");
                    let id = classes.find_map(|class| {
                        class.strip_prefix("sample-id-").or_else(|| {
                            class
                                .strip_prefix("button-sample-")
                                .filter(|&id| button_row && id != "row")
                        })
                    })?;
                    let r = layout.rect;
                    Some(serde_json::json!({"id":id,"x":r.origin.x,"y":r.origin.y,
                        "width":r.size.width,"height":r.size.height}))
                });
                serde_json::Value::Array(rows.collect()).to_string()
            })
        })
    }

    /// Each example's own box and the boxes inside it, from the layout result,
    /// in canvas CSS pixels. Containers paint no control, so no other function
    /// reports them.
    #[wasm_bindgen]
    pub fn debug_example_boxes() -> String {
        use mikui_runtime::{view_geometry::ElementAttributes, AppTree, NodeId, NodeKind};
        use std::collections::HashMap;
        fn describe(
            tree: &AppTree,
            boxes: &HashMap<NodeId, [f32; 4]>,
            id: NodeId,
        ) -> serde_json::Value {
            let Some(node) = tree.get(id) else {
                return serde_json::Value::Null;
            };
            let kind = match &node.kind {
                NodeKind::Custom { type_name, .. } => type_name.as_str(),
                NodeKind::Text(_) => "text",
                NodeKind::TextField(_) => "input",
                NodeKind::Button(_) => "button",
                _ => "view",
            };
            let slot = tree
                .presentation::<ElementAttributes>(id)
                .and_then(|attributes| attributes.0.iter().find(|(key, _)| *key == "data-slot"))
                .map(|(_, value)| value.as_str());
            let children: Vec<_> = node
                .children
                .iter()
                .map(|&child| describe(tree, boxes, child))
                .collect();
            serde_json::json!({"kind": kind, "slot": slot, "class": node.class.raw(),
                "box": boxes.get(&id), "children": children})
        }
        CANVAS_HANDLE.with_borrow(|slot| {
            let Some(canvas) = slot.as_ref() else {
                return "[]".into();
            };
            canvas.inspect(|tree, layouts| {
                let boxes: HashMap<_, _> = layouts
                    .iter()
                    .map(|layout| {
                        let r = layout.rect;
                        let rect = [r.origin.x, r.origin.y, r.size.width, r.size.height];
                        (layout.node, rect)
                    })
                    .collect();
                let has = |id: NodeId, class: &str| {
                    tree.get(id)
                        .is_some_and(|node| node.class.raw().split_whitespace().any(|c| c == class))
                };
                let examples = layouts.iter().filter_map(|layout| {
                    let row = tree.get(layout.node)?;
                    let id = row
                        .class
                        .raw()
                        .split_whitespace()
                        .find_map(|class| class.strip_prefix("sample-id-"))?;
                    // The row holds its top line and a column; the column holds
                    // the example's frame, which a centred row wraps once more.
                    let column = tree.get(*row.children.last()?)?;
                    let mut body = *column.children.first()?;
                    if has(body, "justify-center") {
                        body = *tree.get(body)?.children.first()?;
                    }
                    let example = *tree.get(body)?.children.first()?;
                    Some(serde_json::json!({"id": id, "example": describe(tree, &boxes, example)}))
                });
                serde_json::Value::Array(examples.collect()).to_string()
            })
        })
    }

    /// Show transitions at `milliseconds` of a clock the test moves.
    #[wasm_bindgen]
    pub fn debug_set_motion_time(milliseconds: Option<f64>) {
        CANVAS_HANDLE.with_borrow(|slot| {
            if let Some(canvas) = slot.as_ref() {
                canvas.debug_set_motion_time(milliseconds);
            }
        });
    }

    #[wasm_bindgen]
    pub fn debug_motion_running() -> Option<bool> {
        CANVAS_HANDLE.with_borrow(|slot| slot.as_ref().map(|canvas| canvas.debug_motion_running()))
    }

    /// Each custom node's properties, box, hit rects and painted shapes.
    #[wasm_bindgen]
    pub fn debug_painted_shapes() -> String {
        use mikui_runtime::NodeKind;
        CANVAS_HANDLE.with_borrow(|slot| {
            let Some(canvas) = slot.as_ref() else {
                return "null".into();
            };
            let painted = canvas.debug_painted_shapes();
            canvas.inspect(|tree, _| {
                let nodes = painted.into_iter().filter_map(|(id, mut node)| {
                    let NodeKind::Custom { type_name, props } = &tree.get(id)?.kind else {
                        return None;
                    };
                    node["kind"] = serde_json::json!(type_name);
                    node["props"] = props.clone();
                    Some(node)
                });
                serde_json::Value::Array(nodes.collect()).to_string()
            })
        })
    }

    /// Every Button, top to bottom.
    #[wasm_bindgen]
    pub fn debug_buttons() -> String {
        serde_json::Value::Array(
            top_to_bottom(|canvas| canvas.debug_painted_buttons()).unwrap_or_default(),
        )
        .to_string()
    }

    fn top_to_bottom(
        read: impl Fn(&mikui_web::canvas::CanvasHandle) -> Vec<serde_json::Value>,
    ) -> Option<Vec<serde_json::Value>> {
        CANVAS_HANDLE.with_borrow(|slot| {
            let mut painted = read(slot.as_ref()?);
            painted.sort_by(|a, b| {
                a["box"][1]
                    .as_f64()
                    .partial_cmp(&b["box"][1].as_f64())
                    .unwrap()
            });
            Some(painted)
        })
    }

    fn named(painted: Option<Vec<serde_json::Value>>, names: Vec<String>) -> String {
        let Some(painted) = painted.filter(|painted| painted.len() == names.len()) else {
            return "null".into();
        };
        let named = painted.into_iter().zip(names).map(|(mut control, name)| {
            control["props"] = serde_json::json!({"id": name, "disabled": control["disabled"]});
            control
        });
        serde_json::Value::Array(named.collect()).to_string()
    }

    /// Each Button of the specimens shown, top to bottom, named by its axes.
    #[wasm_bindgen]
    pub fn debug_painted_buttons() -> String {
        named(
            top_to_bottom(|canvas| canvas.debug_painted_buttons()),
            super::viewer_button_specimens::shown_names(),
        )
    }

    /// Each Badge of the specimens shown, as the Buttons are reported.
    #[wasm_bindgen]
    pub fn debug_painted_badges() -> String {
        named(
            top_to_bottom(|canvas| canvas.debug_painted_badges()),
            super::viewer_badge_specimens::shown_names(),
        )
    }

    /// What is painted turning, and the Buttons and Badges that hold it.
    #[wasm_bindgen]
    pub fn debug_painted_turns() -> String {
        CANVAS_HANDLE.with_borrow(|slot| {
            let Some(canvas) = slot.as_ref() else {
                return "null".into();
            };
            let mut holders = canvas.debug_painted_buttons();
            holders.extend(canvas.debug_painted_badges());
            serde_json::json!({ "turns": canvas.debug_painted_turns(), "holders": holders })
                .to_string()
        })
    }

    /// Each view with the class `class`, as `debug_painted_shapes` reports a
    /// node, with the control inside it.
    #[wasm_bindgen]
    pub fn debug_painted_views(class: &str) -> String {
        CANVAS_HANDLE.with_borrow(|slot| {
            let Some(canvas) = slot.as_ref() else {
                return "null".into();
            };
            let painted = canvas.debug_painted_views(class);
            let nodes: Vec<_> = painted.into_iter().map(|(_, node)| node).collect();
            serde_json::Value::Array(nodes).to_string()
        })
    }

    /// Each Slider's parts, as `debug_painted_shapes` reports a node.
    #[wasm_bindgen]
    pub fn debug_painted_sliders() -> String {
        CANVAS_HANDLE.with_borrow(|slot| {
            slot.as_ref().map_or_else(
                || "null".into(),
                |canvas| serde_json::Value::Array(canvas.debug_painted_sliders()).to_string(),
            )
        })
    }

    /// Each Tabs' parts and what is painted around them.
    #[wasm_bindgen]
    pub fn debug_painted_tabs() -> String {
        CANVAS_HANDLE.with_borrow(|slot| {
            slot.as_ref().map_or_else(
                || "null".into(),
                |canvas| serde_json::Value::Array(canvas.debug_painted_tabs()).to_string(),
            )
        })
    }

    /// Each Card's box, the boxes of its parts and the shapes painted for it.
    #[wasm_bindgen]
    pub fn debug_painted_cards() -> String {
        CANVAS_HANDLE.with_borrow(|slot| {
            slot.as_ref().map_or_else(
                || "null".into(),
                |canvas| serde_json::Value::Array(canvas.debug_painted_cards()).to_string(),
            )
        })
    }

    /// Each Table's parts and the shapes painted for it.
    #[wasm_bindgen]
    pub fn debug_painted_tables() -> String {
        CANVAS_HANDLE.with_borrow(|slot| {
            slot.as_ref().map_or_else(
                || "null".into(),
                |canvas| serde_json::Value::Array(canvas.debug_painted_tables()).to_string(),
            )
        })
    }

    /// Each Select list's state, as the canvas holds it.
    #[wasm_bindgen]
    pub fn debug_select_lists() -> String {
        CANVAS_HANDLE.with_borrow(|slot| {
            slot.as_ref()
                .map_or_else(|| "null".into(), |canvas| canvas.debug_select_lists())
        })
    }

    /// Test/debug introspection only.
    #[wasm_bindgen]
    pub fn debug_select_paint() -> String {
        CANVAS_HANDLE.with_borrow(|slot| {
            slot.as_ref()
                .map_or_else(|| "null".into(), |canvas| canvas.debug_select_paint())
        })
    }

    /// What the painter was given for each custom node, with its kind and the
    /// example it is in.
    #[wasm_bindgen]
    pub fn debug_painted_nodes() -> String {
        use mikui_runtime::NodeKind;
        CANVAS_HANDLE.with_borrow(|slot| {
            let Some(canvas) = slot.as_ref() else {
                return "null".into();
            };
            let (linear, painted) = canvas.debug_painted_nodes();
            canvas.inspect(|tree, _| {
                let nodes = painted.iter().filter_map(|(id, quads)| {
                    let node = tree.get(*id)?;
                    let NodeKind::Custom { type_name, .. } = &node.kind else {
                        return None;
                    };
                    let example = std::iter::successors(node.parent, |id| tree.get(*id)?.parent)
                        .filter_map(|id| tree.get(id))
                        .find_map(|node| {
                            let mut classes = node.class.raw().split_whitespace();
                            classes.find_map(|class| class.strip_prefix("sample-id-"))
                        });
                    Some(serde_json::json!(
                        {"kind": type_name, "example": example, "quads": quads}
                    ))
                });
                let nodes: Vec<_> = nodes.collect();
                serde_json::json!({"linear": linear, "nodes": nodes}).to_string()
            })
        })
    }

    #[wasm_bindgen]
    pub fn debug_dropdown_menus() -> String {
        debug_anchored_overlays()
    }

    #[wasm_bindgen]
    pub fn debug_anchored_overlays() -> String {
        use mikui_core::components::overlay::{self, Bounds};
        use mikui_runtime::{view_geometry::ElementAttributes, NodeKind};
        use serde_json::json;
        CANVAS_HANDLE.with_borrow(|slot| {
            let Some(canvas) = slot.as_ref() else { return "{}".into() };
            let [x,y,width,height] = canvas.debug_overlay_viewport();
            let focused = canvas.debug_focused_control_center();
            canvas.inspect(|tree, layouts| {
                let viewport = Bounds { x,y,width,height };
                let layers = overlay::layers(tree,viewport);
                let mut controls = Vec::new();
                for layout in layouts {
                    let id = layout.node;
                    if !overlay::routed(tree,id) { continue; }
                    let Some(node) = tree.get(id) else { continue };
                    let attr = |name| tree.presentation::<ElementAttributes>(id)?
                        .0.iter().find(|(k,_)| *k == name).map(|(_,value)|value.as_str());
                    let name = match &node.kind {
                        NodeKind::Button(props) => props.label.as_str(),
                        _ => attr("aria-label").unwrap_or_default(),
                    };
                    let r = layout.rect;
                    let x = r.origin.x + r.size.width / 2.;
                    let y = r.origin.y + r.size.height / 2.;
                    let layer = layers.iter().rposition(|l| overlay::contains(tree,l.panel,id));
                    let example=std::iter::successors(node.parent,|id|tree.get(*id)?.parent)
                        .filter_map(|id|tree.get(id)).find_map(|n|n.class.raw().split_whitespace().find_map(|t|t.strip_prefix("sample-id-")));
                    let href=tree.binding::<mikui_core::headless::link::Link>(id).map(|link|link.href.as_str());
                    let icon=node.children.iter().any(|id|tree.get(*id).is_some_and(|node|matches!(node.kind,NodeKind::Icon(_))));
                    controls.push(json!({
                        "example":example,"href":href,"icon":icon,
                        "name":name,"x":x,"y":y,"width":r.size.width,"height":r.size.height,
                        "slot":attr("data-slot"), "role":attr("role"), "variant":attr("data-variant"),
                        "tabindex":attr("tabindex"), "expanded":overlay::expanded(tree,id),
                        "layer":layer, "checked":attr("aria-checked").map(|v| v=="true"),
                        "disabled":attr("aria-disabled")==Some("true"), "focused":focused==Some([x,y]),
                    }));
                }
                let rects = layers.iter().filter_map(|l| {
                    let r=layouts.iter().find(|layout| layout.node==l.panel)?.rect;
                    Some(json!({"x":r.origin.x,"y":r.origin.y,"width":r.size.width,"height":r.size.height}))
                }).collect::<Vec<_>>();
                json!({"controls":controls,"layers":rects,"openLayers":layers.len()}).to_string()
            })
        })
    }

    #[wasm_bindgen]
    pub fn debug_drawers() -> String {
        CANVAS_HANDLE.with_borrow(|slot| {
            slot.as_ref()
                .map_or_else(|| "{}".into(), super::viewer_drawer::inspect)
        })
    }

    /// Every painted text and its lines, for browser checks.
    #[wasm_bindgen]
    pub fn debug_texts() -> String {
        CANVAS_HANDLE.with_borrow(|slot| {
            slot.as_ref()
                .map_or_else(|| "[]".into(), mikui_web::canvas::CanvasHandle::debug_texts)
        })
    }

    /// Generic modal control state and measured input bounds for browser checks.
    #[wasm_bindgen]
    pub fn debug_dialogs() -> String {
        CANVAS_HANDLE.with_borrow(|slot| {
            slot.as_ref().map_or_else(
                || "[]".into(),
                mikui_web::canvas::CanvasHandle::debug_dialogs,
            )
        })
    }

    /// Combobox control state and measured input bounds for browser checks.
    #[wasm_bindgen]
    pub fn debug_comboboxes() -> String {
        CANVAS_HANDLE.with_borrow(|slot| {
            slot.as_ref().map_or_else(
                || "[]".into(),
                mikui_web::canvas::CanvasHandle::debug_comboboxes,
            )
        })
    }

    /// Chart control state and measured input bounds for browser checks.
    #[wasm_bindgen]
    pub fn debug_charts() -> String {
        CANVAS_HANDLE.with_borrow(|slot| {
            slot.as_ref().map_or_else(
                || "[]".into(),
                mikui_web::canvas::CanvasHandle::debug_charts,
            )
        })
    }

    /// Overlay state for trusted Bubble browser interaction checks.
    #[wasm_bindgen]
    pub fn debug_overlay() -> String {
        CANVAS_HANDLE.with_borrow(|slot| {
            slot.as_ref().map_or_else(
                || "null".into(),
                mikui_web::canvas::CanvasHandle::debug_overlay,
            )
        })
    }

    /// Attached menu hit geometry, for the CDP checks.
    #[wasm_bindgen]
    pub fn debug_dropdown() -> String {
        CANVAS_HANDLE.with_borrow(|slot| {
            slot.as_ref().map_or_else(
                || "null".into(),
                mikui_web::canvas::CanvasHandle::debug_dropdown,
            )
        })
    }

    /// Data table state and control geometry for browser checks.
    #[wasm_bindgen]
    pub fn debug_data_tables() -> String {
        CANVAS_HANDLE.with_borrow(|slot| {
            slot.as_ref()
                .map_or_else(|| "[]".into(), super::viewer_data_table::debug_data_tables)
        })
    }

    /// Code block state and control geometry for browser checks.
    #[wasm_bindgen]
    pub fn debug_code_blocks() -> String {
        CANVAS_HANDLE.with_borrow(|slot| {
            slot.as_ref()
                .map_or_else(|| "[]".into(), super::viewer_code_block::debug_canvas)
        })
    }

    /// Carousel selection and control geometry for browser checks.
    #[wasm_bindgen]
    pub fn debug_carousels() -> String {
        CANVAS_HANDLE.with_borrow(|slot| {
            slot.as_ref()
                .map_or_else(|| "[]".into(), super::viewer_carousel::debug_carousels)
        })
    }

    /// Accordion trigger state and measured hit geometry for browser checks.
    #[wasm_bindgen]
    pub fn debug_disclosures() -> String {
        CANVAS_HANDLE.with_borrow(|slot| {
            slot.as_ref().map_or_else(
                || "[]".into(),
                mikui_web::canvas::CanvasHandle::debug_disclosures,
            )
        })
    }

    /// Alert Dialog trigger state and measured hit geometry for browser checks.
    #[wasm_bindgen]
    pub fn debug_alert_dialogs() -> String {
        CANVAS_HANDLE.with_borrow(|slot| {
            slot.as_ref().map_or_else(
                || "[]".into(),
                mikui_web::canvas::CanvasHandle::debug_alert_dialogs,
            )
        })
    }

    /// Calendar state and hit geometry for browser checks.
    #[wasm_bindgen]
    pub fn debug_calendars() -> String {
        CANVAS_HANDLE.with(|slot| {
            slot.borrow().as_ref().map_or_else(
                || "[]".into(),
                mikui_web::canvas::CanvasHandle::debug_calendars,
            )
        })
    }

    /// The focused control's box in canvas CSS pixels, without its ring, for
    /// the canvas focus check.
    #[wasm_bindgen]
    pub fn debug_focused_rect() -> Vec<f32> {
        CANVAS_HANDLE.with_borrow(|slot| {
            slot.as_ref()
                .and_then(mikui_web::canvas::CanvasHandle::debug_focused_rect)
                .map_or_else(Vec::new, |rect| rect.to_vec())
        })
    }

    macro_rules! canvas_focus_reads {
        ($($name:ident: $type:ty),*) => {$(
            #[wasm_bindgen]
            pub fn $name() -> $type {
                CANVAS_HANDLE.with_borrow(|slot| {
                    slot.as_ref()
                        .map(mikui_web::canvas::CanvasHandle::$name)
                        .unwrap_or_default()
                })
            }
        )*};
    }
    canvas_focus_reads!(
        debug_focused_clips: Vec<f32>,
        debug_scroll_offsets: Vec<f32>,
        debug_caret_visible: bool,
        debug_focused_text: Vec<f32>
    );

    /// Test/debug coordinates for hitting the focused control by pointer.
    #[wasm_bindgen]
    pub fn debug_focused_control_center() -> Vec<f32> {
        CANVAS_HANDLE.with(|cell| {
            cell.borrow()
                .as_ref()
                .and_then(mikui_web::canvas::CanvasHandle::debug_focused_control_center)
                .map_or_else(Vec::new, |center| center.to_vec())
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
                handle.set_theme(canvas_theme(value.as_deref()));
            }
        });
    }

    #[wasm_bindgen]
    pub fn set_animation_time(seconds: Option<f32>) {
        CANVAS_HANDLE.with_borrow(|slot| {
            if let Some(handle) = slot {
                handle.set_animation_time(seconds);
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

    /// Reports whether the most recently presented frame used readable sRGB.
    #[wasm_bindgen]
    pub fn debug_uses_readable_srgb() -> bool {
        CANVAS_HANDLE.with(|cell| {
            cell.borrow()
                .as_ref()
                .is_some_and(|handle| handle.active_render_mode() == CanvasRenderMode::ReadableSrgb)
        })
    }

    /// Fixture trigger + test/debug entry point (#385) — see
    /// [`mikui_web::canvas::CanvasHandle::debug_open_confirm_dialog`]. A
    /// no-op before `canvas_start` has mounted, same convention as
    /// [`debug_is_armed`] — this fixture's own `webgpu.html` only ever
    /// calls it after `canvas_start` resolves.
    #[wasm_bindgen]
    pub fn debug_open_confirm_dialog(message: String) {
        CANVAS_HANDLE.with(|cell| {
            if let Some(handle) = cell.borrow().as_ref() {
                handle.debug_open_confirm_dialog(&message);
            }
        });
    }

    /// Test/debug introspection only (#385) — see
    /// [`mikui_web::canvas::CanvasHandle::debug_confirm_dialog_is_open`].
    /// `false` (rather than a panic) before `canvas_start` has mounted,
    /// same convention as [`debug_is_armed`].
    #[wasm_bindgen]
    pub fn debug_confirm_dialog_is_open() -> bool {
        CANVAS_HANDLE.with(|cell| {
            cell.borrow()
                .as_ref()
                .is_some_and(|h| h.debug_confirm_dialog_is_open())
        })
    }

    /// Test/debug introspection only (#385) — see
    /// [`mikui_web::canvas::CanvasHandle::debug_confirm_dialog_trapped_focus`].
    /// Empty string (rather than a panic) before `canvas_start` has
    /// mounted, same convention as [`debug_is_armed`].
    #[wasm_bindgen]
    pub fn debug_confirm_dialog_trapped_focus() -> String {
        CANVAS_HANDLE.with(|cell| {
            cell.borrow()
                .as_ref()
                .map(|h| h.debug_confirm_dialog_trapped_focus())
                .unwrap_or_default()
        })
    }

    /// Test/debug introspection only (#385) — see
    /// [`mikui_web::canvas::CanvasHandle::debug_confirm_dialog_result`].
    /// Empty string (rather than a panic) before `canvas_start` has
    /// mounted, same convention as [`debug_is_armed`].
    #[wasm_bindgen]
    pub fn debug_confirm_dialog_result() -> String {
        CANVAS_HANDLE.with(|cell| {
            cell.borrow()
                .as_ref()
                .map(|h| h.debug_confirm_dialog_result())
                .unwrap_or_default()
        })
    }

    /// Test/debug introspection only (#385 review round 3) — see
    /// [`mikui_web::canvas::CanvasHandle::
    /// debug_confirm_dialog_gesture_owned_after_close`]. `false` (rather
    /// than a panic) before `canvas_start` has mounted, same convention
    /// as [`debug_is_armed`].
    #[wasm_bindgen]
    pub fn debug_confirm_dialog_gesture_owned_after_close() -> bool {
        CANVAS_HANDLE.with(|cell| {
            cell.borrow()
                .as_ref()
                .is_some_and(|h| h.debug_confirm_dialog_gesture_owned_after_close())
        })
    }

    /// Test/debug introspection only (#385 review round 6) — see
    /// [`mikui_web::canvas::CanvasHandle::debug_confirm_dialog_ok_rect`].
    /// Empty string (rather than a panic) before `canvas_start` has
    /// mounted, same convention as [`debug_is_armed`].
    #[wasm_bindgen]
    pub fn debug_confirm_dialog_ok_rect() -> String {
        CANVAS_HANDLE.with(|cell| {
            cell.borrow()
                .as_ref()
                .map(|h| h.debug_confirm_dialog_ok_rect())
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
        super::read_motion_preference();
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
        // page-margin wrapper. #587: `harness: true` — this pane is paired
        // with `shadcn.html` in the same page (`webgpu.html`/`index.html`)
        // for pixel-level diffing, so it keeps the `parity-*` marker
        // classes `canvas_root()`'s own doc comment describes.
        CONTEXT_MENU_SELECTIONS.with_borrow_mut(Vec::clear);
        // #461: opt-in, small focus-capture scene. Reuse the real Input
        // row and its recipes/fonts while avoiding unrelated showcase work
        // during temporal capture. The default parity pane stays intact.
        let selected = super::viewer::selected();
        if selected.is_some() {
            super::install_component_styles(&document)?;
        }
        let root = if let Some(id) = selected.as_deref() {
            super::viewer::scene(id)
        } else if query_param("focusCapture").as_deref() == Some("1") {
            mikui_core::components::View::new()
                .class("flex flex-col p-6")
                .child(super::inputs(true))
        } else {
            super::canvas_root_with_checkbox_geometry(
                true,
                query_param("checkboxGeometry").as_deref() != Some("legacy"),
            )
        };
        let mut core = mikui_core::components::Mikui::new()
            .register::<super::viewer_button_specimens::Marked>()
            .register::<super::viewer_table_specimens::Rows>()
            .child(root);
        if selected.as_deref() == Some("tabs-placed") {
            super::viewer_tabs_specimens::size_boxes(core.tree_mut());
        }
        if matches!(selected.as_deref(), Some("combobox" | "date-picker")) {
            use super::viewer_browser_widths::{apply, measure};
            apply(core.tree_mut(), measure(&document)?);
        }
        let mut registry = WgpuRendererRegistry::with_defaults();
        if query_param("checkboxPaint").as_deref() == Some("measured") {
            // Track trusted input on this fixture canvas. The renderer retains
            // visibility on same-control pointer clicks, like Chrome's DOM
            // Checkbox, but suppresses it on pointer focus to another control.
            let keyboard = std::rc::Rc::new(std::cell::Cell::new(false));
            for (event, value) in [("keydown", true), ("pointerdown", false)] {
                let keyboard = keyboard.clone();
                let listener = wasm_bindgen::closure::Closure::<dyn FnMut(web_sys::Event)>::new(
                    move |event: web_sys::Event| {
                        if event.is_trusted() {
                            keyboard.set(value);
                        }
                    },
                );
                canvas
                    .add_event_listener_with_callback(event, listener.as_ref().unchecked_ref())?;
                listener.forget();
            }
            registry.register(
                super::checkbox_paint::CheckboxPaint::new(move || keyboard.get())
                    .with_reference_indicator(
                        query_param("checkboxIndicator").as_deref() == Some("reference"),
                    ),
            );
        }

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

        if matches!(
            selected.as_deref(),
            Some(
                "button"
                    | "accordion"
                    | "alert"
                    | "alert-dialog"
                    | "aspect-ratio"
                    | "date-picker"
                    | "dialog"
                    | "context-menu"
                    | "direction"
                    | "drawer"
                    | "dropdown-menu"
                    | "empty"
                    | "field"
                    | "hover-card"
                    | "input"
                    | "input-group"
                    | "input-otp"
                    | "item"
                    | "kbd"
                    | "label"
                    | "marker"
                    | "menubar"
                    | "native-select"
                    | "navigation-menu"
                    | "pagination"
                    | "popover"
                    | "progress"
                    | "questionnaire"
                    | "radio-group"
                    | "scroll-area"
                    | "select"
                    | "separator"
                    | "table"
                    | "sheet"
                    | "sidebar"
                    | "skeleton"
                    | "slider"
                    | "spinner"
                    | "switch"
                    | "tabs"
                    | "data-table"
                    | "command"
                    | "combobox"
                    | "collapsible"
                    | "code-block"
                    | "checkbox"
                    | "chart"
                    | "carousel"
                    | "calendar"
                    | "card"
                    | "avatar"
                    | "breadcrumb"
                    | "badge"
                    | "text-input"
            )
        ) {
            super::viewer_rtl::configure_bidi_labels(
                &mut text_system,
                &[lato_font_id, lato_medium_font_id, lato_bold_font_id],
                &[],
            )
            .map_err(JsValue::from_str)?;
        }
        if matches!(selected.as_deref(), Some("bubble" | "message")) {
            super::viewer_bubble::configure_emoji_labels(
                &mut text_system,
                &[lato_font_id, lato_medium_font_id, lato_bold_font_id],
            )
            .map_err(JsValue::from_str)?;
        }
        let avatar_menu = if selected.as_deref() == Some("avatar") {
            Some(
                super::viewer_avatar::canvas_menu_trigger(&core)
                    .ok_or_else(|| JsValue::from_str("Avatar menu trigger unavailable"))?,
            )
        } else {
            None
        };
        let command_dialogs = if selected.as_deref() == Some("command") {
            super::viewer_command::canvas_dialog_triggers(&core)
        } else {
            Vec::new()
        };
        let date_picker_targets = if selected.as_deref() == Some("date-picker") {
            super::viewer_date_picker::canvas_picker_targets(&core)
        } else {
            Vec::new()
        };

        let attachment_preview = if selected.as_deref() == Some("attachment") {
            Some(
                super::viewer_attachment::canvas_preview_trigger(&core)
                    .ok_or_else(|| JsValue::from_str("Attachment trigger unavailable"))?,
            )
        } else {
            None
        };
        let row_menus = if selected.as_deref() == Some("data-table") {
            super::viewer_data_table::canvas_menus(&core)
        } else if selected.as_deref() == Some("breadcrumb") {
            super::viewer_breadcrumb::canvas_menus(&core)
        } else {
            Vec::new()
        };
        let initial_theme = canvas_theme(query_param("theme").as_deref());
        // Fixture-only lane probe for Checkbox captures. Keep the normal
        // registered-font path as the default; exercise actual bitmap GPU
        // rendering with BitmapTextSystem and no Slug font IDs.
        let checkbox_bitmap = query_param("checkboxText").as_deref() == Some("bitmap");
        let text_system: Box<dyn mikui_text::TextSystem> = if checkbox_bitmap {
            Box::new(mikui_text::BitmapTextSystem::new())
        } else {
            Box::new(text_system)
        };
        KEPT_LAYOUTS.set(text_system.layout_store().cloned());
        let render_mode = match query_param("canvasRenderMode").as_deref() {
            Some("direct") => CanvasRenderMode::Direct,
            _ => CanvasRenderMode::ReadableSrgb,
        };
        let handle = mount_with_render_mode(
            canvas,
            core,
            registry,
            initial_theme,
            text_system,
            (!checkbox_bitmap).then_some(lato_font_id),
            (!checkbox_bitmap).then_some(lato_bold_font_id),
            (!checkbox_bitmap).then_some(lato_medium_font_id),
            render_mode,
        )
        .await
        .map_err(JsValue::from)?;

        if matches!(
            selected.as_deref(),
            Some("bubble" | "drawer" | "marker" | "questionnaire")
        ) {
            super::viewer_toast::mount()?;
        }
        if let Some(trigger) = avatar_menu {
            super::viewer_avatar::canvas_menu(&handle, trigger)?;
        }
        if !command_dialogs.is_empty() {
            super::viewer_command::mount_canvas_dialogs(&handle, command_dialogs)?;
        }
        if !date_picker_targets.is_empty() {
            super::viewer_date_picker::mount_canvas_pickers(&handle, date_picker_targets)?;
        }

        if let Some(trigger) = attachment_preview {
            super::viewer_attachment::mount_canvas_preview(&handle, trigger)?;
        }
        for menu in row_menus {
            handle
                .attach_dropdown(menu)
                .map_err(|error| JsValue::from_str(&error.to_string()))?;
        }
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
            message_handle.set_theme(canvas_theme(value.as_deref()));
        }) as Box<dyn FnMut(web_sys::MessageEvent)>);
        window.add_event_listener_with_callback("message", onmessage.as_ref().unchecked_ref())?;
        onmessage.forget();

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    /// #276: the native per-component capture builds the same shared recipe
    /// as the DOM pane and refuses ids it cannot render.
    #[test]
    fn native_component_root_wraps_the_input_group_recipe_and_rejects_unknown_ids() {
        use mikui_core::layout::Direction;
        assert!(super::native_component_root("input-group", true, Direction::Ltr, 80).is_some());
        assert!(super::native_component_root("input", true, Direction::Ltr, 80).is_some());
        assert!(super::native_component_root("popover", true, Direction::Ltr, 80).is_none());
        assert!(super::native_component_root("", true, Direction::Ltr, 80).is_none());
        let core = mikui_core::components::Mikui::new()
            .child(super::native_component_root("input-group", true, Direction::Ltr, 80).unwrap());
        let groups = core
            .tree()
            .nodes()
            .filter(|node| node.class.raw().starts_with("input-group "))
            .count();
        assert_eq!(groups, 3, "inline, textarea and disabled groups");
    }

    /// #1214: each compared family renders from the function the DOM page mounts.
    #[test]
    fn native_component_root_builds_the_six_compared_families() {
        use mikui_core::layout::Direction;
        for (id, marker) in [
            ("card", "parity-card"),
            ("button", "parity-btn-focus-target"),
            ("input", "parity-input-focus-target"),
            ("badge", "parity-badge"),
            ("scroll", "parity-scroll"),
            ("scroll-area", "parity-scroll"),
            ("toggle", "parity-toggle-group"),
            ("toggle-group", "parity-toggle-group"),
        ] {
            let root = super::native_component_root(id, true, Direction::Ltr, 80)
                .unwrap_or_else(|| panic!("{id} is supported"));
            let core = mikui_core::components::Mikui::new().child(root);
            assert!(
                core.tree()
                    .nodes()
                    .any(|n| n.class.raw().split_whitespace().any(|c| c == marker)),
                "{id}: no {marker} node"
            );
        }
    }

    #[test]
    fn native_component_root_scopes_every_group_to_the_requested_direction() {
        use mikui_core::layout::Direction;
        for requested in [Direction::Ltr, Direction::Rtl] {
            let core = mikui_core::components::Mikui::new()
                .child(super::native_component_root("input-group", true, requested, 80).unwrap());
            let tree = core.tree();
            let groups: Vec<_> = tree
                .nodes()
                .filter(|node| node.class.raw().starts_with("input-group "))
                .map(|node| node.id)
                .collect();
            assert_eq!(groups.len(), 3);
            for id in groups {
                assert_eq!(tree.direction(id), requested);
            }
        }
    }

    use super::*;
    use mikui_graphics::{Color, WgpuTheme};
    use mikui_runtime::{NodeId, NodeKind};

    #[test]
    fn canvas_theme_changes_only_page_opacity() {
        for value in [None, Some("light"), Some("dark")] {
            let original = theme_for(value);
            let mut canvas = canvas_theme(value);
            assert_eq!(canvas.tokens.surface.a, 1.0);
            canvas.tokens.surface.a = original.tokens.surface.a;
            assert_eq!(canvas, original);
        }
    }

    #[test]
    fn browser_checkbox_geometry_changes_only_box_size_and_retains_native_defaults() {
        use mikui_graphics::{walk_app_tree, Primitive, Size, WalkOptions, WgpuRendererRegistry};
        use mikui_text::BitmapTextSystem;
        use std::collections::HashMap;

        for measured in [false, true] {
            let app = Mikui::new().child(checkbox_row(true, measured));
            let text = BitmapTextSystem::new();
            let options = WalkOptions {
                viewport: Size::new(400.0, 100.0),
                theme: light_theme(),
                text_system: &text,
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
                blend_space: mikui_graphics::BlendSpace::SrgbDirect,
            };
            let out = walk_app_tree(app.tree(), &WgpuRendererRegistry::with_defaults(), &options)
                .expect("Checkbox row walks");
            let boxes: Vec<_> = app.tree().nodes().filter(|n|
                matches!(&n.kind, NodeKind::Custom { type_name, .. } if type_name == "checkbox")
            ).collect();
            assert_eq!(boxes.len(), 4);
            let size = Size::new(
                if measured { 16.0 } else { 18.0 },
                if measured { 16.0 } else { 18.0 },
            );
            for (i, node) in boxes.iter().enumerate() {
                let rect = out.layouts.iter().find(|l| l.node == node.id).unwrap().rect;
                assert_eq!(rect.size, size, "actual resolved box {i}");
                let hit = out.hit_tests.iter().find(|h| h.node == node.id).unwrap();
                assert_eq!(hit.rect, rect.expand(6.0), "hit padding remains 6px");
                assert_eq!(hit.disabled, i == 3);
                assert!(
                    out.scene
                        .primitives
                        .iter()
                        .any(|p| matches!(p, Primitive::Quad(q) if q.rect == rect)),
                    "painter uses the resolved box, not an 18px fallback"
                );
            }
        }
        // The native fixture and DOM builder keep the unsized row. This is
        // a browser-fixture candidate, not a change to the shared default.
        for root in [canvas_root(false), canvas_root(true), checkboxes(true)] {
            let app = Mikui::new().child(root);
            for node in app.tree().nodes().filter(|n|
                matches!(&n.kind, NodeKind::Custom { type_name, .. } if type_name == "checkbox")
            ) {
                assert!(!node.class.raw().split_whitespace().any(|c| c == "w-4" || c == "h-4"));
            }
        }
    }

    /// #504 regression: `light_theme()` must set its own `primary`/
    /// `primary_foreground` rather than silently inheriting
    /// `WgpuTheme::default()`'s dark-theme pair (near-white/near-black) —
    /// the root cause of the wrong-color selection highlight this issue
    /// fixes (every direct `primary`/`primary_foreground` consumer,
    /// selection included, was reading the dark palette's values even in
    /// light mode).
    #[test]
    fn light_theme_overrides_primary_pair_away_from_dark_default() {
        let dark_tokens = WgpuTheme::dark().tokens;
        let light_tokens = light_theme().tokens;
        assert_ne!(
            light_tokens.primary, dark_tokens.primary,
            "light_theme() must not inherit the dark default's `primary`"
        );
        assert_ne!(
            light_tokens.primary_foreground, dark_tokens.primary_foreground,
            "light_theme() must not inherit the dark default's `primary_foreground`"
        );
        // shadcn's light-mode pair is the *inverse* of dark mode's: a
        // near-black `primary` or`primary-foreground` reads `r < 0.15`,
        // same bound #366's own `default_theme_primary_matches_shadcn_
        // near_white` test (in `mikui_graphics::theme`) uses for the dark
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
    /// (`mikui_graphics::theme::WgpuTheme::button_style`), same shape as
    /// the `primary` test just above.
    #[test]
    fn light_theme_overrides_accent_pair_away_from_dark_default() {
        let dark_tokens = WgpuTheme::dark().tokens;
        let light_tokens = light_theme().tokens;
        assert_ne!(
            light_tokens.accent, dark_tokens.accent,
            "light_theme() must not inherit the dark default's `accent`"
        );
        assert_ne!(
            light_tokens.accent_foreground, dark_tokens.accent_foreground,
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
    /// token the idle fill itself paints — not the raw `tokens.secondary`
    /// token directly. `button_secondary_idle_fill` is its own hand-picked
    /// token (no shadcn CSS-variable analogue), distinct from
    /// `tokens.secondary` (sourced from `mikui-style`'s catalog, #549), so
    /// dimming `tokens.secondary` directly would resolve against the
    /// wrong color family entirely — the exact shape of bug #504 fixed
    /// for `primary`, just caught one token family over before it
    /// shipped. Asserts the real end-to-end call through
    /// `WgpuTheme::button_style` on `light_theme()` itself, not just the
    /// token values in isolation.
    #[test]
    fn light_theme_secondary_button_hover_tracks_its_own_idle_fill_not_the_raw_secondary_token() {
        use mikui_graphics::theme::{ButtonSize, ButtonVariant};

        let theme = light_theme();
        assert_ne!(
            theme.tokens.button_secondary_idle_fill, theme.tokens.secondary,
            "fixture must actually distinguish idle_fill from the raw \
             (different-token-family) value for this test to mean anything"
        );
        let secondary = theme.button_style(ButtonVariant::Secondary, ButtonSize::Default);
        assert_eq!(
            secondary.active_fill,
            theme.tokens.button_secondary_idle_fill.multiply_alpha(0.8),
            "active_fill must dim idle_fill, not tokens.secondary directly"
        );
        assert!(
            secondary.active_fill.r > 0.5,
            "a light-theme Secondary button's hover fill must stay light, \
             got {}",
            secondary.active_fill.r
        );
    }

    /// #504: `dark_theme()` is `WgpuTheme::default()` verbatim — confirms
    /// the light-theme fix above doesn't regress dark mode's own
    /// (already-correct) `primary`/`primary_foreground` pair.
    #[test]
    fn dark_theme_primary_pair_is_unchanged_from_default() {
        let dark_default_tokens = WgpuTheme::dark().tokens;
        let dark_tokens = dark_theme().tokens;
        assert_eq!(dark_tokens.primary, dark_default_tokens.primary);
        assert_eq!(
            dark_tokens.primary_foreground,
            dark_default_tokens.primary_foreground
        );
    }

    /// #509, same shape as the `primary` test just above: `dark_theme()`
    /// must leave `accent`/`accent_foreground` unchanged from
    /// `WgpuTheme::default()` too.
    #[test]
    fn dark_theme_accent_pair_is_unchanged_from_default() {
        let dark_default_tokens = WgpuTheme::dark().tokens;
        let dark_tokens = dark_theme().tokens;
        assert_eq!(dark_tokens.accent, dark_default_tokens.accent);
        assert_eq!(
            dark_tokens.accent_foreground,
            dark_default_tokens.accent_foreground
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

    /// #374 review round 5 / #483: the base shape `canvas_demo::
    /// canvas_start` derives from — `canvas_root()`'s `p-6` page-margin wrapper
    /// included, so this host-side harness walks the same tree the real
    /// canvas pane does. `mikui_web::canvas::CanvasApp::rebuild_and_render`
    /// still grows the `<canvas>` element itself to match this tree's
    /// natural content height, so this pane needs no page-level *scroll*
    /// chrome of its own any more than the DOM pane does — #483's wrapper
    /// is a margin, not a scroll container. #587: `harness: true`, matching
    /// `canvas_demo::canvas_start`'s marker setting — this suite's existing
    /// `parity-*`-class assertions (e.g.
    /// `fixture_has_one_scroll_area_with_ten_rows`) pin that real pane's
    /// shape; `canvas_root_without_harness_drops_every_parity_class_but_
    /// keeps_the_same_shape` below covers the `harness: false` side
    /// separately.
    fn fixture() -> Mikui {
        Mikui::new().child(canvas_root(true))
    }

    /// #517 regression: pins `light_theme()`'s corrected `--ring`/
    /// `--destructive` resolutions against their exact shadcn light-mode
    /// oklch conversions, so a future edit can't silently reintroduce the
    /// dark-mode values this issue found leaking into the light palette
    /// (salmon/light-red invalid borders, a too-dark focus ring — see that
    /// function's own `#517` doc comments for the full conversion math).
    /// `crates/graphics/src/walker.rs`'s own tests (e.g.
    /// `text_field_focus_ring_tints_destructive_when_invalid`,
    /// `invalid_text_field_uses_the_destructive_stroke_color`) already
    /// cover that `primary_ring`/`destructive` correctly *propagate* to the
    /// focus ring/invalid border for any theme; this test only pins that
    /// `light_theme()` feeds them the *right* colors.
    #[test]
    fn light_theme_ring_and_destructive_match_shadcns_light_mode_tokens() {
        let theme = light_theme();
        // Within 8-bit rounding of the oklch-catalog conversion, not a
        // bit-exact hand-rounded literal (#549 switched these from
        // hand-picked literals to `oklch_to_color(ColorTokens::light()
        // .ring/.destructive)`).
        let close = |a: f32, b: f32| (a - b).abs() < 0.002;
        assert!(
            close(theme.tokens.primary_ring.r, 0.6302),
            "--ring: oklch(0.708 0 0), not the dark palette's darker \
             oklch(0.556 0 0) — got {}",
            theme.tokens.primary_ring.r
        );
        assert!(
            close(theme.tokens.destructive.r, 0.9065)
                && close(theme.tokens.destructive.g, 0.0)
                && close(theme.tokens.destructive.b, 0.0422),
            "--destructive: oklch(0.577 0.245 27.325), not the dark \
             palette's lighter/less-saturated oklch(0.704 0.191 22.216) — \
             got {:?}",
            theme.tokens.destructive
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
        // Within 8-bit rounding of the oklch-catalog conversion — see
        // `light_theme_ring_and_destructive_match_shadcns_light_mode_tokens`'s
        // own comment on why this isn't a bit-exact literal.
        let close = |a: f32, b: f32| (a - b).abs() < 0.002;
        assert!(
            close(theme.tokens.button_default_idle_fill.r, 0.0905),
            "light-mode --primary: oklch(0.205 0 0), not the dark \
             palette's near-white oklch(0.922 0 0) — got {}",
            theme.tokens.button_default_idle_fill.r
        );
        assert!(
            close(theme.tokens.button_default_idle_label.r, 0.9803),
            "light-mode --primary-foreground: oklch(0.985 0 0), not the \
             dark palette's near-black oklch(0.205 0 0) — got {}",
            theme.tokens.button_default_idle_label.r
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

    /// #517 sanity check: `dark_theme()` is `WgpuTheme::dark()` verbatim
    /// (see its own one-line body) — the light-mode fix above must never
    /// touch the dark palette's own, already-correct `--ring`/
    /// `--destructive` resolutions. #520 extends this: `dark_theme()`'s
    /// focused-input border must also track `WgpuTheme::dark()`'s own
    /// (now shadcn-matching) `input_focus_stroke`.
    #[test]
    fn dark_theme_ring_and_destructive_are_unaffected_by_the_light_mode_fix() {
        let dark = dark_theme();
        let dark_default = WgpuTheme::dark();
        assert_eq!(dark.tokens.primary_ring, dark_default.tokens.primary_ring);
        assert_eq!(dark.tokens.destructive, dark_default.tokens.destructive);
        assert_eq!(
            dark.tokens.input_focus_stroke,
            dark_default.tokens.primary_ring
        );
    }

    /// #506 review round 7/8/10: real-Chrome-measured ground truth for a
    /// disabled `Default` button sitting directly on the page surface (no
    /// `Card` behind it) in `shadcn.html` itself, light theme only — fill
    /// ≈ rgb(138, 138, 138), label ≈ rgb(252, 252, 252). Walked through
    /// the real embedded/browser path (`root_backdrop: None`,
    /// `BlendSpace::SrgbDirect` — CSS/browser alpha compositing never
    /// linearizes, the one half of round 7's claim round 8 did NOT
    /// retract; see `BlendSpace`'s own doc for the native half that was
    /// wrong) — not `crates/graphics`'s own unit tests, which exercise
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
    /// `BlendSpace` for a genuinely translucent input — see `mikui_graphics`'s
    /// own `composite_over_respects_the_requested_blend_space` for a
    /// dedicated discriminator.
    #[test]
    fn disabled_default_button_on_the_page_surface_matches_shadcns_measured_pixels_in_light_theme()
    {
        use mikui_graphics::{
            walk_app_tree, BlendSpace, Primitive, Size, WalkOptions, WgpuRendererRegistry,
        };
        use mikui_text::BitmapTextSystem;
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
        use mikui_graphics::{
            walk_app_tree, BlendSpace, Primitive, Size, WalkOptions, WgpuRendererRegistry,
        };
        use mikui_text::BitmapTextSystem;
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
        use mikui_graphics::{
            walk_app_tree, BlendSpace, Primitive, Size, WalkOptions, WgpuRendererRegistry,
        };
        use mikui_text::BitmapTextSystem;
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
        // same primitive `mikui_graphics::components::blend_channel` applies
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
    fn fixture_has_one_card_and_nine_buttons() {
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
        assert_eq!(
            button_count, 24,
            "card footer (2) + button row (4) + menu triggers (3) + pagination (7) \
             + command items (3) + context menu items (3) + alert dialog actions (2)"
        );
    }

    #[test]
    fn exactly_one_button_is_disabled() {
        let app = fixture();
        let disabled_count = app
            .tree()
            .nodes()
            .filter(|node| matches!(&node.kind, NodeKind::Button(b) if b.disabled))
            .count();
        assert_eq!(
            disabled_count, 2,
            "the 'Disabled' button, plus #582's pagination current-page \
             button (page 5 of 20 has neither Previous nor Next disabled)"
        );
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
    /// so `mikui-graphics::walker::text_font_size_px` fell back to
    /// `TextVariant::Body`'s 16px default instead of the 14px shadcn's real
    /// `CardTitle`/`CardContent` actually render (inherited from the page's
    /// `body { font-size: 14px }`, which the canvas has no equivalent of).
    /// The title also needs `leading-none` — shadcn's real `CardTitle`
    /// carries that one explicitly (not via inheritance) — or the title
    /// takes the 20px line paired with 14px (see `walker.rs`'s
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
            // Each Select's closed list scrolls on its own.
            .filter(|node| !node.class.raw().contains("select-viewport"))
            .count();
        assert_eq!(scroll_areas, 1, "exactly one ScrollArea node");

        let rows = app
            .tree()
            .nodes()
            .filter(|node| node.class.raw().contains("parity-scroll-item"))
            .count();
        assert_eq!(rows, 10, "ten rows, taller than the bounded box");
    }

    /// #587: `examples/native-showcase` has no `shadcn.html` counterpart to
    /// pair fixture-only `parity-*` marker classes against, so
    /// `canvas_root(false)` must drop every one of them while keeping the
    /// tree's shape (node count/kind/order) and every real layout utility
    /// class (`flex`, `gap-*`, `text-sm`, …) byte-identical to the
    /// `harness: true` tree — otherwise this stops being the same
    /// byte-identical-tree guarantee `canvas_root()`'s own doc comment
    /// promises, just with fewer classes.
    #[test]
    fn canvas_root_without_harness_drops_every_parity_class_but_keeps_the_same_shape() {
        let harness_app = Mikui::new().child(canvas_root(true));
        let plain_app = Mikui::new().child(canvas_root(false));

        let harness_classes: Vec<String> = harness_app
            .tree()
            .nodes()
            .map(|node| node.class.raw().to_string())
            .collect();
        let plain_classes: Vec<String> = plain_app
            .tree()
            .nodes()
            .map(|node| node.class.raw().to_string())
            .collect();

        assert_eq!(
            harness_classes.len(),
            plain_classes.len(),
            "harness: false must not add/remove any node"
        );
        assert!(
            harness_classes
                .iter()
                .any(|c| c.split_whitespace().any(|t| t.starts_with("parity-"))),
            "sanity: the harness: true tree must actually carry parity-* \
             classes, or this test proves nothing"
        );

        for (harness_class, plain_class) in harness_classes.iter().zip(plain_classes.iter()) {
            assert!(
                !plain_class
                    .split_whitespace()
                    .any(|t| t.starts_with("parity-")),
                "harness: false must drop every parity-* token, got {plain_class:?}"
            );

            let harness_non_parity: Vec<&str> = harness_class
                .split_whitespace()
                .filter(|t| !t.starts_with("parity-"))
                .collect();
            let plain_tokens: Vec<&str> = plain_class.split_whitespace().collect();
            assert_eq!(
                harness_non_parity, plain_tokens,
                "every non-parity-* utility class must survive unchanged \
                 (harness={harness_class:?}, plain={plain_class:?})"
            );
        }
    }

    /// #374 host-side (no browser/WebGPU needed) regression coverage for
    /// the canvas-pane layout fix, the real-font fix, and the `shrink-0`
    /// fix (review round 2): walks the exact same `fixture()` shape
    /// `canvas_demo::canvas_start` mounts through `mikui-graphics`'s real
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
        use mikui_graphics::{
            rect_contains, walk_app_tree, NodeLayout, Point, Primitive, Rect, Size, WalkOptions,
            WalkOutput, WgpuRendererRegistry, WgpuTheme,
        };
        use mikui_text::{CompositeTextSystem, FontId};
        use mikui_vector::{SlugBlobCache, SlugConfig};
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
                blend_space: mikui_graphics::BlendSpace::SrgbDirect,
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
        // `mikui_graphics::natural_content_height` (shared between that method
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
            let natural_height =
                mikui_graphics::natural_content_height(app.tree(), &output.layouts);
            assert!(
                natural_height > 413.0 + 0.5,
                "sanity: this fixture's natural content height ({natural_height}) \
                 must actually exceed a 413px viewport, or `CanvasApp::\
                 rebuild_and_render`'s grow-the-canvas fix (#374 review \
                 round 5) has nothing to prove itself against"
            );
            // #580/#271/#274: the ScrollArea stopped being this fixture's
            // bottommost top-level sibling once the Badge/Toggle/Slider/
            // Toggle-Group rows, the menu triggers, and the Table were
            // appended after it (`canvas_root()`'s own doc comment) — the
            // correct natural content height is now whichever top-level
            // row's own box reaches furthest down, plus `canvas_root()`'s
            // own #483 `p-6` bottom padding (24px), not the ScrollArea's
            // bottom edge specifically. A natural height noticeably taller
            // than this is exactly the symptom of accidentally counting
            // the ScrollArea's own unclamped children instead of stopping
            // at its clipped box.
            const PAGE_MARGIN_PX: f32 = 24.0;
            let canvas_root_wrapper = app
                .tree()
                .get(app.tree().root())
                .unwrap()
                .children
                .first()
                .copied()
                .expect("fixture()'s root has canvas_root()'s own View as its one child");
            let top_level_rows = &app.tree().get(canvas_root_wrapper).unwrap().children;
            let last_row_bottom = top_level_rows
                .iter()
                .map(|&id| {
                    output
                        .layouts
                        .iter()
                        .find(|layout| layout.node == id)
                        .map(|layout| layout.rect.origin.y + layout.rect.size.height)
                        .expect("every top-level row has a layout rect")
                })
                .fold(f32::MIN, f32::max)
                + PAGE_MARGIN_PX;
            assert!(
                (natural_height - last_row_bottom).abs() < 0.5,
                "natural content height ({natural_height}) must equal the \
                 bottommost top-level row's own box's bottom edge plus the \
                 #483 page margin ({last_row_bottom}), not reach past it \
                 into the ScrollArea's own clipped, independently-\
                 scrollable children"
            );
            // The ScrollArea itself must still be the row that was
            // asserted above this edit — a sanity check that the new
            // trailing rows didn't accidentally reflow it taller than the
            // page.
            assert!(
                too_short_rect.origin.y + too_short_rect.size.height <= last_row_bottom + 0.5,
                "the ScrollArea's own bottom edge must not exceed the \
                 fixture's overall bottommost row"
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
        // Each row is `py-2 px-3` around 14px text. The DOM pane inherits
        // `tokens.css`'s `line-height: 1.5`, so the row says
        // `leading-normal`: 21 + 16 = 37px, plus a 1px `border-b` on all
        // rows but the last. 9 × 38 + 37 = 379.
        const EXPECTED_CONTENT_LEN_PX: f32 = 379.0;
        assert!(
            (content_len - EXPECTED_CONTENT_LEN_PX).abs() < 0.5,
            "row pitch must match the fixture's own spec (9 × 38px \
             bordered rows + 1 × 37px unbordered last row = \
             {EXPECTED_CONTENT_LEN_PX}px total), got {content_len}px"
        );

        // Font (#374 root cause #2): every button label must survive as a
        // real Slug glyph once a font is registered, mirroring
        // `crates/graphics/src/walker.rs`'s own #311 guard — a fallback to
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
            mikui_graphics::FontWeight::Bold,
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
            mikui_graphics::FontWeight::Medium,
            "a themed Button's label must resolve to FontWeight::Medium"
        );

        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let expanded = mikui_graphics::slug_text::expand_slug_text(
            &output.scene.primitives,
            Some(font_id),
            Some(bold_font_id),
            Some(medium_font_id),
            mikui_text::HintingMode::None,
            1.0,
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

    /// #654: `badges()`'s own row (`flex flex-wrap gap-2`) used to force
    /// every badge into a flat 80px box regardless of its label — six
    /// short labels (New/Beta/Error/Draft/Muted/Link) at 80px each plus
    /// five 8px gaps summed to 520px of reserved width, wider than the
    /// DOM/shadcn reference's own tightly-fit pills ever need, and visibly
    /// different from it once `measure_custom`'s `"badge"` arm reserves
    /// each badge's own real-glyph-measured content box instead (same
    /// fix `measure_custom_sizes_a_badge_to_its_own_real_label_width`,
    /// `crates/graphics/src/walker.rs`, covers at the `measure_custom` layer
    /// directly). Walks the real `badges(false)` fixture at the same
    /// 1265px canvas viewport width
    /// `canvas_walker_lays_out_the_footer_buttons_side_by_side_with_a_bounded_scroll_area`
    /// above documents for this crate's canvas pane, and checks the row
    /// end to end: every badge lands on the same row (the `flex-wrap`
    /// container never had to wrap six short labels onto a second line),
    /// and the row's total reserved width is now meaningfully narrower
    /// than the old flat-80px total — not just "fits", which could pass
    /// vacuously at a wide-enough viewport even with the pre-#654 boxes.
    #[test]
    fn badges_row_fits_on_one_line_narrower_than_the_old_fixed_width_total() {
        use mikui_graphics::{
            walk_app_tree, BlendSpace, Primitive, Size, WalkOptions, WgpuRendererRegistry,
        };
        use mikui_text::BitmapTextSystem;
        use std::collections::HashMap;

        let text_system = BitmapTextSystem::new();
        let registry = WgpuRendererRegistry::with_defaults();
        let app = Mikui::new().child(badges(false));
        let options = WalkOptions {
            viewport: Size::new(1265.0, 600.0),
            theme: WgpuTheme::default(),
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
            blend_space: BlendSpace::Linear,
        };
        let out = walk_app_tree(app.tree(), &registry, &options).expect("walk");

        // Read all six emitted label boxes: Ghost/Link have no Slug chrome.
        // Restore their horizontal padding to measure the same outer row extent
        // as the original Quad-based check, including the transparent variants.
        let padding = options
            .theme
            .badge_style(
                mikui_graphics::theme::BadgeVariant::Default,
                mikui_graphics::theme::BadgeSize::Default,
            )
            .padding;
        let badge_labels: Vec<_> = out
            .scene
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Text(text) => Some(text),
                _ => None,
            })
            .collect();
        assert_eq!(
            badge_labels
                .iter()
                .map(|text| text.content.as_str())
                .collect::<Vec<_>>(),
            ["New", "Beta", "Error", "Draft", "Muted", "Link"],
            "badges() declares exactly six badges in paint order"
        );

        let first_y = badge_labels[0].rect.origin.y;
        assert!(
            badge_labels
                .iter()
                .all(|text| (text.rect.origin.y - first_y).abs() < 0.5),
            "all six short-label badges must land on the same row — a \
             flex-wrap container wrapping any of them here would mean the \
             row is still reserving more width per badge than it needs: {:?}",
            badge_labels
                .iter()
                .map(|text| text.rect)
                .collect::<Vec<_>>()
        );

        let row_extent = badge_labels
            .iter()
            .map(|text| text.rect.width_end() + padding.right)
            .fold(0.0_f32, f32::max)
            - badge_labels
                .iter()
                .map(|text| text.rect.origin.x - padding.left)
                .fold(f32::INFINITY, f32::min);
        const OLD_FIXED_WIDTH_TOTAL_PX: f32 = 6.0 * 80.0 + 5.0 * 8.0; // 520px
        assert!(
            row_extent < OLD_FIXED_WIDTH_TOTAL_PX - 40.0,
            "six short-label badges' real content box must reserve \
             meaningfully less total width ({row_extent}px) than the old \
             flat-80px-per-badge total ({OLD_FIXED_WIDTH_TOTAL_PX}px) — \
             otherwise this fix isn't actually shrinking anything"
        );
    }

    /// #525: host-side (no browser needed) bisection of the canvas-vs-DOM
    /// content-height gap #518 found — walks `canvas_root(true)` at the
    /// exact 900x1000 viewport `webgpu-smoke.mjs`'s checks 22/24 already
    /// use, and pins each top-level row's own height against either the
    /// DOM pane's real CSS recipe for it (a genuine parity claim), or —
    /// for the rows where the walker's current value provably, for a
    /// documented and currently-unresolved reason, diverges from it — the
    /// walker's own current value instead, as a regression guard only,
    /// never mistaken for the former. The same pinned-exact-pixel style
    /// #432/#528/#580's own fixture edits already use elsewhere in this
    /// file, not a live `mikui.html` capture here, since the whole point
    /// is a browser-free regression gate `webgpu-smoke.mjs` (browser-
    /// dependent) can't give.
    ///
    /// Measured directly against a real `mikui.html?theme=light` render at
    /// this same 900x1000 window (`getBoundingClientRect()` per row, light
    /// theme — matching this walk's own `WgpuTheme::default()`) to find
    /// these numbers:
    ///
    /// | row               | DOM (mikui.html) | canvas (pre-#525 fix) | canvas (post-fix) |
    /// |-------------------|-------------------|------------------------|---------------------|
    /// | card              | 197 (by the CSS)  | 196                    | 195 (known gap, see below) |
    /// | button-row        | 36                | 36                     | 36                  |
    /// | input-row         | 180               | 180                    | 180                 |
    /// | scroll-area       | 192               | 192                    | 192 (explicit h-48) |
    /// | badge-row         | 22                | 22                     | 22                  |
    /// | toggle-row        | 21                | 24                     | 24 (`h-6`, kept)    |
    /// | slider-row        | 24                | 24                     | 24 (measured)       |
    /// | toggle-group-row  | 36                | 32                     | 36 (**this fix**)   |
    ///
    /// `card`'s 2px gap is **real and understood, not fixed here**:
    /// `crates/web/styles.css`'s `.card` rule carries a real `border: 1px
    /// solid var(--border, ...)` (line 18); `examples/shadcn-parity/
    /// tokens.css`'s global `* { box-sizing: border-box; }` reset means an
    /// *explicit*-height box (e.g. `button-row`'s `h-9` buttons, `input-
    /// row`'s `h-9` fields — both of which also carry a real border and
    /// still match exactly above) absorbs its own border inside that
    /// stated height, but `.card` sets no explicit height at all — it's
    /// `auto`-sized from its content — and CSS's auto-height algorithm
    /// always adds a block's border *outside* its content+padding box
    /// regardless of `box-sizing` (border-box only changes how an
    /// *explicit* size is interpreted, never how much extra space `auto`
    /// gets). That's exactly this gap's 2px: one top + one bottom border.
    /// Summing the walker's own recipe by hand (`py-6` top 24, the
    /// header's `title` 14 `leading-none`, `gap-2` 8, `description` 20
    /// `text-sm`'s paired line, `gap-6` 24, `content` 21 `leading-normal`,
    /// `gap-6` 24, `footer` 36 `h-9` buttons, `py-6` bottom 24) comes to
    /// exactly 195 — the walker's own content+padding total, with no
    /// border added, confirming the walker (unlike the DOM) never reserves
    /// space for a Card's border at all.
    ///
    /// Fixing this for real means `mikui-layout`'s auto-height sizing
    /// would need to know a node's border width and add it outside the
    /// content+padding box the way CSS does — but `crates/layout/src/`
    /// has **no border-width concept whatsoever** today, for any node
    /// kind, not just `Card` (grepped for `border_width`/`stroke_width`:
    /// zero hits) — a Card's border lives purely in
    /// `crate::theme::CardStyle`/`crate::components::card`, a renderer/
    /// theme concept the layout engine never sees. Teaching the layout
    /// engine about border width at all is a cross-cutting box-model
    /// change (affecting every `Card` consumer in this workspace, not
    /// just this fixture), well past this issue's own bisect-and-fix-the-
    /// CSS-recipe-divergences scope. Tracked here, explicitly, as a real
    /// known gap rather than asserted as (false) DOM parity or waved off
    /// as noise — the assertion below pins the walker's own current,
    /// internally-consistent value (195) as a regression guard only.
    ///
    /// `toggle-row` is a *different* kind of gap, and also deliberately
    /// **not** asserted against the DOM column above: the canvas toggle row
    /// is given a whole-pixel height (see `canvas_root`). The assertion below
    /// pins the walker's own `h-6` against an accidental regression.
    ///
    /// `toggle-group-row` was the one real, CSS-governed divergence this
    /// bisection found: `mikui-web`'s `SegmentedSelect` renders as a
    /// plain, fully CSS-styled `<button>` (`crates/web/src/render.rs`'s
    /// `render_segmented_select`, `crates/web/styles.css`'s
    /// `.segmented-select-option { height: 2.25rem }` — real shadcn `h-9`,
    /// *not* a native-widget default), so unlike `toggle-row`/`slider-row`
    /// above there is a principled DOM-sourced target height to match.
    /// `crate::components::SEGMENTED_SELECT_HEIGHT_PX`'s pre-fix `32.0` had
    /// no CSS source at all; this issue's fix corrects it to `36.0`
    /// (`2.25rem`) — see `crates/graphics/src/components/segmented_select.rs`'s
    /// `DEFAULT_HEIGHT_PX` doc comment for the same derivation.
    #[test]
    fn canvas_walker_row_heights_match_the_dom_panes_css_recipe_or_a_documented_gap() {
        use mikui_graphics::{
            walk_app_tree, NodeLayout, Size, WalkOptions, WgpuRendererRegistry, WgpuTheme,
        };
        use mikui_text::CompositeTextSystem;
        use std::collections::HashMap;

        const LATO: &[u8] =
            include_bytes!("../../../crates/text/tests/fixtures/lato/Lato-Regular.ttf");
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

        let app = fixture();
        let registry = WgpuRendererRegistry::with_defaults();
        let options = WalkOptions {
            // 900x1000: the exact window `webgpu-smoke.mjs`'s checks 22/24
            // already drive for this fixture's `#518` content-height
            // regression coverage, so this test's own numbers stay
            // checkable against that real-browser run.
            viewport: Size::new(900.0, 1000.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: Some(font_id),
            slug_font_id_bold: Some(bold_font_id),
            slug_font_id_medium: Some(medium_font_id),
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &HashMap::new(),
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: mikui_graphics::BlendSpace::SrgbDirect,
        };
        let output = walk_app_tree(app.tree(), &registry, &options).expect("walk (#525 diag)");

        let canvas_root_wrapper = app
            .tree()
            .get(app.tree().root())
            .unwrap()
            .children
            .first()
            .copied()
            .expect("fixture()'s root has canvas_root()'s own View as its one child");
        let top_level_rows = &app.tree().get(canvas_root_wrapper).unwrap().children;

        // `DomMatch`: this row's height is expected to (and does) equal
        // the DOM pane's own real CSS recipe — a genuine parity claim.
        // `KnownGap`: this row's height is pinned to the walker's own
        // current, internally-consistent value only, as a regression
        // guard — explicitly *not* a DOM-parity claim, because the gap
        // from the DOM number in this test's own doc comment is real and
        // (for now) unresolved, not noise. Never conflate the two: an
        // honest future fix that *closes* a `KnownGap` row's gap (e.g.
        // teaching `mikui-layout` about `card`'s border) must update that
        // row's own pinned value here, not be rejected by a false
        // DOM-parity assertion.
        enum RowParity {
            DomMatch(f32),
            KnownGap(f32),
        }
        let expectations: [(&str, RowParity); 28] = [
            // #525 review: *not* DOM parity — see this test's own doc
            // comment on `card`'s real, unresolved `.card { border: 1px
            // solid }` (`crates/web/styles.css:18`) gap.
            ("card", RowParity::KnownGap(195.0)),
            ("button-row", RowParity::DomMatch(36.0)),
            ("input-row", RowParity::DomMatch(180.0)),
            ("scroll-area", RowParity::DomMatch(192.0)),
            ("badge-row", RowParity::DomMatch(22.0)),
            ("toggle-row", RowParity::KnownGap(24.0)),
            // The measured heights of the reference's two Sliders and the gap.
            ("slider-row", RowParity::DomMatch(24.0)),
            ("toggle-group-row", RowParity::DomMatch(36.0)),
            // #271: `menu_triggers` carries no `parity-*` markers and has
            // no `shadcn.html` counterpart of its own to claim parity
            // against — walker's own current value only, same convention
            // as `toggle-row`/`slider-row` above.
            ("menu-triggers", RowParity::KnownGap(36.0)),
            // The height of the DOM pane's table: a head row of 40, four rows
            // of 36, and the lines between them, 3.5 in collapsed borders.
            ("table-row", RowParity::DomMatch(187.5)),
            // #581 added seven new rows total (checkbox/radio-group/
            // separator/label/textarea/tabs/select). Five of those seven
            // (every one except separator and select, which get their own
            // `DomMatch` entries below) are pinned here as `KnownGap` (the
            // walker's own current value, a regression guard only)
            // rather than `DomMatch` — unlike the #580 batch above, no
            // one has run `compare-computed-styles.mjs` against
            // `shadcn.html`'s real `checkbox.tsx`/`radio-group.tsx`/
            // `separator.tsx`/`label.tsx`/`textarea.tsx`/`tabs.tsx`
            // markup yet to confirm these numbers actually
            // equal that CSS recipe — see `mikui.css`'s own
            // `.parity-checkbox-row` etc. doc comment for why this is a
            // plain row-layout recipe, not a proven pixel-parity claim.
            ("checkbox-row", RowParity::KnownGap(18.0)),
            ("radio-group-row", RowParity::KnownGap(72.0)),
            // shadcn's own `separator.tsx` is `h-px` (1px) for a
            // horizontal rule — this one genuinely does match that CSS
            // recipe, not just the walker's own current value.
            ("separator-row", RowParity::DomMatch(1.0)),
            ("label-row", RowParity::KnownGap(48.0)),
            ("textarea-row", RowParity::KnownGap(260.0)),
            // #581: same "no one has run compare-computed-styles.mjs
            // against shadcn.html's real tabs.tsx markup yet"
            // reasoning as the checkbox/radio-group/label/textarea rows
            // above — pinned as a regression guard only.
            ("tabs-row", RowParity::KnownGap(136.0)),
            // The measured height of the reference's trigger (#1367).
            ("select-row", RowParity::DomMatch(32.0)),
            ("alert-row", RowParity::KnownGap(136.0)),
            ("skeleton-row", RowParity::KnownGap(44.0)),
            ("breadcrumb-row", RowParity::KnownGap(20.0)),
            ("avatar-row", RowParity::KnownGap(24.0)),
            ("collapsible-row", RowParity::KnownGap(104.0)),
            ("accordion-row", RowParity::KnownGap(119.0)),
            ("pagination-row", RowParity::KnownGap(36.0)),
            ("input-otp-row", RowParity::KnownGap(40.0)),
            ("command-row", RowParity::KnownGap(144.0)),
            // Closed by default: the content `View` collapses to zero,
            // so this row is just the trigger `<button>`'s own height —
            // the same real `btn`/`h-9` (36px) recipe `button-row`'s own
            // `DomMatch` above already pins, not a gap of its own.
            ("context-menu-row", RowParity::DomMatch(36.0)),
            // #672 round 2: same reasoning as `context-menu-row` just
            // above — closed by default, content collapses to zero, so
            // this row is just the trigger `<button>`'s own real
            // `btn`/`h-9` (36px) height.
            ("alert-dialog-row", RowParity::DomMatch(36.0)),
        ];

        assert_eq!(
            top_level_rows.len(),
            expectations.len(),
            "canvas_root()'s own top-level row count must match this test's \
             own row list, or a row was added/removed without updating this \
             bisection"
        );
        for ((name, parity), &id) in expectations.iter().zip(top_level_rows.iter()) {
            let height = output
                .layouts
                .iter()
                .find(|NodeLayout { node, .. }| *node == id)
                .map(|l| l.rect.size.height)
                .unwrap_or_else(|| panic!("no layout rect for row {name:?}"));
            let (expected, kind) = match parity {
                RowParity::DomMatch(h) => (*h, "DOM CSS recipe"),
                RowParity::KnownGap(h) => {
                    (*h, "walker's own current value, NOT a DOM-parity claim — see this test's own doc comment")
                }
            };
            assert!(
                (height - expected).abs() < 0.5,
                "row {name:?}: expected height {expected} ({kind}), got {height}"
            );
        }

        // The sum of the pinned rows and their margins.
        let natural_height = mikui_graphics::natural_content_height(app.tree(), &output.layouts);
        assert!(
            (natural_height - 2934.5).abs() < 0.5,
            "natural content height must reflect every pinned row height \
             above plus its own mt-6 margin, plus the #483 p-6 top/bottom \
             page margin — got {natural_height}"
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
        use mikui_graphics::{
            walk_app_tree, BlendSpace, NodeLayout, Primitive, Size, WalkOptions,
            WgpuRendererRegistry, WgpuTheme,
        };
        use mikui_text::CompositeTextSystem;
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

        // The reference's bar: a 10 px track, found by its width.
        const SCROLLBAR_TRACK_WIDTH_PX: f32 = 10.0;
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
        // The track is flush with the inner side of the border.
        let hairline = WgpuTheme::default().tokens.spacing.stroke_width_hairline;
        let track_right_edge = track.origin.x + track.size.width;
        let box_right_edge = scroll_rect.origin.x + scroll_rect.size.width - hairline;
        assert!(
            (track_right_edge - box_right_edge).abs() < 0.5,
            "scrollbar track must sit at the ScrollArea box's own \
             border-inset right edge ({box_right_edge}), not the full \
             canvas's — got track {track:?}"
        );
        assert!(
            (track.origin.y - scroll_rect.origin.y - hairline).abs() < 0.5
                && (track.size.height - scroll_rect.size.height + 2.0 * hairline).abs() < 0.5,
            "scrollbar track must run the whole inner height of the box \
             {scroll_rect:?} — got track {track:?}"
        );
    }
}

#[cfg(target_arch = "wasm32")]
fn read_motion_preference() {
    if let Some(query) = web_sys::window().and_then(|w| {
        w.match_media("(prefers-reduced-motion: reduce)")
            .ok()
            .flatten()
    }) {
        use wasm_bindgen::{closure::Closure, JsCast};
        mikui_runtime::animation::set_reduced_motion(query.matches());
        // Each pane owns one media query for the lifetime of its document.
        let current = query.clone();
        let change = Closure::<dyn FnMut()>::new(move || {
            mikui_runtime::animation::set_reduced_motion(current.matches());
        });
        if query
            .add_event_listener_with_callback("change", change.as_ref().unchecked_ref())
            .is_ok()
        {
            change.forget();
        }
    }
}
