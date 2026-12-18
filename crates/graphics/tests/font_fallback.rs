#![cfg(feature = "slug")]

use std::sync::Arc;

use mikui_graphics::components::{caret_for_x, word_click_byte_at_x};
use mikui_graphics::{place_slug_run, Color, Point, Rect, Size, WgpuTheme};
use mikui_text::{CompositeTextSystem, FontId, LayoutSpec, TextRenderClass, TextSystem};
use mikui_vector2d::{SlugBlobCache, SlugConfig};

#[test]
fn secondary_cff_runs_reach_slug_cache_and_caret_byte_mapping() {
    // Existing renamed OFL subsets; provenance/licenses live beside the fonts.
    let mut system = CompositeTextSystem::new();
    let primary =
        system
            .register_sfnt_face(
                Arc::from(
                    &include_bytes!(
                        "../../text/tests/fixtures/cff/MikuiSerifFixture-BoldItalic.otf"
                    )[..],
                ),
                0,
            )
            .unwrap();
    let secondary = system
        .register_sfnt_face(
            Arc::from(
                &include_bytes!("../../text/tests/fixtures/cff/MikuiCIDFixture-Regular.otf")[..],
            ),
            0,
        )
        .unwrap();
    system.set_fallback_chain(primary, &[secondary]).unwrap();
    let style = WgpuTheme::light().input(false);
    let spec = LayoutSpec {
        font_id: primary,
        font_size_px: style.text_style.font_size_px,
        line_height_px: style.text_style.line_height_px,
        ..Default::default()
    };
    let text = "A𠀋🦀V";
    let runs = system.layout(text, &spec, None);
    assert_eq!(
        runs.iter().map(|r| r.font_id).collect::<Vec<_>>(),
        [primary, secondary, FontId::BITMAP, primary]
    );
    let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));
    let mut first_blobs = Vec::new();
    for pass in 0..2 {
        for (index, run) in runs.iter().enumerate() {
            let placed = place_slug_run(
                &system,
                &mut cache,
                run,
                1.0,
                1.0,
                [0.0, 0.0],
                Color::rgb(1.0, 1.0, 1.0),
            );
            if run.render_class == TextRenderClass::Bitmap {
                assert!(placed.glyphs.is_empty());
                continue;
            }
            assert!(placed.bitmap_fallback.is_empty());
            assert_eq!(placed.glyphs.len(), 1);
            let glyph = &placed.glyphs[0];
            assert_eq!(glyph.origin_px, [run.origin_x_px, run.line_y_baseline_px]);
            assert_eq!(
                glyph.scale_px_per_unit,
                spec.font_size_px / system.sfnt_face(run.font_id).unwrap().units_per_em() as f32
            );
            if pass == 0 {
                first_blobs.push((index, glyph.blob.clone()));
            } else {
                let first = first_blobs.iter().find(|(i, _)| *i == index).unwrap();
                assert!(Arc::ptr_eq(&first.1, &glyph.blob));
            }
        }
    }
    assert_eq!(cache.misses(), 3);
    assert_eq!(cache.hits(), 3);

    let rect = Rect::new(Point::new(0.0, 0.0), Size::new(300.0, 40.0));
    let left = rect.inset(style.padding).origin.x;
    for (run, byte) in runs.iter().zip([0, 1, 5, 9]) {
        assert_eq!(
            caret_for_x(&system, text, primary, style, rect, left + run.origin_x_px),
            byte
        );
        let middle = left + run.origin_x_px + run.glyphs[0].x_advance_px * 0.5;
        assert_eq!(
            word_click_byte_at_x(&system, text, primary, style, rect, middle),
            byte
        );
    }
    assert_eq!(
        caret_for_x(&system, text, primary, style, rect, 1000.0),
        text.len()
    );
}
