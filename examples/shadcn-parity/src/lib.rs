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
fn card() -> Card {
    Card::new()
        .class("parity-card")
        .child(
            View::new()
                .class("parity-card-header")
                .child(Text::new("Team members").class("parity-card-title"))
                .child(
                    Text::new("Invite teammates to collaborate.").class("parity-card-description"),
                ),
        )
        .child(Text::new("3 members · 2 pending invites").class("parity-card-content"))
        .child(
            View::new()
                .class("parity-card-footer")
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
    View::new()
        .class("parity-button-row")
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
    View::new()
        .class("parity-input-row")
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
    let mut area = ScrollArea::new().class("parity-scroll");
    for n in 1..=10 {
        area = area.child(Text::new(format!("Item {n:02}")).class("parity-scroll-item"));
    }
    area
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
    use super::{buttons, card, inputs, scroll_area};
    use mikui_wgpu::{Color, WgpuRendererRegistry, WgpuTheme};
    use std::cell::RefCell;
    use wasm_bindgen::prelude::*;
    use wasm_bindgen::JsCast;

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

        let core = mikui_core::components::Mikui::new()
            .child(card())
            .child(buttons())
            .child(inputs())
            .child(scroll_area());
        let registry = WgpuRendererRegistry::with_defaults();

        let initial_theme = theme_for(query_param("theme").as_deref());
        let handle = mikui_web::canvas::mount(canvas, core, registry, initial_theme)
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
    use mikui_runtime::NodeKind;

    fn fixture() -> Mikui {
        Mikui::new()
            .child(card())
            .child(buttons())
            .child(inputs())
            .child(scroll_area())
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
}
