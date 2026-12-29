//! What is asked of the system's fonts. Only properties are asserted, never
//! font names: another machine may have other fonts. Included by
//! `tests/system_text.rs`, and on macOS by the tests of the Linux backend.

use super::api::{
    self, language, line_breaks, outline, picture, shape, shape_in, FaceId, PathCommand, Picture,
    ShapeRequest, ShapedGlyph, ShapedRun,
};

fn request<'a>(text: &'a str, language: Option<&'a str>) -> ShapeRequest<'a> {
    ShapeRequest {
        text,
        weight: 400,
        italic: false,
        language,
        rtl: false,
    }
}

/// Say that something is not tested here. Where the fonts are installed on
/// purpose, that is a failure.
fn skip(what: &str, why: &str) {
    assert!(
        std::env::var_os("MIKUI_REQUIRE_SYSTEM_FONTS").is_none(),
        "{what} would be skipped: {why}"
    );
    println!("SKIPPED {what}: {why}");
}

fn has_font(tag: &str, text: &str) -> bool {
    if api::ALWAYS.contains(&tag) {
        return true;
    }
    let found = api::has_font(tag, text);
    if !found {
        skip(tag, "no font");
    }
    found
}

/// Whether there are pictures of emoji. A Linux system may have no emoji font,
/// or one without colours.
fn has_color_emoji() -> bool {
    let found = !api::ALWAYS.is_empty()
        || shape(&request("😀", None))
            .runs
            .first()
            .is_some_and(|run| run.color);
    if !found {
        skip("emoji", "no colour emoji font");
    }
    found
}

fn glyphs(runs: &[ShapedRun]) -> impl Iterator<Item = (&ShapedRun, &ShapedGlyph)> {
    runs.iter()
        .flat_map(|run| run.glyphs.iter().map(move |glyph| (run, glyph)))
}

fn first_outline(request: &ShapeRequest<'_>) -> Vec<PathCommand> {
    let runs = shape(request).runs;
    let (run, glyph) = glyphs(&runs).next().expect("covered");
    outline(run.face, glyph.glyph_id).expect("an outline")
}

fn first_picture(text: &str, size: u32) -> Picture {
    let runs = shape(&request(text, None)).runs;
    let (run, glyph) = glyphs(&runs).next().expect("covered");
    assert!(run.color, "{text:?} is drawn with pictures");
    picture(run.face, glyph.glyph_id, size)
        .unwrap_or_else(|| panic!("a picture of {text:?} at {size}"))
}

const SCRIPTS: &[(&str, &str, bool)] = &[
    ("ja", "日本語のかなカナ", false),
    ("zh-Hans", "简体中文汉字", false),
    ("zh-Hant", "繁體中文漢字", false),
    ("ko", "한국어한글", false),
    ("th", "ภาษาไทยที่นี่", false),
    ("hi", "हिन्दी भाषा", false),
    ("ar", "اللغة العربية", true),
    ("he", "שלום עולם", true),
    ("el", "Ελληνικά", false),
    ("ru", "Русский язык", false),
    ("en", "→★☎✓∑♜", false),
];

#[test]
fn every_script_is_covered_and_has_ink() {
    for &(tag, text, rtl) in SCRIPTS {
        if !has_font(tag, text) {
            continue;
        }
        let mut request = request(text, Some(tag));
        request.rtl = rtl;
        let time = || {
            let start = std::time::Instant::now();
            shape(&request);
            start.elapsed()
        };
        let (first, second) = (time(), time());
        println!("{tag:8} first {first:>12.3?}  second {second:>10.3?}");
        let shaped = shape(&request);
        assert_eq!(shaped.uncovered, [0u32; 0], "{text:?}");
        let runs = shaped.runs;
        let mut bytes = Vec::new();
        for (run, glyph) in glyphs(&runs) {
            let byte = glyph.byte as usize;
            assert!(text.is_char_boundary(byte), "{text:?} at {byte}");
            bytes.push(byte);
            let ink = if run.color {
                picture(run.face, glyph.glyph_id, 32)
                    .is_some_and(|picture| picture.rgba.chunks(4).any(|pixel| pixel[3] > 0))
            } else {
                outline(run.face, glyph.glyph_id).is_some_and(|outline| !outline.is_empty())
            };
            assert!(
                ink || text[byte..].starts_with(' '),
                "no ink for {text:?} at {byte}"
            );
        }
        // Every word is there from its first character to its last one.
        assert!(bytes.contains(&0), "{text:?}");
        for word in text.split(' ') {
            let start = word.as_ptr() as usize - text.as_ptr() as usize;
            assert!(
                bytes
                    .iter()
                    .any(|byte| (start..start + word.len()).contains(byte)),
                "{word:?}"
            );
        }
        // Scripts that are not joined have a glyph for each character.
        if ["ja", "zh-Hans", "zh-Hant", "ko", "el", "en", "he"].contains(&tag) {
            for (byte, character) in text.char_indices() {
                assert!(bytes.contains(&byte), "{character} of {text:?}");
            }
        }
    }
}

#[test]
fn glyphs_come_in_visual_order() {
    if !(has_font("ar", "مرحبا") && has_font("en", "abc")) {
        return;
    }
    let mut arabic = request("مرحبا", None);
    let order = |request: &ShapeRequest<'_>| -> Vec<u32> {
        glyphs(&shape(request).runs)
            .map(|(_, glyph)| glyph.byte)
            .collect()
    };
    arabic.rtl = true;
    let right_to_left = order(&arabic);
    assert!(right_to_left.windows(2).all(|pair| pair[0] >= pair[1]));
    assert!(right_to_left.len() > 1);
    arabic.rtl = false;
    assert!(order(&arabic).windows(2).all(|pair| pair[0] <= pair[1]));

    let mut latin = request("abc", None);
    assert_eq!(order(&latin), [0, 1, 2]);
    latin.rtl = true;
    assert_eq!(order(&latin), [2, 1, 0]);
}

/// A part of rich text is shaped alone, in the direction of its paragraph.
#[test]
fn a_bracket_alone_takes_the_direction_asked() {
    if !has_font("ja", "（）") {
        return;
    }
    let mut open = request("（", Some("ja"));
    open.rtl = true;
    assert_eq!(
        first_outline(&open),
        first_outline(&request("）", Some("ja")))
    );
}

#[test]
fn emoji_sequences_are_one_colour_glyph() {
    if !has_color_emoji() {
        return;
    }
    // One character, skin tone, family, flag, keycaps.
    for text in ["😀", "👍🏽", "👨‍👩‍👧‍👦", "🇯🇵", "1️⃣", "#️⃣"]
    {
        // Windows has no pictures of flags: the two letters, in one font.
        if cfg!(target_os = "windows") && text == "🇯🇵" {
            let shaped = shape(&request(text, None));
            assert_eq!(shaped.uncovered, [0u32; 0], "{shaped:?}");
            assert_eq!(shaped.runs.len(), 1, "{shaped:?}");
            continue;
        }
        let shaped = shape(&request(text, None));
        // The fonts differ between versions of Windows: for the log.
        if cfg!(target_os = "windows") {
            println!("{text:?} {shaped:?}");
        }
        let runs = shaped.runs;
        let all: Vec<_> = glyphs(&runs).collect();
        // Fonts of Windows may build a family or a keycap from several
        // glyphs: one face, something coloured, and nothing missing.
        if cfg!(target_os = "windows") && ["👨‍👩‍👧‍👦", "1️⃣", "#️⃣"].contains(&text)
        {
            assert_eq!(shaped.uncovered, [0u32; 0], "{text:?}");
            assert!(
                runs.windows(2).all(|pair| pair[0].face == pair[1].face),
                "{text:?} {runs:?}"
            );
            assert!(
                all.iter().any(
                    |(run, glyph)| run.color && picture(run.face, glyph.glyph_id, 40).is_some()
                ),
                "{text:?} {runs:?}"
            );
            assert!(
                all.iter().map(|(_, glyph)| glyph.advance).sum::<f32>() > 0.0,
                "{text:?} {runs:?}"
            );
            continue;
        }
        assert_eq!(all.len(), 1, "{text:?}");
        let (run, glyph) = all[0];
        assert!(run.color, "{text:?}");
        assert_eq!(glyph.byte, 0);
        assert!(glyph.advance > 0.5 && glyph.advance < 2.0, "{glyph:?}");
        assert_eq!(outline(run.face, glyph.glyph_id), None);
        first_picture(text, 40);
    }
}

#[test]
fn a_picture_is_coloured_with_straight_alpha_and_a_clear_edge() {
    if !(has_color_emoji()) {
        return;
    }
    let picture = first_picture("😀", 64);
    let (width, height) = (picture.width as usize, picture.height as usize);
    assert_eq!(picture.rgba.len(), width * height * 4);
    let pixel = |x: usize, y: usize| &picture.rgba[(y * width + x) * 4..][..4];
    for x in 0..width {
        assert_eq!((pixel(x, 0)[3], pixel(x, height - 1)[3]), (0, 0));
    }
    for y in 0..height {
        assert_eq!((pixel(0, y)[3], pixel(width - 1, y)[3]), (0, 0));
    }
    let pixels: Vec<_> = picture.rgba.chunks(4).collect();
    assert!(pixels
        .iter()
        .any(|p| p[3] == 255 && p[0].abs_diff(p[2]) > 60));
    // Premultiplied colour could not be brighter than its alpha.
    assert!(pixels.iter().any(|p| p[3] > 0 && p[3] < 128 && p[0] > p[3]));
    // The placement is in em and agrees with the pixels.
    assert!((picture.em_width - width as f32 / 64.0).abs() < 1e-4);
    assert!((picture.em_height - height as f32 / 64.0).abs() < 1e-4);
    assert!(picture.top > 0.5 && picture.top - picture.em_height < 0.1);
    assert!(picture.left.abs() < 0.3);
}

#[test]
fn a_chinese_character_takes_the_shape_of_its_language() {
    if !(has_font("ja", "直") && has_font("zh-Hans", "直")) {
        return;
    }
    assert_ne!(
        first_outline(&request("直", Some("ja"))),
        first_outline(&request("直", Some("zh-Hans")))
    );
}

#[test]
fn weight_and_italic_change_the_outline() {
    for (tag, text) in [("en", "A"), ("el", "Ω"), ("ja", "あ")] {
        if !has_font(tag, text) {
            continue;
        }
        let mut bold = request(text, Some("ja"));
        bold.weight = 700;
        assert_ne!(
            first_outline(&bold),
            first_outline(&request(text, Some("ja"))),
            "{text:?}"
        );
    }
    if !has_font("en", "l") {
        return;
    }
    let mut italic = request("l", None);
    italic.italic = true;
    assert_ne!(first_outline(&italic), first_outline(&request("l", None)));
}

/// A face without an italic may be slanted by the system, but only once.
#[test]
fn italic_is_slanted_at_most_once() {
    let width = |outline: Vec<PathCommand>| {
        let points: Vec<f32> = outline
            .iter()
            .filter_map(|command| match *command {
                PathCommand::MoveTo { x, .. }
                | PathCommand::LineTo { x, .. }
                | PathCommand::QuadTo { x, .. }
                | PathCommand::CubicTo { x, .. } => Some(x),
                PathCommand::Close => None,
            })
            .collect();
        points.iter().copied().fold(f32::MIN, f32::max)
            - points.iter().copied().fold(f32::MAX, f32::min)
    };
    if !has_font("ja", "丨") {
        return;
    }
    let upright = request("丨", Some("ja"));
    let italic = ShapeRequest {
        italic: true,
        ..upright
    };
    // A slant of 20 degrees moves the top of a full-height stroke by 0.36 em.
    assert!(width(first_outline(&italic)) - width(first_outline(&upright)) < 400.0);
}

#[test]
fn a_character_no_font_has_is_reported() {
    if !(has_font("en", "ab")) {
        return;
    }
    let alone = shape(&request("\u{10FFFD}", None));
    assert!(alone.runs.is_empty());
    assert_eq!(alone.uncovered, [0]);
    let between = shape(&request("a\u{10FFFD}b", None));
    assert_eq!(between.uncovered, [1]);
    let all: Vec<_> = glyphs(&between.runs).map(|(_, glyph)| *glyph).collect();
    assert_eq!(all.iter().map(|g| g.byte).collect::<Vec<_>>(), [0, 5]);
    // The part left out takes no room in the pen, for those that follow.
    assert!(all.iter().all(|glyph| glyph.x_offset.abs() < 0.01));
}

/// A cluster that the system may split between faces can be asked for in one.
#[test]
fn a_cluster_can_be_asked_for_in_one_face() {
    let cluster = request("日\u{0651}", None);
    let split = shape(&cluster);
    for run in &split.runs {
        assert!(shape_in(&cluster, run.face).is_some());
        // A character the face has stays in it.
        let byte = run.glyphs[0].byte as usize;
        let alone: String = cluster.text[byte..].chars().take(1).collect();
        let alone = request(&alone, None);
        let again = shape_in(&alone, run.face).expect("a face of the system");
        assert!(again.uncovered.is_empty());
        assert!(again.runs.iter().all(|r| r.face == run.face), "{again:?}");
    }
    assert_eq!(shape_in(&cluster, FaceId(u64::MAX)), None);
}

/// Fewer glyphs than characters does not mean a character is missing.
#[test]
fn characters_that_share_a_glyph_are_covered() {
    if !(has_font("ar", "لا") && has_color_emoji()) {
        return;
    }
    let mut lam_alef = request("لا", None);
    lam_alef.rtl = true;
    for request in [lam_alef, request("👨‍👩‍👧‍👦", None)] {
        let shaped = shape(&request);
        assert!(!shaped.runs.is_empty());
        assert_eq!(shaped.uncovered, [0u32; 0], "{:?}", request.text);
    }
}

/// A vowel and a tone mark stand above their consonant, whether the font has
/// them as glyphs of their own or as one with it.
#[test]
fn marks_are_not_lost() {
    if !has_font("th", "นี้") {
        return;
    }
    let top = |text| {
        let runs = shape(&request(text, Some("th"))).runs;
        glyphs(&runs)
            .flat_map(|(run, glyph)| {
                let rise = glyph.y_offset * 1000.0;
                outline(run.face, glyph.glyph_id)
                    .expect("an outline")
                    .into_iter()
                    .filter_map(move |command| match command {
                        PathCommand::MoveTo { y, .. }
                        | PathCommand::LineTo { y, .. }
                        | PathCommand::QuadTo { y, .. }
                        | PathCommand::CubicTo { y, .. } => Some(y + rise),
                        PathCommand::Close => None,
                    })
            })
            .fold(f32::MIN, f32::max)
    };
    assert!(top("นี้") > top("น") + 150.0);
}

#[test]
fn a_face_keeps_its_number_also_between_threads() {
    let faces = || -> Vec<FaceId> {
        SCRIPTS
            .iter()
            .map(|&(tag, text, _)| (tag, text))
            .chain([("en", "😀")])
            .flat_map(|(tag, text)| shape(&request(text, Some(tag))).runs)
            .map(|run| run.face)
            .collect()
    };
    let together: Vec<_> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..8).map(|_| scope.spawn(faces)).collect();
        threads.into_iter().map(|t| t.join().unwrap()).collect()
    });
    let first = faces();
    assert_eq!(first, faces());
    assert!(together.iter().all(|other| *other == first));
}

#[test]
fn what_does_not_exist_gives_nothing() {
    if !(has_font("en", "a b")) {
        return;
    }
    let runs = shape(&request("a b", None)).runs;
    let space = glyphs(&runs).find(|(_, glyph)| glyph.byte == 1).unwrap();
    assert_eq!(outline(space.0.face, space.1.glyph_id), Some(Vec::new()));
    assert_eq!(picture(space.0.face, space.1.glyph_id, 32), None);

    let face = runs[0].face;
    let letter = runs[0].glyphs[0].glyph_id;
    assert_eq!(outline(FaceId(u64::MAX), letter), None);
    assert_eq!(outline(face, u32::MAX), None);
    assert_eq!(outline(face, u32::from(u16::MAX)), None);
    assert_eq!(picture(face, letter, 0), None);
    let largest = picture(face, letter, u32::MAX).expect("the size is limited");
    assert!(largest.width <= 4096 && largest.height <= 4096);
}

#[test]
fn unusual_texts_are_taken() {
    assert_eq!(shape(&request("", None)), Default::default());
    assert_eq!(line_breaks("", None), Some(Vec::new()));
    let long = "a 漢\u{301}😀".repeat(64 * 1024 / 11 + 1);
    assert!(long.len() >= 64 * 1024);
    for text in [
        "a\0b\n", "\u{301}", "\u{e49}", "\u{200d}", "\u{fe0f}", &long,
    ] {
        let mut request = request(text, Some("not a language"));
        for rtl in [false, true] {
            request.rtl = rtl;
            for (_, glyph) in glyphs(&shape(&request).runs) {
                assert!(text.is_char_boundary(glyph.byte as usize));
            }
        }
        // Without libthai, a Linux system cannot tell for Thai.
        let Some(breaks) = line_breaks(text, Some("th")) else {
            assert!(
                api::ALWAYS.is_empty() && text.contains('\u{e49}'),
                "{text:?}"
            );
            continue;
        };
        assert!(breaks.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(breaks
            .iter()
            .all(|&at| at > 0 && at < text.len() && text.is_char_boundary(at)));
    }
}

#[test]
fn lines_break_between_words_of_a_script_without_spaces() {
    // On Linux it takes libthai.
    if line_breaks("ก", Some("th")).is_none() {
        skip("th line breaks", "no libthai");
        return;
    }
    let text = "สวัสดีชาวโลก abc def";
    #[cfg(target_os = "windows")]
    println!(
        "DirectWrite {:?}, Uniscribe {:?}",
        api::__debug_directwrite_breaks(text),
        line_breaks(text, Some("th")),
    );
    let breaks = line_breaks(text, Some("th")).expect("breaks");
    let thai_end = text.find(' ').unwrap();
    assert!(breaks.iter().any(|&at| at < thai_end), "{breaks:?}");
    // After a space, never inside a Latin word.
    assert!(breaks.contains(&text.find("abc").unwrap()));
    assert!(breaks.contains(&text.find("def").unwrap()));
    assert!(breaks
        .iter()
        .all(|&at| at <= thai_end || text[..at].ends_with(' ')));
}

#[test]
fn the_system_has_a_preferred_language() {
    // On Linux it is the locale's, which `C` has none of.
    if language().is_none() && api::ALWAYS.is_empty() {
        skip("language", "no locale");
        return;
    }
    assert!(language().is_some_and(|tag| !tag.is_empty()));
}

/// Run alone, to see the cost of a first and a second look:
/// `cargo test -p mikui-native --test system_text -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, printed"]
fn measure_shaping() {
    for &(tag, text, rtl) in SCRIPTS.iter().chain(&[("emoji", "😀👍🏽🇯🇵", false)]) {
        let mut request = request(text, Some(tag));
        request.rtl = rtl;
        let time = || {
            let start = std::time::Instant::now();
            shape(&request);
            start.elapsed()
        };
        let (first, second) = (time(), time());
        println!("{tag:8} first {first:>12.3?}  second {second:>10.3?}");
    }
}
