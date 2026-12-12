//! Native showcase — drives `examples/shadcn-parity::canvas_root()` through
//! the mikui-wgpu declarative bridge (issue #56 §7, AC #1 + #4).
//!
//! #570: this binary used to render `examples/showcase-common::
//! create_showcase_ui`'s own marketing-style landing page — a component
//! list independently maintained from, and visually unrelated to,
//! `examples/shadcn-parity`'s pixel-checked Card/Button/Input/ScrollArea
//! fixture. That made the two examples useless for direct side-by-side
//! comparison: a visual difference between this window and the shadcn/ui
//! reference could be a real parity gap, or just the two examples showing
//! different content. Rendering `shadcn-parity`'s own `canvas_root()` here
//! instead means this window is now verifiably the *same* interface the
//! native-GPU screenshot tool (`examples/wgpu-screenshot`'s
//! `shadcn-parity-screenshot` binary, #542/#545) already captures and the
//! real WebGPU canvas pane (`examples/shadcn-parity`'s `canvas_demo`)
//! already mounts in a browser — so a human (or that screenshot tool) can
//! diff them directly. Sizing/color parity follows from sharing that exact
//! tree; #568 closed the remaining font gap below (this binary's Slug face
//! was still Abel, while the browser canvas pane had already moved to
//! Lato in #381), and #434 closed the remaining bold/medium-weight gap
//! (this binary registered only the regular Lato face, so a Card title's
//! `font-semibold` or a themed Button's label fell back to it instead of
//! a dedicated bold/medium face, while the browser canvas pane already
//! registered all three).
//!
//! `HEADLESS=1 cargo run -p native-showcase --release` exits
//! after a single walker pass — useful for CI smoke validation when
//! there is no display server.
//!
//! With the (default-on) `slug` feature, `main` below also selects Slug
//! fonts before `.run()` (#311, #434) — the declarative-bridge counterpart
//! of `examples/host-embed-wgpu`'s hand-wired `EmbeddedRenderer::
//! set_slug_font` call (#259). This can no longer go through the one-line
//! `mikui::run!` macro, since that macro only calls `.run()` with no seam
//! to select a font in between; `main` below is `run!`'s own `wgpu` arm,
//! expanded by hand with the Slug step inserted.

use mikui_core::components::{Button, View};
use mikui_core::headless::ButtonVariant;

/// #570: the exact tree this binary renders — `shadcn-parity`'s own
/// canonical `canvas_root()` fixture, wrapped in a `ScrollArea` the same
/// way #328 wrapped `create_showcase_ui`'s own content: this fixture's
/// measured natural height (724px at the default 1280×720 window — see
/// `examples/wgpu-screenshot/screenshots/shadcn-parity/manifest.json`)
/// already exceeds that default window by a few pixels, and a user can
/// always resize smaller still, so the content must stay reachable rather
/// than clip. Factored into its own function (rather than inlined in
/// `main`) so `mod tests` below can pin its exact shape.
///
/// #587: `harness: false` — this window has no `shadcn.html` counterpart
/// to pair `canvas_root()`'s fixture-only `parity-*` marker classes
/// against, so it skips them entirely rather than silently inheriting the
/// comparison-only noise (and the `mikui-runtime: unrecognized class
/// token` log spam that came with it — see `canvas_root()`'s own doc
/// comment).
fn showcase_root() -> mikui_core::components::ScrollArea {
    mikui_core::components::ScrollArea::new()
        .class("flex-1")
        .child(shadcn_parity::canvas_root(false))
}

/// Lato (Google Fonts, SIL Open Font License 1.1) — embedded for this
/// example only, same fixture `examples/shadcn-parity`'s own `canvas_demo`
/// registers for the browser WebGPU canvas pane this binary mirrors (#381).
/// #568: this used to be the condensed-display Abel face
/// `examples/host-embed-wgpu`'s own per-example embed (#259) also uses —
/// Abel never matched shadcn/ui's sans-serif shape, a divergence `canvas_
/// demo` already fixed on the web side in #381 but this native binary had
/// not picked up. Never bundled into the `mikui-wgpu` library itself (font
/// choice is a host/app decision, not a library one). Only referenced
/// under `slug`; an off-feature (`--no-default-features --features wgpu`)
/// build never decodes it and stays on the original bitmap lane.
#[cfg(feature = "slug")]
const LATO_TTF: &[u8] = include_bytes!("../../../crates/text/tests/fixtures/lato/Lato-Regular.ttf");

/// Bold counterpart of [`LATO_TTF`] (#434) — closes the remaining
/// native-vs-browser visual-parity gap: `examples/shadcn-parity`'s own
/// `canvas_demo` (the browser WebGPU canvas pane) already registers this
/// same face for `FontWeight::Bold` runs (a Card title's `font-semibold`),
/// but this native binary had no bold-face API to register it against
/// until `Mikui::with_slug_font_weights` (#434).
#[cfg(feature = "slug")]
const LATO_BOLD_TTF: &[u8] =
    include_bytes!("../../../crates/text/tests/fixtures/lato/Lato-Bold.ttf");

/// Medium counterpart of [`LATO_TTF`] (#434) — same reasoning as
/// [`LATO_BOLD_TTF`], for `FontWeight::Medium` runs (every themed
/// `Button` label, via `WgpuTheme::button_style`).
#[cfg(feature = "slug")]
const LATO_MEDIUM_TTF: &[u8] =
    include_bytes!("../../../crates/text/tests/fixtures/lato/Lato-Medium.ttf");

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
    let app = match mikui::Mikui::new() {
        Ok(app) => app.child(showcase_root()),
        Err(e) => {
            eprintln!("Failed to create app: {}", e);
            return Err(Box::<dyn std::error::Error>::from(e.to_string()));
        }
    };

    // #569: a real, visible toggle control alongside F6 below — F6 alone
    // was discoverable only via a line printed to this binary's own
    // console log, which a user looking at just the window never sees.
    // Native-showcase-only: `Button::on_press` is a plain `Fn()` with no
    // `RuntimeCtx` to signal through, so the handler sets this shared
    // flag instead (see `Mikui::theme_toggle_flag`'s doc for the full
    // why), and only the wgpu backend has a live theme to flip — adding
    // this to `showcase-common`'s shared tree would give console-showcase
    // and web-showcase a button with nothing to do. A root-level sibling
    // of the page's `ScrollArea` (appended here, after that scrollable
    // tree is already built) rather than a header child, so it stays
    // pinned on screen instead of scrolling away with the content.
    let theme_toggle_flag = app.theme_toggle_flag();
    let app = app.child(
        View::new().class("border-t px-4 py-2").child(
            Button::new("Toggle theme")
                .variant(ButtonVariant::Outline)
                .on_press(move || theme_toggle_flag.set(true)),
        ),
    );

    #[cfg(feature = "slug")]
    let app = {
        let mut text_system = mikui::CompositeTextSystem::new();
        let font_id = text_system
            .register_sfnt_face(
                std::sync::Arc::from(LATO_TTF.to_vec().into_boxed_slice()),
                0,
            )
            .expect("Lato registers");
        // #434: register the bold/medium counterparts alongside the
        // regular face, same three-face pattern `examples/shadcn-parity`'s
        // `canvas_demo` already uses for the browser WebGPU canvas pane.
        let bold_font_id = text_system
            .register_sfnt_face(
                std::sync::Arc::from(LATO_BOLD_TTF.to_vec().into_boxed_slice()),
                0,
            )
            .expect("Lato Bold registers");
        let medium_font_id = text_system
            .register_sfnt_face(
                std::sync::Arc::from(LATO_MEDIUM_TTF.to_vec().into_boxed_slice()),
                0,
            )
            .expect("Lato Medium registers");
        match app.with_slug_font_weights(
            text_system,
            font_id,
            Some(bold_font_id),
            Some(medium_font_id),
        ) {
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
    // demonstrates on the web backend. Arms both the F6 keybinding and
    // the "Toggle theme" button added above (#569) — `fire_action` only
    // drains that button's flag when this is `true`, matching F6's own
    // "host decides, library ships no default" gate.
    let app = app.with_theme_toggle(true);
    println!(
        "Press F6 (Fn+F6 on a Mac laptop keyboard, where the bare F-row sends media keys), \
         or click the \"Toggle theme\" button, to toggle between the light and dark theme."
    );

    match app.run() {
        Ok(()) => Ok(()),
        Err(e) => {
            eprintln!("Failed to run app: {}", e);
            Err(Box::<dyn std::error::Error>::from(e.to_string()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::showcase_root;
    use mikui_core::components::Mikui as CoreMikui;
    use mikui_runtime::NodeKind;

    /// #570 — `main`'s app (built from this file's own `showcase_root()`,
    /// the exact function `main` calls) must carry `shadcn-parity`'s own
    /// canonical `canvas_root()` fixture (Card, then the Button row, then
    /// the Input row, then the ScrollArea, then the #580 Badge/Toggle/
    /// Slider/Toggle-Group rows, the #271 menu triggers, the #274 Table, and the #581 rows,
    /// in that order) inside `showcase_root()`'s `ScrollArea` wrapper, not a
    /// separate, independently maintained component list — the whole
    /// point of this crate's switch away from
    /// `showcase-common::create_showcase_ui` (see this file's own module
    /// doc). Lowers into a backend-free `mikui_core::components::Mikui`
    /// tree, same pattern `examples/showcase-common`'s and
    /// `examples/shadcn-parity`'s own tests already use, so this runs
    /// under the default `--workspace` test leg with no GPU/display
    /// server required.
    #[test]
    fn renders_shadcn_paritys_canonical_fixture_in_order() {
        let app = CoreMikui::new().child(showcase_root());
        let root = app.tree().get(app.tree().root()).unwrap();
        let scroll_wrapper = app.tree().get(root.children[0]).unwrap();
        assert!(
            matches!(scroll_wrapper.kind, NodeKind::ScrollArea(_)),
            "showcase_root's own ScrollArea wrapper (#570/#328)"
        );

        let wrapper = app.tree().get(scroll_wrapper.children[0]).unwrap();
        assert_eq!(
            wrapper.children.len(),
            17,
            "canvas_root includes the #580, #271, #274, and #581 rows"
        );

        let card = app.tree().get(wrapper.children[0]).unwrap();
        assert!(
            matches!(card.kind, NodeKind::Card(_)),
            "first section must be the Card"
        );

        let button_row = app.tree().get(wrapper.children[1]).unwrap();
        assert_eq!(
            button_row.children.len(),
            4,
            "default/outline/disabled/keyboard-focus buttons"
        );
        for &id in &button_row.children {
            let node = app.tree().get(id).unwrap();
            assert!(
                matches!(node.kind, NodeKind::Button(_)),
                "every button-row child must be a Button"
            );
        }

        let input_row = app.tree().get(wrapper.children[2]).unwrap();
        assert_eq!(
            input_row.children.len(),
            4,
            "default/disabled/invalid/keyboard-focus fields"
        );
        for &id in &input_row.children {
            let node = app.tree().get(id).unwrap();
            assert!(
                matches!(node.kind, NodeKind::TextField(_)),
                "every input-row child must be a TextField"
            );
        }

        let scroll_area = app.tree().get(wrapper.children[3]).unwrap();
        assert!(
            matches!(scroll_area.kind, NodeKind::ScrollArea(_)),
            "fourth section must be the ScrollArea"
        );
        assert_eq!(scroll_area.children.len(), 10, "ten overflowing rows");

        // #580: Badge/Toggle/Slider/Toggle-Group each lower through
        // `NodeKind::Custom` (see `mikui_core::components::Badge`'s own doc
        // comment for why — not a dedicated `NodeKind` variant), so these
        // four rows are asserted by their `type_name` rather than a
        // `NodeKind` pattern match the way Button/TextField/ScrollArea
        // above are.
        let assert_custom_row =
            |row_index: usize, expected_len: usize, type_name: &str, what: &str| {
                let row = app.tree().get(wrapper.children[row_index]).unwrap();
                assert_eq!(row.children.len(), expected_len, "{what} row length");
                for &id in &row.children {
                    let node = app.tree().get(id).unwrap();
                    let NodeKind::Custom {
                        type_name: actual, ..
                    } = &node.kind
                    else {
                        panic!("every {what}-row child must be a Custom(\"{type_name}\") node");
                    };
                    assert_eq!(actual, type_name, "{what}-row child's type_name");
                }
            };

        assert_custom_row(4, 6, "badge", "badge");
        assert_custom_row(5, 3, "toggle", "toggle");
        assert_custom_row(6, 2, "slider", "slider");
        assert_custom_row(7, 2, "segmented_select", "toggle-group");

        // #271: decorative-only Dropdown/Select/Combobox trigger visuals —
        // see `shadcn_parity::menu_triggers`'s own doc comment for why
        // these are three plain Buttons, not a live composed menu.
        let menu_triggers = app.tree().get(wrapper.children[8]).unwrap();
        assert_eq!(
            menu_triggers.children.len(),
            3,
            "dropdown/select/combobox trigger buttons"
        );
        for &id in &menu_triggers.children {
            let node = app.tree().get(id).unwrap();
            assert!(
                matches!(node.kind, NodeKind::Button(_)),
                "every menu_triggers child must be a Button"
            );
        }

        let table = app.tree().get(wrapper.children[9]).unwrap();
        assert!(
            matches!(table.kind, NodeKind::Table(_)),
            "tenth section must be the Table"
        );
        assert_eq!(
            table.children.len(),
            3,
            "header + body + footer TableSections"
        );

        // #581: Checkbox/RadioGroup/Separator/Textarea each lower through
        // `NodeKind::Custom` the same way; `Label` does not (see
        // `mikui_core::components::Label`'s own doc) — it reuses
        // `NodeKind::Text` with `TextVariant::Label` instead, so it gets
        // its own assertion below rather than going through
        // `assert_custom_row`.
        assert_custom_row(10, 4, "checkbox", "checkbox");
        assert_custom_row(11, 2, "radio_group", "radio-group");
        assert_custom_row(12, 1, "separator", "separator");

        let label_row = app.tree().get(wrapper.children[13]).unwrap();
        assert_eq!(label_row.children.len(), 2, "label row length");
        for &id in &label_row.children {
            let node = app.tree().get(id).unwrap();
            let NodeKind::Text(text) = &node.kind else {
                panic!("every label-row child must be a NodeKind::Text node")
            };
            assert_eq!(
                text.variant,
                mikui_runtime::TextVariant::Label,
                "every label-row child must use TextVariant::Label"
            );
        }

        assert_custom_row(14, 3, "textarea", "textarea");

        // #581: `Tabs` lowers to a `View` wrapper (containing a Custom
        // "tabs" bar as its first child, then one panel `View` per tab)
        // rather than a bare `Custom` node directly (see
        // `mikui_core::components::Tabs`' own doc) — so unlike every
        // row above, this one can't go through `assert_custom_row`;
        // each of its own two children is itself a wrapper `View` whose
        // first child is the real "tabs" bar.
        let tabs_row = app.tree().get(wrapper.children[15]).unwrap();
        assert_eq!(tabs_row.children.len(), 2, "tabs row length");
        for &id in &tabs_row.children {
            let tabs_wrapper = app.tree().get(id).unwrap();
            assert!(
                matches!(tabs_wrapper.kind, NodeKind::View(_)),
                "every tabs-row child must be Tabs' own View wrapper"
            );
            let bar = app.tree().get(tabs_wrapper.children[0]).unwrap();
            let NodeKind::Custom { type_name, .. } = &bar.kind else {
                panic!("the wrapper's first child must be the \"tabs\" bar")
            };
            assert_eq!(type_name, "tabs");
        }

        assert_custom_row(16, 2, "select", "select");
    }
}
