//! Native-GPU screenshot of `examples/shadcn-parity`'s actual canvas-pane
//! fixture (#542):
//!
//! ```sh
//! cargo run -p wgpu-screenshot --release --features offscreen --bin shadcn-parity-screenshot
//! ```
//!
//! `examples/wgpu-screenshot`'s main binary (`src/main.rs`, #354) already
//! proved out `OffscreenRenderer`/`capture_scene_rgba`/PNG-writing/
//! `manifest.json` against `examples/showcase-common`'s own gallery
//! sections — this binary reuses that exact pipeline, but against
//! `shadcn-parity`'s `canvas_root()` tree instead: the same Card/Button/
//! Input/ScrollArea shape and Lato font registration
//! `examples/shadcn-parity`'s `canvas_demo::canvas_start` mounts into the
//! real WebGPU canvas pane (`webgpu.html`) in a browser.
//!
//! The point (see issue #542's own motivation): every other "ground truth"
//! screenshot of that fixture goes through headless Chrome + WASM +
//! swiftshader software Vulkan — this binary instead drives `mikui-wgpu`'s
//! `OffscreenRenderer` directly against a *real* native GPU adapter (Metal
//! on macOS, Vulkan elsewhere), so a native-GPU-vs-browser/WASM rendering
//! divergence (the #512 disabled-opacity saga's own category of bug) is
//! something a developer can now screenshot and compare, not just suspect.
//!
//! Not a pixel-diff tool against `shadcn.html` or the browser WebGPU
//! capture — this just produces the native-rendered PNGs; comparing them is
//! a manual/follow-up step (see `examples/shadcn-parity`'s own
//! `capture.mjs`/`compare-computed-styles.mjs` pipeline for that half).

#[cfg(not(feature = "offscreen"))]
fn main() {
    eprintln!(
        "shadcn-parity-screenshot requires the `offscreen` feature (OffscreenRenderer) — \
         run with `cargo run -p wgpu-screenshot --release --features offscreen \
         --bin shadcn-parity-screenshot`."
    );
    std::process::exit(1);
}

#[cfg(feature = "offscreen")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::path::Path;

    let out_dir = Path::new("examples/wgpu-screenshot/screenshots/shadcn-parity");
    std::fs::create_dir_all(out_dir)?;

    let (text_system, lato, lato_bold, lato_medium) = build_text_system();
    let text_system = text_system.as_ref();

    // `examples/shadcn-parity/index.html`'s own default canvas-pane width
    // (`data-width="1280"`, `aria-pressed="true"` — the "Desktop (1280px)"
    // toggle) — the same 1280 CSS px `capture.mjs`/`webgpu-smoke.mjs` already
    // treat as this fixture's canonical desktop viewport.
    let width = 1280.0_f32;

    // #587: `harness: true` — this binary exists to pixel-diff against
    // `shadcn.html`, so it keeps the fixture-only `parity-*` marker
    // classes `canvas_root()`'s own doc comment describes.
    let core = mikui_core::components::Mikui::new().child(shadcn_parity::canvas_root(true));
    let registry = mikui_wgpu::WgpuRendererRegistry::with_defaults();

    // First pass: layout only, to measure this tree's natural content
    // height the same way `mikui_web::canvas::CanvasApp::rebuild_and_render`
    // does for the real wasm canvas pane (`crates/web/src/canvas.rs:818`) —
    // `mikui_wgpu::natural_content_height`'s own doc comment explains why a
    // single walk at any viewport height already reports every node's true,
    // unclamped rect (nothing in this fixture clips against viewport
    // height; `ScrollArea` has its own fixed `h-48`), so the height handed
    // to this measuring pass is never a real constraint, just tall enough
    // to not matter. Theme is irrelevant to layout, so `light_theme()` here
    // is an arbitrary pick, not a second theme-specific measurement.
    let empty_scroll_offsets = std::collections::HashMap::new();
    let measure_options = walk_options(
        width,
        4096.0,
        shadcn_parity::light_theme(),
        None,
        text_system,
        lato,
        lato_bold,
        lato_medium,
        &empty_scroll_offsets,
    );
    let measured = mikui_wgpu::walk_app_tree(core.tree(), &registry, &measure_options)?;
    let height = mikui_wgpu::natural_content_height(core.tree(), &measured.layouts);

    let themes: [(&str, mikui_wgpu::WgpuTheme); 2] = [
        ("light", shadcn_parity::light_theme()),
        ("dark", shadcn_parity::dark_theme()),
    ];
    let mut shots = Vec::with_capacity(themes.len());
    for (name, theme) in themes {
        shots.push(capture_theme(
            name,
            theme,
            text_system,
            lato,
            lato_bold,
            lato_medium,
            core.tree(),
            &registry,
            width,
            height,
            out_dir,
        )?);
    }

    write_manifest(&out_dir.join("manifest.json"), &shots)?;
    Ok(())
}

/// One capture's recorded metadata, mirroring `wgpu-screenshot`'s own
/// `main.rs::Shot` shape (#354) — see that struct's doc comment for why:
/// goldens here are adapter-specific, so this is the record future-you (or
/// a native-vs-browser comparison) checks against.
#[cfg(feature = "offscreen")]
struct Shot {
    name: String,
    width: u32,
    height: u32,
    theme: String,
    adapter_name: String,
    backend: String,
    device_type: String,
}

/// The real page background behind this fixture's canvas in a browser
/// (#542) — `shadcn-parity`'s `light_theme()`/`dark_theme()` both set
/// `tokens.surface` to the exact sRGB conversion of shadcn's own
/// `tokens.css` `--background` for that mode (pure white for light;
/// `WgpuTheme::dark()`'s near-black `rgb(10, 10, 10)` for dark, itself
/// `oklch(0.145 0 0)`'s conversion), forced opaque — `surface` itself is
/// never fully transparent, this just documents the invariant at the call
/// site. Used both as this capture's actual GPU clear color (`offscreen`
/// never otherwise paints a page-background quad of its own — `canvas_root`
/// wraps the fixture in a plain `p-6` margin, no `bg-*` class, same as the
/// real canvas pane) and as `WalkOptions::root_backdrop`, so a disabled
/// control's dim bakes against the exact color this binary actually clears
/// to, not this crate's unrelated fixed native-window chrome color
/// (`native_clear_color`) — nothing here has a native window, so that
/// color was never the right backdrop to guess against in the first place.
#[cfg(feature = "offscreen")]
fn page_background(theme: &mikui_wgpu::WgpuTheme) -> mikui_wgpu::Color {
    mikui_wgpu::Color {
        a: 1.0,
        ..theme.tokens.surface
    }
}

/// Build `WalkOptions` for a single walk of `shadcn_parity::canvas_root()`'s
/// tree — every field but `viewport`/`theme`/`root_backdrop` is the same
/// idle/no-interaction default every other headless `walk_app_tree` caller
/// in this repo already uses (no hover/armed/focus, caret off, no in-flight
/// focus-ring fade, no scroll offset). `blend_space: Linear` matches
/// `WgpuApp`'s own native rebuild path (`crates/wgpu/src/app.rs`), not the
/// browser/embedded `SrgbDirect` path — this binary captures the *native*
/// GPU rendering, so it must blend the same way `WgpuApp` itself does.
#[cfg(feature = "offscreen")]
#[allow(clippy::too_many_arguments)]
fn walk_options<'a>(
    width: f32,
    height: f32,
    theme: mikui_wgpu::WgpuTheme,
    root_backdrop: Option<mikui_wgpu::Color>,
    text_system: &'a dyn mikui_text::TextSystem,
    // `None` under `--no-default-features` (no `slug`) — see
    // `build_text_system`'s own doc comment for why this must track the
    // `slug` feature exactly, not be unconditionally `Some`.
    lato: Option<mikui_text::FontId>,
    lato_bold: Option<mikui_text::FontId>,
    lato_medium: Option<mikui_text::FontId>,
    // Never actually scrolled (this capture has no interactive host to
    // scroll it) — owned by the caller so `WalkOptions`'s own borrow can
    // outlive this function, rather than referencing a `HashMap::new()`
    // temporary dropped at the end of this call.
    empty_scroll_offsets: &'a std::collections::HashMap<mikui_runtime::NodeId, f32>,
) -> mikui_wgpu::WalkOptions<'a> {
    mikui_wgpu::WalkOptions {
        viewport: mikui_wgpu::Size::new(width, height),
        theme,
        text_system,
        slug_font_id: lato,
        slug_font_id_bold: lato_bold,
        slug_font_id_medium: lato_medium,
        caret_visible: false,
        focus_ring_fade_delta: 1.0,
        scroll_offsets: empty_scroll_offsets,
        hovered_node: None,
        armed_node: None,
        focused_node: None,
        root_backdrop,
        blend_space: mikui_wgpu::BlendSpace::Linear,
        supports_disabled_layers: false,
    }
}

/// Walk `tree` fresh under `theme` at `width`×`height`, capture it through
/// #106's offscreen harness (`OffscreenRenderer::with_backends`/
/// `capture_scene_rgba_with_slug_weights` — the bold/medium-aware sibling
/// #542 added to `mikui-wgpu`, since the Card title's `font-semibold` and
/// every Button label need their own registered Lato weight, not just the
/// regular face `capture_scene_rgba` alone selects), and write it to
/// `<out_dir>/shadcn-parity-<name>.png`.
#[cfg(feature = "offscreen")]
#[allow(clippy::too_many_arguments)]
fn capture_theme(
    name: &str,
    theme: mikui_wgpu::WgpuTheme,
    text_system: &dyn mikui_text::TextSystem,
    lato: Option<mikui_text::FontId>,
    lato_bold: Option<mikui_text::FontId>,
    lato_medium: Option<mikui_text::FontId>,
    tree: &mikui_runtime::AppTree,
    registry: &mikui_wgpu::WgpuRendererRegistry,
    width: f32,
    height: f32,
    out_dir: &std::path::Path,
) -> Result<Shot, Box<dyn std::error::Error>> {
    let backdrop = page_background(&theme);
    let empty_scroll_offsets = std::collections::HashMap::new();
    let options = walk_options(
        width,
        height,
        theme,
        Some(backdrop),
        text_system,
        lato,
        lato_bold,
        lato_medium,
        &empty_scroll_offsets,
    );
    let output = mikui_wgpu::walk_app_tree(tree, registry, &options)?;

    let offscreen = mikui_wgpu::OffscreenRenderer::with_backends(
        wgpu::Backends::PRIMARY,
        width as u32,
        height as u32,
    )?;
    let info = offscreen.adapter_info();
    eprintln!(
        "shadcn-parity-{name}: adapter={:?} backend={:?} device_type={:?}",
        info.name, info.backend, info.device_type
    );
    let shot = Shot {
        name: name.to_string(),
        width: width as u32,
        height: height as u32,
        theme: name.to_string(),
        adapter_name: info.name.clone(),
        backend: format!("{:?}", info.backend),
        device_type: format!("{:?}", info.device_type),
    };

    let pixels = mikui_wgpu::capture_scene_rgba_with_slug_weights(
        &offscreen,
        &output.scene,
        text_system,
        lato,
        lato_bold,
        lato_medium,
        Some(backdrop),
    )?;

    let path = out_dir.join(format!("shadcn-parity-{name}.png"));
    write_png(&path, width as u32, height as u32, &pixels)?;
    println!("wrote {}", path.display());
    Ok(shot)
}

#[cfg(feature = "offscreen")]
fn write_manifest(
    path: &std::path::Path,
    shots: &[Shot],
) -> Result<(), Box<dyn std::error::Error>> {
    fn escape(s: &str) -> String {
        s.replace('\\', "\\\\").replace('"', "\\\"")
    }

    let mut json = String::from("{\n  \"shots\": [\n");
    for (i, shot) in shots.iter().enumerate() {
        json.push_str(&format!(
            "    {{\n      \"name\": \"shadcn-parity-{}.png\",\n      \"theme\": \"{}\",\n      \"width\": {},\n      \"height\": {},\n      \"adapter\": \"{}\",\n      \"backend\": \"{}\",\n      \"deviceType\": \"{}\"\n    }}",
            escape(&shot.name),
            escape(&shot.theme),
            shot.width,
            shot.height,
            escape(&shot.adapter_name),
            escape(&shot.backend),
            escape(&shot.device_type),
        ));
        json.push_str(if i + 1 < shots.len() { ",\n" } else { "\n" });
    }
    json.push_str("  ]\n}\n");
    std::fs::write(path, json)?;
    println!("wrote {}", path.display());
    Ok(())
}

/// Lato (Google Fonts, SIL Open Font License 1.1) — the exact three weights
/// `examples/shadcn-parity`'s `canvas_demo` module registers for the real
/// WebGPU canvas pane (`LATO_TTF`/`LATO_BOLD_TTF`/`LATO_MEDIUM_TTF`), not
/// `wgpu-screenshot`'s own Abel-based `build_text_system()` in `main.rs` —
/// this binary captures the shadcn-parity fixture specifically, so it must
/// match that fixture's real font setup, not the unrelated gallery's.
#[cfg(all(feature = "offscreen", feature = "slug"))]
const LATO_TTF: &[u8] =
    include_bytes!("../../../../crates/text/tests/fixtures/lato/Lato-Regular.ttf");
#[cfg(all(feature = "offscreen", feature = "slug"))]
const LATO_BOLD_TTF: &[u8] =
    include_bytes!("../../../../crates/text/tests/fixtures/lato/Lato-Bold.ttf");
#[cfg(all(feature = "offscreen", feature = "slug"))]
const LATO_MEDIUM_TTF: &[u8] =
    include_bytes!("../../../../crates/text/tests/fixtures/lato/Lato-Medium.ttf");

/// Slug lane on (this crate's default, mirroring `main.rs`'s own
/// `build_text_system` split): a `CompositeTextSystem` with all three Lato
/// weights registered and selected.
///
/// `--no-default-features --features offscreen` (bitmap fallback, this
/// function's `not(feature = "slug")` twin below): the bare
/// `BitmapTextSystem`, every font id `None`. This must track the `slug`
/// feature exactly, not just skip *drawing* through the registered faces —
/// `mikui_wgpu::WalkOptions::slug_font_id{,_bold,_medium}` also drives
/// *measurement* (`mikui-layout`'s text metrics), so a `Some(_)` id handed
/// to the walker makes it measure every run against Lato's metrics even
/// when the `slug` feature is off and `capture_scene_rgba_with_slug_weights`
/// can only ever paint bitmap glyphs for it — a layout computed against one
/// face's metrics but painted with another's silently shifts every
/// subsequent rect (confirmed empirically: bitmap-rendered "Keyboard focus"
/// measures 113.2px wide; Lato's own metrics for the same string measure
/// 128.901px). Returning `None` here for the bitmap-fallback build keeps
/// measurement and painting on the same (bitmap) metrics, the same
/// contract `main.rs`'s own two-armed `build_text_system` already honors
/// for the gallery-section capture.
#[cfg(all(feature = "offscreen", feature = "slug"))]
fn build_text_system() -> (
    std::sync::Arc<dyn mikui_text::TextSystem>,
    Option<mikui_text::FontId>,
    Option<mikui_text::FontId>,
    Option<mikui_text::FontId>,
) {
    let mut text_system = mikui_text::CompositeTextSystem::new();
    let lato = text_system
        .register_sfnt_face(
            std::sync::Arc::from(LATO_TTF.to_vec().into_boxed_slice()),
            0,
        )
        .expect("Lato registers");
    let lato_bold = text_system
        .register_sfnt_face(
            std::sync::Arc::from(LATO_BOLD_TTF.to_vec().into_boxed_slice()),
            0,
        )
        .expect("Lato-Bold registers");
    let lato_medium = text_system
        .register_sfnt_face(
            std::sync::Arc::from(LATO_MEDIUM_TTF.to_vec().into_boxed_slice()),
            0,
        )
        .expect("Lato-Medium registers");
    (
        std::sync::Arc::new(text_system),
        Some(lato),
        Some(lato_bold),
        Some(lato_medium),
    )
}

/// `--no-default-features --features offscreen` (bitmap fallback): see the
/// slug-on twin above for why every font id must be `None` here, not just
/// the text system swapped.
#[cfg(all(feature = "offscreen", not(feature = "slug")))]
fn build_text_system() -> (
    std::sync::Arc<dyn mikui_text::TextSystem>,
    Option<mikui_text::FontId>,
    Option<mikui_text::FontId>,
    Option<mikui_text::FontId>,
) {
    (
        std::sync::Arc::new(mikui_text::BitmapTextSystem::new()),
        None,
        None,
        None,
    )
}

#[cfg(feature = "offscreen")]
fn write_png(
    path: &std::path::Path,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<(), Box<dyn std::error::Error>> {
    let file = std::fs::File::create(path)?;
    let mut encoder = png::Encoder::new(file, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(rgba)?;
    Ok(())
}
