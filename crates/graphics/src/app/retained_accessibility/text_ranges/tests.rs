use super::*;

const FAMILY: &str = "👨‍👩‍👧";
/// é as two code points.
const ACUTE: &str = "e\u{301}";

/// The units of `text`, as expanding at each boundary and moving give them.
fn units(text: &str, unit: Unit) -> Vec<&str> {
    let document = Document(text);
    let mut range = document.expand(0..0, unit);
    let mut units = vec![&text[range.clone()]];
    while !range.is_empty() {
        let (next, moved) = document.move_range(range, unit, 1);
        if moved == 0 {
            break;
        }
        units.push(&text[next.clone()]);
        range = next;
    }
    units
}

#[test]
fn units_of_each_script() {
    let family = format!("a{FAMILY}{ACUTE}");
    for (text, unit, expected) in [
        ("ab c", Unit::Character, vec!["a", "b", " ", "c"]),
        (family.as_str(), Unit::Character, vec!["a", FAMILY, ACUTE]),
        ("かな", Unit::Character, vec!["か", "な"]),
        ("مرحبا بك", Unit::Word, vec!["مرحبا ", "بك"]),
        (
            "one  two, three",
            Unit::Word,
            vec!["one  ", "two", ", ", "three"],
        ),
        ("  a \n b", Unit::Word, vec!["  ", "a ", "\n", " ", "b"]),
        ("カタカナ text", Unit::Word, vec!["カタカナ ", "text"]),
        ("a\nb c\n", Unit::Paragraph, vec!["a\n", "b c\n", ""]),
        ("a\n\nb", Unit::Line, vec!["a\n", "\n", "b"]),
        ("a\r\nb", Unit::Paragraph, vec!["a\r\n", "b"]),
        ("a\nb", Unit::Page, vec!["a\nb"]),
        ("a\nb", Unit::Document, vec!["a\nb"]),
        ("", Unit::Character, vec![""]),
        ("", Unit::Word, vec![""]),
        ("", Unit::Paragraph, vec![""]),
        ("", Unit::Document, vec![""]),
    ] {
        assert_eq!(units(text, unit), expected, "{text:?} {unit:?}");
    }
}

#[test]
fn expanding_takes_the_unit_of_the_start() {
    for (text, range, unit, expected) in [
        ("one two", 1..1, Unit::Word, 0..4),
        ("one two", 5..7, Unit::Character, 5..6),
        ("one two", 2..6, Unit::Word, 0..4),
        // At the end there is no character, but there is a last word.
        ("one two", 7..7, Unit::Character, 7..7),
        ("one two", 7..7, Unit::Word, 4..7),
        ("one two", 7..7, Unit::Paragraph, 0..7),
        ("a\n", 2..2, Unit::Paragraph, 2..2),
        ("a\n", 2..2, Unit::Document, 0..2),
        // Inside a character.
        ("é", 1..1, Unit::Character, 0..2),
        ("", 0..0, Unit::Word, 0..0),
    ] {
        let got = Document(text).expand(range.clone(), unit);
        assert_eq!(got, expected, "{text:?} {range:?} {unit:?}");
    }
}

#[test]
fn an_empty_range_stays_empty_and_another_becomes_one_unit() {
    let document = Document("one two three");
    for (range, count, expected, moved) in [
        (0..0, 1, 4..4, 1),
        (0..0, 9, 13..13, 3),
        (6..6, -1, 4..4, -1),
        (6..6, -9, 0..0, -2),
        (13..13, 1, 13..13, 0),
        (0..3, 1, 4..8, 1),
        (0..3, 9, 8..13, 2),
        (9..10, -1, 4..8, -1),
        (1..9, -1, 0..4, 0),
        (5..6, 0, 5..6, 0),
    ] {
        let got = document.move_range(range.clone(), Unit::Word, count);
        assert_eq!(got, (expected, moved), "{range:?} by {count}");
    }
    let got = Document("").move_range(0..0, Unit::Character, 1);
    assert_eq!(got, (0..0, 0));
}

#[test]
fn the_ends_of_a_range_never_cross() {
    let document = Document("one two three");
    for (end, count, expected, moved) in [
        (End::Start, -1, 0..8, -1),
        (End::Start, 1, 8..8, 1),
        (End::Start, 2, 13..13, 2),
        (End::End, 1, 4..13, 1),
        (End::End, -1, 4..4, -1),
        (End::End, -2, 0..0, -2),
        (End::End, 9, 4..13, 1),
    ] {
        let got = document.move_end(4..8, end, Unit::Word, count);
        assert_eq!(got, (expected, moved), "{end:?} by {count}");
    }
}

#[test]
fn any_count_is_taken_at_once() {
    let text = "a".repeat(64 * 1024);
    let len = text.len();
    let all = len as i32;
    let document = Document(&text);
    let unit = Unit::Character;
    for (count, at, moved) in [(i32::MAX, len, all / 2), (i32::MIN, 0, -all / 2)] {
        let middle = len / 2..len / 2;
        let got = document.move_range(middle.clone(), unit, count);
        assert_eq!(got, (at..at, moved), "{count}");
        for end in [End::Start, End::End] {
            // The other end stays, unless it would be crossed.
            let crosses = (end == End::Start) == (count > 0);
            let expected = if crosses {
                at..at
            } else {
                at.min(len / 2)..at.max(len / 2)
            };
            let got = document.move_end(middle.clone(), end, unit, count);
            assert_eq!(got, (expected, moved), "{count} {end:?}");
        }
    }
}

#[test]
fn text_is_found_forward_backward_and_in_either_case() {
    let text = "Ab ab AB";
    let all = 0..text.len();
    for (needle, backward, ignore_case, expected) in [
        ("ab", false, false, Some(3..5)),
        ("ab", false, true, Some(0..2)),
        ("ab", true, true, Some(6..8)),
        ("aB", true, false, None),
        ("", false, true, None),
        ("abc", false, true, None),
    ] {
        let got = Document(text).find(all.clone(), needle, backward, ignore_case);
        assert_eq!(got, expected, "{needle:?} {backward} {ignore_case}");
    }
    assert_eq!(Document(text).find(1..4, "ab", false, true), None, "within");
    // Lower case can be longer than the capital.
    let document = Document("İx ΣΑ");
    assert_eq!(
        document.find(0..document.0.len(), "x", false, true),
        Some(2..3)
    );
    assert_eq!(
        document.find(0..document.0.len(), "σα", false, true),
        Some(4..8)
    );
    // A part of a character is no match.
    let document = Document(ACUTE);
    assert_eq!(document.find(0..ACUTE.len(), "e", false, false), None);
    assert_eq!(
        document.find(0..ACUTE.len(), ACUTE, false, false),
        Some(0..3)
    );
    let document = Document(FAMILY);
    assert_eq!(document.find(0..FAMILY.len(), "👨", false, false), None);
}

#[test]
fn utf16_offsets_stay_on_characters() {
    let text = format!("a😀{FAMILY}z");
    let document = Document(&text);
    let z = text.len() - 1;
    assert_eq!(document.utf16_of(1), 1);
    assert_eq!(document.utf16_of(5), 3);
    assert_eq!(document.utf16_of(z), 11);
    assert_eq!(document.byte_of_utf16(1), 1);
    // Inside a surrogate pair, and inside a character.
    assert_eq!(document.byte_of_utf16(2), 1);
    assert_eq!(document.byte_of_utf16(6), 5);
    assert_eq!(document.byte_of_utf16(11), z);
    assert_eq!(document.byte_of_utf16(99), text.len());
    assert_eq!(Document("").byte_of_utf16(1), 0);
}

#[test]
fn a_kept_range_is_clamped_to_the_characters_of_a_new_text() {
    let text = format!("a{FAMILY}b");
    let document = Document(&text);
    let inside = 1 + "👨".len();
    let len = text.len();
    for (range, expected) in [
        (0..1, 0..1),
        (inside..len, 1..len),
        (0..inside, 0..1),
        (len + 3..len + 9, len..len),
        // Crossed ends do not stay so.
        (Range { start: len, end: 0 }, len..len),
    ] {
        assert_eq!(document.clamp(range.clone()), expected, "{range:?}");
    }
}

#[test]
fn an_end_put_past_the_other_takes_it_along() {
    for (end, at, expected) in [
        (End::Start, 1, 1..4),
        (End::Start, 6, 6..6),
        (End::End, 6, 2..6),
        (End::End, 1, 1..1),
    ] {
        assert_eq!(Document::with_end(2..4, end, at), expected, "{end:?} {at}");
    }
}

#[test]
fn a_text_is_limited_in_utf16_units_without_a_cut_character() {
    let text = format!("a😀{ACUTE}");
    let all = 0..text.len();
    for (max, expected) in [
        (None, text.as_str()),
        (Some(0), ""),
        (Some(1), "a"),
        (Some(2), "a"),
        (Some(3), "a😀"),
        (Some(4), "a😀"),
        (Some(99), text.as_str()),
    ] {
        assert_eq!(Document(&text).slice(all.clone(), max), expected, "{max:?}");
    }
}

#[test]
fn a_point_is_before_a_frame_above_it_or_left_of_it() {
    let frame = [10., 10., 50., 30.];
    for (x, y, before) in [
        (20., 9., true),
        (9., 20., true),
        (10., 10., false),
        (60., 20., false),
        // Left of it and below is after it.
        (0., 30., false),
    ] {
        assert_eq!(before_frame(x, y, frame), before, "{x} {y}");
    }
}

/// A search that started again from each character would take minutes here.
#[test]
fn a_long_needle_that_nearly_matches_is_searched_for_once() {
    let started = std::time::Instant::now();
    for (text, needle) in [
        ("a".repeat(1 << 16), format!("{}b", "a".repeat(1 << 15))),
        // One cluster, in which every mark starts a match that splits it.
        (
            format!("e{}", "\u{301}".repeat(1 << 15)),
            "\u{301}".repeat(1 << 14),
        ),
    ] {
        for backward in [false, true] {
            for ignore_case in [false, true] {
                let found = Document(&text).find(0..text.len(), &needle, backward, ignore_case);
                assert_eq!(found, None);
            }
        }
    }
    assert!(started.elapsed().as_secs() < 30);
}

/// Folding can change lengths; the offsets are those of the text.
#[test]
fn a_match_is_found_after_and_over_a_rejected_one() {
    let text = "e\u{301}ee İİx straße STRASSE";
    let document = Document(text);
    let all = 0..text.len();
    // "e" inside the accented cluster is passed over.
    assert_eq!(document.find(all.clone(), "ee", false, false), Some(3..5));
    let dotted = document.find(all.clone(), "İx", false, true);
    assert_eq!(dotted.map(|at| &text[at]), Some("İx"));
    // Half of what "İ" folds to is no match.
    assert_eq!(document.find(all.clone(), "i", false, true), None);
    assert_eq!(
        document
            .find(all.clone(), "straß", false, true)
            .map(|at| at.len()),
        Some(6)
    );
    // Overlapping places: the last one, whole.
    let document = Document("aaaa");
    assert_eq!(document.find(0..4, "aaa", true, false), Some(1..4));
}
