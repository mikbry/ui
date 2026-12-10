//! Headless wgpu screenshot capture (#354) — drives each of
//! `examples/showcase-common`'s gallery sections through #106's offscreen
//! harness instead of a real window, and writes one PNG per section. Closes
//! ADR 0006's deferred "Visual regression / screenshot diff infrastructure"
//! gap and replaces `examples/component-gallery`'s old manual-OS-screenshot
//! README instructions with this reproducible command:
//!
//! ```sh
//! cargo run -p wgpu-screenshot --release --features offscreen
//! ```
//!
//! Needs the `offscreen` feature (off by default — see `Cargo.toml`) and a
//! real GPU adapter at run time: `mikui_wgpu::OffscreenRenderer::with_backends`
//! is called here with `wgpu::Backends::PRIMARY`, so whichever backend the
//! local machine actually has (Metal on macOS, Vulkan/Lavapipe in CI) works —
//! unlike the library's own `gpu-tests` acceptance suite, which pins
//! Vulkan+CPU specifically for cross-machine determinism (see
//! `mikui-wgpu/src/render/offscreen.rs`'s module docs).
//!
//! Five sections, five PNGs. Button/Card/Input/ScrollArea are the four with
//! a real shadcn/ui equivalent — see this crate's own `README.md` for the
//! comparison table against the same pinned reference
//! `examples/shadcn-parity` uses. Image has none; it's a self-contained
//! golden screenshot primarily exercising this capture pipeline itself (see
//! issue #354's own scope note).

#[cfg(not(feature = "offscreen"))]
fn main() {
    eprintln!(
        "wgpu-screenshot requires the `offscreen` feature (OffscreenRenderer) — \
         run with `cargo run -p wgpu-screenshot --release --features offscreen`."
    );
    std::process::exit(1);
}

#[cfg(feature = "offscreen")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::path::Path;

    let out_dir = Path::new("examples/wgpu-screenshot/screenshots");
    std::fs::create_dir_all(out_dir)?;

    let (text_system, slug_font_id) = build_text_system();

    // Canvases are sized generously around each section's own known content
    // (padding + heading + the variant row/column it demonstrates) rather
    // than measured — a fixed, documented size is the point of a golden
    // screenshot; see this crate's README for why each one is this size.
    let shots = [
        capture_section(
            text_system.clone(),
            slug_font_id,
            "button",
            960.0,
            170.0,
            showcase_common::button_section(),
            out_dir,
        )?,
        capture_section(
            text_system.clone(),
            slug_font_id,
            "card",
            960.0,
            250.0,
            showcase_common::card_section(),
            out_dir,
        )?,
        capture_section(
            text_system.clone(),
            slug_font_id,
            "input",
            480.0,
            260.0,
            showcase_common::text_field_section(),
            out_dir,
        )?,
        capture_section(
            text_system.clone(),
            slug_font_id,
            "scroll-area",
            320.0,
            330.0,
            showcase_common::scroll_area_section(),
            out_dir,
        )?,
        capture_section(
            text_system,
            slug_font_id,
            "image",
            960.0,
            380.0,
            showcase_common::image_section(),
            out_dir,
        )?,
    ];

    write_manifest(&out_dir.join("manifest.json"), &shots)?;
    Ok(())
}

/// One capture's recorded metadata — written into `manifest.json` (#354,
/// mirroring `examples/shadcn-parity/screenshots/manifest.json`'s own
/// shape) so a captured PNG can always be traced back to the adapter that
/// drew it. Goldens here are adapter-specific the same way shadcn-parity's
/// are Chrome-version-specific: a different machine or backend can shift
/// anti-aliasing, and this is the record future-you (or CI) checks against
/// to tell "different adapter, expected drift" from "same adapter,
/// something actually regressed".
#[cfg(feature = "offscreen")]
struct Shot {
    name: String,
    width: u32,
    height: u32,
    adapter_name: String,
    backend: String,
    device_type: String,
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
            "    {{\n      \"name\": \"component-gallery-{}.png\",\n      \"width\": {},\n      \"height\": {},\n      \"adapter\": \"{}\",\n      \"backend\": \"{}\",\n      \"deviceType\": \"{}\"\n    }}",
            escape(&shot.name),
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

/// Build a fresh, isolated `mikui_core::components::Mikui` tree holding only
/// `section`, walk it through `mikui-wgpu`'s declarative bridge at a fixed
/// `width`×`height` viewport (so the capture is reproducible independent of
/// any real window's size), capture it via #106's offscreen harness, and
/// write it to `<out_dir>/component-gallery-<name>.png` — the same naming
/// `examples/component-gallery`'s old manual-capture README suggested.
#[cfg(feature = "offscreen")]
fn capture_section<C>(
    text_system: std::sync::Arc<dyn mikui_text::TextSystem>,
    slug_font_id: Option<mikui_text::FontId>,
    name: &str,
    width: f32,
    height: f32,
    section: C,
    out_dir: &std::path::Path,
) -> Result<Shot, Box<dyn std::error::Error>>
where
    C: mikui_core::components::Component + 'static,
{
    let core = mikui_core::components::Mikui::new().child(section);
    let registry = mikui_wgpu::WgpuRendererRegistry::with_defaults();
    let mut app = mikui_wgpu::WgpuApp::with_app_tree_and_text_system(core, registry, text_system);
    #[cfg(feature = "slug")]
    app.set_slug_font_id(slug_font_id);
    #[cfg(not(feature = "slug"))]
    let _ = slug_font_id;
    app.set_scene(mikui_wgpu::Scene::new(mikui_wgpu::Size::new(width, height)));
    app.rebuild_scene_from_tree();

    let offscreen = mikui_wgpu::OffscreenRenderer::with_backends(
        wgpu::Backends::PRIMARY,
        width as u32,
        height as u32,
    )?;
    let info = offscreen.adapter_info();
    eprintln!(
        "{name}: adapter={:?} backend={:?} device_type={:?}",
        info.name, info.backend, info.device_type
    );
    let shot = Shot {
        name: name.to_string(),
        width: width as u32,
        height: height as u32,
        adapter_name: info.name.clone(),
        backend: format!("{:?}", info.backend),
        device_type: format!("{:?}", info.device_type),
    };

    // #549: clear to the app's own `surface` (forced opaque) explicitly,
    // rather than relying on `capture_scene_rgba_with_slug_weights`'s own
    // `None` default (the *library default* theme's surface, #549
    // follow-up review — no relationship to whatever theme this specific
    // `app` actually built, if it ever differs). Previously that default
    // was a fixed, theme-independent native-window chrome color, close
    // enough to this app's own then-dark default surface by coincidence
    // not to matter; once the default flipped to `WgpuTheme::light()`'s
    // near-white, the mismatch became visible: page-level text some
    // sections paint directly over bare canvas, like `Card`'s/
    // `ScrollArea`'s own heading, would otherwise sit near-illegibly on a
    // near-black clear.
    let clear = mikui_wgpu::Color {
        a: 1.0,
        ..app.theme().tokens.surface
    };
    let pixels = mikui_wgpu::capture_scene_rgba_with_slug_weights(
        &offscreen,
        app.scene(),
        app.text_system().as_ref(),
        slug_font_id,
        None,
        None,
        Some(clear),
    )?;

    let path = out_dir.join(format!("component-gallery-{name}.png"));
    write_png(&path, width as u32, height as u32, &pixels)?;
    println!("wrote {}", path.display());
    Ok(shot)
}

/// Lato (Google Fonts, SIL Open Font License 1.1) — the same fixture
/// `examples/shadcn-parity`'s own `canvas_demo`/`shadcn-parity-screenshot`
/// register for the Slug lane. #568: this used to be the condensed-display
/// Abel face `examples/component-gallery`/`native-showcase` previously used
/// (#330/#311/#259) — Abel never matched shadcn/ui's sans-serif shape, so
/// this gallery capture (a `showcase-common` consumer) picks up the same
/// Lato swap `native-showcase` made. Never bundled into `mikui-wgpu` itself.
#[cfg(all(feature = "offscreen", feature = "slug"))]
const LATO_TTF: &[u8] = include_bytes!("../../../crates/text/tests/fixtures/lato/Lato-Regular.ttf");

/// Slug lane on (this crate's default, mirroring `component-gallery`'s own
/// #330 default): a `CompositeTextSystem` with Lato registered as the Slug
/// face every component's text routes through.
#[cfg(all(feature = "offscreen", feature = "slug"))]
fn build_text_system() -> (
    std::sync::Arc<dyn mikui_text::TextSystem>,
    Option<mikui_text::FontId>,
) {
    let mut text_system = mikui_text::CompositeTextSystem::new();
    let font_id = text_system
        .register_sfnt_face(
            std::sync::Arc::from(LATO_TTF.to_vec().into_boxed_slice()),
            0,
        )
        .expect("Lato registers");
    (std::sync::Arc::new(text_system), Some(font_id))
}

/// `--no-default-features --features offscreen` (bitmap fallback): the
/// bare `BitmapTextSystem`, no Slug face selected.
#[cfg(all(feature = "offscreen", not(feature = "slug")))]
fn build_text_system() -> (
    std::sync::Arc<dyn mikui_text::TextSystem>,
    Option<mikui_text::FontId>,
) {
    (
        std::sync::Arc::new(mikui_text::BitmapTextSystem::new()),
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
