//! Fixture parity between the owned resolver and the production adapter's
//! `unicode-bidi` on the supported Latin/Arabic repertoire. The production
//! adapter stays in place until this passes and a follow-up switches over.
#![cfg(feature = "opentype-shaping")]

use mikui_text::bidi::{BaseDirection, BidiInfo};
use unicode_bidi::Level;

const TOKENS: &[&str] = &[
    "a", "b", " ", "\u{0627}", "\u{0628}", "\u{064B}", "1", "\u{0663}", "(", ")", "[", "]", ".",
    ",", "-", "$", "\u{2066}", "\u{2067}", "\u{2068}", "\u{2069}", "\u{202A}", "\u{202B}",
    "\u{202C}", "\u{202D}", "\u{202E}", "\u{200E}", "\u{200F}", "\u{061C}", "\n", "\t",
];

fn compare(text: &str) {
    for (base, theirs) in [
        (BaseDirection::Auto, None),
        (BaseDirection::Ltr, Some(Level::ltr())),
        (BaseDirection::Rtl, Some(Level::rtl())),
    ] {
        let mine = BidiInfo::new(text, base);
        let other = unicode_bidi::BidiInfo::new(text, theirs);
        assert_eq!(mine.paragraphs().len(), other.paragraphs.len(), "{text:?}");
        for (m, o) in mine.paragraphs().iter().zip(&other.paragraphs) {
            assert_eq!(m.range, o.range, "{text:?} {base:?}");
            assert_eq!(m.level, o.level.number(), "{text:?} {base:?}");
            // unicode-bidi returns levels for the whole text; take the line.
            let want: Vec<u8> = other.reordered_levels(o, o.range.clone())[o.range.clone()]
                .iter()
                .map(|l| l.number())
                .collect();
            assert_eq!(mine.line_levels(m.range.clone()), want, "{text:?} {base:?}");
            let (levels, runs) = other.visual_runs(o, o.range.clone());
            let want_runs: Vec<_> = runs
                .iter()
                .map(|r| (r.start, r.end, levels[r.start].number()))
                .collect();
            let got: Vec<_> = mine
                .visual_runs(m.range.clone())
                .into_iter()
                .map(|r| (r.range.start, r.range.end, r.level))
                .collect();
            assert_eq!(got, want_runs, "{text:?} {base:?}");
        }
    }
}

#[test]
fn exhaustive_short_sequences_match_unicode_bidi() {
    fn go(prefix: &mut String, depth: usize) {
        if !prefix.is_empty() {
            compare(prefix);
        }
        if depth == 0 {
            return;
        }
        for t in TOKENS {
            let n = prefix.len();
            prefix.push_str(t);
            go(prefix, depth - 1);
            prefix.truncate(n);
        }
    }
    go(&mut String::new(), 3);
}

#[test]
fn existing_planner_fixtures_match_unicode_bidi() {
    for text in [
        "abc \u{0627}\u{0644}\u{0639}\u{0631}\u{0628}\u{064A}\u{0629} 123",
        "\u{0627}\u{0628} (abc) \u{0628}\u{0627}",
        "a [b (c \u{0627}) d] e",
        "\u{2067}\u{0627}\u{2069} abc \u{2068}x\u{0628}\u{2069}",
        "abc\u{200F}def\u{200E}\u{0627}",
        "\u{202B}abc\u{202C} \u{202E}abc\u{202C}",
        "price: $12.50 \u{0627}\u{0644}\u{0633}\u{0639}\u{0631} \u{0661}\u{0662}.\u{0665}",
        "line one\n\u{0627}\u{0628}\nline three",
    ] {
        compare(text);
    }
}
