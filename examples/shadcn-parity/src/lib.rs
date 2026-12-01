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
#[cfg(any(test, target_arch = "wasm32"))]
use mikui_core::prelude::*;

/// Card: header (title + description), content, and a two-button footer —
/// the shadcn `Card`/`CardHeader`/`CardTitle`/`CardDescription`/
/// `CardContent`/`CardFooter` slots, mirrored in `shadcn.html`.
#[cfg(any(test, target_arch = "wasm32"))]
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
fn card() -> Card {
    Card::new()
        // `py-6` = `mikui.css`'s `padding-block: 1.5rem` (top/bottom only —
        // the card's own left/right inset comes from each child row's own
        // `px-6` below, matching `padding-inline` on those same rows, not
        // the card itself).
        .class("parity-card flex flex-col gap-6 py-6")
        .child(
            // `px-6` = that same file's `.parity-card-header`'s
            // `padding-inline: 1.5rem`.
            View::new()
                .class("parity-card-header flex flex-col gap-2 px-6")
                .child(Text::new("Team members").class("parity-card-title"))
                .child(
                    Text::new("Invite teammates to collaborate.").class("parity-card-description"),
                ),
        )
        // #374 known gap: `.parity-card-content`'s own `padding-inline:
        // 1.5rem` has no canvas-pane equivalent here — `mikui-layout` only
        // resolves padding on a container (`View`/`Card`/`ScrollArea`), not
        // a bare `Text` leaf (`crates/layout/src/flex.rs`'s `layout_
        // container` is the only `padding_x_px`/`padding_y_px` caller) — so
        // this line's text sits flush against the card's own edge instead
        // of inset like the header/footer rows either side of it. Filed as
        // a follow-up rather than restructuring this leaf into a wrapping
        // `View` just to carry padding, which the issue doesn't ask for.
        .child(Text::new("3 members · 2 pending invites").class("parity-card-content"))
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
#[cfg(any(test, target_arch = "wasm32"))]
fn buttons() -> View {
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
#[cfg(any(test, target_arch = "wasm32"))]
fn inputs() -> View {
    // `mt-6` = `mikui.css`'s `.parity-input-row { margin-top: 1.5rem }`.
    View::new()
        .class("parity-input-row flex flex-col gap-3 mt-6")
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
#[cfg(any(test, target_arch = "wasm32"))]
fn scroll_area() -> ScrollArea {
    // `h-48` = 192px = `mikui.css`'s `.scroll-area.parity-scroll { height:
    // 12rem }` — without a bounded height the canvas pane's `ScrollArea`
    // has nothing to clip against, so all 10 rows render unclipped (#374).
    // `mt-6` = that file's `margin-top: 1.5rem`. `flex flex-col gap-4`
    // approximates (no exact equivalent — see `card()`'s "known gap" note
    // above: a `Text` leaf can't carry its own padding here) each row's
    // `.parity-scroll-item { padding: 0.5rem 0.75rem }` vertical inset as
    // an inter-row gap instead, so the box's row density is closer to the
    // DOM pane's rather than every row packed edge-to-edge.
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
    // it never degenerates to zero; the accepted trade-off is that the
    // *page* as a whole can now overflow a too-short canvas instead. #374
    // review round 3's `canvas_fixture()` (the canvas pane's own wrapper,
    // below) is what actually makes that overflow *reachable* again — one
    // more outer `ScrollArea` around every top-level child, the canvas
    // pane's closest equivalent to the ordinary page scroll the DOM/
    // shadcn panes already get for free, since the `<canvas>` itself has
    // no scroll chrome of its own to fall back on. Without `shrink-0`
    // here, that outer area's own forced-short budget (it hands this
    // area the same short viewport height it was itself shrunk to) would
    // collapse this inner area to zero all over again — `shrink-0` is
    // still load-bearing even once the page itself can scroll.
    let mut area = ScrollArea::new().class("parity-scroll h-48 mt-6 flex flex-col gap-4 shrink-0");
    for n in 1..=10 {
        area = area.child(Text::new(format!("Item {n:02}")).class("parity-scroll-item"));
    }
    area
}

/// Canvas-only wrapper around the shared fixture (#374 review round 3):
/// the DOM/shadcn panes' `fixture()` (via `web::start` below) relies on
/// ordinary browser page scroll once the content overflows a short
/// viewport — a `<canvas>` has none of its own. Review round 2 fixed the
/// inner `scroll_area()`'s own collapsed *height* (`shrink-0`), but at a
/// viewport shorter than everything above that box's full unshrinkable
/// natural height (card + button row + input row), its content still
/// rendered entirely below the visible canvas with no way to reach it —
/// not an overflow bug, a missing-scroll-chrome one.
///
/// Wrapping every top-level child in one more `ScrollArea` gives the
/// canvas pane the same "the page scrolls when it's too short" fallback,
/// using `mikui-wgpu`'s own already-shipped nested-scroll support (#328,
/// #341) rather than inventing a separate mechanism. No explicit height or
/// `flex-1` is needed on this outer area: it's the sole child of the
/// (always viewport-sized) root, so `layout_column_children`'s existing
/// `ScrollArea.shrink_to_zero` floor — the same mechanism #328 introduced,
/// deliberately *not* opted out via `shrink-0` here — shrinks it down to
/// exactly whatever budget the root viewport hands it, same as it would
/// shrink any other no-explicit-height `ScrollArea` in the same spot.
/// Nothing below it needs to change to become scrollable as a result: a
/// `ScrollArea`'s own box is the only thing that gets clamped to a budget —
/// its children keep their full natural (overflowing) height internally,
/// which is exactly the overflow this area's own scroll chrome now exists
/// to absorb.
#[cfg(any(test, target_arch = "wasm32"))]
fn canvas_fixture() -> ScrollArea {
    ScrollArea::new()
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

/// WebGPU canvas pane (#277, third pane alongside `mikui.html`/`shadcn.html`
/// in `index.html`). Separate `#[wasm_bindgen]` entry point from `web::start`
/// above, built into its own `pkg-canvas/` artifact (`build.sh`) so the DOM
/// pane's own `pkg/` stays free of `mikui-wgpu`/`wgpu`. Renders the *same*
/// `card()`/`buttons()`/`inputs()`/`scroll_area()` fixture the DOM and
/// shadcn/ui reference panes show, through `mikui-wgpu`'s pipeline via
/// `mikui_web::canvas::mount` (ADR 0012's host-owned-GPU path).
#[cfg(all(target_arch = "wasm32", feature = "webgpu-canvas"))]
mod canvas_demo {
    use super::canvas_fixture;
    use mikui_text::CompositeTextSystem;
    use mikui_wgpu::{Color, WgpuRendererRegistry, WgpuTheme};
    use std::cell::RefCell;
    use wasm_bindgen::prelude::*;
    use wasm_bindgen::JsCast;

    /// Abel (Google Fonts, SIL Open Font License 1.1) — the same real SFNT
    /// face `examples/host-embed-wgpu`/`native-showcase`/`component-gallery`
    /// already register for the native Slug lane; #374 wires this pane's own
    /// `mikui_web::canvas::mount` through the same `CompositeTextSystem` +
    /// registered-face pattern instead of the bare bitmap default, so the
    /// canvas pane's text is real anti-aliased glyphs, not blocky 5×7 bitmap
    /// cells. Abel is a condensed display face and so won't match shadcn/
    /// ui's own sans-serif typeface shape pixel-for-pixel — a known,
    /// accepted divergence (see README.md's "Layout + fonts (#374)"
    /// section) — but it clears the "blocky bitmap glyph, garbled
    /// characters" bug this issue reports.
    const ABEL_TTF: &[u8] =
        include_bytes!("../../../crates/text/tests/fixtures/abel/Abel-Regular.ttf");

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

    /// `mikui-wgpu` ships no built-in light theme (`WgpuTheme::default()` is
    /// a dark palette) — pixel parity with shadcn's own light tokens is
    /// #278's DOM-path concern, not this pane's. This is a plausible,
    /// hand-picked light palette so the "Light" toggle visibly changes the
    /// canvas pane in real time, same as the other two panes.
    fn light_theme() -> WgpuTheme {
        let mut theme = WgpuTheme::default();
        let t = &mut theme.tokens;
        t.surface = Color::rgba(0.98, 0.98, 0.97, 1.0);
        t.surface_foreground = Color::rgba(0.09, 0.09, 0.10, 1.0);
        t.card_fill = Color::rgba(1.0, 1.0, 1.0, 1.0);
        t.card_border = Color::rgba(0.0, 0.0, 0.0, 0.12);
        t.border = Color::rgba(0.0, 0.0, 0.0, 0.12);
        t.body_foreground = Color::rgba(0.09, 0.09, 0.10, 1.0);
        t.muted = Color::rgba(0.93, 0.93, 0.92, 1.0);
        t.muted_foreground = Color::rgba(0.40, 0.40, 0.42, 1.0);
        t.button_secondary_idle_fill = Color::rgba(0.93, 0.93, 0.92, 1.0);
        t.button_ghost_idle_fill = Color::rgba(0.93, 0.93, 0.92, 0.0);
        t.button_ghost_active_fill = Color::rgba(0.88, 0.88, 0.87, 1.0);
        t.input_active_fill = Color::rgba(0.95, 0.95, 0.94, 1.0);
        t.surface_sunken = Color::rgba(0.95, 0.95, 0.94, 1.0);
        t.scrollbar_track = Color::rgba(0.0, 0.0, 0.0, 0.08);
        t.card_selected_fill = Color::rgba(0.90, 0.90, 0.89, 1.0);
        theme
    }

    fn dark_theme() -> WgpuTheme {
        WgpuTheme::default()
    }

    fn theme_for(value: Option<&str>) -> WgpuTheme {
        match value {
            Some("dark") => dark_theme(),
            _ => light_theme(),
        }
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

        // #374 review round 3: `canvas_fixture()`, not the DOM-only
        // `card()`/`buttons()`/`inputs()`/`scroll_area()` chain directly —
        // see its own doc comment for why this pane needs one more outer
        // `ScrollArea` the DOM/shadcn panes don't.
        let core = mikui_core::components::Mikui::new().child(canvas_fixture());
        let registry = WgpuRendererRegistry::with_defaults();

        // #374: real anti-aliased Abel glyphs via the Slug lane instead of
        // `mikui-web`'s pre-#374 bare `BitmapTextSystem` default — same
        // `CompositeTextSystem` + `register_sfnt_face` pattern
        // `examples/host-embed-wgpu`'s own `resumed` uses for the native
        // Slug lane.
        let mut text_system = CompositeTextSystem::new();
        let abel_font_id = text_system
            .register_sfnt_face(
                std::sync::Arc::from(ABEL_TTF.to_vec().into_boxed_slice()),
                0,
            )
            .expect("Abel registers");

        let initial_theme = theme_for(query_param("theme").as_deref());
        let handle = mikui_web::canvas::mount(
            canvas,
            core,
            registry,
            initial_theme,
            Box::new(text_system),
            Some(abel_font_id),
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

    fn fixture() -> Mikui {
        Mikui::new()
            .child(card())
            .child(buttons())
            .child(inputs())
            .child(scroll_area())
    }

    /// #374 review round 3: the exact shape `canvas_demo::canvas_start`
    /// mounts — `fixture()` above is the DOM/shadcn panes' own shape
    /// (which has no outer `ScrollArea`, since a real page already scrolls
    /// without one) and must stay that way for `fixture_has_one_card_and_
    /// six_buttons`/`fixture_has_one_scroll_area_with_ten_rows`/etc. to
    /// keep asserting what those panes actually render.
    fn canvas_fixture_tree() -> Mikui {
        Mikui::new().child(canvas_fixture())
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
    /// the canvas-pane layout fix, the real-font fix, and (review round 3)
    /// the outer page-scroll reachability fix: walks the exact same
    /// `canvas_fixture()` shape `canvas_demo::canvas_start` mounts through
    /// `mikui-wgpu`'s real walker, with a `CompositeTextSystem` + registered
    /// Abel face standing in for what that module builds in the browser.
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

        // Abel (Google Fonts, SIL Open Font License 1.1) — the same
        // real SFNT face `canvas_demo::canvas_start` registers; test-only
        // here, never bundled into this crate's shipped (non-test) code
        // outside the `canvas_demo` module's own copy.
        const ABEL: &[u8] =
            include_bytes!("../../../crates/text/tests/fixtures/abel/Abel-Regular.ttf");

        let mut text_system = CompositeTextSystem::new();
        let font_id = text_system
            .register_sfnt_face(std::sync::Arc::from(ABEL.to_vec().into_boxed_slice()), 0)
            .expect("Abel registers");

        // Helper: a fresh `canvas_fixture_tree()`, walked at
        // `viewport_height` with `scroll_offsets` (empty for an
        // unscrolled walk). Returns the app alongside the output — every
        // lookup below needs `app.tree()` to tell the two `ScrollArea`s
        // apart by node kind/class, not just by rect.
        fn walk_at(
            text_system: &CompositeTextSystem,
            font_id: FontId,
            viewport_height: f32,
            scroll_offsets: &HashMap<NodeId, f32>,
        ) -> (Mikui, WalkOutput) {
            let app = canvas_fixture_tree();
            let registry = WgpuRendererRegistry::with_defaults();
            let options = WalkOptions {
                viewport: Size::new(1265.0, viewport_height),
                theme: WgpuTheme::default(),
                text_system,
                slug_font_id: Some(font_id),
                caret_visible: true,
                scroll_offsets,
                hovered_node: None,
                armed_node: None,
            };
            let output = walk_app_tree(app.tree(), &registry, &options).expect("walk (walk_at)");
            (app, output)
        }

        // Helper: the *inner* `scroll_area()` box specifically (its own
        // `parity-scroll` class, #374 review round 3's own way to tell it
        // apart from `canvas_fixture()`'s outer, page-level `ScrollArea` —
        // both are `NodeKind::ScrollArea`, so a plain kind match alone no
        // longer picks a unique node the way it did before that wrapper
        // existed).
        fn inner_scroll_rect(app: &Mikui, output: &WalkOutput) -> (NodeId, Rect, f32) {
            let (node, rect) = output
                .layouts
                .iter()
                .find_map(|NodeLayout { node, rect }| {
                    let n = app.tree().get(*node)?;
                    let is_inner = matches!(n.kind, NodeKind::ScrollArea(_))
                        && n.class.raw().contains("parity-scroll");
                    is_inner.then_some((*node, *rect))
                })
                .expect("inner scroll area has a layout rect");
            let content_len = output
                .scroll_content_lens
                .get(&node)
                .copied()
                .expect("inner scroll area has a content length entry");
            (node, rect, content_len)
        }

        // Helper: the *outer* `canvas_fixture()` wrapper's own node id —
        // simply the tree root's one and only child, since `canvas_fixture()`
        // itself is that `ScrollArea` (no class of its own to match against,
        // unlike the inner one above).
        fn outer_scroll_id(app: &Mikui) -> NodeId {
            app.tree()
                .get(app.tree().root())
                .expect("root exists")
                .children[0]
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
        {
            let (app, output) = walk_at(&text_system, font_id, 413.0, &HashMap::new());
            let (_, too_short_rect, _) = inner_scroll_rect(&app, &output);
            assert!(
                (too_short_rect.size.height - 192.0).abs() < 0.5,
                "`shrink-0` must keep the ScrollArea at its full explicit \
                 h-48 (192px) even when the column above it alone exceeds \
                 the viewport — got {too_short_rect:?} (a collapsed/\
                 degenerate height here is the #374 review round 2 \
                 regression — see the review round 3 block below for why \
                 this alone doesn't make it *reachable* too)"
            );
        }

        // #374 review round 3 regression: round 2 only fixed the inner
        // ScrollArea's own collapsed *height* — at this same 413px canvas
        // its rect still sits entirely below the fold (origin.y ≈ 424,
        // this column's unshrinkable natural height above it), with
        // nothing on a bare `<canvas>` able to reach it the way ordinary
        // browser page scroll would on the DOM/shadcn panes.
        // `canvas_fixture()`'s own outer `ScrollArea` fixes that: scrolled
        // all the way down, it must bring the inner area fully back
        // inside the visible viewport.
        {
            let (app, output) = walk_at(&text_system, font_id, 413.0, &HashMap::new());

            let outer_id = outer_scroll_id(&app);
            let outer_rect = output
                .layouts
                .iter()
                .find_map(|NodeLayout { node, rect }| (*node == outer_id).then_some(*rect))
                .expect("outer scroll area has a layout rect");
            assert!(
                outer_rect.origin.x.abs() < 0.5 && outer_rect.origin.y.abs() < 0.5,
                "the outer, page-level ScrollArea's own box must sit at the \
                 canvas origin: got {outer_rect:?}"
            );
            assert!(
                outer_rect.size.height <= 413.0 + 0.5,
                "the outer ScrollArea must itself be clamped to the 413px \
                 viewport (`ScrollArea.shrink_to_zero`'s own floor, #328) \
                 rather than overflowing the canvas directly — got {outer_rect:?}"
            );

            let (_, inner_rect_unscrolled, _) = inner_scroll_rect(&app, &output);
            assert!(
                inner_rect_unscrolled.origin.y + 0.5 >= 413.0,
                "sanity: at scroll offset 0 the inner ScrollArea must still \
                 sit below the fold (got {inner_rect_unscrolled:?}) — \
                 otherwise this test isn't exercising the unreachability \
                 regression review round 3 fixes"
            );

            let outer_content_len = output
                .scroll_content_lens
                .get(&outer_id)
                .copied()
                .expect("outer scroll area has a content length entry");
            let max_offset = (outer_content_len - outer_rect.size.height).max(0.0);
            assert!(
                max_offset > 0.0,
                "sanity: the page must actually have somewhere to scroll \
                 to at this canvas size — got max_offset {max_offset}"
            );

            // `f32::MAX`: an intentionally over-scrolled raw offset —
            // `apply_scroll_offsets` (#328) clamps it to the real max, so
            // this scrolls all the way to the bottom regardless of this
            // fixture's exact content length.
            let mut scrolled = HashMap::new();
            scrolled.insert(outer_id, f32::MAX);
            let (app2, output2) = walk_at(&text_system, font_id, 413.0, &scrolled);

            let clamped = output2
                .scroll_offsets
                .get(&outer_id)
                .copied()
                .expect("outer scroll area reports a clamped offset");
            assert!(
                (clamped - max_offset).abs() < 0.5,
                "an over-scrolled raw offset (f32::MAX) must clamp to the \
                 real max ({max_offset}), got {clamped}"
            );

            let (inner_node, inner_rect_scrolled, _) = inner_scroll_rect(&app2, &output2);
            assert!(
                (inner_rect_scrolled.origin.y - (inner_rect_unscrolled.origin.y - clamped)).abs()
                    < 0.5,
                "scrolling the outer page-level ScrollArea must translate \
                 the inner one's rect by exactly its own clamped offset — \
                 unscrolled {inner_rect_unscrolled:?}, offset {clamped}, \
                 got {inner_rect_scrolled:?} (node {inner_node:?})"
            );
            assert!(
                inner_rect_scrolled.origin.y >= -0.5
                    && inner_rect_scrolled.origin.y + inner_rect_scrolled.size.height
                        <= 413.0 + 0.5,
                "after scrolling the page all the way down, the inner \
                 ScrollArea must be fully reachable within the 413px \
                 viewport — got {inner_rect_scrolled:?}"
            );
        }

        // Separately: `webgpu-smoke.mjs`'s `?testWheel=…` check (the
        // deltaY-to-pixels conversion itself) needs the *inner* ScrollArea
        // directly reachable (its origin within the visible canvas, with
        // no page scroll needed first) to dispatch a wheel event at it —
        // a materially taller requirement than review round 3's "reachable
        // via page scroll" above, since this column's ~424px of
        // unshrinkable content above the ScrollArea places its own origin
        // at y≈424 regardless of viewport (none of those siblings ever
        // move or shrink). 1265x603 (`--window-size=1280,690`) is the
        // shortest canvas at which that origin still falls inside the
        // visible viewport without scrolling, confirmed empirically — this
        // is the fixture's real geometric floor now that it's correctly
        // styled (the DOM reference pane needs comparably as much space
        // before reaching its own `.scroll-area` — verified via a manual
        // screenshot at the same window size), not a workaround for either
        // regression fixed above.
        {
            let (app, output) = walk_at(&text_system, font_id, 603.0, &HashMap::new());
            let (node, rect, content_len) = inner_scroll_rect(&app, &output);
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
        let (app, output) = walk_at(&text_system, font_id, 713.0, &HashMap::new());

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
        const SMOKE_TEST_CLICK: Point = Point { x: 40.0, y: 155.0 };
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
        let (_, scroll_rect, content_len) = inner_scroll_rect(&app, &output);
        assert!(
            (scroll_rect.size.height - 192.0).abs() < 0.5,
            "scroll area must be bounded to h-48 (192px), got {scroll_rect:?}"
        );
        // The box must actually have somewhere to scroll *to* — a box
        // whose content fits inside it isn't meaningfully "bounded", it's
        // just the auto-sized case with an incidentally-matching height.
        // 1.5x the box height keeps this from passing on a near-miss (#335
        // `WalkOutput::scroll_content_lens` is the same value
        // `render_scroll_area`'s scrollbar chrome sizes itself from).
        assert!(
            content_len >= scroll_rect.size.height * 1.5,
            "ten rows must overflow the bounded box by a comfortable \
             margin, not just barely — box height={}, content length={content_len}",
            scroll_rect.size.height,
        );

        // Font (#374 root cause #2): every button label must survive as a
        // real Slug glyph once a font is registered, mirroring
        // `crates/wgpu/src/walker.rs`'s own #311 guard — a fallback to
        // bitmap here would mean `slug_font_id` is being ignored somewhere
        // in the canvas path, exactly the bug this issue reports.
        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let expanded = mikui_wgpu::slug_text::expand_slug_text(
            &output.scene.primitives,
            font_id,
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
}
