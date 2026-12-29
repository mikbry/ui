//! Shaped labels choose a face per character from the primary and its chain.
//! Expected advances come from the font files and the HarfBuzz fixtures.
#![cfg(feature = "opentype-shaping")]

use std::sync::Arc;

use mikui_text::shaping::opentype::bidi::{plan_bidi_text, ParagraphDirection};
use mikui_text::shaping::opentype::ShapeError;
use mikui_text::{
    CompositeTextSystem, FontId, LayoutRun, LayoutSpec, TextAlign, TextRenderClass, TextSystem,
};

const LATO: &[u8] = include_bytes!("fixtures/lato/Lato-Regular.ttf");
const AMIRI: &[u8] = include_bytes!("fixtures/amiri/Amiri-Regular.ttf");
const SIZE: f32 = 20.0;
const LINE: f32 = 28.0;
/// "سَلَام", as in the mixed HarfBuzz fixture.
const SALAM: &str = "\u{633}\u{64e}\u{644}\u{64e}\u{627}\u{645}";

struct Fonts {
    system: CompositeTextSystem,
    lato: FontId,
    amiri: FontId,
}

fn fonts() -> Fonts {
    let mut system = CompositeTextSystem::new();
    let lato = system.register_sfnt_face(Arc::from(LATO), 0).unwrap();
    let amiri = system.register_sfnt_face(Arc::from(AMIRI), 0).unwrap();
    system.set_fallback_chain(lato, &[amiri]).unwrap();
    system.enable_bidi_labels();
    Fonts {
        system,
        lato,
        amiri,
    }
}

impl Fonts {
    fn spec(&self) -> LayoutSpec {
        LayoutSpec {
            font_id: self.lato,
            font_size_px: SIZE,
            line_height_px: LINE,
            ..LayoutSpec::default()
        }
    }

    fn layout(&self, text: &str) -> Vec<LayoutRun> {
        self.system.layout(text, &self.spec(), None)
    }
}

/// Unkerned advance of `text`, straight from `hmtx`.
fn hmtx(font: &[u8], text: &str) -> f32 {
    let face = ttf_parser::Face::parse(font, 0).unwrap();
    text.chars()
        .map(|ch| {
            let glyph = face.glyph_index(ch).unwrap();
            f32::from(face.glyph_hor_advance(glyph).unwrap())
        })
        .sum::<f32>()
        * SIZE
        / f32::from(face.units_per_em())
}

/// The advance of [`SALAM`], from the fixture's rows for its source bytes.
fn salam_advance() -> f32 {
    let face = ttf_parser::Face::parse(AMIRI, 0).unwrap();
    let units: i32 = salam_rows().iter().map(|row| row[2]).sum();
    units as f32 * SIZE / f32::from(face.units_per_em())
}

/// `glyph, byte, x_advance, y_advance, x_offset, y_offset`, in paint order.
fn salam_rows() -> Vec<Vec<i32>> {
    include_str!("fixtures/amiri/mixed.shaping.txt")
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| {
            line.split_whitespace()
                .map(|n| n.parse().unwrap())
                .collect::<Vec<i32>>()
        })
        .filter(|row| (7..19).contains(&row[1]))
        .collect()
}

fn glyphs(runs: &[LayoutRun]) -> impl Iterator<Item = (&LayoutRun, &mikui_text::LayoutGlyph)> {
    runs.iter()
        .flat_map(|run| run.glyphs.iter().map(move |glyph| (run, glyph)))
}

fn right_edge(run: &LayoutRun) -> f32 {
    run.glyphs
        .iter()
        .map(|g| run.origin_x_px + g.x_px + g.x_advance_px)
        .fold(run.origin_x_px, f32::max)
}

fn near(a: f32, b: f32) {
    assert!((a - b).abs() < 0.001, "{a} != {b}");
}

/// The source of each visual line, without the spaces that hang past it.
fn lines(text: &str, runs: &[LayoutRun]) -> Vec<String> {
    let chars: Vec<_> = text.chars().collect();
    let mut lines: Vec<(f32, usize, usize)> = Vec::new();
    for (run, glyph) in glyphs(runs) {
        let at = glyph.cluster as usize;
        match lines.iter_mut().find(|l| l.0 == run.line_y_baseline_px) {
            Some(line) => {
                line.1 = line.1.min(at);
                line.2 = line.2.max(at);
            }
            None => lines.push((run.line_y_baseline_px, at, at)),
        }
    }
    lines
        .iter()
        .map(|&(_, first, last)| chars[first..=last].iter().collect::<String>())
        .map(|line| line.trim_end().to_owned())
        .collect()
}

#[test]
fn a_mixed_label_takes_each_character_from_the_first_face_that_has_it() {
    let fonts = fonts();
    let text = "min 12 (\u{627}\u{644}\u{639}\u{631}\u{628}\u{64a}\u{629})";
    let runs = fonts.layout(text);
    let chars: Vec<_> = text.chars().collect();
    for (run, glyph) in glyphs(&runs) {
        let ch = chars[glyph.cluster as usize];
        let arabic = ('\u{600}'..='\u{6ff}').contains(&ch);
        assert_eq!(
            run.font_id,
            if arabic { fonts.amiri } else { fonts.lato },
            "{ch:?}"
        );
        assert_eq!(run.render_class, TextRenderClass::Slug);
    }
    // Latin, digits, spaces and both brackets around one Arabic stretch.
    assert_eq!(
        runs.iter().map(|run| run.font_id).collect::<Vec<_>>(),
        [fonts.lato, fonts.amiri, fonts.lato]
    );
    near(runs[0].origin_x_px, 0.0);
    near(runs[1].origin_x_px, hmtx(LATO, "min 12 ("));
    near(runs[2].origin_x_px, right_edge(&runs[1]));
    near(right_edge(&runs[2]) - runs[2].origin_x_px, hmtx(LATO, ")"));
}

#[test]
fn joined_forms_and_marks_are_those_harfbuzz_gives_the_script_face() {
    let fonts = fonts();
    let text = format!("nun ({SALAM}) 12");
    let runs = fonts.layout(&text);
    let run = runs.iter().find(|run| run.font_id == fonts.amiri).unwrap();
    let face = ttf_parser::Face::parse(AMIRI, 0).unwrap();
    let scale = SIZE / f32::from(face.units_per_em());
    let rows = salam_rows();
    assert_eq!(run.glyphs.len(), rows.len());
    for (glyph, row) in run.glyphs.iter().zip(&rows) {
        assert_eq!(glyph.glyph_id, row[0] as u32);
        near(glyph.x_advance_px, row[2] as f32 * scale);
        near(glyph.x_offset_px, row[4] as f32 * scale);
        near(glyph.y_offset_px, row[5] as f32 * scale);
    }
    // Scalar indices into the whole label.
    assert_eq!(
        run.glyphs.iter().map(|g| g.cluster).collect::<Vec<_>>(),
        [10, 9, 7, 7, 5, 5].map(|i| i as u32)
    );
}

#[test]
fn line_metrics_are_the_primary_faces() {
    let fonts = fonts();
    let latin = fonts.layout("Button")[0].clone();
    for text in [SALAM.to_owned(), format!("Button {SALAM}")] {
        for run in fonts.layout(&text) {
            assert_eq!(run.line_y_baseline_px, latin.line_y_baseline_px, "{text}");
            assert_eq!(run.line_ascent_px, latin.line_ascent_px, "{text}");
            assert_eq!(run.line_descent_px, latin.line_descent_px, "{text}");
            assert_eq!(run.origin_y_px, latin.origin_y_px, "{text}");
        }
    }
}

#[test]
fn center_and_end_alignment_move_every_run_of_a_line_together() {
    let fonts = fonts();
    let text = format!("nun {SALAM} nun");
    let total = hmtx(LATO, "nun  nun") + salam_advance();
    let start = fonts.layout(&text);
    assert_eq!(start.len(), 3);
    near(right_edge(&start[2]), total);
    for (align, factor) in [(TextAlign::Center, 0.5), (TextAlign::End, 1.0)] {
        let spec = LayoutSpec {
            align,
            max_lines: Some(1),
            ..fonts.spec()
        };
        let runs = fonts.system.layout(&text, &spec, Some(total + 60.0));
        assert_eq!(runs.len(), start.len());
        for (run, start) in runs.iter().zip(&start) {
            near(run.origin_x_px, start.origin_x_px + 60.0 * factor);
            assert_eq!(run.glyphs, start.glyphs);
        }
    }
}

#[test]
fn wrapping_keeps_the_faces_and_aligns_each_line() {
    let fonts = fonts();
    let text = format!("nun {SALAM} nun {SALAM} nun");
    let first = hmtx(LATO, "nun ") + salam_advance();
    let width = first + 2.0;
    let spec = LayoutSpec {
        align: TextAlign::End,
        ..fonts.spec()
    };
    let runs = fonts.system.layout(&text, &spec, Some(width));
    assert_eq!(
        lines(&text, &runs),
        [format!("nun {SALAM}"), format!("nun {SALAM}"), "nun".into()]
    );
    assert_eq!(
        runs.iter().map(|run| run.font_id).collect::<Vec<_>>(),
        [fonts.lato, fonts.amiri, fonts.lato, fonts.amiri, fonts.lato]
    );
    let baseline = runs[0].line_y_baseline_px;
    for (run, line) in runs.iter().zip([0.0, 0.0, 1.0, 1.0, 2.0]) {
        near(run.line_y_baseline_px, baseline + line * LINE);
        // The line's top goes down with its baseline.
        near(run.origin_y_px, line * LINE);
    }
    near(runs[0].origin_x_px, width - first);
    near(right_edge(&runs[1]), width);
    near(runs[2].origin_x_px, width - first);
    near(right_edge(&runs[3]), width);
    near(runs[4].origin_x_px, width - hmtx(LATO, "nun"));
}

#[test]
fn a_right_to_left_paragraph_places_a_latin_word_between_its_arabic_words() {
    let fonts = fonts();
    let text = format!("{SALAM} nun {SALAM}");
    let runs = fonts.layout(&text);
    assert_eq!(
        runs.iter().map(|run| run.font_id).collect::<Vec<_>>(),
        [fonts.amiri, fonts.lato, fonts.amiri]
    );
    // Visually: the second word, the Latin word with its spaces, the first.
    assert!(runs[0].glyphs.iter().all(|g| g.cluster >= 11));
    assert_eq!(
        runs[1].glyphs.iter().map(|g| g.cluster).collect::<Vec<_>>(),
        [10, 7, 8, 9, 6]
    );
    assert!(runs[2].glyphs.iter().all(|g| g.cluster < 6));
    near(runs[1].origin_x_px, salam_advance());
    near(runs[2].origin_x_px, salam_advance() + hmtx(LATO, " nun "));
}

#[test]
fn a_combining_latin_mark_stays_in_its_bases_face() {
    let fonts = fonts();
    let text = format!("q\u{301} {SALAM}");
    let runs = fonts.layout(&text);
    let marked: Vec<_> = glyphs(&runs).filter(|(_, g)| g.cluster == 0).collect();
    assert_eq!(marked.len(), 2);
    assert!(marked.iter().all(|(run, _)| run.font_id == fonts.lato));
    assert_eq!(runs.last().unwrap().font_id, fonts.amiri);
}

#[test]
fn arabic_separators_and_general_punctuation_stay_on_the_shaped_path() {
    let fonts = fonts();
    let lato = ttf_parser::Face::parse(LATO, 0).unwrap();
    let amiri = ttf_parser::Face::parse(AMIRI, 0).unwrap();
    let punctuation = ['\u{66b}', '\u{66c}', '\u{2022}', '\u{2026}']
        .into_iter()
        .chain('\u{6f0}'..='\u{6f9}')
        .chain('\u{2010}'..='\u{2015}')
        .chain('\u{2018}'..='\u{201f}');
    for ch in punctuation {
        let text = format!("{SALAM}{ch}{SALAM}");
        let runs = fonts.layout(&text);
        assert!(
            runs.iter()
                .all(|run| run.render_class == TextRenderClass::Slug),
            "U+{:04X}",
            ch as u32
        );
        // An initial seen is not the glyph the character map names.
        let seen = glyphs(&runs).find(|(_, g)| g.cluster == 0).unwrap().1;
        assert_ne!(
            seen.glyph_id,
            u32::from(amiri.glyph_index('\u{633}').unwrap().0),
            "U+{:04X}",
            ch as u32
        );
        let (run, _) = glyphs(&runs).find(|(_, g)| g.cluster == 6).unwrap();
        let expected = if lato.glyph_index(ch).is_some() {
            fonts.lato
        } else {
            fonts.amiri
        };
        assert_eq!(run.font_id, expected, "U+{:04X}", ch as u32);
        // The public whole-input planner keeps its repertoire.
        assert_eq!(
            plan_bidi_text(
                &fonts.system,
                &text,
                SIZE,
                &[fonts.amiri],
                ParagraphDirection::Auto
            )
            .unwrap_err(),
            ShapeError::UnsupportedSource
        );
    }
}

#[test]
fn label_order_matches_icu_on_the_fixture_paragraphs() {
    let fonts = fonts();
    let mut checked = 0;
    for fixture in include_str!("fixtures/amiri/bidi.txt")
        .lines()
        .filter(|line| line.starts_with("auto|"))
    {
        let columns: Vec<_> = fixture.split('|').collect();
        let source: String = columns[1]
            .split_whitespace()
            .map(|s| char::from_u32(u32::from_str_radix(s, 16).unwrap()).unwrap())
            .collect();
        // Only text with a right-to-left character is a shaped label.
        if !source
            .chars()
            .any(|ch| ('\u{590}'..='\u{6ff}').contains(&ch))
        {
            continue;
        }
        let runs = fonts.layout(&source);
        let mut actual: Vec<usize> = glyphs(&runs).map(|(_, g)| g.cluster as usize).collect();
        actual.dedup();
        let expected: Vec<usize> = columns[3]
            .split_whitespace()
            .map(|s| s.parse().unwrap())
            .filter(|scalar| actual.contains(scalar))
            .collect();
        assert_eq!(actual, expected, "{source:?}");
        assert!(runs
            .iter()
            .all(|run| run.render_class == TextRenderClass::Slug));
        checked += 1;
    }
    assert_eq!(checked, 10);
}

/// The lines of `before + " ع"` in a box that holds `fits` and little more.
fn broken(before: &str, fits: &str) -> String {
    let fonts = fonts();
    let text = format!("{before} \u{639}");
    let runs = fonts
        .system
        .layout(&text, &fonts.spec(), Some(hmtx(LATO, fits) + 0.6));
    lines(&text, &runs).swap_remove(0)
}

#[test]
fn labels_break_after_a_hyphen_or_dash_inside_a_word() {
    assert_eq!(broken("xx well-knownnnn", "xx well-"), "xx well-");
    assert_eq!(
        broken("xx well\u{2010}knownnnn", "xx well\u{2010}"),
        "xx well\u{2010}"
    );
    assert_eq!(
        broken("xx well\u{2013}knownnnn", "xx well\u{2013}"),
        "xx well\u{2013}"
    );
    // An em dash breaks on both sides.
    assert_eq!(
        broken("xx well\u{2014}knownnnn", "xx well\u{2014}"),
        "xx well\u{2014}"
    );
    assert_eq!(broken("xx well\u{2014}knownnnn", "xx well"), "xx well");
}

#[test]
fn labels_do_not_break_where_uax14_forbids_it() {
    // A number.
    assert_eq!(broken("xx 2-33333333", "xx 2-"), "xx");
    assert_eq!(broken("xx -555555555", "xx -"), "xx");
    // A hyphen that starts a word.
    assert_eq!(broken("xx -abcdefghi", "xx -"), "xx");
    // Before another hyphen, a closing bracket or a quote.
    assert_eq!(broken("xx ab--cdefghi", "xx ab-"), "xx");
    assert_eq!(broken("xx ab-)cdefghi", "xx ab-"), "xx");
    assert_eq!(broken("xx ab-\u{201d}cdefgh", "xx ab-"), "xx");
    // Between two em dashes.
    assert_eq!(
        broken("xx ab\u{2014}\u{2014}cdefghi", "xx ab\u{2014}"),
        "xx ab"
    );
}
