use super::*;

fn shaped(text: &str) -> Shaped {
    shape(&ShapeRequest {
        text,
        weight: 400,
        italic: false,
        language: None,
        rtl: false,
    })
}

/// Each base that a font has, with each mark that no font here has. Few fonts
/// have these marks.
fn bases_and_marks(bases: &[&'static str]) -> Vec<(&'static str, char)> {
    let marks = ['\u{1abf}', '\u{1ace}', '\u{1e4ec}', '\u{10efd}'];
    let marks = marks.map(|mark| (mark, shaped(&mark.to_string()).uncovered.is_empty()));
    let mut pairs = Vec::new();
    for &base in bases {
        if shaped(base).uncovered.is_empty() {
            let lacking = marks.iter().filter(|(_, drawn)| !drawn);
            pairs.extend(lacking.map(|&(mark, _)| (base, mark)));
        }
    }
    if pairs.is_empty() {
        skip(
            "a mark that no font has",
            "no libraries, or a font has them all",
        );
    }
    pairs
}

/// The character that has a font is not listed with the mark that has none.
#[test]
fn only_what_no_font_has_is_listed_of_a_cluster() {
    for (base, mark) in bases_and_marks(&["A", "क"]) {
        let listed = shaped(&format!("{base}{mark}")).uncovered;
        assert_eq!(listed, [base.len() as u32], "{base} {mark:?}");
    }
}

/// Layout may cut the text elsewhere than this backend does, so a character with
/// neither a glyph nor a place in the list would vanish without a box.
#[test]
fn every_character_has_a_glyph_or_is_listed() {
    for (base, mark) in bases_and_marks(&["A", "क", "日本"]) {
        let text = format!("{base}{mark}{base}{mark}{mark}");
        let shaped = shaped(&text);
        let drawn: Vec<u32> = shaped
            .runs
            .iter()
            .flat_map(|run| run.glyphs.iter().map(|glyph| glyph.byte))
            .collect();
        for (at, c) in text.char_indices() {
            let at = at as u32;
            let listed = shaped.uncovered.contains(&at);
            assert_eq!(listed, c == mark, "{c:?} at {at} of {text:?}");
            assert_eq!(drawn.contains(&at), !listed, "{c:?} at {at} of {text:?}");
        }
    }
}
