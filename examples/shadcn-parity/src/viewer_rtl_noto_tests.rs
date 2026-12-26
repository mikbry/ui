//! Lato with the Noto Arabic and Hebrew faces behind it, as a browser's font
//! list reads them.

use std::sync::Arc;

use mikui_text::shaping::opentype::bidi::{plan_bidi_text, ParagraphDirection};
use mikui_text::{CompositeTextSystem, FontId, LayoutRun, LayoutSpec, TextRenderClass, TextSystem};

type Weight = (&'static [u8], &'static [u8], &'static [u8]);

macro_rules! weight {
    ($name:literal) => {
        (
            include_bytes!(concat!("../fonts/lato/Lato-", $name, ".ttf")),
            include_bytes!(concat!("../fonts/arabic/NotoSansArabic-", $name, ".ttf")),
            include_bytes!(concat!("../fonts/hebrew/NotoSansHebrew-", $name, ".ttf")),
        )
    };
}

const WEIGHTS: [Weight; 3] = [weight!("Regular"), weight!("Medium"), weight!("Bold")];
const ARABIC: &str = "العربية";
const HEBREW: &str = "עברית";

fn register(system: &mut CompositeTextSystem, bytes: &[u8]) -> FontId {
    system.register_sfnt_face(Arc::from(bytes), 0).unwrap()
}

fn layout(system: &CompositeTextSystem, font_id: FontId, text: &str) -> Vec<LayoutRun> {
    let spec = LayoutSpec {
        font_id,
        font_size_px: 14.0,
        line_height_px: 20.0,
        ..LayoutSpec::default()
    };
    system.layout(text, &spec, None)
}

#[test]
fn one_label_takes_latin_arabic_and_hebrew_from_their_own_faces() {
    for (lato, arabic, hebrew) in WEIGHTS {
        let mut system = CompositeTextSystem::new();
        let faces = [lato, arabic, hebrew].map(|bytes| register(&mut system, bytes));
        system.set_fallback_chain(faces[0], &faces[1..]).unwrap();
        system.enable_bidi_labels();
        let text = format!("in {ARABIC} (12) {HEBREW}—in");
        let runs = layout(&system, faces[0], &text);
        let latin = layout(&system, faces[0], "in")[0].clone();
        let chars: Vec<_> = text.chars().collect();
        for run in &runs {
            assert_eq!(run.render_class, TextRenderClass::Slug);
            assert_eq!(run.line_y_baseline_px, latin.line_y_baseline_px);
            assert_eq!(run.line_ascent_px, latin.line_ascent_px);
            assert_eq!(run.line_descent_px, latin.line_descent_px);
            for glyph in &run.glyphs {
                let ch = chars[glyph.cluster as usize];
                let expected = match ch {
                    '\u{600}'..='\u{6ff}' => faces[1],
                    '\u{590}'..='\u{5ff}' => faces[2],
                    _ => faces[0],
                };
                assert_eq!(run.font_id, expected, "{ch:?}");
            }
        }
        // Each run starts where the glyphs before it end.
        let mut pen = 0.0;
        for run in &runs {
            assert!((run.origin_x_px - pen).abs() < 0.001);
            pen += run.glyphs.iter().map(|g| g.x_advance_px).sum::<f32>();
        }
        // The digits, spaces and brackets have Lato's own advances.
        let face = system.sfnt_face(faces[0]).unwrap();
        for glyph in runs.iter().flat_map(|run| &run.glyphs) {
            let ch = chars[glyph.cluster as usize];
            if matches!(ch, ' ' | '(' | ')' | '1' | '2') {
                let id = face.glyph_index(ch).unwrap();
                let width =
                    f32::from(face.advance_width(id)) * 14.0 / f32::from(face.units_per_em());
                assert!((glyph.x_advance_px - width).abs() < 0.001, "{ch:?}");
            }
        }
        // The script letters are shaped as by their face alone.
        for (word, face) in [(ARABIC, faces[1]), (HEBREW, faces[2])] {
            let start = text[..text.find(word).unwrap()].chars().count();
            let range = start as u32..(start + word.chars().count()) as u32;
            let mixed: Vec<_> = runs
                .iter()
                .flat_map(|run| &run.glyphs)
                .filter(|g| range.contains(&g.cluster))
                .map(|g| (g.glyph_id, g.x_advance_px))
                .collect();
            let alone: Vec<_> = if face == faces[1] {
                let plan =
                    plan_bidi_text(&system, word, 14.0, &[face], ParagraphDirection::Auto).unwrap();
                plan.place_paragraph(0)
                    .unwrap()
                    .iter()
                    .flat_map(|placed| &plan.clusters()[placed.logical_index].glyphs)
                    .map(|g| (g.glyph_id, g.advance_px))
                    .collect()
            } else {
                // The public planner takes no Hebrew.
                layout(&system, face, word)[0]
                    .glyphs
                    .iter()
                    .map(|g| (g.glyph_id, g.x_advance_px))
                    .collect()
            };
            assert_eq!(mixed, alone, "{word}");
        }
    }
}

#[test]
fn an_arabic_decimal_separator_is_shaped_with_the_arabic_face() {
    let (lato, arabic, _) = WEIGHTS[0];
    let mut system = CompositeTextSystem::new();
    let lato = register(&mut system, lato);
    let arabic = register(&mut system, arabic);
    system.set_fallback_chain(lato, &[arabic]).unwrap();
    system.enable_bidi_labels();
    let runs = layout(&system, lato, "سم ٫٠٠");
    assert!(runs
        .iter()
        .filter(|run| run.glyphs.iter().any(|g| g.cluster != 2))
        .all(|run| run.font_id == arabic && run.render_class == TextRenderClass::Slug));
    // Shaped: the first letter has its joined form, not the character map's.
    let face = system.sfnt_face(arabic).unwrap();
    let seen = runs
        .iter()
        .flat_map(|run| &run.glyphs)
        .find(|g| g.cluster == 0)
        .unwrap();
    assert_ne!(seen.glyph_id, u32::from(face.glyph_index('س').unwrap()));
}
