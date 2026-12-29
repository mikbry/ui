//! System layout against a scripted provider, which shapes every character
//! as a one-em glyph of a face for its script.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use super::state::{MAX_PICTURE_BYTES, MAX_SPANS, MAX_SPAN_TEXT_BYTES};
use crate::*;

const JAPANESE: u64 = 1;
const ARABIC: u64 = 2;
const THAI: u64 = 3;
const EMOJI: u64 = 4;
const OTHER: u64 = 9;
const NO_FONT: char = '\u{10fffd}';
const SIZE: f32 = 10.0;

/// The text, language, direction and weight of a shaping.
type Asked = (String, Option<String>, bool, u16);

#[derive(Default)]
struct Scripted {
    shapes: AtomicUsize,
    /// The text and face of each shaping in one face.
    singles: Mutex<Vec<(String, u64)>>,
    /// The face that has every character.
    covering: Option<u64>,
    breaks_asked: AtomicUsize,
    languages: AtomicUsize,
    pictures: AtomicUsize,
    requests: Mutex<Vec<Asked>>,
    breaks: Vec<usize>,
    system_language: Option<&'static str>,
}

impl Scripted {
    fn calls(&self) -> usize {
        [&self.shapes, &self.breaks_asked, &self.pictures]
            .iter()
            .map(|count| count.load(Ordering::Relaxed))
            .sum::<usize>()
            + self.singles().len()
    }

    fn singles(&self) -> Vec<(String, u64)> {
        self.singles.lock().unwrap().clone()
    }

    fn last_language(&self) -> Option<String> {
        self.requests.lock().unwrap().last().unwrap().1.clone()
    }
}

fn face_of(c: char) -> u64 {
    match c as u32 {
        0x3000..=0x9fff => JAPANESE,
        0x600..=0x6ff => ARABIC,
        0xe00..=0xe7f => THAI,
        0x2600..=0x27bf | 0x1f000..=0x1faff => EMOJI,
        _ => OTHER,
    }
}

fn is_mark(c: char) -> bool {
    matches!(c, '\u{e31}' | '\u{e34}'..='\u{e3a}' | '\u{e47}'..='\u{e4e}' | '\u{64b}'..='\u{652}'
        | '\u{300}'..='\u{36f}' | '\u{1ab0}')
}

impl SystemFonts for Scripted {
    fn shape(&self, request: &SystemRequest<'_>) -> SystemShaped {
        self.shapes.fetch_add(1, Ordering::Relaxed);
        self.requests.lock().unwrap().push((
            request.text.to_owned(),
            request.language.map(str::to_owned),
            request.rtl,
            request.weight,
        ));
        let mut glyphs: Vec<(u64, SystemGlyph)> = Vec::new();
        let mut uncovered = Vec::new();
        let mut previous = ' ';
        for (byte, c) in request.text.char_indices() {
            let joined = previous == '\u{200d}'
                // The second letter of a flag, and the alef of a lam-alef.
                || (('\u{1f1e6}'..='\u{1f1ff}').contains(&c)
                    && ('\u{1f1e6}'..='\u{1f1ff}').contains(&previous))
                || (previous == '\u{644}' && c == '\u{627}');
            previous = if joined { ' ' } else { c };
            if c >= '\u{10fffb}' || matches!(c, '\u{1ab1}' | '\u{1ab2}' | '7') {
                uncovered.push(byte as u32);
                continue;
            }
            // Joiners are listed as a real provider may list them.
            if matches!(c, '\u{200d}' | '\u{fe0f}' | '\u{200b}') {
                uncovered.push(byte as u32);
                continue;
            }
            if joined {
                continue;
            }
            let mark = is_mark(c);
            glyphs.push((
                face_of(c),
                SystemGlyph {
                    glyph_id: c as u32,
                    byte: byte as u32,
                    advance: if mark { 0.0 } else { 1.0 },
                    x_offset: if mark { -0.5 } else { 0.0 },
                    y_offset: if mark { 0.25 } else { 0.0 },
                },
            ));
        }
        if request.rtl {
            glyphs.reverse();
        }
        let mut runs: Vec<SystemRun> = Vec::new();
        for (face, glyph) in glyphs {
            match runs.last_mut() {
                Some(run) if run.face.0 == face => run.glyphs.push(glyph),
                _ => runs.push(SystemRun {
                    face: SystemFaceKey(face),
                    color: face == EMOJI,
                    glyphs: vec![glyph],
                }),
            }
        }
        SystemShaped { runs, uncovered }
    }

    fn shape_in(&self, request: &SystemRequest<'_>, face: SystemFaceKey) -> Option<SystemShaped> {
        let asked = (request.text.to_owned(), face.0);
        self.singles.lock().unwrap().push(asked);
        let mut glyphs = Vec::new();
        let mut uncovered = Vec::new();
        for (byte, c) in request.text.char_indices() {
            // A joiner is listed, and is no reason to give up the face.
            if c == '\u{200d}' || (Some(face.0) != self.covering && face_of(c) != face.0) {
                uncovered.push(byte as u32);
                continue;
            }
            glyphs.push(SystemGlyph {
                glyph_id: c as u32,
                byte: byte as u32,
                advance: if is_mark(c) { 0.0 } else { 1.0 },
                x_offset: 0.0,
                y_offset: 0.0,
            });
        }
        if request.rtl {
            glyphs.reverse();
        }
        let run = SystemRun {
            face,
            color: false,
            glyphs,
        };
        Some(SystemShaped {
            runs: vec![run],
            uncovered,
        })
    }

    fn outline(&self, _face: SystemFaceKey, glyph: u32) -> Option<GlyphOutline> {
        (glyph != 0).then(|| GlyphOutline {
            units_per_em: 1000,
            ink_bounds: OutlineBounds::default(),
            commands: Vec::new(),
        })
    }

    fn picture(&self, _face: SystemFaceKey, _glyph: u32, size_px: u32) -> Option<SystemPicture> {
        self.pictures.fetch_add(1, Ordering::Relaxed);
        Some(SystemPicture {
            width: size_px,
            height: size_px,
            left: 0.0,
            top: 1.0,
            em_width: 1.0,
            em_height: 1.0,
            rgba: vec![0; (size_px * size_px * 4) as usize].into(),
        })
    }

    fn language(&self) -> Option<String> {
        self.languages.fetch_add(1, Ordering::Relaxed);
        self.system_language.map(str::to_owned)
    }

    fn line_breaks(&self, _text: &str, _language: Option<&str>) -> Option<Vec<usize>> {
        self.breaks_asked.fetch_add(1, Ordering::Relaxed);
        Some(self.breaks.clone())
    }
}

fn lato() -> (CompositeTextSystem, LayoutSpec) {
    let mut system = CompositeTextSystem::new();
    let font_id = system
        .register_sfnt_face(
            Arc::from(&include_bytes!("../../tests/fixtures/lato/Lato-Regular.ttf")[..]),
            0,
        )
        .unwrap();
    let spec = LayoutSpec {
        font_id,
        font_size_px: SIZE,
        line_height_px: 16.0,
        ..LayoutSpec::default()
    };
    (system, spec)
}

fn attached(provider: Scripted) -> (CompositeTextSystem, LayoutSpec, Arc<Scripted>) {
    let (system, spec) = lato();
    let provider = Arc::new(provider);
    system.attach_system_fonts(provider.clone());
    (system, spec, provider)
}

fn advance(system: &CompositeTextSystem, spec: &LayoutSpec, c: char) -> f32 {
    system.layout(&c.to_string(), spec, None)[0].glyphs[0].x_advance_px
}

/// The characters of each line's glyphs, in visual order.
fn lines(spec: &LayoutSpec, text: &str, runs: &[LayoutRun]) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut lines: Vec<(f32, String)> = Vec::new();
    for run in runs {
        if lines.last().map(|l| l.0) != Some(run.line_y_baseline_px) {
            lines.push((run.line_y_baseline_px, String::new()));
        }
        let line = &mut lines.last_mut().unwrap().1;
        // The scripted system names each glyph by its character.
        let system = run.render_class == TextRenderClass::Slug && run.font_id != spec.font_id;
        for glyph in &run.glyphs {
            line.push(glyph.fallback_char.unwrap_or_else(|| {
                if system {
                    char::from_u32(glyph.glyph_id).unwrap()
                } else {
                    chars[glyph.cluster as usize]
                }
            }));
        }
    }
    lines.into_iter().map(|l| l.1).collect()
}

fn assert_covers(text: &str, clusters: &[TextCluster]) {
    let mut at = 0;
    for cluster in clusters {
        assert_eq!(cluster.bytes.start, at, "{text:?}");
        assert!(cluster.bytes.end > at);
        at = cluster.bytes.end;
    }
    assert_eq!(at, text.len(), "{text:?}");
}

#[test]
fn covered_text_is_laid_out_as_before_without_a_call() {
    let (plain, spec) = lato();
    let (system, mut own_spec, provider) = attached(Scripted::default());
    own_spec.max_lines = Some(2);
    let text = "AV To, fi é\u{301}\nsecond line that wraps and is cut";
    let spec = LayoutSpec {
        max_lines: Some(2),
        ..spec
    };
    let before = plain.layout(text, &spec, Some(60.0));
    let (after, clusters) = system.layout_with_clusters(text, &own_spec, Some(60.0));
    assert!(clusters.is_none());
    let glyphs = |runs: &[LayoutRun]| {
        runs.iter()
            .map(|r| (r.origin_x_px, r.line_y_baseline_px, r.glyphs.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(glyphs(&after), glyphs(&before));
    assert_eq!(provider.calls(), 0);
}

#[test]
fn a_cluster_goes_whole_to_the_system_and_is_never_cut() {
    let (system, spec, _) = attached(Scripted::default());
    // Only the mark of the first is missing from the primary.
    for cluster in [
        "e\u{1ab0}",
        "👨\u{200d}👩\u{200d}👧",
        "🇯🇵",
        "\u{915}\u{94d}\u{937}\u{93f}",
    ] {
        let text = format!("A{cluster}A");
        let (runs, clusters) = system.layout_with_clusters(&text, &spec, Some(1.0));
        let clusters = clusters.expect("system layout");
        assert_covers(&text, &clusters);
        assert_eq!(clusters.len(), 3, "{cluster:?}");
        assert_eq!(clusters[1].bytes, 1..1 + cluster.len());
        let own: Vec<_> = runs
            .iter()
            .filter(|run| run.glyphs.iter().any(|g| g.cluster == 1))
            .collect();
        assert_eq!(own.len(), 1, "one line and one face: {cluster:?}");
        assert!(system.is_system_face(own[0].font_id), "{cluster:?}");
        assert!(own[0].glyphs.iter().all(|g| g.cluster == 1));
    }
}

#[test]
fn a_digit_or_symbol_leaves_the_text_face_only_for_its_emoji_form() {
    let (system, spec, provider) = attached(Scripted::default());
    for text in ["1 # © ™", "A\u{fe0f}"] {
        assert!(system.layout_with_clusters(text, &spec, None).1.is_none());
    }
    assert_eq!(provider.calls(), 0);
    let (runs, _) = system.layout_with_clusters("1\u{fe0f}", &spec, None);
    assert!(system.is_system_face(runs[0].font_id));
}

#[test]
fn a_mixed_line_is_ordered_and_placed() {
    let (system, spec, _) = attached(Scripted::default());
    let text = "A日本 مر ก\u{e34}😀B";
    let runs = system.layout(text, &spec, None);
    assert_eq!(lines(&spec, text, &runs), ["A日本 رم ก\u{e34}😀B"]);
    let a = advance(&system, &spec, 'A');
    let space = advance(&system, &spec, ' ');
    let b = advance(&system, &spec, 'B');
    let glyphs: Vec<(f32, f32)> = runs
        .iter()
        .flat_map(|run| {
            run.glyphs
                .iter()
                .map(|g| (run.origin_x_px + g.x_px, g.x_advance_px))
        })
        .collect();
    let expected = [a, 10.0, 10.0, space, 10.0, 10.0, space, 10.0, 0.0, 10.0, b];
    let mut pen = 0.0;
    for ((x, width), expected) in glyphs.iter().zip(expected) {
        assert!((x - pen).abs() < 0.001 && (width - expected).abs() < 0.001);
        pen += expected;
    }
    assert_eq!(glyphs.len(), expected.len());
    // Offsets are y up, as the renderers read them.
    let mark = runs
        .iter()
        .flat_map(|run| &run.glyphs)
        .find(|g| g.x_advance_px == 0.0)
        .unwrap();
    assert_eq!((mark.x_offset_px, mark.y_offset_px), (-5.0, 2.5));
    let emoji = runs
        .iter()
        .find(|run| run.glyphs[0].format == GlyphFormat::ColorBitmap)
        .unwrap();
    assert_eq!(emoji.render_class, TextRenderClass::Slug);
    assert_eq!(emoji.hinting, HintingMode::None);
}

#[test]
fn right_to_left_text_starts_at_the_right_and_mirrors_own_brackets() {
    let (system, spec, provider) = attached(Scripted::default());
    let text = "مر (A) حب";
    let runs = system.layout(text, &spec, None);
    // Base direction is that of the first strong character. The brackets of
    // the primary face are mirrored: each still opens toward the A.
    assert_eq!(lines(&spec, text, &runs), ["بح (A) رم"]);
    assert!(provider.requests.lock().unwrap().iter().all(|r| r.2));
}

#[test]
fn lines_break_between_ideographs_but_not_before_closing_punctuation() {
    let (system, spec, _) = attached(Scripted::default());
    let text = "日本語。「中」きょ";
    let runs = system.layout(text, &spec, Some(30.0));
    assert_eq!(
        lines(&spec, text, &runs),
        ["日本", "語。", "「中」", "きょ"]
    );
    let text = "日 本語";
    let runs = system.layout(text, &spec, Some(10.0));
    assert_eq!(lines(&spec, text, &runs), ["日", "本", "語"]);
}

#[test]
fn thai_breaks_where_the_system_says_and_asks_once() {
    let word = "กขคง";
    let (system, spec, provider) = attached(Scripted {
        breaks: vec![word.len(), 2 * word.len()],
        ..Scripted::default()
    });
    let text = word.repeat(3);
    let runs = system.layout(&text, &spec, Some(60.0));
    assert_eq!(lines(&spec, &text, &runs), [word, word, word]);
    let calls = provider.calls();
    let revision = system.font_registry_revision();
    let again = system.layout(&text, &spec, Some(90.0));
    assert_eq!(
        lines(&spec, &text, &again),
        [word.repeat(2), word.to_owned()]
    );
    system.layout(&text, &spec, Some(60.0));
    assert_eq!(provider.calls(), calls, "measured text makes no call");
    assert_eq!(system.font_registry_revision(), revision);
    assert_eq!(provider.shapes.load(Ordering::Relaxed), 1);
    assert_eq!(provider.languages.load(Ordering::Relaxed), 1);
}

#[test]
fn arabic_wraps_at_spaces_with_each_line_in_order() {
    let (system, spec, provider) = attached(Scripted::default());
    let text = "مرح بكم هنا";
    let runs = system.layout(text, &spec, Some(30.0));
    assert_eq!(lines(&spec, text, &runs), ["حرم", "مكب", "انه"]);
    // Each word is one span, shaped whole, however it breaks.
    let calls = provider.shapes.load(Ordering::Relaxed);
    assert_eq!(calls, 3);
    system.layout(text, &spec, Some(10.0));
    assert_eq!(provider.shapes.load(Ordering::Relaxed), calls);
}

#[test]
fn a_ligature_is_one_cluster_that_no_line_cuts() {
    let (system, spec, _) = attached(Scripted::default());
    let text = "بلاب";
    let (runs, clusters) = system.layout_with_clusters(text, &spec, Some(10.0));
    let clusters = clusters.unwrap();
    assert_covers(text, &clusters);
    assert_eq!(
        clusters.iter().map(|c| c.bytes.clone()).collect::<Vec<_>>(),
        [0..2, 2..6, 6..8]
    );
    assert!(clusters.iter().all(|c| c.level == 1));
    assert_eq!(lines(&spec, text, &runs), ["ب", "ل", "ب"]);
}

#[test]
fn a_mark_on_the_end_of_a_ligature_stays_with_it() {
    let (system, spec, _) = attached(Scripted::default());
    let text = "بلا\u{64e}ب";
    let (runs, clusters) = system.layout_with_clusters(text, &spec, None);
    assert_eq!(
        clusters
            .unwrap()
            .iter()
            .map(|c| c.bytes.clone())
            .collect::<Vec<_>>(),
        [0..2, 2..8, 8..10]
    );
    assert_eq!(lines(&spec, text, &runs), ["ب\u{64e}لب"]);
}

#[test]
fn text_fits_the_width_it_was_measured_at() {
    let (system, spec, _) = attached(Scripted::default());
    let engine = TextEngine::new(Arc::new(system));
    let texts = [
        "To AV مرحبا بكم 日本語。 😀 fi, end",
        "مرحبا Wave 日本 (AV) حب",
        "日本語 Type AVATAR 😀😀 Yo.",
        "e\u{1ab0} Lorem ipsum دolor 本 sit amet",
    ];
    for text in texts {
        for tenth in 90..300 {
            let spec = LayoutSpec {
                font_size_px: tenth as f32 / 10.0,
                ..spec.clone()
            };
            for max_lines in [None, Some(1)] {
                let spec = LayoutSpec {
                    max_lines,
                    ..spec.clone()
                };
                let prepared = engine.prepare(text, spec);
                let free = prepared.layout(None);
                let fitted = prepared.layout(Some(prepared.intrinsic_width_px()));
                let size = tenth as f32 / 10.0;
                assert_eq!(fitted.lines.len(), 1, "{text:?} at {size}");
                let count = |layout: &TextLayout| layout.runs.iter().map(|r| r.glyphs.len()).sum();
                let glyphs: [usize; 2] = [count(&free), count(&fitted)];
                assert_eq!(glyphs[0], glyphs[1], "{text:?} at {size}");
            }
        }
    }
}

#[test]
fn the_ellipsis_cuts_between_clusters() {
    let (system, spec, _) = attached(Scripted::default());
    let spec = LayoutSpec {
        max_lines: Some(1),
        ..spec
    };
    let dots = advance(&system, &spec, '…');
    let text = "日e\u{1ab0}本語";
    let (runs, clusters) = system.layout_with_clusters(text, &spec, Some(20.0 + dots));
    assert_eq!(lines(&spec, text, &runs), ["日e\u{1ab0}…"]);
    assert_covers(text, &clusters.unwrap());
    let last = runs.last().unwrap().glyphs.last().unwrap();
    assert_eq!(last.cluster as usize, text.chars().count());
    let runs = system.layout(text, &spec, Some(19.0 + dots));
    assert_eq!(lines(&spec, text, &runs), ["日…"]);
    let none = LayoutSpec {
        max_lines: Some(0),
        ..spec
    };
    assert!(system.layout(text, &none, None).is_empty());
}

#[test]
fn line_height_and_baseline_are_those_of_the_primary_face() {
    let (system, spec, _) = attached(Scripted::default());
    let engine = TextEngine::new(Arc::new(system));
    let measure = |text: &str| engine.prepare(text, spec.clone()).layout(None);
    let plain = measure("Ab\nAb");
    let mixed = measure("Ab日\nAb😀\u{10fffc}");
    assert_eq!(plain.block_height_px, mixed.block_height_px);
    assert_eq!(mixed.lines.len(), 2);
    for (plain, mixed) in plain.lines.iter().zip(&mixed.lines) {
        assert_eq!(plain.baseline_px, mixed.baseline_px);
        assert!((plain.top_px - mixed.top_px).abs() < 0.001);
    }
    for run in &mixed.runs {
        assert!(mixed
            .lines
            .iter()
            .any(|line| line.baseline_px == run.line_y_baseline_px));
    }
}

#[test]
fn clusters_cover_every_source_and_paragraph_separators_break_lines() {
    let (system, spec, _) = attached(Scripted::default());
    for text in [
        "日\r\n本",
        "مر\u{2029}حب",
        "日\n\n本\n",
        "日   ",
        "a\u{200b}日\u{200f}",
        "مر\rA\u{85}日",
    ] {
        let (_, clusters) = system.layout_with_clusters(text, &spec, Some(10.0));
        assert_covers(text, &clusters.unwrap());
    }
    let runs = system.layout("日\r\n本\u{2029}語", &spec, None);
    assert_eq!(
        lines(&spec, "日\r\n本\u{2029}語", &runs),
        ["日", "本", "語"]
    );
    let runs = system.layout("日\n\n本", &spec, None);
    assert_eq!(runs.len(), 3);
    assert!(runs[1].glyphs.is_empty());
}

#[test]
fn what_no_font_has_is_one_box_named_once() {
    let named = Arc::new(Mutex::new(Vec::new()));
    let hook = |named: &Arc<Mutex<Vec<(char, &'static str)>>>| -> MissingGlyphHook {
        let named = named.clone();
        Arc::new(move |missing| named.lock().unwrap().push((missing.ch, missing.script)))
    };
    let (system, spec, _) = attached(Scripted::default());
    let (other, other_spec, _) = attached(Scripted::default());
    system.set_missing_glyph_hook(hook(&named));
    other.set_missing_glyph_hook(hook(&named));
    // A mark that the system has does not hide a base that it lacks.
    let text = "A\u{10fffb}\u{301}B";
    let (runs, clusters) = system.layout_with_clusters(text, &spec, None);
    assert_covers(text, &clusters.unwrap());
    let marked: Vec<_> = runs
        .iter()
        .flat_map(|run| &run.glyphs)
        .filter(|glyph| glyph.cluster == 1)
        .collect();
    assert_eq!(marked.len(), 1);
    assert_eq!(marked[0].fallback_char, Some('\u{10fffb}'));
    if cfg!(debug_assertions) {
        let name = ('\u{10fffb}', "unlisted script");
        assert_eq!(std::mem::take(&mut *named.lock().unwrap()), [name]);
    }
    let text = "A\u{10fffd}B";
    for (system, spec) in [(&system, &spec), (&other, &other_spec)] {
        let runs = system.layout(text, spec, None);
        system.layout(text, spec, Some(100.0));
        let boxed = &runs[1].glyphs;
        assert_eq!(boxed.len(), 1);
        assert_eq!(boxed[0].fallback_char, Some(NO_FONT));
        assert_eq!(runs[1].font_id, FontId::BITMAP);
    }
    if cfg!(debug_assertions) {
        assert_eq!(*named.lock().unwrap(), [(NO_FONT, "unlisted script")]);
    }
}

#[test]
fn an_uncovered_mark_makes_its_whole_cluster_one_box() {
    let (system, spec, provider) = attached(Scripted::default());
    let text = "A日\u{1ab1}B";
    let (runs, clusters) = system.layout_with_clusters(text, &spec, None);
    assert_covers(text, &clusters.unwrap());
    assert_eq!(runs.len(), 3);
    assert_eq!(runs[1].font_id, FontId::BITMAP);
    assert_eq!(runs[1].glyphs.len(), 1);
    assert_eq!(runs[1].glyphs[0].fallback_char, Some('\u{1ab1}'));
    assert_eq!(provider.shapes.load(Ordering::Relaxed), 1);
}

/// A system may list all of a cluster that no one font has. The box is then named
/// by what is missing, not by a base that the application can draw.
#[test]
fn a_box_is_named_by_the_mark_and_not_by_the_base_before_it() {
    let named = Arc::new(Mutex::new(Vec::new()));
    let (system, spec, _) = attached(Scripted::default());
    let names = named.clone();
    system.set_missing_glyph_hook(Arc::new(move |missing| {
        names.lock().unwrap().push(missing.ch);
    }));
    // The scripted system lists both characters. No other test may use this mark:
    // a character is named once per process.
    let runs = system.layout("A7\u{1ab2}B", &spec, None);
    assert_eq!(runs.len(), 3);
    assert_eq!(runs[1].font_id, FontId::BITMAP);
    assert_eq!(runs[1].glyphs.len(), 1);
    assert_eq!(runs[1].glyphs[0].fallback_char, Some('\u{1ab2}'));
    if cfg!(debug_assertions) {
        assert_eq!(*named.lock().unwrap(), ['\u{1ab2}']);
    }
}

#[test]
fn covered_text_asks_the_resolver_no_more_than_before() {
    let (system, spec, _) = attached(Scripted::default());
    let questions = || system.fallback.questions.load(Ordering::Relaxed);
    let text = "AV To\nsecond line";
    system.layout(text, &spec, Some(60.0));
    // One for each character, the line break too.
    assert_eq!(questions(), text.chars().count());
}

#[test]
fn a_digit_without_an_emoji_form_stays_with_the_text_face() {
    // The provider has no `7`.
    let (system, spec, _) = attached(Scripted::default());
    let runs = system.layout("7\u{fe0f}", &spec, None);
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].font_id, spec.font_id);
    assert_eq!(runs[0].glyphs.len(), 1);
}

#[test]
fn without_a_provider_the_drawing_is_as_before_and_is_named() {
    let named = Arc::new(AtomicUsize::new(0));
    let (system, spec) = lato();
    let count = named.clone();
    system.set_missing_glyph_hook(Arc::new(move |missing| {
        assert_eq!((missing.ch, missing.script), ('\u{1200}', "Ethiopic"));
        count.fetch_add(1, Ordering::Relaxed);
    }));
    let (runs, clusters) = system.layout_with_clusters("A\u{1200}\n\u{1200}", &spec, None);
    assert!(clusters.is_none());
    assert_eq!(runs[1].font_id, FontId::BITMAP);
    assert_eq!(
        named.load(Ordering::Relaxed),
        usize::from(cfg!(debug_assertions))
    );
}

#[test]
fn a_bitmap_primary_takes_system_fonts_for_what_it_lacks() {
    let system = CompositeTextSystem::new();
    let spec = LayoutSpec::default();
    let before = system.layout("ab", &spec, None);
    let provider = Arc::new(Scripted::default());
    system.attach_system_fonts(provider.clone());
    assert_eq!(system.layout("ab", &spec, None), before);
    assert_eq!(provider.calls(), 0);
    let runs = system.layout("ab日", &spec, None);
    assert_eq!(runs.len(), 2);
    assert!(system.is_system_face(runs[1].font_id));
    assert_eq!(runs[0].line_y_baseline_px, before[0].line_y_baseline_px);
    assert_eq!(runs[1].line_y_baseline_px, before[0].line_y_baseline_px);
}

#[test]
fn the_text_then_the_application_then_the_system_name_the_language() {
    let (system, spec, provider) = attached(Scripted {
        system_language: Some("zh-Hans"),
        ..Scripted::default()
    });
    let language = |text: &str| {
        system.layout(text, &spec, None);
        provider.last_language()
    };
    assert_eq!(language("直").as_deref(), Some("zh-Hans"));
    system.set_language(Some("zh-HK"));
    assert_eq!(language("直").as_deref(), Some("zh-HK"));
    assert_eq!(language("直の").as_deref(), Some("ja"));
    assert_eq!(language("直한").as_deref(), Some("ko"));
    assert_eq!(language("直ㄅ").as_deref(), Some("zh-Hant"));
    system.set_language(None);
    assert_eq!(language("直直").as_deref(), Some("zh-Hans"));
}

#[test]
fn the_revision_follows_the_provider_and_language_not_new_faces() {
    let (system, spec) = lato();
    let first = system.font_registry_revision();
    let provider = Arc::new(Scripted::default());
    system.attach_system_fonts(provider.clone());
    let attached = system.font_registry_revision();
    assert_ne!(first, attached);
    // The first provider stays.
    system.attach_system_fonts(Arc::new(Scripted::default()));
    system.set_language(None);
    assert_eq!(system.font_registry_revision(), attached);
    system.set_language(Some("ja"));
    let japanese = system.font_registry_revision();
    assert_ne!(japanese, attached);
    system.set_language(Some("ja"));
    system.layout("日😀", &spec, None);
    assert_eq!(system.font_registry_revision(), japanese);
    assert!(provider.shapes.load(Ordering::Relaxed) > 0);
}

#[test]
fn stored_spans_are_bounded_and_faces_are_kept() {
    let (system, spec, provider) = attached(Scripted::default());
    // So that the repeated text reaches the store of spans.
    system.layout_store().unwrap().set_enabled(false);
    let runs = system.layout("😀", &spec, None);
    let face = runs[0].font_id;
    for index in 0..=MAX_SPANS as u32 {
        let c = char::from_u32(0x4e00 + index).unwrap();
        system.layout(&c.to_string(), &spec, None);
    }
    assert_eq!(system.system.counts(), (MAX_SPANS, 2));
    let shapes = provider.shapes.load(Ordering::Relaxed);
    // The oldest went out, and comes back to the same face.
    assert_eq!(system.layout("😀", &spec, None)[0].font_id, face);
    assert_eq!(provider.shapes.load(Ordering::Relaxed), shapes + 1);

    let long = "日".repeat(MAX_SPAN_TEXT_BYTES / 6);
    system.layout(&long, &spec, None);
    system.layout(&format!("{long}本"), &spec, None);
    system.layout(&format!("{long}語"), &spec, None);
    assert_eq!(system.system.counts().0, 1);
}

#[test]
fn outlines_and_pictures_come_by_the_face_id() {
    let (system, spec, provider) = attached(Scripted::default());
    let runs = system.layout("日😀", &spec, None);
    let (text, emoji) = (&runs[0], &runs[1]);
    assert_eq!(
        system.render_class(text.font_id),
        Some(TextRenderClass::Slug)
    );
    assert_eq!(system.font_generation(text.font_id), Some(0));
    assert_eq!(system.font_source(text.font_id), Some(FontSource::System));
    assert!(system.sfnt_face(text.font_id).is_none());
    let key = OutlineKey {
        font_id: text.font_id,
        font_generation: 0,
        glyph_id: text.glyphs[0].glyph_id,
        variations: Default::default(),
        synthesis_flags: 0,
        transform: Affine2Fixed::IDENTITY,
    };
    assert_eq!(system.glyph_outline(&key).unwrap().units_per_em, 1000);
    assert_eq!(
        system
            .rasterize(text.cache_key(&text.glyphs[0]))
            .unwrap_err(),
        TextError::UnsupportedRaster
    );
    let id = emoji.glyphs[0].glyph_id;
    let picture = system.system_picture(emoji.font_id, id, 512).unwrap();
    assert_eq!(picture.width, 512);
    system.system_picture(emoji.font_id, id, 512).unwrap();
    assert_eq!(provider.pictures.load(Ordering::Relaxed), 1);
    // Pictures of 1 MiB push the first one out.
    for glyph in 0..(MAX_PICTURE_BYTES >> 20) as u32 {
        system.system_picture(emoji.font_id, glyph, 512).unwrap();
    }
    let before = provider.pictures.load(Ordering::Relaxed);
    system.system_picture(emoji.font_id, id, 512).unwrap();
    assert_eq!(provider.pictures.load(Ordering::Relaxed), before + 1);
}

#[test]
fn two_text_systems_keep_their_own_faces() {
    let (first, spec, _) = attached(Scripted::default());
    let (second, other_spec, _) = attached(Scripted::default());
    let a = first.layout("日", &spec, None)[0].font_id;
    let b = second.layout("日", &other_spec, None)[0].font_id;
    assert_ne!(a, b);
    assert!(!second.is_system_face(a));
    assert_eq!(first.layout("日", &spec, Some(50.0))[0].font_id, a);
}

#[test]
fn no_line_breaks_beside_a_no_break_space() {
    for space in ['\u{a0}', '\u{202f}', '\u{2007}'] {
        // The system offers a break on each side of the space.
        let (system, spec, _) = attached(Scripted {
            breaks: vec![3, 3 + space.len_utf8()],
            ..Scripted::default()
        });
        let glued = format!("日{space}本");
        for width in [1.0, 10.0, 200.0] {
            let runs = system.layout(&glued, &spec, Some(width));
            assert_eq!(lines(&spec, &glued, &runs), [glued.as_str()], "{width}");
        }
        // The group overflows alone, and the text around it still wraps.
        let text = format!("語{glued}{space}語 語");
        let group = format!("{glued}{space}語");
        let runs = system.layout(&text, &spec, Some(10.0));
        assert_eq!(lines(&spec, &text, &runs), ["語", group.as_str(), "語"]);
    }
    let (system, spec, _) = attached(Scripted::default());
    let text = "日日\u{a0}本";
    let runs = system.layout(text, &spec, Some(22.0));
    assert_eq!(lines(&spec, text, &runs), ["日", "日\u{a0}本"]);

    let text = "10\u{202f}km 日本";
    let width = |text: &str| {
        let runs = system.layout(text, &spec, None);
        let glyphs = runs.iter().flat_map(|run| &run.glyphs);
        glyphs.map(|glyph| glyph.x_advance_px).sum::<f32>()
    };
    let runs = system.layout(text, &spec, Some(width("10\u{202f}km") + 0.5));
    assert_eq!(lines(&spec, text, &runs), ["10\u{202f}km", "日本"]);
    // Narrower than the group, it is cut only away from the space.
    let runs = system.layout(text, &spec, Some(width("10\u{202f}km") - 0.5));
    assert_eq!(lines(&spec, text, &runs), ["10\u{202f}k", "m 日", "本"]);
}

/// The face and characters of each run that draws cluster `cluster`.
fn faces_of(system: &CompositeTextSystem, runs: &[LayoutRun], cluster: u32) -> Vec<(u64, String)> {
    runs.iter()
        .filter_map(|run| {
            let text: String = run
                .glyphs
                .iter()
                .filter(|glyph| glyph.cluster == cluster)
                .map(|g| g.fallback_char.or(char::from_u32(g.glyph_id)).unwrap())
                .collect();
            let face = system.system.face_key(run.font_id).map_or(0, |key| key.0);
            (!text.is_empty()).then_some((face, text))
        })
        .collect()
}

#[test]
fn a_cluster_of_two_faces_is_asked_again_in_one() {
    // The base's face is tried first, also where it is drawn last.
    for (text, covering, asked) in [
        ("日\u{651}", JAPANESE, vec![JAPANESE]),
        ("日\u{651}", ARABIC, vec![JAPANESE, ARABIC]),
        ("م\u{300}", OTHER, vec![ARABIC, OTHER]),
    ] {
        let (system, spec, provider) = attached(Scripted {
            covering: Some(covering),
            ..Scripted::default()
        });
        let runs = system.layout(text, &spec, None);
        let faces = faces_of(&system, &runs, 0);
        assert_eq!(faces.len(), 1, "{text:?}");
        assert_eq!(faces[0].0, covering, "{text:?}");
        assert_eq!(faces[0].1.chars().count(), 2, "{text:?}");
        let asked: Vec<_> = asked.iter().map(|&f| (text.to_owned(), f)).collect();
        assert_eq!(provider.singles(), asked, "{text:?}");
        let calls = provider.calls();
        assert_eq!(system.layout(text, &spec, None), runs);
        system.layout(text, &spec, Some(1.0));
        assert_eq!(provider.calls(), calls, "measured text asks nothing");
    }
}

#[test]
fn a_cluster_that_no_one_face_has_is_one_box() {
    let (system, spec, provider) = attached(Scripted::default());
    let text = "A日\u{651}B";
    let (runs, clusters) = system.layout_with_clusters(text, &spec, None);
    assert_covers(text, &clusters.unwrap());
    assert_eq!(faces_of(&system, &runs, 1), [(0, "日".to_owned())]);
    assert_eq!(runs[1].font_id, FontId::BITMAP);
    assert_eq!(provider.singles().len(), 2);
    let calls = provider.calls();
    system.layout(text, &spec, Some(5.0));
    assert_eq!(provider.calls(), calls, "that no face has it is kept too");
}

#[test]
fn a_mark_merged_into_a_cluster_shares_its_face() {
    // The alef has no glyph of its own, and its mark is of a third face.
    let text = "بلا\u{300}ب";
    for covering in [Some(OTHER), None] {
        let (system, spec, provider) = attached(Scripted {
            covering,
            ..Scripted::default()
        });
        let (runs, clusters) = system.layout_with_clusters(text, &spec, None);
        assert_covers(text, &clusters.unwrap());
        assert_eq!(provider.singles()[0], ("لا\u{300}".to_owned(), ARABIC));
        let faces = faces_of(&system, &runs, 1);
        assert_eq!(faces.len(), 1, "{faces:?}");
        assert_eq!(faces[0].0, covering.unwrap_or(0));
    }
}

#[test]
fn a_cluster_of_one_face_asks_nothing_more() {
    let (system, spec, provider) = attached(Scripted::default());
    system.layout("日本 مر ก\u{e34} 👨\u{200d}👩 e\u{1ab0}", &spec, None);
    assert_eq!(provider.singles(), []);
}
