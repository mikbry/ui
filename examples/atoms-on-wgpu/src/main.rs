//! Atoms-on-wgpu — declarative AppTree rendering of the wgpu badge atom and
//! the status icon (re-introduction of the v0.5.x closed-not-merged #48 demo, now
//! via the runtime AppTree path — issue #56 §6).
//!
//! The tree is built directly with `tree.push_text` /
//! `tree.push_custom`; `WgpuRendererRegistry::with_defaults()` ships the
//! `BadgeRenderer` so the `NodeKind::Custom` payloads resolve without
//! per-app wiring; the status icons are `NodeKind::Icon` elements built with
//! `mikui_core::components::Icon::status`. The tree builder itself
//! ([`atoms_on_wgpu::build_tree`]) and the Slug-font registration helper
//! (`atoms_on_wgpu::slug_text_system`, `--features slug` only) now live in
//! this crate's `src/lib.rs` (#604), so `examples/wgpu-screenshot`'s headless
//! `atoms-slug-screenshot` golden-image binary can drive the exact same
//! tree without copying this file's logic.
//!
//! `HEADLESS=1 cargo run -p atoms-on-wgpu --release` exits after a single
//! walker pass (acceptance criterion #18 — the headless smoke gate).
//!
//! With `--features slug` (default off — see this crate's own `[features]`
//! table), `main` below also selects a Slug font before `.run()` (#165) —
//! this example's own counterpart of the seam #311/#330 wired into
//! `examples/native-showcase`/`examples/component-gallery`.

use mikui_core::components::Mikui as CoreMikui;
use mikui_graphics::Mikui;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let tree = atoms_on_wgpu::build_tree();
    let core = CoreMikui::with_tree(tree);
    let app = Mikui::from_core(core)?;

    // #165: select a Slug font before `.run()`, the same seam #311 wired
    // into `native-showcase`'s `main` — without this, `slug_font_id` stayed
    // `None` even on a `--features slug` build, so this example's title
    // text rendered through the bitmap fallback regardless of the feature
    // flag. Default (and `--no-default-features`) builds skip this block
    // entirely and keep #323's deliberate bitmap-only behavior.
    #[cfg(feature = "slug")]
    let app = {
        let (text_system, font_id) = atoms_on_wgpu::slug_text_system();
        match app.with_slug_font(text_system, font_id) {
            Ok(app) => app,
            Err(e) => {
                eprintln!("Failed to select Slug font: {}", e);
                return Err(Box::<dyn std::error::Error>::from(e.to_string()));
            }
        }
    };

    app.run()?;
    Ok(())
}
