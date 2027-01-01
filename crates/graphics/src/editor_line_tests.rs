//! The caret, clicks, highlights and composing text of editors over text of
//! fonts of the system, against a scripted provider.

use std::sync::Arc;

use mikui_core::headless::word_range;
use mikui_text::bidi::BaseDirection;
use mikui_text::system_fonts::{
    SystemFaceKey, SystemFonts, SystemGlyph, SystemPicture, SystemRequest, SystemRun, SystemShaped,
};
use mikui_text::{CompositeTextSystem, FontId, GlyphOutline, TextSystem};
use unicode_segmentation::UnicodeSegmentation;

use crate::components::{text_field_editable, textarea_composing};
use crate::editor_line::EditorLine;
use crate::scene::{Primitive, Scene, SelectionPass};
use crate::text_edit::TextEditState;
use crate::theme::WgpuTheme;
use crate::types::{Point, Rect, Size};

const JAPANESE: &str = "日本語のテキスト";
const HINDI: &str = "हिन्दी भाषा";
const THAI: &str = "ภาษาไทยดี";
const MIXED: &str = "ab مرحبا cd";
const ARABIC: &str = "مرحبا";
const FAMILY_AND_FLAG: &str = "a👨\u{200d}👩\u{200d}👧b🇫🇷c";
const TEXTS: [&str; 6] = [JAPANESE, HINDI, THAI, MIXED, ARABIC, FAMILY_AND_FLAG];

/// One em-wide glyph for each grapheme cluster, and one for lam and alef
/// together. Right-to-left glyphs come in visual order.
struct Scripted;

/// The system's one break in the Thai of these tests: after its first word.
const THAI_BREAK: &str = "ภาษา";

impl SystemFonts for Scripted {
    fn line_breaks(&self, text: &str, _language: Option<&str>) -> Option<Vec<usize>> {
        Some(
            text.match_indices(THAI_BREAK)
                .map(|(at, word)| at + word.len())
                .collect(),
        )
    }

    fn shape(&self, request: &SystemRequest<'_>) -> SystemShaped {
        let mut glyphs = Vec::new();
        let mut after_lam = false;
        for (byte, grapheme) in request.text.grapheme_indices(true) {
            let joined = after_lam && grapheme == "ا";
            after_lam = grapheme == "ل";
            if !joined {
                glyphs.push(SystemGlyph {
                    glyph_id: grapheme.chars().next().unwrap_or(' ') as u32,
                    byte: byte as u32,
                    advance: 1.0,
                    x_offset: 0.0,
                    y_offset: 0.0,
                });
            }
        }
        if request.rtl {
            glyphs.reverse();
        }
        SystemShaped {
            runs: vec![SystemRun {
                face: SystemFaceKey(1),
                color: false,
                glyphs,
            }],
            uncovered: Vec::new(),
        }
    }

    fn outline(&self, _face: SystemFaceKey, _glyph: u32) -> Option<GlyphOutline> {
        None
    }

    fn picture(&self, _face: SystemFaceKey, _glyph: u32, _size_px: u32) -> Option<SystemPicture> {
        None
    }

    fn language(&self) -> Option<String> {
        None
    }
}

pub(crate) fn scripted() -> (CompositeTextSystem, FontId) {
    let fonts = crate::default_fonts();
    fonts.text_system.attach_system_fonts(Arc::new(Scripted));
    (fonts.text_system, fonts.regular)
}

struct Field {
    system: CompositeTextSystem,
    font: FontId,
    theme: WgpuTheme,
}

impl Field {
    fn new((system, font): (CompositeTextSystem, FontId)) -> Self {
        Self {
            system,
            font,
            theme: WgpuTheme::default(),
        }
    }

    fn line<'a>(&self, text: &'a str) -> EditorLine<'a> {
        let style = self.theme.input(true);
        EditorLine::measure(&self.system, text, self.font, &style.text_style)
    }
}

fn boundaries(text: &str) -> Vec<usize> {
    text.grapheme_indices(true)
        .map(|(at, _)| at)
        .chain([text.len()])
        .collect()
}

/// What holds for any text, with real or scripted fonts.
fn check_editing(field: &Field) {
    for text in TEXTS {
        let line = field.line(text);
        assert!(line.in_clusters(), "{text}");
        let stops = boundaries(text);
        let width = line.width();
        assert!(width > 0.0, "{text}");

        // A click or a drag never lands inside a cluster.
        let mut x = -5.0;
        while x < width + 5.0 {
            assert!(stops.contains(&line.caret_at(x)), "{text} at {x}");
            let character = line.character_at(x);
            assert!(stops.contains(&character) && character < text.len());
            // A double click takes whole clusters.
            let word = word_range(text, character);
            assert!(stops.contains(&word.start) && stops.contains(&word.end));
            x += 1.5;
        }

        // Each cluster has its own box, and a highlight covers exactly those.
        let mut covered = 0.0;
        for pair in stops.windows(2) {
            let spans = line.spans(pair[0], pair[1]);
            assert_eq!(spans.len(), 1, "{text} {pair:?}");
            let (left, right) = spans[0];
            assert!(right > left, "{text} {pair:?}");
            assert_eq!(line.character_at((left + right) * 0.5), pair[0], "{text}");
            covered += right - left;
        }
        assert!((covered - width).abs() < 0.1, "{text}: {covered} {width}");
        let all: f32 = line
            .spans(0, text.len())
            .iter()
            .map(|(left, right)| right - left)
            .sum();
        assert!((all - width).abs() < 0.1, "{text}");

        // Shift and an arrow walk the clusters, and what is copied is the
        // source; Home and End reach the ends.
        let mut edit = TextEditState::from_parts(text, 0, None);
        for &stop in &stops[1..] {
            edit.move_right(true);
            assert_eq!(edit.caret(), stop, "{text}");
            assert_eq!(edit.copy().as_deref(), Some(&text[..stop]), "{text}");
        }
        edit.move_home(false);
        assert_eq!(edit.caret(), 0);
        edit.move_end(true);
        assert_eq!(edit.copy().as_deref(), Some(text));
    }
}

#[test]
fn the_caret_stays_between_clusters_and_highlights_cover_them() {
    let field = Field::new(scripted());
    check_editing(&field);
    // Left to right, the caret follows the text.
    for text in [JAPANESE, HINDI, THAI, FAMILY_AND_FLAG] {
        let line = field.line(text);
        let xs: Vec<f32> = boundaries(text).iter().map(|&at| line.x(at)).collect();
        assert!(xs.windows(2).all(|pair| pair[1] > pair[0]), "{text} {xs:?}");
        for &at in &boundaries(text) {
            assert_eq!(line.caret_at(line.x(at)), at, "{text}");
        }
    }
    // Right to left, it goes the other way.
    let line = field.line(ARABIC);
    let xs: Vec<f32> = boundaries(ARABIC).iter().map(|&at| line.x(at)).collect();
    assert!(xs.windows(2).all(|pair| pair[1] < pair[0]), "{xs:?}");
    assert_eq!(line.caret_at(-1.0), ARABIC.len());
    assert_eq!(line.caret_at(line.width() + 1.0), 0);
}

#[test]
fn the_caret_stays_where_one_clicks_across_a_change_of_direction() {
    let field = Field::new(scripted());
    for text in [MIXED, ARABIC, "مرحبا ab", "ab مرحبا"] {
        let line = field.line(text);
        for pair in boundaries(text).windows(2) {
            for (left, right) in line.spans(pair[0], pair[1]) {
                for edge in [left, right] {
                    let painted = line.x(line.caret_at(edge));
                    assert!((painted - edge).abs() < 0.01, "{text}: {edge} {painted}");
                }
            }
        }
    }
}

#[test]
fn a_ligature_is_divided_evenly() {
    let field = Field::new(scripted());
    // Lam and alef: one glyph, two clusters, read from the right.
    let line = field.line("لا");
    let width = line.width();
    assert!((line.x(0) - width).abs() < 0.01);
    assert!((line.x(2) - width * 0.5).abs() < 0.01);
    assert!(line.x(4).abs() < 0.01);
    assert_eq!(line.caret_at(width * 0.55), 2);
    assert_eq!(line.spans(0, 2), [(width * 0.5, width)]);
}

#[test]
fn leading_spaces_take_no_room() {
    let field = Field::new(scripted());
    let line = field.line("  日本");
    assert_eq!([line.x(0), line.x(1), line.x(2)], [0.0, 0.0, 0.0]);
    assert_eq!(line.caret_at(0.0), 0);
    assert!(line.x(5) > 0.0);
    assert_eq!(line.caret_at(line.width() + 1.0), "  日本".len());
}

fn selected_passes(scene: &Scene) -> Vec<Rect> {
    scene
        .primitives
        .iter()
        .filter_map(|primitive| match primitive {
            Primitive::PushSelectionPass(rect, SelectionPass::Selected) => Some(*rect),
            _ => None,
        })
        .collect()
}

#[test]
fn a_selection_in_two_places_is_painted_in_both() {
    let field = Field::new(scripted());
    let rect = Rect::new(Point::new(0.0, 0.0), Size::new(600.0, 36.0));
    // From "a" into the Arabic word: its first letters are at its right.
    let end = "ab مر".len();
    assert_eq!(field.line(MIXED).spans(0, end).len(), 2);
    let edit = TextEditState::from_parts(MIXED, end, Some(0));
    let mut scene = Scene::new(Size::new(600.0, 80.0));
    text_field_editable(
        &mut scene,
        rect,
        &edit,
        field.theme.input(true),
        &field.system,
        field.font,
        true,
    );
    let passes = selected_passes(&scene);
    assert_eq!(passes.len(), 2);
    assert!(passes[0].width_end() < passes[1].origin.x);
}

/// Japanese through an input method: kana, then kanji. Each step shows its
/// glyphs, underlined to the caret, on the same baseline.
fn check_composing(field: &Field) {
    let style = field.theme.input(true);
    let rect = Rect::new(Point::new(0.0, 0.0), Size::new(400.0, 36.0));
    let text_rect = rect.inset(style.padding);
    let spec = crate::components::line_spec(field.font, &style.text_style);
    let baseline = |text: &str| {
        let runs = field.system.layout(text, &spec, None);
        assert!(runs.iter().all(|run| !run.glyphs.is_empty()), "{text}");
        assert!(
            runs.iter().all(|run| run.font_id != FontId::BITMAP),
            "{text}"
        );
        (
            runs[0].line_y_baseline_px,
            runs[0].line_ascent_px,
            runs[0].line_descent_px,
        )
    };
    let first = baseline("a");
    let mut edit = TextEditState::from_parts("a", 1, None);
    for preedit in ["に", "にほ", "にほん", "日本"] {
        edit.set_composing(preedit, None);
        let text = edit.text().to_owned();
        assert_eq!(baseline(&text), first, "{preedit}");
        let end = field.line(&text).x(text.len());

        let mut scene = Scene::new(Size::new(400.0, 80.0));
        text_field_editable(
            &mut scene,
            rect,
            &edit,
            style,
            &field.system,
            field.font,
            true,
        );
        let quads: Vec<Rect> = scene
            .primitives
            .iter()
            .filter_map(|primitive| match primitive {
                Primitive::Quad(quad) => Some(quad.rect),
                _ => None,
            })
            .collect();
        let underline = quads
            .iter()
            .find(|quad| quad.size.height == 1.0)
            .expect("an underline");
        let start = text_rect.origin.x + field.line(&text).x(1);
        assert!((underline.origin.x - start).abs() < 0.01, "{preedit}");
        assert!((underline.width_end() - text_rect.origin.x - end).abs() < 0.01);
        let caret = quads.last().expect("a caret");
        assert!((caret.origin.x - text_rect.origin.x - end).abs() < 0.01);

        let mut scene = Scene::new(Size::new(400.0, 80.0));
        let caret = textarea_composing(
            &mut scene,
            rect,
            &text,
            Some(edit.caret()),
            24.0,
            &style,
            &field.system,
            field.font,
            edit.composing(),
            true,
        )
        .expect("a caret");
        assert!((caret.origin.x - text_rect.origin.x - end).abs() < 0.01);
    }
    edit.commit_composing("日本");
    assert_eq!(edit.text(), "a日本");
}

#[test]
fn composing_japanese_shows_at_every_step() {
    check_composing(&Field::new(scripted()));
}

#[cfg(target_os = "macos")]
#[test]
fn the_fonts_of_macos_edit_the_same_way() {
    let fonts = crate::default_fonts();
    crate::attach_system_fonts(&fonts.text_system);
    let field = Field::new((fonts.text_system, fonts.regular));
    check_editing(&field);
    check_composing(&field);
    let fonts = crate::default_fonts();
    let faces = crate::rich_text::TextFaces {
        regular: Some(fonts.regular),
        bold: Some(fonts.bold),
        medium: Some(fonts.medium),
    };
    crate::attach_system_fonts(&fonts.text_system);
    check_rich(&fonts.text_system, faces);
    check_rich_paragraphs(&fonts.text_system, faces);
    check_vowels(&fonts.text_system, faces);
    check_contexts(&fonts.text_system, faces);
}

/// Rich text in two styles, with fonts of the system.
fn check_rich(system: &CompositeTextSystem, faces: crate::rich_text::TextFaces) {
    use mikui_runtime::rich_text::RichText;

    // The bold style ends between a letter and its vowel sign.
    let rich = RichText::from_markup("<b>ह</b><em>िन्दी 日本語 </em><b>مرحبا</b>");
    let text = rich.as_str().to_owned();
    let prepared = crate::rich_text::PreparedRichText::new(
        &rich,
        system,
        faces,
        crate::types::FontWeight::Regular,
        16.0,
        24.0,
    );
    let layout = prepared.layout(None, crate::types::TextAlign::Start);
    let clusters = layout.clusters.expect("clusters");
    // Whole clusters, which cover the source.
    let stops = boundaries(&text);
    let mut at = 0;
    for cluster in clusters.iter() {
        assert_eq!(cluster.bytes.start, at);
        assert!(stops.contains(&cluster.bytes.end), "{cluster:?}");
        at = cluster.bytes.end;
    }
    assert_eq!(at, text.len());
    let glyphs: Vec<_> = layout
        .runs
        .iter()
        .flat_map(|run| run.glyphs.iter().map(move |glyph| (run, glyph)))
        .collect();
    assert!(glyphs.iter().all(|(run, _)| run.font_id != FontId::BITMAP));
    // The glyphs follow one another, the Arabic ones from its end.
    let xs: Vec<f32> = glyphs
        .iter()
        .map(|(run, glyph)| run.origin_x_px + glyph.x_px)
        .collect();
    assert!(
        xs.windows(2).all(|pair| pair[1] >= pair[0] - 0.01),
        "{xs:?}"
    );
    let arabic: Vec<u32> = glyphs
        .iter()
        .map(|(_, glyph)| glyph.cluster)
        .filter(|&cluster| cluster as usize >= text.chars().count() - 5)
        .collect();
    assert!(
        arabic.windows(2).all(|pair| pair[1] <= pair[0]),
        "{arabic:?}"
    );

    // A narrow box breaks between ideographs, never inside a cluster.
    let narrow = prepared.layout(Some(40.0), crate::types::TextAlign::Start);
    assert!(narrow.lines > 2);
    for run in &narrow.runs {
        for glyph in &run.glyphs {
            let byte = text.char_indices().nth(glyph.cluster as usize).unwrap().0;
            assert!(stops.contains(&byte));
        }
    }
}

#[test]
fn rich_text_keeps_clusters_whole_and_in_order() {
    let fonts = crate::default_fonts();
    fonts.text_system.attach_system_fonts(Arc::new(Scripted));
    let faces = crate::rich_text::TextFaces {
        regular: Some(fonts.regular),
        bold: Some(fonts.bold),
        medium: Some(fonts.medium),
    };
    check_rich(&fonts.text_system, faces);
}

/// U+2029 starts a new line, as a newline does.
fn check_rich_paragraphs(system: &CompositeTextSystem, faces: crate::rich_text::TextFaces) {
    use mikui_runtime::rich_text::RichText;

    let prepare = |markup: &str| {
        let rich = RichText::from_markup(markup);
        let prepared = crate::rich_text::PreparedRichText::new(
            &rich,
            system,
            faces,
            crate::types::FontWeight::Regular,
            16.0,
            24.0,
        );
        (rich.as_str().to_owned(), prepared)
    };
    for template in [
        "日|本",
        "<b>日</b>|本",
        "日本語|",
        "|日",
        "日||本",
        "<b>ab|cd</b>日",
        "ab مرحبا|日本 cd",
    ] {
        let (_, newline) = prepare(&template.replace('|', "\n"));
        let (text, prepared) = prepare(&template.replace('|', "\u{2029}"));
        assert!(text.contains('\u{2029}'), "{text:?}");
        let (narrowest, expected) = (prepared.min_content_width(), newline.min_content_width());
        assert!((narrowest - expected).abs() < 0.01, "{text:?}");
        for width in [None, Some(20.0)] {
            let layout = prepared.layout(width, crate::types::TextAlign::Start);
            let expected = newline.layout(width, crate::types::TextAlign::Start);
            assert_eq!(layout.lines, expected.lines, "{text:?} {width:?}");
            assert_eq!(layout.line_boxes, expected.line_boxes, "{text:?} {width:?}");
            assert!((layout.width - expected.width).abs() < 0.01, "{text:?}");
            let mut at = 0;
            for cluster in layout.clusters.expect("clusters").iter() {
                assert_eq!(cluster.bytes.start, at, "{text:?}");
                at = cluster.bytes.end;
            }
            assert_eq!(at, text.len(), "{text:?}");
        }
    }
}

#[test]
fn rich_text_starts_a_line_after_a_paragraph_separator() {
    let fonts = crate::default_fonts();
    fonts.text_system.attach_system_fonts(Arc::new(Scripted));
    let faces = crate::rich_text::TextFaces {
        regular: Some(fonts.regular),
        bold: Some(fonts.bold),
        medium: Some(fonts.medium),
    };
    check_rich_paragraphs(&fonts.text_system, faces);
}

#[cfg(native_shell)]
#[test]
fn the_language_is_kept_for_a_new_text_system_and_lays_out_again() {
    let revision = |app: &crate::app::WgpuApp| app.text_system().font_registry_revision();
    // Systems of their own: the default one is shared by every test.
    let system = || Arc::new(crate::default_fonts().text_system);
    let scene = Scene::new(Size::new(10.0, 10.0));
    let mut app = crate::app::WgpuApp::with_text_system(scene, system()).language("ja");
    app.set_text_system(system());
    let first = revision(&app);
    // The new system already has it: setting it again changes nothing.
    app.set_language(Some("ja"));
    assert_eq!(revision(&app), first);
    app.set_language(Some("zh-Hans"));
    assert_ne!(revision(&app), first);
}

#[test]
fn rich_text_breaks_where_the_system_says() {
    use mikui_runtime::rich_text::RichText;

    let fonts = crate::default_fonts();
    fonts.text_system.attach_system_fonts(Arc::new(Scripted));
    let faces = crate::rich_text::TextFaces {
        regular: Some(fonts.regular),
        bold: Some(fonts.bold),
        medium: Some(fonts.medium),
    };
    // The style changes in the middle of the first word.
    let rich = RichText::from_markup("<b>ภา</b>ษาไทย");
    let prepared = crate::rich_text::PreparedRichText::new(
        &rich,
        &fonts.text_system,
        faces,
        crate::types::FontWeight::Regular,
        16.0,
        24.0,
    );
    let whole = prepared.layout(None, crate::types::TextAlign::Start).width;
    let narrowest = prepared.min_content_width();
    assert!(narrowest > 0.0 && narrowest < whole, "{narrowest} {whole}");
    let layout = prepared.layout(Some(whole - 1.0), crate::types::TextAlign::Start);
    assert_eq!(layout.lines, 2);
    // The second line starts with the second word.
    let second = layout.line_boxes[1].0;
    let first_of_second = layout
        .runs
        .iter()
        .filter(|run| run.line_y_baseline_px == second)
        .flat_map(|run| &run.glyphs)
        .map(|glyph| glyph.cluster as usize)
        .min();
    assert_eq!(first_of_second, Some(THAI_BREAK.chars().count()));
}

#[test]
fn rich_text_keeps_a_no_break_space_with_its_neighbors() {
    use mikui_runtime::rich_text::RichText;

    let fonts = crate::default_fonts();
    fonts.text_system.attach_system_fonts(Arc::new(Scripted));
    let faces = crate::rich_text::TextFaces {
        regular: Some(fonts.regular),
        bold: Some(fonts.bold),
        medium: Some(fonts.medium),
    };
    let prepare = |markup: &str| {
        crate::rich_text::PreparedRichText::new(
            &RichText::from_markup(markup),
            &fonts.text_system,
            faces,
            crate::types::FontWeight::Regular,
            16.0,
            24.0,
        )
    };
    let count = |markup: &str, width: f32| {
        let layout = prepare(markup).layout(Some(width), crate::types::TextAlign::Start);
        layout.lines
    };
    for markup in ["日\u{a0}本", "<b>日</b>\u{a0}本", "日<b>\u{202f}</b>本"] {
        let prepared = prepare(markup);
        let whole = prepared.layout(None, crate::types::TextAlign::Start).width;
        let narrowest = prepared.min_content_width();
        assert!((narrowest - whole).abs() < 0.01, "{markup:?} {narrowest}");
        for width in [1.0, narrowest, 4.0 * whole] {
            assert_eq!(count(markup, width), 1, "{markup:?} {width}");
        }
    }
    let group = prepare("10\u{202f}km").min_content_width();
    assert_eq!(count("10\u{202f}km 日本", group + 0.5), 2);
    // Both groups are whole at the width of the widest.
    let markup = "10\u{202f}km 日\u{2007}本";
    assert_eq!(count(markup, prepare(markup).min_content_width()), 2);
}

/// Arabic letters with vowel marks, which Core Text places with a mark before
/// its base: the mark moves the pen back, and is drawn away from it.
const VOWELLED: &str = "مُحَمَّد";

/// As [`Scripted`], with a second glyph for a cluster that has marks: before
/// its base, with a negative advance and an offset.
struct Marked;

impl SystemFonts for Marked {
    fn line_breaks(&self, _text: &str, _language: Option<&str>) -> Option<Vec<usize>> {
        None
    }

    fn shape(&self, request: &SystemRequest<'_>) -> SystemShaped {
        let glyph = |c: char, byte: usize, advance, x_offset| SystemGlyph {
            glyph_id: c as u32,
            byte: byte as u32,
            advance,
            x_offset,
            y_offset: 0.0,
        };
        let mut clusters: Vec<Vec<SystemGlyph>> = request
            .text
            .grapheme_indices(true)
            .map(|(byte, grapheme)| {
                let mut chars = grapheme.chars();
                let base = chars.next().unwrap_or(' ');
                match chars.next() {
                    Some(mark) => vec![glyph(mark, byte, -0.25, 0.5), glyph(base, byte, 1.25, 0.0)],
                    None => vec![glyph(base, byte, 1.0, 0.0)],
                }
            })
            .collect();
        if request.rtl {
            clusters.reverse();
        }
        SystemShaped {
            runs: vec![SystemRun {
                face: SystemFaceKey(1),
                color: false,
                glyphs: clusters.concat(),
            }],
            uncovered: Vec::new(),
        }
    }

    fn outline(&self, _face: SystemFaceKey, _glyph: u32) -> Option<GlyphOutline> {
        None
    }

    fn picture(&self, _face: SystemFaceKey, _glyph: u32, _size_px: u32) -> Option<SystemPicture> {
        None
    }

    fn language(&self) -> Option<String> {
        None
    }
}

/// `(glyph, character, x of the pen, x where it is drawn)` of each glyph.
fn placed(runs: &[mikui_text::LayoutRun]) -> Vec<(u32, u32, f32, f32)> {
    runs.iter()
        .flat_map(|run| {
            run.glyphs.iter().map(|glyph| {
                let x = run.origin_x_px + glyph.x_px;
                (glyph.glyph_id, glyph.cluster, x, x + glyph.x_offset_px)
            })
        })
        .collect()
}

/// Rich text puts each glyph where plain text does, and the clusters' boxes
/// meet and fill the line, the caret going one way through them.
fn check_vowels(system: &CompositeTextSystem, faces: crate::rich_text::TextFaces) {
    use mikui_runtime::rich_text::RichText;

    let font = faces.regular.expect("a font");
    let theme = WgpuTheme::default();
    let style = theme.input(true).text_style;
    let spec = mikui_text::LayoutSpec {
        font_id: font,
        font_size_px: 16.0,
        line_height_px: 24.0,
        ..mikui_text::LayoutSpec::default()
    };
    for text in [VOWELLED, "ab مُحَمَّد cd", "مُحَمَّد مُحَمَّد"] {
        let prepared = crate::rich_text::PreparedRichText::new(
            &RichText::from_markup(text),
            system,
            faces,
            crate::types::FontWeight::Regular,
            16.0,
            24.0,
        );
        let rich = placed(&prepared.layout(None, crate::types::TextAlign::Start).runs);
        let plain = placed(&system.layout(text, &spec, None));
        assert_eq!(rich.len(), plain.len(), "{text}");
        for (rich, plain) in rich.iter().zip(&plain) {
            assert_eq!((rich.0, rich.1), (plain.0, plain.1), "{text}");
            assert!(
                (rich.2 - plain.2).abs() < 0.01,
                "{text}: {rich:?} {plain:?}"
            );
            assert!(
                (rich.3 - plain.3).abs() < 0.01,
                "{text}: {rich:?} {plain:?}"
            );
        }
    }

    let line = EditorLine::measure(system, VOWELLED, font, &style);
    let stops = boundaries(VOWELLED);
    let xs: Vec<f32> = stops.iter().map(|&at| line.x(at)).collect();
    assert!(xs.windows(2).all(|pair| pair[1] < pair[0]), "{xs:?}");
    // Right to left: each box ends where the one before it starts.
    let boxes: Vec<(f32, f32)> = stops
        .windows(2)
        .map(|pair| line.spans(pair[0], pair[1])[0])
        .collect();
    for pair in boxes.windows(2) {
        assert!((pair[1].1 - pair[0].0).abs() < 0.01, "{boxes:?}");
    }
    let total: f32 = boxes.iter().map(|(left, right)| right - left).sum();
    let advances: f32 = system
        .layout(VOWELLED, &crate::components::line_spec(font, &style), None)
        .iter()
        .flat_map(|run| &run.glyphs)
        .map(|glyph| glyph.x_advance_px)
        .sum();
    assert!((total - advances).abs() < 0.01, "{total} {advances}");
    assert!((line.width() - advances).abs() < 0.01);
}

#[test]
fn a_mark_that_moves_the_pen_back_keeps_its_cluster_in_place() {
    let fonts = crate::default_fonts();
    fonts.text_system.attach_system_fonts(Arc::new(Marked));
    let faces = crate::rich_text::TextFaces {
        regular: Some(fonts.regular),
        bold: Some(fonts.bold),
        medium: Some(fonts.medium),
    };
    check_vowels(&fonts.text_system, faces);
}

/// A cluster of rich text is that of the system, whatever the styles,
/// paragraphs and lengths of the characters before it.
#[test]
fn rich_text_counts_the_characters_of_each_cluster() {
    use mikui_runtime::rich_text::RichText;

    let fonts = crate::default_fonts();
    fonts.text_system.attach_system_fonts(Arc::new(Marked));
    let faces = crate::rich_text::TextFaces {
        regular: Some(fonts.regular),
        bold: Some(fonts.bold),
        medium: Some(fonts.medium),
    };
    let rich = RichText::from_markup("é 日本\u{2029}<b>مُحَمَّد 👨\u{200d}👩</b> x\nहिन्दी لا");
    let text = rich.as_str();
    let layout = crate::rich_text::PreparedRichText::new(
        &rich,
        &fonts.text_system,
        faces,
        crate::types::FontWeight::Regular,
        16.0,
        24.0,
    )
    .layout(None, crate::types::TextAlign::Start);
    let bytes: Vec<_> = layout
        .clusters
        .expect("clusters")
        .iter()
        .map(|cluster| cluster.bytes.clone())
        .collect();
    let expected: Vec<_> = text
        .grapheme_indices(true)
        .map(|(at, grapheme)| at..at + grapheme.len())
        .collect();
    assert_eq!(bytes, expected);
}

/// As [`Scripted`], but the glyphs asked for in Japanese are others, so that
/// the language a part was shaped with shows.
struct Speaking;

const JAPANESE_GLYPHS: u32 = 1 << 24;

impl SystemFonts for Speaking {
    fn line_breaks(&self, text: &str, language: Option<&str>) -> Option<Vec<usize>> {
        Scripted.line_breaks(text, language)
    }

    fn shape(&self, request: &SystemRequest<'_>) -> SystemShaped {
        let mut shaped = Scripted.shape(request);
        if request.language == Some("ja") {
            for run in &mut shaped.runs {
                for glyph in &mut run.glyphs {
                    glyph.glyph_id += JAPANESE_GLYPHS;
                }
            }
        }
        shaped
    }

    fn outline(&self, _face: SystemFaceKey, _glyph: u32) -> Option<GlyphOutline> {
        None
    }

    fn picture(&self, _face: SystemFaceKey, _glyph: u32, _size_px: u32) -> Option<SystemPicture> {
        None
    }

    fn language(&self) -> Option<String> {
        None
    }
}

/// `(character, face, glyph)` of each glyph, line by line and left to right.
fn drawn(runs: &[mikui_text::LayoutRun]) -> Vec<(u32, FontId, u32)> {
    let mut glyphs: Vec<_> = runs
        .iter()
        .flat_map(|run| {
            run.glyphs.iter().map(move |glyph| {
                let at = (run.line_y_baseline_px, run.origin_x_px + glyph.x_px);
                (at, (glyph.cluster, run.font_id, glyph.glyph_id))
            })
        })
        .collect();
    glyphs.sort_by(|a, b| a.0 .0.total_cmp(&b.0 .0).then(a.0 .1.total_cmp(&b.0 .1)));
    glyphs.into_iter().map(|glyph| glyph.1).collect()
}

/// A style changes neither direction, mirroring nor language: rich text shows
/// the glyphs of the same plain text, in its order, bold ones those of the
/// bold face.
fn check_contexts(system: &CompositeTextSystem, faces: crate::rich_text::TextFaces) {
    use mikui_runtime::rich_text::RichText;

    system.set_language(Some("zh-Hans"));
    for markup in [
        "<b>(</b>مرحبا<b>)</b>",
        "مرحبا <b>12 (ab)</b> مرحبا",
        "مرحبا <b>12</b> <b>(</b>ab<b>)</b>",
        "ab (<b>مرحبا</b>) cd",
        "<b>مرحبا</b> (ab)\n<b>ab</b> (مرحبا) cd",
        "<b>直</b>かな",
        "直<b>かな</b>",
    ] {
        let rich = RichText::from_markup(markup);
        let bold: Vec<bool> = rich
            .runs()
            .flat_map(|(span, style)| span.chars().map(move |_| style.strong))
            .collect();
        let plain = |font: Option<FontId>| {
            let spec = mikui_text::LayoutSpec {
                font_id: font.expect("a font"),
                font_size_px: 16.0,
                line_height_px: 24.0,
                ..mikui_text::LayoutSpec::default()
            };
            drawn(&system.layout(rich.as_str(), &spec, None))
        };
        let heavy = plain(faces.bold);
        let expected: Vec<_> = plain(faces.regular)
            .into_iter()
            .map(|glyph| {
                if !bold[glyph.0 as usize] {
                    return glyph;
                }
                *heavy
                    .iter()
                    .find(|other| other.0 == glyph.0)
                    .expect("a glyph")
            })
            .collect();
        let layout = crate::rich_text::PreparedRichText::new(
            &rich,
            system,
            faces,
            crate::types::FontWeight::Regular,
            16.0,
            24.0,
        )
        .layout(None, crate::types::TextAlign::Start);
        assert_eq!(drawn(&layout.runs), expected, "{markup:?}");
    }
}

#[test]
fn a_style_changes_neither_direction_nor_language() {
    let fonts = crate::default_fonts();
    fonts.text_system.attach_system_fonts(Arc::new(Speaking));
    let faces = crate::rich_text::TextFaces {
        regular: Some(fonts.regular),
        bold: Some(fonts.bold),
        medium: Some(fonts.medium),
    };
    check_contexts(&fonts.text_system, faces);
}

/// [`Scripted`], counting what it is asked.
#[derive(Clone, Default)]
struct Asked(Arc<std::sync::atomic::AtomicUsize>);

impl SystemFonts for Asked {
    fn line_breaks(&self, text: &str, language: Option<&str>) -> Option<Vec<usize>> {
        self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Scripted.line_breaks(text, language)
    }

    fn shape(&self, request: &SystemRequest<'_>) -> SystemShaped {
        self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Scripted.shape(request)
    }

    fn outline(&self, _face: SystemFaceKey, _glyph: u32) -> Option<GlyphOutline> {
        None
    }

    fn picture(&self, _face: SystemFaceKey, _glyph: u32, _size_px: u32) -> Option<SystemPicture> {
        None
    }

    fn language(&self) -> Option<String> {
        None
    }
}

#[test]
fn rich_text_of_the_applications_fonts_asks_the_system_nothing() {
    let asked = Asked::default();
    let lay = |provider: Option<Asked>| {
        let fonts = crate::default_fonts();
        if let Some(provider) = provider {
            fonts.text_system.attach_system_fonts(Arc::new(provider));
        }
        let faces = crate::rich_text::TextFaces {
            regular: Some(fonts.regular),
            bold: Some(fonts.bold),
            medium: Some(fonts.medium),
        };
        let layout = crate::rich_text::PreparedRichText::new(
            &mikui_runtime::rich_text::RichText::from_markup(
                "<b>(</b>AV <em>12</em>)\n<small>a b</small>",
            ),
            &fonts.text_system,
            faces,
            crate::types::FontWeight::Regular,
            16.0,
            24.0,
        )
        .layout(Some(60.0), crate::types::TextAlign::Start);
        assert!(layout.clusters.is_none());
        let glyphs = layout.runs.iter().flat_map(|run| {
            run.glyphs
                .iter()
                .map(|glyph| (glyph.glyph_id, run.origin_x_px + glyph.x_px))
        });
        (glyphs.collect::<Vec<_>>(), layout.line_boxes)
    };
    assert_eq!(lay(Some(asked.clone())), lay(None));
    assert_eq!(asked.0.load(std::sync::atomic::Ordering::Relaxed), 0);
}

/// The application's own shaped labels resolve direction from the whole source
/// too.
#[cfg(feature = "opentype-shaping")]
#[test]
fn a_style_does_not_change_the_direction_of_a_shaped_label() {
    let lato: &[u8] = include_bytes!("../../text/tests/fixtures/lato/Lato-Regular.ttf");
    let amiri: &[u8] = include_bytes!("../../text/tests/fixtures/amiri/Amiri-Regular.ttf");
    let mut system = CompositeTextSystem::new();
    let font = system.register_sfnt_face(Arc::from(lato), 0).unwrap();
    let arabic = system.register_sfnt_face(Arc::from(amiri), 0).unwrap();
    system.set_fallback_chain(font, &[arabic]).unwrap();
    system.enable_bidi_labels();
    let spec = mikui_text::LayoutSpec {
        font_id: font,
        font_size_px: 16.0,
        line_height_px: 24.0,
        ..mikui_text::LayoutSpec::default()
    };
    let faces = crate::rich_text::TextFaces {
        regular: Some(font),
        ..Default::default()
    };
    for markup in [
        "<small>(</small>مرحبا<small>)</small>",
        "مرحبا <small>12 (ab)</small> مرحبا",
    ] {
        let rich = mikui_runtime::rich_text::RichText::from_markup(markup);
        let layout = crate::rich_text::PreparedRichText::new(
            &rich,
            &system,
            faces,
            crate::types::FontWeight::Regular,
            16.0,
            24.0,
        )
        .layout(None, crate::types::TextAlign::Start);
        let plain = system.layout(rich.as_str(), &spec, None);
        assert_eq!(drawn(&layout.runs), drawn(&plain), "{markup:?}");
    }
}

/// A part that the shaped labels cannot take does not leave the others without
/// their context.
#[cfg(feature = "opentype-shaping")]
#[test]
fn a_part_without_a_shaped_label_keeps_the_direction_of_the_source() {
    let lato: &[u8] = include_bytes!("../../text/tests/fixtures/lato/Lato-Regular.ttf");
    let amiri: &[u8] = include_bytes!("../../text/tests/fixtures/amiri/Amiri-Regular.ttf");
    let mut system = CompositeTextSystem::new();
    let regular = system.register_sfnt_face(Arc::from(lato), 0).unwrap();
    let arabic = system.register_sfnt_face(Arc::from(amiri), 0).unwrap();
    // The bold face has no chain, so it has no Arabic.
    let bold = system.register_sfnt_face(Arc::from(lato), 0).unwrap();
    system.set_fallback_chain(regular, &[arabic]).unwrap();
    system.enable_bidi_labels();
    system.attach_system_fonts(Arc::new(Scripted));
    let faces = crate::rich_text::TextFaces {
        regular: Some(regular),
        bold: Some(bold),
        medium: None,
    };
    let rich = mikui_runtime::rich_text::RichText::from_markup("(<b>مرحبا</b>) مرحبا");
    let layout = crate::rich_text::PreparedRichText::new(
        &rich,
        &system,
        faces,
        crate::types::FontWeight::Regular,
        16.0,
        24.0,
    )
    .layout(None, crate::types::TextAlign::Start);
    assert!(layout.clusters.is_some());
    let spec = mikui_text::LayoutSpec {
        font_id: regular,
        font_size_px: 16.0,
        line_height_px: 24.0,
        ..mikui_text::LayoutSpec::default()
    };
    let brackets = |runs: &[mikui_text::LayoutRun]| -> Vec<(u32, u32)> {
        drawn(runs)
            .into_iter()
            .filter(|glyph| [0, 6].contains(&glyph.0))
            .map(|glyph| (glyph.0, glyph.2))
            .collect()
    };
    let plain = system.layout(rich.as_str(), &spec, None);
    assert_eq!(brackets(&layout.runs), brackets(&plain));
}

/// Passes on to a system with the scripted provider, counting the calls of
/// `layout_parts` and of the two layout functions.
struct Counting {
    system: CompositeTextSystem,
    parts: std::sync::atomic::AtomicUsize,
    layouts: std::sync::atomic::AtomicUsize,
}

impl Counting {
    fn new(system: CompositeTextSystem) -> Self {
        Self {
            system,
            parts: Default::default(),
            layouts: Default::default(),
        }
    }

    /// `(calls of layout_parts, calls of the layout functions)`.
    fn calls(&self) -> (usize, usize) {
        let count = |counter: &std::sync::atomic::AtomicUsize| {
            counter.load(std::sync::atomic::Ordering::Relaxed)
        };
        (count(&self.parts), count(&self.layouts))
    }
}

impl TextSystem for Counting {
    fn resolve_font(&self, query: &mikui_text::FontQuery) -> Option<FontId> {
        self.system.resolve_font(query)
    }

    fn register_font_bytes(
        &self,
        bytes: Arc<[u8]>,
        index: u32,
    ) -> Result<FontId, mikui_text::TextError> {
        self.system.register_font_bytes(bytes, index)
    }

    fn layout(
        &self,
        text: &str,
        spec: &mikui_text::LayoutSpec,
        max_width_px: Option<f32>,
    ) -> Vec<mikui_text::LayoutRun> {
        self.layouts
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.system.layout(text, spec, max_width_px)
    }

    fn layout_with_clusters(
        &self,
        text: &str,
        spec: &mikui_text::LayoutSpec,
        max_width_px: Option<f32>,
    ) -> (
        Vec<mikui_text::LayoutRun>,
        Option<Arc<[mikui_text::TextCluster]>>,
    ) {
        self.layouts
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.system.layout_with_clusters(text, spec, max_width_px)
    }

    fn layout_parts(
        &self,
        source: &str,
        base: &mikui_text::LayoutSpec,
        parts: &[(std::ops::Range<usize>, mikui_text::LayoutSpec)],
    ) -> Option<Vec<mikui_text::PartLayout>> {
        self.parts
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.system.layout_parts(source, base, parts)
    }

    fn rasterize(
        &self,
        key: mikui_text::GlyphCacheKey,
    ) -> Result<mikui_text::GlyphImage, mikui_text::TextError> {
        self.system.rasterize(key)
    }

    fn sfnt_face(&self, font_id: FontId) -> Option<&mikui_text::SfntFace> {
        self.system.sfnt_face(font_id)
    }

    fn system_line_breaks(&self, paragraph: &str) -> Arc<Vec<usize>> {
        self.system.system_line_breaks(paragraph)
    }

    fn families(&self) -> Vec<String> {
        self.system.families()
    }
}

#[test]
fn covered_rich_text_is_laid_out_once_a_fragment() {
    let lay = |system: &dyn TextSystem, faces| {
        let layout = crate::rich_text::PreparedRichText::new(
            &mikui_runtime::rich_text::RichText::from_markup("<b>(</b>AV 12)\n<small>a b</small>"),
            system,
            faces,
            crate::types::FontWeight::Regular,
            16.0,
            24.0,
        )
        .layout(None, crate::types::TextAlign::Start);
        assert!(layout.clusters.is_none());
        (drawn(&layout.runs), layout.line_boxes)
    };
    let fonts = crate::default_fonts();
    let faces = crate::rich_text::TextFaces {
        regular: Some(fonts.regular),
        bold: Some(fonts.bold),
        medium: Some(fonts.medium),
    };
    let plain = lay(&fonts.text_system, faces);
    fonts.text_system.attach_system_fonts(Arc::new(Scripted));
    let counting = Counting::new(fonts.text_system);
    assert_eq!(lay(&counting, faces), plain);
    // The empty base line, then "(", "AV 12)" and "a b".
    assert_eq!(counting.calls(), (0, 4));
}

#[test]
fn rich_text_that_needs_the_system_asks_for_its_parts_once() {
    let (system, font) = scripted();
    let faces = crate::rich_text::TextFaces {
        regular: Some(font),
        ..Default::default()
    };
    let counting = Counting::new(system);
    let rich = mikui_runtime::rich_text::RichText::from_markup("ab\n<small>日</small>\n日 cd");
    let layout = crate::rich_text::PreparedRichText::new(
        &rich,
        &counting,
        faces,
        crate::types::FontWeight::Regular,
        16.0,
        24.0,
    )
    .layout(None, crate::types::TextAlign::Start);
    assert_eq!(counting.calls().0, 1);
    // Each character is drawn once: what was laid out before is dropped.
    let characters: Vec<u32> = drawn(&layout.runs).iter().map(|glyph| glyph.0).collect();
    assert_eq!(characters, [0, 1, 3, 5, 6, 7, 8]);
    assert!(layout.clusters.is_some());
}

/// The source index of each glyph, from left to right.
fn visual_order(runs: &[mikui_text::LayoutRun]) -> Vec<u32> {
    let mut glyphs: Vec<(f32, u32)> = runs
        .iter()
        .flat_map(|run| {
            run.glyphs
                .iter()
                .map(|glyph| (run.origin_x_px + glyph.x_px, glyph.cluster))
        })
        .collect();
    glyphs.sort_by(|a, b| a.0.total_cmp(&b.0));
    glyphs.into_iter().map(|glyph| glyph.1).collect()
}

/// Only the bold face has Arabic, so each styled part has its characters and
/// the base face does not.
#[test]
fn parts_with_their_own_fonts_keep_the_order_of_the_paragraph() {
    let lato: &[u8] = include_bytes!("../../text/tests/fixtures/lato/Lato-Regular.ttf");
    let amiri: &[u8] = include_bytes!("../../text/tests/fixtures/amiri/Amiri-Regular.ttf");
    // Then with Arabic in both chains: nothing needs the system, and the
    // parts are not asked for a second time.
    for (base_has_arabic, expected_calls) in [(false, (1, 1)), (true, (1, 4))] {
        let mut system = CompositeTextSystem::new();
        let regular = system.register_sfnt_face(Arc::from(lato), 0).unwrap();
        let arabic = system.register_sfnt_face(Arc::from(amiri), 0).unwrap();
        let bold = system.register_sfnt_face(Arc::from(lato), 0).unwrap();
        system.set_fallback_chain(bold, &[arabic]).unwrap();
        if base_has_arabic {
            system.set_fallback_chain(regular, &[arabic]).unwrap();
        }
        system.attach_system_fonts(Arc::new(Scripted));
        let counting = Counting::new(system);
        let faces = crate::rich_text::TextFaces {
            regular: Some(regular),
            bold: Some(bold),
            medium: None,
        };
        let layout = crate::rich_text::PreparedRichText::new(
            &mikui_runtime::rich_text::RichText::from_markup("(<b>مرحبا</b>)"),
            &counting,
            faces,
            crate::types::FontWeight::Regular,
            16.0,
            24.0,
        )
        .layout(None, crate::types::TextAlign::Start);
        if !base_has_arabic {
            // A right-to-left paragraph: the brackets change sides too.
            assert_eq!(visual_order(&layout.runs), [6, 5, 4, 3, 2, 1, 0]);
        }
        assert_eq!(counting.calls(), expected_calls);
    }
}

/// Has 直 only when asked in Japanese, and records each request.
#[derive(Default)]
struct JapaneseOnly(std::sync::Mutex<Vec<(String, Option<String>)>>);

impl SystemFonts for JapaneseOnly {
    fn shape(&self, request: &SystemRequest<'_>) -> SystemShaped {
        let language = request.language.map(str::to_owned);
        self.0
            .lock()
            .unwrap()
            .push((request.text.to_owned(), language));
        let mut shaped = Scripted.shape(request);
        if request.language != Some("ja") {
            for (byte, _) in request.text.match_indices('直') {
                let byte = byte as u32;
                for run in &mut shaped.runs {
                    run.glyphs.retain(|glyph| glyph.byte != byte);
                }
                shaped.uncovered.push(byte);
            }
        }
        shaped
    }

    fn outline(&self, _face: SystemFaceKey, _glyph: u32) -> Option<GlyphOutline> {
        None
    }

    fn picture(&self, _face: SystemFaceKey, _glyph: u32, _size_px: u32) -> Option<SystemPicture> {
        None
    }

    fn language(&self) -> Option<String> {
        None
    }
}

#[test]
fn a_part_is_asked_for_in_the_language_of_the_whole_text() {
    let provider = Arc::new(JapaneseOnly::default());
    let fonts = crate::default_fonts();
    fonts.text_system.attach_system_fonts(provider.clone());
    fonts.text_system.set_language(Some("zh-Hans"));
    let missing = Arc::new(std::sync::Mutex::new(Vec::new()));
    let named = missing.clone();
    fonts
        .text_system
        .set_missing_glyph_hook(Arc::new(move |glyph| named.lock().unwrap().push(glyph.ch)));
    let faces = crate::rich_text::TextFaces {
        regular: Some(fonts.regular),
        bold: Some(fonts.bold),
        medium: Some(fonts.medium),
    };
    crate::rich_text::PreparedRichText::new(
        &mikui_runtime::rich_text::RichText::from_markup("<b>直</b>かな"),
        &fonts.text_system,
        faces,
        crate::types::FontWeight::Regular,
        16.0,
        24.0,
    );
    let requests = provider.0.lock().unwrap();
    let elsewhere: Vec<_> = requests
        .iter()
        .filter(|(text, language)| text.contains('直') && language.as_deref() != Some("ja"))
        .collect();
    assert!(requests.iter().any(|(text, _)| text.contains('直')));
    assert_eq!(
        (elsewhere, missing.lock().unwrap().clone()),
        (Vec::new(), Vec::new())
    );
}

/// The application's fonts with and without fonts of the system, and the
/// bitmap face.
fn directed_fields() -> [(&'static str, Field); 3] {
    let plain = crate::default_fonts();
    [
        ("face", Field::new((plain.text_system, plain.regular))),
        ("face with system fonts", Field::new(scripted())),
        (
            "bitmap",
            Field::new((CompositeTextSystem::new(), FontId::BITMAP)),
        ),
    ]
}

fn directed_line<'a>(field: &Field, text: &'a str, base: BaseDirection) -> EditorLine<'a> {
    let mut style = field.theme.input(true).text_style;
    style.base_direction = base;
    EditorLine::measure(&field.system, text, field.font, &style)
}

/// The byte offsets of the carets from left to right.
fn caret_order(line: &EditorLine<'_>, text: &str) -> Vec<usize> {
    let mut stops = boundaries(text);
    stops.sort_by(|&a, &b| line.x(a).total_cmp(&line.x(b)));
    stops
}

/// Every caret is found again where it stands, and every character under its
/// highlight.
fn check_round_trip(line: &EditorLine<'_>, text: &str, context: &str) {
    let stops = boundaries(text);
    for &at in &stops {
        assert_eq!(line.caret_at(line.x(at)), at, "{context} {text:?}");
    }
    for pair in stops.windows(2) {
        let spans = line.spans(pair[0], pair[1]);
        let [(left, right)] = spans[..] else {
            panic!("{context} {text:?}: {spans:?}");
        };
        assert!(left < right, "{context} {text:?}: {spans:?}");
        let found = line.character_at((left + right) / 2.0);
        assert_eq!(found, pair[0], "{context} {text:?}");
    }
}

/// The offsets are those of a Chrome `input` with `dir="rtl"`.
#[test]
fn the_caret_of_a_right_to_left_line_is_where_a_browser_has_it() {
    // Each text, and its characters in the order of their carets.
    let cases: [(&str, &[usize]); 7] = [
        ("sk-...", &[6, 5, 4, 3, 2, 1, 0]),
        ("+33 12", &[6, 5, 4, 3, 2, 1, 0]),
        ("a.b@c.fr", &[8, 1, 2, 3, 4, 5, 6, 7, 0]),
        ("abc", &[3, 1, 2, 0]),
        ("abc ", &[4, 3, 1, 2, 0]),
        ("•••", &[3, 2, 1, 0]),
        ("אבג abc", &[7, 5, 6, 4, 3, 2, 1, 0]),
    ];
    for (name, field) in &directed_fields() {
        for (text, chars) in cases {
            let line = directed_line(field, text, BaseDirection::Rtl);
            let starts = boundaries(text);
            let expected: Vec<usize> = chars.iter().map(|&at| starts[at]).collect();
            assert_eq!(caret_order(&line, text), expected, "{name} {text:?}");
            assert_eq!(line.x(0), line.width(), "{name} {text:?}");
            assert_eq!(line.x(text.len()), 0.0, "{name} {text:?}");
            check_round_trip(&line, text, name);
        }
        let empty = directed_line(field, "", BaseDirection::Rtl);
        assert_eq!(
            (empty.width(), empty.x(0), empty.caret_at(4.0)),
            (0.0, 0.0, 0)
        );
    }
}

#[test]
fn a_hebrew_line_with_a_number_edits_in_either_direction() {
    let text = "אבג 12";
    let starts = boundaries(text);
    for (name, field) in &directed_fields() {
        // Both show the number left of the word.
        for (base, start, end) in [
            (BaseDirection::Rtl, true, false),
            (BaseDirection::Ltr, false, true),
        ] {
            let line = directed_line(field, text, base);
            let width = line.width();
            let at_right = |at: bool| if at { width } else { 0.0 };
            assert_eq!(line.x(0), at_right(start), "{name} {base:?}");
            assert_eq!(line.x(text.len()), at_right(end), "{name} {base:?}");
            let caret = |at: usize| line.x(starts[at]);
            assert!(
                caret(1) > caret(2) && caret(2) > caret(3),
                "{name} {base:?}"
            );
            assert!(caret(5) < caret(3), "{name} {base:?}");
        }
    }
}

/// Paint leaves leading whitespace out, at the start of the line.
#[test]
fn spaces_at_the_start_of_a_right_to_left_line_take_no_room() {
    for (name, field) in &directed_fields() {
        let line = directed_line(field, "  ab", BaseDirection::Rtl);
        let width = directed_line(field, "ab", BaseDirection::Rtl).width();
        assert_eq!(line.width(), width, "{name}");
        assert_eq!([line.x(0), line.x(1), line.x(2)], [width; 3], "{name}");
        assert_eq!((line.x(4), line.caret_at(width + 9.0)), (0.0, 0), "{name}");

        let blank = directed_line(field, "  ", BaseDirection::Rtl);
        assert!(blank.width() > 0.0, "{name}");
        assert_eq!((blank.x(0), blank.x(2)), (blank.width(), 0.0), "{name}");
        check_round_trip(&blank, "  ", name);
    }
}
