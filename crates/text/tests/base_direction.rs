//! A paragraph in a given base direction. The orders are those of the Unicode
//! algorithm (UAX #9), as a browser shows them.

use std::sync::Arc;

use mikui_text::bidi::BaseDirection;
use mikui_text::{
    BitmapTextSystem, CompositeTextSystem, FontId, GlyphOutline, LayoutRun, LayoutSpec,
    SystemFaceKey, SystemFonts, SystemPicture, SystemRequest, SystemShaped, TextSystem,
};

const LATO: &[u8] = include_bytes!("fixtures/lato/Lato-Regular.ttf");

/// System fonts that have nothing: it is attached, and asked.
struct NoSystemFaces;

impl SystemFonts for NoSystemFaces {
    fn shape(&self, request: &SystemRequest<'_>) -> SystemShaped {
        SystemShaped {
            uncovered: request
                .text
                .char_indices()
                .map(|(at, _)| at as u32)
                .collect(),
            ..SystemShaped::default()
        }
    }

    fn outline(&self, _face: SystemFaceKey, _glyph: u32) -> Option<GlyphOutline> {
        None
    }

    fn picture(&self, _face: SystemFaceKey, _glyph: u32, _size_px: u32) -> Option<SystemPicture> {
        None
    }

    fn line_breaks(&self, _text: &str, _language: Option<&str>) -> Option<Vec<usize>> {
        None
    }

    fn language(&self) -> Option<String> {
        None
    }
}

/// Every path of a single run of text: the application's font and the bitmap
/// face, each with and without system fonts, and the bitmap system itself.
fn paths() -> Vec<(&'static str, Box<dyn TextSystem>, FontId)> {
    let mut paths: Vec<(&str, Box<dyn TextSystem>, FontId)> = Vec::new();
    for (name, system_fonts) in [("face", false), ("face with system fonts", true)] {
        let mut system = CompositeTextSystem::new();
        let font = system.register_sfnt_face(Arc::from(LATO), 0).unwrap();
        if system_fonts {
            system.attach_system_fonts(Arc::new(NoSystemFaces));
        }
        paths.push((name, Box::new(system), font));
    }
    for (name, system_fonts) in [("bitmap", false), ("bitmap with system fonts", true)] {
        let system = CompositeTextSystem::new();
        if system_fonts {
            system.attach_system_fonts(Arc::new(NoSystemFaces));
        }
        paths.push((name, Box::new(system), FontId::BITMAP));
    }
    paths.push((
        "bitmap system",
        Box::new(BitmapTextSystem::new()),
        FontId::BITMAP,
    ));
    paths
}

fn spec(font_id: FontId, base_direction: BaseDirection) -> LayoutSpec {
    LayoutSpec {
        font_id,
        font_size_px: 16.0,
        line_height_px: 24.0,
        base_direction,
        ..LayoutSpec::default()
    }
}

/// The source characters of each line, from left to right.
fn lines(runs: &[LayoutRun]) -> Vec<Vec<u32>> {
    runs.chunk_by(|a, b| a.line_y_baseline_px == b.line_y_baseline_px)
        .map(|line| {
            let mut glyphs: Vec<(f32, u32)> = line
                .iter()
                .flat_map(|run| {
                    run.glyphs
                        .iter()
                        .map(|glyph| (run.origin_x_px + glyph.x_px, glyph.cluster))
                })
                .collect();
            glyphs.sort_by(|a, b| a.0.total_cmp(&b.0));
            glyphs.into_iter().map(|(_, cluster)| cluster).collect()
        })
        .collect()
}

#[test]
fn a_given_direction_orders_every_path() {
    use BaseDirection::{Ltr, Rtl};
    let cases: [(&str, BaseDirection, &[u32]); 9] = [
        // Shown as "...-sk".
        ("sk-...", Rtl, &[5, 4, 3, 2, 0, 1]),
        // Shown as "12 33+".
        ("+33 12", Rtl, &[4, 5, 3, 1, 2, 0]),
        ("a.b@c.fr", Rtl, &[0, 1, 2, 3, 4, 5, 6, 7]),
        ("•••", Rtl, &[2, 1, 0]),
        ("abc", Rtl, &[0, 1, 2]),
        ("אבג 12", Rtl, &[4, 5, 3, 2, 1, 0]),
        ("אבג 12", Ltr, &[4, 5, 3, 2, 1, 0]),
        ("אבג abc", Ltr, &[2, 1, 0, 3, 4, 5, 6]),
        ("אבג abc", Rtl, &[4, 5, 6, 3, 2, 1, 0]),
    ];
    for (path, system, font) in paths() {
        for (text, base, expected) in cases {
            let (runs, clusters) = system.layout_with_clusters(text, &spec(font, base), None);
            assert_eq!(lines(&runs), [expected], "{path} {text:?} {base:?}");
            // Latin text that is left to right needs no clusters.
            if base == Rtl {
                let clusters = clusters.expect("clusters");
                assert_eq!(clusters.len(), text.chars().count(), "{path} {text:?}");
            }
        }
    }
}

#[test]
fn brackets_are_mirrored_at_right_to_left_levels() {
    for (path, system, font) in paths() {
        let glyph = |text: &str, at: usize, base| {
            let runs = system.layout(text, &spec(font, base), None);
            let glyphs = runs.iter().flat_map(|run| &run.glyphs);
            let found = glyphs.clone().find(|glyph| glyph.cluster == at as u32);
            found.expect("a glyph").glyph_id
        };
        assert_eq!(
            glyph("(12", 0, BaseDirection::Rtl),
            glyph(")", 0, BaseDirection::Auto),
            "{path}"
        );
    }
}

#[test]
fn each_line_is_ordered_and_the_ellipsis_ends_at_the_left() {
    for (path, system, font) in paths() {
        let rtl = spec(font, BaseDirection::Rtl);
        let two = system.layout("ab.\ncd.", &rtl, None);
        assert_eq!(lines(&two), [[2, 0, 1], [6, 4, 5]], "{path}");

        let one = LayoutSpec {
            max_lines: Some(1),
            ..rtl.clone()
        };
        let cut = lines(&system.layout("abcdefghijklmnop", &one, Some(60.0)));
        let past_the_end = 16;
        assert_eq!(cut.len(), 1, "{path}");
        assert_eq!(cut[0][0], past_the_end, "{path} {cut:?}");
        assert_eq!(cut[0].last(), cut[0].iter().filter(|&&c| c < 16).max());

        // A separator that ends a paragraph but no line.
        system.layout("a\rb\u{2029}c.", &rtl, None);
    }
}

#[test]
fn the_direction_is_part_of_a_kept_layout() {
    for (path, system, font) in paths() {
        let lay = |base| system.layout("sk-...", &spec(font, base), Some(200.0));
        let first = lay(BaseDirection::Auto);
        let turned = lay(BaseDirection::Rtl);
        assert_ne!(first, turned, "{path}");
        assert_eq!(first, lay(BaseDirection::Auto), "{path}");
    }
}

#[test]
fn styled_parts_take_the_levels_of_their_source() {
    let mut system = CompositeTextSystem::new();
    let font = system.register_sfnt_face(Arc::from(LATO), 0).unwrap();
    let rtl = spec(font, BaseDirection::Rtl);
    let parts = [(0..3, rtl.clone()), (3..6, rtl.clone())];
    assert!(system
        .layout_parts("sk-...", &spec(font, BaseDirection::Auto), &parts)
        .is_none());
    let shaped = system.layout_parts("sk-...", &rtl, &parts).expect("parts");
    // The hyphen is between the dots and the word: right to left.
    assert_eq!(lines(&shaped[0].0), [[2, 0, 1]]);
    assert_eq!(lines(&shaped[1].0), [[2, 1, 0]]);
    let levels: Vec<u8> = shaped[0].1.iter().map(|cluster| cluster.level).collect();
    assert_eq!(levels, [2, 2, 1]);
}

#[cfg(feature = "opentype-shaping")]
#[test]
fn a_shaped_label_takes_the_direction_and_is_kept_by_it() {
    let amiri: &[u8] = include_bytes!("fixtures/amiri/Amiri-Regular.ttf");
    let mut system = CompositeTextSystem::new();
    let font = system.register_sfnt_face(Arc::from(LATO), 0).unwrap();
    let arabic = system.register_sfnt_face(Arc::from(amiri), 0).unwrap();
    system.set_fallback_chain(font, &[arabic]).unwrap();
    system.enable_bidi_labels();
    let text = "abc مرحبا";
    for width in [None, Some(50.0)] {
        let lay = |base| system.layout(text, &spec(font, base), width);
        let first = lay(BaseDirection::Auto);
        let turned = lay(BaseDirection::Rtl);
        assert_ne!(first, turned, "{width:?}");
        assert_eq!(first, lay(BaseDirection::Auto), "{width:?}");
        if width.is_none() {
            assert_eq!(lines(&first)[0][..3], [0, 1, 2]);
            assert_eq!(lines(&turned)[0].last(), Some(&2));
        }
    }
}
