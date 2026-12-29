//! Native showcase — drives `examples/shadcn-parity::canvas_root()` through
//! the mikui-graphics declarative bridge (issue #56 §7, AC #1 + #4).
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

#[cfg(feature = "screenshot")]
#[path = "../../performance-baseline/measure.rs"]
mod measure;
#[cfg(any(not(target_os = "macos"), feature = "macos-winit"))]
mod navigation_menu;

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
        .child(
            // #601: Tab must reveal the first selected row, and Up/Down
            // (including wrapping) must keep selection visible in both
            // this short viewport and the enclosing page ScrollArea.
            mikui_core::components::ScrollArea::new()
                .class("h-32 shrink-0")
                .child(
                    mikui_core::components::MenuList::new()
                        .item("New game")
                        .item_disabled("Continue (unavailable)")
                        .item("Settings")
                        .item("Load game")
                        .item("Multiplayer")
                        .item("Achievements")
                        .item("Statistics")
                        .item("Credits")
                        .item("Help")
                        .item("Quit")
                        .class("w-80")
                        .on_select(|index| println!("Menu item {index} activated")),
                ),
        )
        .child(showcase_common::menubar_section())
        .child(showcase_common::empty::section())
        .child(
            View::new()
                .class("flex flex-col gap-4 p-6")
                .child(mikui_core::components::Text::new("Progress"))
                .child(shadcn_parity::progress(false)),
        )
        .child(shadcn_parity::button_groups(false))
        .child(showcase_common::popover_section())
        .child(showcase_common::context_menu::section())
        .child(
            View::new()
                .class("flex flex-col gap-3 px-6 py-2")
                .child(mikui_core::components::Text::new("Toggle"))
                .child(showcase_common::toggles::toggle())
                .child(mikui_core::components::Text::new("Toggle Group"))
                .child(showcase_common::toggles::group()),
        )
        .child(
            View::new()
                .class("flex flex-col gap-4 p-6")
                .child(mikui_core::components::Text::new("Conversation"))
                .child(showcase_common::conversation()),
        )
}

/// Lato (Google Fonts, SIL Open Font License 1.1) — embedded for this
/// example only, same fixture `examples/shadcn-parity`'s own `canvas_demo`
/// registers for the browser WebGPU canvas pane this binary mirrors (#381).
/// #568: this used to be the condensed-display Abel face
/// `examples/host-embed-wgpu`'s own per-example embed (#259) also uses —
/// Abel never matched shadcn/ui's sans-serif shape, a divergence `canvas_
/// demo` already fixed on the web side in #381 but this native binary had
/// not picked up. Never bundled into the `mikui-graphics` library itself (font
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

fn showcase_page(mut args: impl Iterator<Item = String>) -> mikui_core::components::ScrollArea {
    if args.any(|arg| arg == "--popover") {
        mikui_core::components::ScrollArea::new()
            .class("flex-1")
            .child(showcase_common::popover_section())
    } else {
        showcase_root()
    }
}

fn showcase_sidebar(
    theme_toggle_flag: std::rc::Rc<std::cell::Cell<bool>>,
    page: mikui_core::components::ScrollArea,
) -> mikui::graphics::WgpuSidebar {
    let navigation = mikui_core::components::MenuList::new()
        .class("w-full")
        .item("Overview")
        .item("Components")
        .item("Settings")
        .on_select(|index| println!("Navigation item {} activated", index + 1));
    // Grow from zero so the full thread cannot set the sidebar's minimum
    // height. The ScrollArea gets the space left above the theme button.
    let content = View::new()
        .class("flex flex-col flex-1 h-0")
        .child(page)
        .child(
            View::new().class("border-t px-4 py-2").child(
                Button::new("Toggle theme")
                    .variant(ButtonVariant::Outline)
                    .on_press(move || theme_toggle_flag.set(true)),
            ),
        );
    mikui::graphics::WgpuSidebar::new("Navigation", navigation, content)
}

#[cfg(feature = "slug")]
fn showcase_fonts() -> (
    mikui::graphics::CompositeTextSystem,
    [mikui::graphics::FontId; 3],
) {
    let mut text = mikui::graphics::CompositeTextSystem::new();
    let faces = [LATO_TTF, LATO_BOLD_TTF, LATO_MEDIUM_TTF].map(|bytes| {
        text.register_sfnt_face(std::sync::Arc::from(bytes), 0)
            .expect("Lato registers")
    });
    (text, faces)
}

/// Offscreen 1280x720 capture of the showcase tree (`--screenshot <out.png>
/// [--dark]`). Build with `--features screenshot`; it needs a GPU adapter.
#[cfg(feature = "screenshot")]
fn screenshot(path: &str, dark: bool) -> Result<(), Box<dyn std::error::Error>> {
    use mikui_graphics::{capture_scene_rgba_with_slug_weights, OffscreenRenderer};

    const SIZE: (u32, u32) = (1280, 720);
    let app = mikui_graphics::Mikui::new()?.with_theme_toggle(true);
    let sidebar = showcase_sidebar(app.theme_toggle_flag(), showcase_root());
    let mut app = app.with_sidebar(sidebar).into_app();
    if dark {
        app.set_theme(mikui_graphics::WgpuTheme::dark());
    }
    app.set_surface_size(SIZE.0, SIZE.1, 1.0);
    if !app.update_frame() || app.scene().primitives.is_empty() {
        return Err("showcase scene could not be built".into());
    }
    let clear = mikui_graphics::Color {
        a: 1.0,
        ..app.theme().tokens.surface
    };
    let backends = if cfg!(target_os = "macos") {
        wgpu::Backends::METAL
    } else {
        wgpu::Backends::PRIMARY
    };
    let gpu = OffscreenRenderer::with_backends(backends, SIZE.0, SIZE.1)?;
    #[cfg(feature = "slug")]
    let fonts = (
        app.slug_font_id(),
        app.slug_font_id_bold(),
        app.slug_font_id_medium(),
    );
    #[cfg(not(feature = "slug"))]
    let fonts = (None, None, None);
    let pixels = capture_scene_rgba_with_slug_weights(
        &gpu,
        app.scene(),
        app.text_system().as_ref(),
        fonts.0,
        fonts.1,
        fonts.2,
        Some(clear),
    )?;
    let mut encoder = png::Encoder::new(std::fs::File::create(path)?, SIZE.0, SIZE.1);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&pixels)?;
    println!("Wrote {path} ({}x{})", SIZE.0, SIZE.1);
    Ok(())
}

/// Frame time and memory of the window's own tree and fonts (#1213),
/// offscreen.
#[cfg(feature = "screenshot")]
fn measure(path: &str) -> Result<(), Box<dyn std::error::Error>> {
    measure::run(path, "native-showcase", || {
        let app = mikui_graphics::Mikui::new()?.with_theme_toggle(true);
        let page = showcase_page(std::iter::empty());
        let sidebar = showcase_sidebar(app.theme_toggle_flag(), page);
        let app = app.with_sidebar(sidebar);
        #[cfg(feature = "slug")]
        let app = {
            let (text, [regular, bold, medium]) = showcase_fonts();
            app.with_slug_font_weights(text, regular, Some(bold), Some(medium))?
        };
        Ok(app.into_app())
    })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(feature = "screenshot")]
    {
        let args: Vec<String> = std::env::args().skip(1).collect();
        if let Some(at) = args.iter().position(|arg| arg == "--screenshot") {
            let path = args
                .get(at + 1)
                .ok_or("--screenshot needs an output path")?;
            return screenshot(path, args.iter().any(|arg| arg == "--dark"));
        }
        if let Some(at) = args.iter().position(|arg| arg == "--measure") {
            let path = args.get(at + 1).ok_or("--measure needs an output path")?;
            return measure(path);
        }
    }
    #[cfg(any(not(target_os = "macos"), feature = "macos-winit"))]
    {
        if std::env::args()
            .skip(1)
            .any(|arg| arg == "--component=dropdown")
        {
            return dropdown_native::run(dropdown_native::Recipe::nested());
        }
        if std::env::args().any(|arg| arg == "--navigation-menu") {
            return navigation_menu::run();
        }
    }
    #[cfg(not(any(not(target_os = "macos"), feature = "macos-winit")))]
    {
        if std::env::args().any(|arg| arg == "--navigation-menu" || arg == "--component=dropdown") {
            return Err("this preview runs on winit; rebuild with `--features macos-winit`".into());
        }
    }

    #[allow(deprecated)] // the showcase still runs on `Mikui`
    let app = mikui::Mikui::new()?;
    let sidebar = showcase_sidebar(
        app.theme_toggle_flag(),
        showcase_page(std::env::args().skip(1)),
    );
    let app = app.with_sidebar(sidebar);

    #[cfg(feature = "slug")]
    let app = {
        let (text_system, [font_id, bold_font_id, medium_font_id]) = showcase_fonts();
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
mod a11y_snapshots;

#[cfg(test)]
mod tests {
    use super::showcase_root;
    use mikui_core::components::Mikui as CoreMikui;
    use mikui_runtime::NodeKind;

    #[test]
    fn direct_popover_route_only_mounts_the_dimensions_recipe() {
        let page = super::showcase_page(std::iter::once("--popover".to_owned()));
        let app = CoreMikui::new().child(page);
        let tree = app.tree();
        let scroll = tree
            .get(tree.get(tree.root()).unwrap().children[0])
            .unwrap();
        assert_eq!(scroll.children.len(), 1);
        let triggers = tree.nodes().filter_map(|node| {
            mikui_core::components::popover::Parts::for_trigger(tree, node.id)?;
            let NodeKind::Button(button) = &node.kind else {
                return None;
            };
            Some(button.label.as_str())
        });
        assert!(triggers.eq(["Open popover", "More options"]));
    }

    fn sidebar_app() -> mikui_graphics::WgpuApp {
        let showcase = mikui_graphics::Mikui::new().unwrap();
        let sidebar = super::showcase_sidebar(showcase.theme_toggle_flag(), showcase_root());
        let showcase = showcase.with_sidebar(sidebar);
        #[cfg(feature = "slug")]
        let showcase = {
            let (text, [regular, bold, medium]) = super::showcase_fonts();
            showcase
                .with_slug_font_weights(text, regular, Some(bold), Some(medium))
                .unwrap()
        };
        showcase.into_app()
    }

    #[test]
    fn sidebar_page_scrolls_to_all_toggle_buttons() {
        for (width, height) in [(360, 512), (1280, 720)] {
            let mut app = sidebar_app();
            app.set_surface_size(width, height, 1.0);
            assert!(app.update_frame());
            // The navigation fits. The first scrollable area is the outer page.
            let page = app
                .scroll_area_ids()
                .into_iter()
                .find(|&id| app.scroll_area_by(id, f32::MAX))
                .unwrap();
            // Conversation follows the toggles. Scroll back until both
            // previews are visible together, including the disabled buttons.
            loop {
                let visible = {
                    let core = app.core().unwrap().borrow();
                    app.hit_test_entries()
                        .iter()
                        .filter(|hit| {
                            matches!(&core.tree().get(hit.node).unwrap().kind,
                            NodeKind::Custom { type_name, .. } if type_name == "toggle_button")
                                && hit.rect.origin.y >= 0.0
                                && hit.rect.origin.y + hit.rect.size.height <= height as f32
                        })
                        .count()
                };
                if visible == 8 {
                    break;
                }
                assert!(
                    app.scroll_area_by(page, -64.0),
                    "unreachable toggles at {width}×{height}"
                );
            }
        }
    }

    #[test]
    fn sidebar_showcase_reveals_conversation_actions_when_tabbing_back_from_the_footer() {
        let mut app = sidebar_app();
        app.set_surface_size(780, 520, 1.0);
        assert!(app.update_frame());
        for label in ["Toggle theme", "Save", "Open Route.pdf"] {
            assert!(app.apply_tab_press(true));
            app.update_frame();
            let id = app.focused_node().unwrap();
            let core = app.core().unwrap().borrow();
            let NodeKind::Button(button) = &core.tree().get(id).unwrap().kind else {
                panic!("expected {label}")
            };
            assert_eq!(button.label, label);
            let hit = app
                .hit_test_entries()
                .iter()
                .find(|h| h.node == id)
                .unwrap();
            // The one painted 3px halo must follow focus before activation.
            let rings: Vec<_> = app
                .scene()
                .primitives
                .iter()
                .filter_map(|p| {
                    let mikui_graphics::Primitive::Quad(q) = p else {
                        return None;
                    };
                    (q.stroke.as_ref()?.width == 3.0).then_some(q.rect)
                })
                .collect();
            assert_eq!(rings, [hit.rect.expand(3.0)]);
            let point = hit.rect.center();
            assert!(
                (0.0..780.0).contains(&point.x) && (0.0..520.0).contains(&point.y),
                "{label} is outside the window at {point:?}"
            );
        }
    }

    #[test]
    fn retained_showcase_reaches_the_shared_menus_popover_and_conversation() {
        let showcase = mikui_graphics::Mikui::new().unwrap().child(showcase_root());
        #[cfg(feature = "slug")]
        let showcase = {
            let mut text = mikui::graphics::CompositeTextSystem::new();
            let font = text
                .register_sfnt_face(std::sync::Arc::from(super::LATO_TTF), 0)
                .unwrap();
            showcase.with_slug_font(text, font).unwrap()
        };
        let mut app = showcase.into_app();
        app.set_surface_size(1280, 720, 1.0);
        assert!(app.update_frame());
        let page = app.scroll_area_ids()[0];
        let owner = app.core().unwrap().clone();
        let core = owner.borrow();
        let tree = core.tree();
        let bar = tree
            .nodes()
            .find(|node| {
                matches!(&node.kind, NodeKind::Custom { type_name, .. }
                if type_name == mikui_core::components::menubar::TYPE_NAME)
            })
            .unwrap()
            .id;
        let trigger = tree
            .nodes()
            .find(|node| {
                mikui_core::components::popover::Parts::for_trigger(tree, node.id).is_some()
            })
            .unwrap()
            .id;
        let document = tree
            .nodes()
            .find(|node| {
                matches!(&node.kind, NodeKind::Custom { type_name, props }
                if type_name == "context_menu_trigger" && props["label"] == "Document")
            })
            .unwrap()
            .id;
        let [open, save]: [_; 2] = tree
            .nodes()
            .filter_map(|node| {
                let NodeKind::Button(button) = &node.kind else {
                    return None;
                };
                (node.class.conversation().is_some() && !button.disabled).then_some(node.id)
            })
            .collect::<Vec<_>>()
            .try_into()
            .unwrap();
        drop(core);

        // Visit overlapping viewports. The menubar precedes Progress and
        // Conversation, so scrolling straight to the end can skip it.
        for id in [bar, trigger, document, open, save] {
            while !app.hit_test_entries().iter().any(|entry| {
                entry.node == id && entry.rect.size.width > 0.0 && entry.rect.size.height > 0.0
            }) {
                assert!(
                    app.scroll_area_by(page, 360.0),
                    "unreachable control {id:?}"
                );
            }
        }

        assert!(app.scroll_area_by(page, f32::MAX));
        // Reveal the menubar again from the end of Conversation.
        assert!(app.focus_node(bar));
        app.rebuild_scene_from_tree();
        assert_eq!(app.focused_node(), Some(bar));
        assert!(app.hit_test_entries().iter().any(|entry| entry.node == bar
            && entry.rect.size.width > 0.0
            && entry.rect.size.height > 0.0));
    }

    /// #570 — `main`'s app (built from this file's own `showcase_root()`,
    /// the exact function `main` calls) must carry `shadcn-parity`'s own
    /// canonical `canvas_root()` fixture (Card, then the Button row, then
    /// the Input row, then the ScrollArea, then the #580 Badge/Toggle/
    /// Slider/Toggle-Group rows, the #271 menu triggers, the #274 Table, the #581 rows, and the #582 rows,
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
        let menu_scroll = app.tree().get(scroll_wrapper.children[1]).unwrap();
        assert!(matches!(menu_scroll.kind, NodeKind::ScrollArea(_)));
        assert_eq!(menu_scroll.class.raw(), "h-32 shrink-0");
        let menu = app.tree().get(menu_scroll.children[0]).unwrap();
        assert!(matches!(&menu.kind, NodeKind::Custom { type_name, props }
            if type_name == "menu_list" && props["item_disabled"][1] == true
                && props["items"].as_array().unwrap().len() == 10));

        let menubar_card = app.tree().get(scroll_wrapper.children[2]).unwrap();
        let menubar_content = app.tree().get(menubar_card.children[0]).unwrap();
        let menubar = app.tree().get(menubar_content.children[1]).unwrap();
        assert!(
            matches!(&menubar.kind, NodeKind::Custom { type_name, props }
            if type_name == mikui_core::components::menubar::TYPE_NAME
                && props["label"] == "Document commands"
                && props["menus"][0]["label"] == "File"
                && props["menus"][2]["disabled"] == true
                && props["actions"][0][0].is_object())
        );

        let empty = app.tree().get(scroll_wrapper.children[3]).unwrap();
        let heading = app.tree().get(empty.children[0]).unwrap();
        assert!(matches!(&heading.kind, NodeKind::Text(text) if text.content == "Empty"));
        let previews = app.tree().get(empty.children[1]).unwrap();
        assert_eq!(previews.children.len(), 3);

        let progress = app.tree().get(scroll_wrapper.children[4]).unwrap();
        let rows = app.tree().get(progress.children[1]).unwrap();
        let expected = [
            ("Upload", "60%"),
            ("Processing", "In progress"),
            ("Download", "40%"),
        ];
        assert_eq!(rows.children.len(), expected.len());
        for (id, (name, status)) in rows.children.iter().zip(expected) {
            let row = app.tree().get(*id).unwrap();
            let bar = app.tree().get(row.children[1]).unwrap();
            let semantics = mikui_runtime::access_semantics(bar);
            assert_eq!(semantics.role, mikui_runtime::AccessRole::ProgressBar);
            assert_eq!(semantics.name.as_deref(), Some(name));
            assert_eq!(semantics.description.as_deref(), Some(status));
        }

        let groups = app.tree().get(scroll_wrapper.children[5]).unwrap();
        let labels = groups.children.iter().map(|&id| {
            let NodeKind::View(props) = &app.tree().get(id).unwrap().kind else {
                panic!("expected a Button Group")
            };
            props.button_group.as_deref().unwrap()
        });
        assert!(labels.eq(["History", "Zoom", "Delivery"]));
        let context_card = app.tree().get(scroll_wrapper.children[7]).unwrap();
        let recipe = app.tree().get(context_card.children[1]).unwrap();
        let context = app.tree().get(recipe.children[0]).unwrap();
        let trigger = app.tree().get(context.children[0]).unwrap();
        assert!(
            matches!(&trigger.kind, NodeKind::Custom { type_name, props }
            if type_name == "context_menu_trigger" && props["label"] == "Document")
        );

        let wrapper = app.tree().get(scroll_wrapper.children[0]).unwrap();
        assert_eq!(
            wrapper.children.len(),
            28,
            "canvas_root includes the #580, #271, #274, #581, and #582 rows"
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

        // #580: Badge/Toggle/Toggle-Group each lower through
        // `NodeKind::Custom` (see `mikui_core::components::Badge`'s own doc
        // comment for why — not a dedicated `NodeKind` variant), so these
        // three rows are asserted by their `type_name` rather than a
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
        assert_custom_row(7, 2, "segmented_select", "toggle-group");

        // A Slider is built from elements: a group with one slider in it.
        fn slider_states(tree: &mikui_runtime::AppTree, id: mikui_runtime::NodeId) -> Vec<bool> {
            let node = tree.get(id).unwrap();
            let semantics = mikui_runtime::semantics::tree_access_semantics(tree, node);
            let own =
                (semantics.role == mikui_runtime::AccessRole::Slider).then_some(semantics.disabled);
            let below = node.children.iter().flat_map(|&c| slider_states(tree, c));
            own.into_iter().chain(below).collect()
        }
        let sliders = app.tree().get(wrapper.children[6]).unwrap();
        assert_eq!(sliders.children.len(), 2, "slider row length");
        for (&id, disabled) in sliders.children.iter().zip([false, true]) {
            let node = app.tree().get(id).unwrap();
            let root = mikui_runtime::semantics::tree_access_semantics(app.tree(), node);
            assert_eq!(root.role, mikui_runtime::AccessRole::Group);
            assert_eq!(root.disabled, disabled);
            assert_eq!(slider_states(app.tree(), id), [disabled]);
        }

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

        // Each Select is a wrapper around its trigger and its list.
        let selects = app.tree().get(wrapper.children[16]).unwrap();
        assert_eq!(selects.children.len(), 2, "select row length");
        for &id in &selects.children {
            let trigger = app.tree().get(id).unwrap().children[0];
            assert!(matches!(
                &app.tree().get(trigger).unwrap().kind,
                NodeKind::Custom { type_name, .. } if type_name == "select"
            ));
        }

        // #582: Alert/Skeleton/Breadcrumb, same `NodeKind::Custom` shape.
        assert_custom_row(17, 2, "alert", "alert");
        assert_custom_row(18, 2, "skeleton", "skeleton");
        assert_custom_row(19, 1, "breadcrumb", "breadcrumb");

        // #582: Avatar is pure composition (View wrapping a Text
        // fallback), not a Custom node — see
        // `mikui_core::components::Avatar`'s own doc.
        let avatar_row = app.tree().get(wrapper.children[20]).unwrap();
        assert_eq!(avatar_row.children.len(), 2, "two avatars in the row");
        for &id in &avatar_row.children {
            let avatar = app.tree().get(id).unwrap();
            assert!(matches!(avatar.kind, NodeKind::View(_)));
            assert_eq!(
                avatar.children.len(),
                1,
                "fallback-only avatar has one child"
            );
            let fallback = app.tree().get(avatar.children[0]).unwrap();
            assert!(matches!(fallback.kind, NodeKind::Text(_)));
        }

        // #672 round 4: Collapsible's content is now always present in
        // the tree (toggled via the "hidden" class, not structurally
        // added/removed — see `mikui_core::components::disclosure`'s own
        // doc for why), so both an open and a closed Collapsible lower
        // to the same trigger-plus-content shape; only the content's own
        // `resolved.hidden` differs.
        let collapsible_row = app.tree().get(wrapper.children[21]).unwrap();
        assert_eq!(collapsible_row.children.len(), 2, "two collapsibles");
        let open_collapsible = app.tree().get(collapsible_row.children[0]).unwrap();
        assert_eq!(
            open_collapsible.children.len(),
            2,
            "open: trigger + content"
        );
        let closed_collapsible = app.tree().get(collapsible_row.children[1]).unwrap();
        assert_eq!(
            closed_collapsible.children.len(),
            2,
            "closed: trigger + content (content hidden, not absent)"
        );
        // The child-count assertions above no longer tell open from
        // closed by shape alone (#672 round 4 review) — assert the
        // actual `resolved.hidden` difference the comment above claims.
        assert!(
            !app.tree()
                .get(open_collapsible.children[1])
                .unwrap()
                .resolved
                .hidden,
            "open collapsible's content must not be hidden"
        );
        assert!(
            app.tree()
                .get(closed_collapsible.children[1])
                .unwrap()
                .resolved
                .hidden,
            "closed collapsible's content must be hidden"
        );

        // #672 round 4: Accordion, same composition shape — every item's
        // content is always present too, so both the open and the closed
        // item contribute trigger + content: 4 children on the
        // accordion's own View wrapper, not 3.
        let accordion_row = app.tree().get(wrapper.children[22]).unwrap();
        assert_eq!(accordion_row.children.len(), 1, "one Accordion in the row");
        let accordion = app.tree().get(accordion_row.children[0]).unwrap();
        assert_eq!(
            accordion.children.len(),
            4,
            "open item's trigger + content, closed item's trigger + content"
        );
        assert!(
            !app.tree()
                .get(accordion.children[1])
                .unwrap()
                .resolved
                .hidden,
            "first (open) accordion item's content must not be hidden"
        );
        assert!(
            app.tree()
                .get(accordion.children[3])
                .unwrap()
                .resolved
                .hidden,
            "second (closed) accordion item's content must be hidden"
        );

        // #582: Pagination, same composition shape — Previous + 5 page
        // slots (page 5 of 20, sibling_count 1: 1, ..., 4, 5, 6, ..., 20)
        // + Next = 7 Button children on the pagination's own View
        // wrapper.
        let pagination_row = app.tree().get(wrapper.children[23]).unwrap();
        assert_eq!(
            pagination_row.children.len(),
            1,
            "one Pagination in the row"
        );
        let pagination = app.tree().get(pagination_row.children[0]).unwrap();
        assert_eq!(
            pagination.children.len(),
            9,
            "Previous + 5 page buttons + Next + 2 ellipsis Text gaps"
        );

        // #582: InputOtp lowers straight to one `NodeKind::Custom` leaf
        // (see `mikui_core::components::InputOtp::lower_to_tree`) —
        // unlike every other #582 row above, there is no composed `View`
        // of child primitives underneath to assert on, only the one
        // Custom node itself.
        let input_otp_row = app.tree().get(wrapper.children[24]).unwrap();
        assert_eq!(input_otp_row.children.len(), 1, "one InputOtp in the row");
        let input_otp = app.tree().get(input_otp_row.children[0]).unwrap();
        assert!(
            matches!(&input_otp.kind, NodeKind::Custom { type_name, .. } if type_name == "input_otp"),
            "InputOtp lowers to a single input_otp Custom leaf"
        );

        // #582: unlike InputOtp, `Command` composes its own `View`
        // wrapper (a `command_query` Custom leaf + one `Button` per item
        // + a hidden empty-state `Text`) rather than lowering to a bare
        // leaf itself — see `mikui_core::components::Command`'s own doc
        // for why.
        let command_row = app.tree().get(wrapper.children[25]).unwrap();
        assert_eq!(command_row.children.len(), 1, "one Command in the row");
        let command = app.tree().get(command_row.children[0]).unwrap();
        assert_eq!(
            command.children.len(),
            5,
            "query leaf + 3 item buttons (Apple/Banana/Cherry) + empty-state text"
        );
        assert!(
            matches!(&app.tree().get(command.children[0]).unwrap().kind, NodeKind::Custom { type_name, .. } if type_name == "command_query"),
            "Command's first child is its own command_query Custom leaf"
        );

        // #582: `ContextMenu` composes its own `View` wrapper too — a
        // `context_menu_trigger` Custom leaf + a hidden content `View`
        // holding one `Button` per item — see
        // `mikui_core::components::ContextMenu::lower_to_tree` for why.
        let context_menu_row = app.tree().get(wrapper.children[26]).unwrap();
        assert_eq!(
            context_menu_row.children.len(),
            1,
            "one ContextMenu in the row"
        );
        let context_menu = app.tree().get(context_menu_row.children[0]).unwrap();
        assert_eq!(
            context_menu.children.len(),
            2,
            "trigger leaf + hidden content View"
        );
        assert!(
            matches!(&app.tree().get(context_menu.children[0]).unwrap().kind, NodeKind::Custom { type_name, .. } if type_name == "context_menu_trigger"),
            "ContextMenu's first child is its own context_menu_trigger Custom leaf"
        );
        let content = app.tree().get(context_menu.children[1]).unwrap();
        assert_eq!(
            content.children.len(),
            3,
            "3 item buttons (Copy/Paste/Delete)"
        );

        let alert_dialog_row = app.tree().get(wrapper.children[27]).unwrap();
        let dialog = app.tree().get(alert_dialog_row.children[0]).unwrap();
        assert!(matches!(
            &app.tree().get(dialog.children[0]).unwrap().kind,
            NodeKind::Custom { type_name, .. } if type_name == "alert_dialog_trigger"
        ));
    }
}
