//! Native-GPU golden screenshot of `examples/atoms-on-wgpu`'s badge/dot atom
//! showcase, through the Slug lane (#604):
//!
//! ```sh
//! cargo run -p wgpu-screenshot --release --features offscreen --bin atoms-slug-screenshot
//! ```
//!
//! #165 wired `atoms-on-wgpu`'s own `main()` to select a Slug font
//! (`.with_slug_font()`) before `.run()`, and that PR's own CPU-only
//! regression test (`title_text_routes_through_the_slug_lane_once_a_
//! slug_font_is_selected`, now in `atoms-on-wgpu`'s `src/lib.rs`) proves the
//! title text's `Primitive::Text` expands into a `Primitive::SlugGlyph` once
//! that font is selected — but neither proved the badge/dot atoms (or the
//! title) actually *render* correctly on real (or Lavapipe/software) GPU
//! hardware. This binary reuses `shadcn-parity-screenshot`'s own
//! `OffscreenRenderer`/`capture_scene_rgba` pipeline (#354) against
//! `atoms_on_wgpu::build_tree()` directly, with the same single Lato face
//! `atoms_on_wgpu::slug_text_system()` registers for the real interactive
//! window (#165) — `main`'s own `with_slug_font` call only ever selects the
//! regular weight, so this binary does too (no bold/medium registration,
//! unlike `shadcn-parity-screenshot`'s three-weight setup).
//!
//! `examples/atoms-on-wgpu`'s badge/dot atoms have no shadcn/ui DOM
//! equivalent to compare against, so — same role #354 gave the `Image`
//! component's own golden — this is a self-contained golden screenshot
//! only, not a pixel-diff gate; comparing a re-capture against the
//! committed PNG is a manual/follow-up step.

#[cfg(not(feature = "offscreen"))]
fn main() {
    eprintln!(
        "atoms-slug-screenshot requires the `offscreen` feature (OffscreenRenderer) — \
         run with `cargo run -p wgpu-screenshot --release --features offscreen \
         --bin atoms-slug-screenshot`."
    );
    std::process::exit(1);
}

#[cfg(all(feature = "offscreen", not(feature = "slug")))]
fn main() {
    eprintln!(
        "atoms-slug-screenshot proves atoms-on-wgpu's Slug lane specifically — \
         run with `cargo run -p wgpu-screenshot --release --features offscreen \
         --bin atoms-slug-screenshot` (the bitmap-fallback path is explicitly \
         out of scope for this golden, see issue #604)."
    );
    std::process::exit(1);
}

#[cfg(all(feature = "offscreen", feature = "slug"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::path::Path;

    let out_dir = Path::new("examples/wgpu-screenshot/screenshots/atoms-on-wgpu");
    std::fs::create_dir_all(out_dir)?;

    let (text_system, font_id) = atoms_on_wgpu::slug_text_system();
    let text_system: std::sync::Arc<dyn mikui_text::TextSystem> = std::sync::Arc::new(text_system);
    let slug_font_id = Some(font_id);

    // `atoms-on-wgpu`'s own canonical window size — `mikui_wgpu::Mikui::
    // from_core`'s `WgpuApp::new(Scene::new(Size::new(1280.0, 720.0)))`
    // default, the same viewport `atoms_on_wgpu`'s own `mod tests` walk
    // against. There's no HTML fixture here to take a canonical width from
    // (unlike `shadcn-parity-screenshot`'s 1280 CSS px canvas-pane width),
    // so this mirrors the real interactive window's own default instead.
    // Wide/tall enough that every absolutely-positioned badge (rightmost
    // edge: x=624+width 96=720) and dot (bottommost: y=284) fits inside the
    // frame with margin.
    let width = 1280.0_f32;
    let height = 720.0_f32;

    let tree = atoms_on_wgpu::build_tree();
    let core = mikui_core::components::Mikui::with_tree(tree);
    let registry = mikui_wgpu::WgpuRendererRegistry::with_defaults();

    let empty_scroll_offsets = std::collections::HashMap::new();
    let options = mikui_wgpu::WalkOptions {
        viewport: mikui_wgpu::Size::new(width, height),
        theme: mikui_wgpu::WgpuTheme::default(),
        text_system: text_system.as_ref(),
        slug_font_id,
        slug_font_id_bold: None,
        slug_font_id_medium: None,
        caret_visible: false,
        focus_ring_fade_delta: 1.0,
        scroll_offsets: &empty_scroll_offsets,
        hovered_node: None,
        armed_node: None,
        focused_node: None,
        root_backdrop: None,
        blend_space: mikui_wgpu::BlendSpace::Linear,
        supports_disabled_layers: false,
    };
    let output = mikui_wgpu::walk_app_tree(core.tree(), &registry, &options)?;

    let offscreen = mikui_wgpu::OffscreenRenderer::with_backends(
        wgpu::Backends::PRIMARY,
        width as u32,
        height as u32,
    )?;
    let info = offscreen.adapter_info();
    eprintln!(
        "atoms-on-wgpu-slug: adapter={:?} backend={:?} device_type={:?}",
        info.name, info.backend, info.device_type
    );

    let pixels = mikui_wgpu::capture_scene_rgba(
        &offscreen,
        &output.scene,
        text_system.as_ref(),
        slug_font_id,
    )?;

    let path = out_dir.join("atoms-on-wgpu-slug.png");
    write_png(&path, width as u32, height as u32, &pixels)?;
    println!("wrote {}", path.display());

    write_manifest(
        &out_dir.join("manifest.json"),
        width as u32,
        height as u32,
        info,
    )?;
    Ok(())
}

#[cfg(all(feature = "offscreen", feature = "slug"))]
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

#[cfg(all(feature = "offscreen", feature = "slug"))]
fn write_manifest(
    path: &std::path::Path,
    width: u32,
    height: u32,
    info: &wgpu::AdapterInfo,
) -> Result<(), Box<dyn std::error::Error>> {
    fn escape(s: &str) -> String {
        s.replace('\\', "\\\\").replace('"', "\\\"")
    }

    let json = format!(
        "{{\n  \"shots\": [\n    {{\n      \"name\": \"atoms-on-wgpu-slug.png\",\n      \"width\": {},\n      \"height\": {},\n      \"adapter\": \"{}\",\n      \"backend\": \"{:?}\",\n      \"deviceType\": \"{:?}\"\n    }}\n  ]\n}}\n",
        width,
        height,
        escape(&info.name),
        info.backend,
        info.device_type,
    );
    std::fs::write(path, json)?;
    println!("wrote {}", path.display());
    Ok(())
}
