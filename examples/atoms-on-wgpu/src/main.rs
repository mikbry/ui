//! Atoms-on-wgpu — declarative AppTree rendering of the wgpu badge + dot
//! atoms (re-introduction of the v0.5.x closed-not-merged #48 demo, now
//! via the runtime AppTree path — issue #56 §6).
//!
//! The tree is built directly with `tree.push_text` /
//! `tree.push_custom`; `WgpuRendererRegistry::with_defaults()` ships the
//! `BadgeRenderer` and `DotRenderer` so the `NodeKind::Custom` payloads
//! resolve without per-app wiring.
//!
//! `HEADLESS=1 cargo run -p atoms-on-wgpu --release` exits after a single
//! walker pass (acceptance criterion #18 — the headless smoke gate).
//!
//! With `--features slug` (default off — see this crate's own `[features]`
//! table), `main` below also selects a Slug font before `.run()` (#165) —
//! this example's own counterpart of the seam #311/#330 wired into
//! `examples/native-showcase`/`examples/component-gallery`.

use mikui_core::components::Mikui as CoreMikui;
use mikui_runtime::{AppTree, TextVariant};
use mikui_wgpu::Mikui;
use serde_json::json;

/// Lato (Google Fonts, SIL Open Font License 1.1) — embedded for this
/// example only, same fixture `examples/native-showcase`'s own `canvas_root()`
/// mirror uses (#381/#568): this example renders shadcn/ui-styled badge
/// variants, and Lato's sans-serif shape matches those better than Abel's
/// condensed-display one (the face `examples/host-embed-wgpu`/`examples/text`
/// use for their own, visually unrelated HUD/smoke content). Never bundled
/// into `mikui-wgpu` itself (font choice is a host/app decision, not a
/// library one). Only referenced under `slug`; an off-feature (default, or
/// `--no-default-features`) build never decodes it and stays on the
/// bitmap-only lane #323 pinned as this example's own default.
#[cfg(feature = "slug")]
const LATO_TTF: &[u8] = include_bytes!("../../../crates/text/tests/fixtures/lato/Lato-Regular.ttf");

/// Register [`LATO_TTF`] on a fresh [`mikui_text::CompositeTextSystem`] and
/// return the [`mikui_text::FontId`] it was minted as (#165). Factored out of
/// `main` so `mod tests` below exercises the exact same registration `main`
/// does, rather than a parallel copy that could drift from it.
#[cfg(feature = "slug")]
fn slug_text_system() -> (mikui_text::CompositeTextSystem, mikui_text::FontId) {
    let mut text_system = mikui_text::CompositeTextSystem::new();
    let font_id = text_system
        .register_sfnt_face(
            std::sync::Arc::from(LATO_TTF.to_vec().into_boxed_slice()),
            0,
        )
        .expect("Lato registers");
    (text_system, font_id)
}

const BADGE_VARIANTS: &[(&str, &str)] = &[
    ("default", "default"),
    ("destructive", "destructive"),
    ("outline", "outline"),
    ("secondary", "secondary"),
    ("ghost", "ghost"),
    ("link", "link"),
];

const DOT_VARIANTS: &[&str] = &["ok", "warn", "danger", "neutral"];
const DOT_ANIMATIONS: &[&str] = &["none", "pulse", "pulse_urgent", "spin"];

fn build_tree() -> AppTree {
    let mut tree = AppTree::new();
    let root = tree.root();

    // Title text — a regular built-in `Text` node, rendered through the
    // walker's fixed path. Position is the walker's default top-left.
    tree.push_text(
        root,
        "atoms-on-wgpu",
        TextVariant::Heading1,
        "text-4xl font-bold",
    )
    .expect("title text");

    // 12-badge grid (6 variants × 2 sizes). Coordinates are absolute so
    // the badges land in a recognisable grid without depending on the
    // walker's still-simple vertical-flow layout.
    let badge_y_default = 90.0_f32;
    let badge_y_sm = 130.0_f32;
    let badge_x_step = 120.0_f32;
    let badge_x_origin = 24.0_f32;
    for (col, (label, variant)) in BADGE_VARIANTS.iter().enumerate() {
        let x = badge_x_origin + col as f32 * badge_x_step;
        tree.push_custom(
            root,
            "badge",
            json!({
                "label": label,
                "variant": variant,
                "size": "default",
                "x": x,
                "y": badge_y_default,
                "width": 96.0,
                "height": 22.0,
            }),
            "",
        )
        .expect("badge default");
        tree.push_custom(
            root,
            "badge",
            json!({
                "label": label,
                "variant": variant,
                "size": "sm",
                "x": x,
                "y": badge_y_sm,
                "width": 72.0,
                "height": 14.0,
            }),
            "",
        )
        .expect("badge sm");
    }

    // Dot showcase — variant × animation grid, with halo + non-halo
    // columns. Mirrors the v0.5.x demo shape.
    let dot_y_origin = 200.0_f32;
    let dot_y_step = 28.0_f32;
    let dot_x_origin = 40.0_f32;
    let dot_x_step = 80.0_f32;
    for (row, variant) in DOT_VARIANTS.iter().enumerate() {
        for (col, animation) in DOT_ANIMATIONS.iter().enumerate() {
            let y = dot_y_origin + row as f32 * dot_y_step;
            let x = dot_x_origin + col as f32 * dot_x_step;
            tree.push_custom(
                root,
                "dot",
                json!({
                    "variant": variant,
                    "size": "sm",
                    "halo": false,
                    "animation": animation,
                    "x": x,
                    "y": y,
                }),
                "",
            )
            .expect("dot no-halo");
            tree.push_custom(
                root,
                "dot",
                json!({
                    "variant": variant,
                    "size": "md",
                    "halo": true,
                    "animation": animation,
                    "x": x + 30.0,
                    "y": y,
                }),
                "",
            )
            .expect("dot with-halo");
        }
    }

    tree
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let tree = build_tree();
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
        let (text_system, font_id) = slug_text_system();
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

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_runtime::NodeKind;
    use mikui_text::BitmapTextSystem;
    use mikui_wgpu::{
        tessellate_scene, walk_app_tree, BlendSpace, Size, WalkOptions, WgpuRendererRegistry,
        WgpuTheme,
    };

    #[test]
    fn build_tree_emits_title_and_twelve_badges_and_dots() {
        let tree = build_tree();
        let mut texts = 0;
        let mut badges = 0;
        let mut dots = 0;
        for node in tree.nodes() {
            match &node.kind {
                NodeKind::Text(_) => texts += 1,
                NodeKind::Custom { type_name, .. } if type_name == "badge" => badges += 1,
                NodeKind::Custom { type_name, .. } if type_name == "dot" => dots += 1,
                _ => {}
            }
        }
        assert_eq!(texts, 1, "single title text");
        assert_eq!(badges, 12, "6 variants × 2 sizes");
        // 4 variants × 4 animations × 2 (halo + no-halo) = 32 dots.
        assert_eq!(dots, 32);
    }

    #[test]
    fn tree_walks_through_default_registry_to_non_empty_render_input() {
        // #93 regression gate: the declarative tree must walk through the
        // default registry (BadgeRenderer + DotRenderer) into a non-empty
        // scene that tessellates to non-empty triangles — the displayless
        // proof that the GPU stage would draw. atoms-on-wgpu rendered empty
        // despite this producing thousands of triangles; the visual fault
        // was the MSAA resolve path (now disabled), not the walker.
        let core = CoreMikui::with_tree(build_tree());
        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = BitmapTextSystem::new();
        let options = WalkOptions {
            viewport: Size::new(1280.0, 720.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &std::collections::HashMap::new(),
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };
        let out = walk_app_tree(core.tree(), &registry, &options).expect("walk");
        assert!(
            !out.scene.primitives.is_empty(),
            "walker must emit primitives for the badge/dot tree"
        );
        let triangles = tessellate_scene(&out.scene);
        assert!(
            !triangles.is_empty(),
            "tessellation must yield non-empty render input"
        );
    }

    /// #165: `main`'s own `with_slug_font` call must actually accept the
    /// `FontId` `slug_text_system` registers — a CPU-only proof this crate
    /// can run with no GPU, mirroring `mikui-wgpu`'s own
    /// `with_scene_applies_with_slug_font_through_into_app` (`crates/wgpu/
    /// src/high_level.rs`).
    #[cfg(feature = "slug")]
    #[test]
    fn main_apps_with_slug_font_pairing_is_accepted() {
        let core = CoreMikui::with_tree(build_tree());
        let app = Mikui::from_core(core).expect("from_core");
        let (text_system, font_id) = slug_text_system();
        assert!(
            app.with_slug_font(text_system, font_id).is_ok(),
            "slug_text_system's Lato face must register as a Slug-class \
             provider that with_slug_font accepts"
        );
    }

    /// #165 regression gate: the title text this example's own `build_tree`
    /// pushes must actually route through the Slug lane once a Slug font is
    /// selected — the bug this issue closes is `main` compiling and running
    /// under `--features slug` while `slug_font_id` silently stayed `None`
    /// forever, leaving every build (feature on or off) on the bitmap
    /// fallback `tree_walks_through_default_registry_to_non_empty_render_
    /// input` above still pins as the *default*-build behavior. This test
    /// is that same walk, but with `slug_font_id: Some(font_id)` and the
    /// Slug-registered text system, then `expand_slug_text`'d the same way
    /// the real renderer's paint path does (see `crate::slug_text`'s own
    /// module doc) — proving at least one `Primitive::SlugGlyph` comes out
    /// the other end instead of a narrowed `Primitive::Text`.
    #[cfg(feature = "slug")]
    #[test]
    fn title_text_routes_through_the_slug_lane_once_a_slug_font_is_selected() {
        use mikui_vector2d::{SlugBlobCache, SlugConfig};
        use mikui_wgpu::slug_text::expand_slug_text;
        use mikui_wgpu::Primitive;

        let (text_system, font_id) = slug_text_system();
        let core = CoreMikui::with_tree(build_tree());
        let registry = WgpuRendererRegistry::with_defaults();
        let options = WalkOptions {
            viewport: Size::new(1280.0, 720.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: Some(font_id),
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &std::collections::HashMap::new(),
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };
        let out = walk_app_tree(core.tree(), &registry, &options).expect("walk");
        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
        let expanded = expand_slug_text(
            &out.scene.primitives,
            options.slug_font_id,
            options.slug_font_id_bold,
            options.slug_font_id_medium,
            &text_system,
            &mut cache,
        );
        assert!(
            expanded
                .iter()
                .any(|p| matches!(p, Primitive::SlugGlyph(_))),
            "the title text's Primitive::Text must expand into at least one \
             Primitive::SlugGlyph once a Slug font is selected — otherwise \
             it silently stayed on the bitmap lane"
        );
    }
}
