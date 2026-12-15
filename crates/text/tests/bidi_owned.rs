//! Behavior of the owned UAX #9 resolver on the Latin/Arabic repertoire the
//! production text stack supports: levels, isolates, brackets, wrapped lines,
//! logical byte mappings and mirroring decisions.

use mikui_text::bidi::{
    bidi_class, l4_mirror, reorder_visual, BaseDirection, BidiClass, BidiInfo, LevelRun,
};

const ALEF: char = '\u{0627}';
const BEH: char = '\u{0628}';

fn info(text: &str, base: BaseDirection) -> BidiInfo {
    BidiInfo::new(text, base)
}

fn runs(info: &BidiInfo, line: std::ops::Range<usize>) -> Vec<(usize, usize, u8)> {
    info.visual_runs(line)
        .into_iter()
        .map(|LevelRun { range, level }| (range.start, range.end, level))
        .collect()
}

#[test]
fn paragraph_direction_follows_first_strong_and_forced_base() {
    let latin = "abc";
    let arabic = format!("{ALEF}{BEH}");
    assert_eq!(info(latin, BaseDirection::Auto).paragraphs()[0].level, 0);
    assert_eq!(info(&arabic, BaseDirection::Auto).paragraphs()[0].level, 1);
    assert_eq!(info("123 !", BaseDirection::Auto).paragraphs()[0].level, 0);
    assert_eq!(info(latin, BaseDirection::Rtl).paragraphs()[0].level, 1);
    assert_eq!(info(&arabic, BaseDirection::Ltr).paragraphs()[0].level, 0);
}

#[test]
fn p2_skips_isolated_content_when_finding_the_first_strong() {
    // The Arabic inside the isolate must not decide the paragraph direction.
    let text = format!("\u{2067}{ALEF}\u{2069}abc");
    assert_eq!(info(&text, BaseDirection::Auto).paragraphs()[0].level, 0);
    // An unmatched isolate hides the rest of the paragraph.
    let text = format!("\u{2067}{ALEF} abc");
    assert_eq!(info(&text, BaseDirection::Auto).paragraphs()[0].level, 0);
}

#[test]
fn paragraphs_split_after_each_separator_with_independent_direction() {
    let text = format!("abc\n{ALEF}{BEH}\u{2029}def");
    let i = info(&text, BaseDirection::Auto);
    let p: Vec<_> = i
        .paragraphs()
        .iter()
        .map(|p| (p.range.clone(), p.level))
        .collect();
    assert_eq!(p, vec![(0..4, 0), (4..11, 1), (11..14, 0)]);
    assert!(i.paragraph_at(5).is_some());
}

#[test]
fn mixed_latin_arabic_numbers_resolve_and_reorder() {
    // "abc <alef><beh> 123" in an LTR paragraph: Arabic is an RTL run and the
    // European number stays at level 2 inside the odd run it follows.
    let text = format!("abc {ALEF}{BEH} 123");
    let i = info(&text, BaseDirection::Auto);
    let lv = i.line_levels(0..text.len());
    assert_eq!(&lv[0..4], &[0, 0, 0, 0]);
    assert_eq!(&lv[4..8], &[1, 1, 1, 1]);
    assert_eq!(lv[8], 1); // space between R and EN
    assert_eq!(&lv[9..12], &[2, 2, 2]);
    // Visual: "abc ", then the digits, then the odd run (Arabic and the space
    // before the number) whose left edge the digits abut.
    let visual: Vec<_> = runs(&i, 0..text.len());
    assert_eq!(visual, vec![(0, 4, 0), (9, 12, 2), (4, 9, 1)]);
}

#[test]
fn rtl_paragraph_places_latin_runs_left_to_right_inside() {
    let text = format!("{ALEF} abc {BEH}");
    let i = info(&text, BaseDirection::Auto);
    assert_eq!(i.paragraphs()[0].level, 1);
    let visual = runs(&i, 0..text.len());
    // Visual order, left to right: the trailing RTL run (space + beh), "abc",
    // then the leading alef at the right edge.
    assert_eq!(visual.first().map(|r| r.1), Some(text.len()));
    assert_eq!(visual.last().map(|r| (r.0, r.1)), Some((0, 3)));
    assert!(visual
        .iter()
        .any(|&(s, e, l)| l == 2 && &text[s..e] == "abc"));
}

#[test]
fn isolates_do_not_leak_direction_to_surroundings() {
    // a RLI alef PDI b: the isolate is RTL but a and b stay LTR.
    let text = format!("a \u{2067}{ALEF}{BEH}\u{2069} b");
    let i = info(&text, BaseDirection::Ltr);
    let lv = i.line_levels(0..text.len());
    let at = |ch: char| lv[text.find(ch).unwrap()];
    assert_eq!(at('a'), 0);
    assert_eq!(at('b'), 0);
    assert_eq!(at(ALEF), 1);
    assert_eq!(at(BEH), 1);
    // Isolate controls take the surrounding (outer) level.
    assert_eq!(lv[text.find('\u{2067}').unwrap()], 0);
    assert_eq!(lv[text.find('\u{2069}').unwrap()], 0);
}

#[test]
fn first_strong_isolate_uses_its_own_content() {
    let rtl = format!("a \u{2068}{ALEF}x\u{2069}");
    let ltr = "a \u{2068}xyz\u{2069}";
    let lv = info(&rtl, BaseDirection::Ltr).line_levels(0..rtl.len());
    assert_eq!(lv[rtl.find(ALEF).unwrap()], 1);
    let lv = info(ltr, BaseDirection::Ltr).line_levels(0..ltr.len());
    // FSI over LTR content acts as an LRI: level 2 above the LTR paragraph.
    assert_eq!(lv[ltr.find('x').unwrap()], 2);
}

#[test]
fn explicit_depth_overflow_recovers_after_matching_closing_controls() {
    // 63 RLEs reach level 125 (the maximum); the other 67 overflow. Each PDF
    // first retires an overflow RLE, then pops a real one, so "b" returns to
    // the paragraph level.
    let text = format!("{}a{}b", "\u{202B}".repeat(130), "\u{202C}".repeat(130));
    let lv = info(&text, BaseDirection::Ltr).line_levels(0..text.len());
    let a = text.find('a').unwrap();
    let b = text.find('b').unwrap();
    assert_eq!(lv[a], 126, "L at odd level 125 resolves one higher");
    assert_eq!(lv[b], 0);
    // One PDF fewer than needed leaves "b" inside the deepest embedding.
    let text = format!("{}a{}b", "\u{202B}".repeat(130), "\u{202C}".repeat(129));
    let lv = info(&text, BaseDirection::Ltr).line_levels(0..text.len());
    assert_eq!(lv[text.find('b').unwrap()], 2);
    // Isolates overflow the same way and recover on their PDIs.
    let text = format!(
        "{}{ALEF}{}x",
        "\u{2067}".repeat(200),
        "\u{2069}".repeat(200)
    );
    let lv = info(&text, BaseDirection::Ltr).line_levels(0..text.len());
    assert!(lv.iter().all(|&l| l <= 126));
    assert_eq!(lv[text.find('x').unwrap()], 0);
}

#[test]
fn paired_brackets_take_the_embedding_direction_around_matching_content() {
    // N0 b: an RTL run inside brackets in an RTL paragraph pulls both
    // brackets to RTL (level 1), not level 2 as plain N1/N2 would do for "a".
    let text = format!("{ALEF} ({BEH})");
    let i = info(&text, BaseDirection::Rtl);
    let lv = i.line_levels(0..text.len());
    assert_eq!(lv[text.find('(').unwrap()], 1);
    assert_eq!(lv[text.find(')').unwrap()], 1);

    // N0 c: opposite-direction content with opposite context inside a pair
    // keeps the brackets with that context ("abc (def)" after an LTR run in an
    // RTL paragraph).
    let text = format!("abc (def) {ALEF}");
    let i = info(&text, BaseDirection::Rtl);
    let lv = i.line_levels(0..text.len());
    assert_eq!(lv[text.find('(').unwrap()], 2);
    assert_eq!(lv[text.find(')').unwrap()], 2);

    // Unmatched brackets get no N0 treatment.
    let text = format!("{ALEF} (abc");
    let lv = info(&text, BaseDirection::Rtl).line_levels(0..text.len());
    assert_eq!(lv[text.find('(').unwrap()], 1);
}

#[test]
fn canonical_equivalent_angle_brackets_pair() {
    // U+2329/U+232A are canonically equivalent to U+3008/U+3009 (BD16).
    let text = format!("a \u{2329}{ALEF}\u{3009} {BEH}");
    let i = info(&text, BaseDirection::Ltr);
    let lv = i.line_levels(0..text.len());
    assert_eq!(
        lv[text.find('\u{2329}').unwrap()],
        lv[text.find('\u{3009}').unwrap()]
    );
}

#[test]
fn bracket_stack_overflow_stops_pairing_exactly_at_the_64th_opener() {
    // RTL paragraph: "b (^N c )^N alef". With every pair found (N <= 63) the
    // pairs enclose Latin after Latin context, so N0 sets the closers to L
    // (level 2). On the 64th opener BD16 stops with no pairs, and the closers
    // between Latin and Arabic fall back to the paragraph direction (level 1).
    for (n, closer_level) in [(1usize, 2u8), (63, 2), (64, 1), (100, 1)] {
        let text = format!("b{}c{}{ALEF}", "(".repeat(n), ")".repeat(n));
        let lv = info(&text, BaseDirection::Rtl).line_levels(0..text.len());
        let first_close = text.find(')').unwrap();
        assert!(
            (first_close..first_close + n).all(|i| lv[i] == closer_level),
            "n={n}: {:?}",
            &lv[first_close..first_close + n]
        );
        // The openers sit between Latin and Latin either way.
        assert!(lv[1..1 + n].iter().all(|&l| l == 2), "n={n}");
    }
}

#[test]
fn wrapped_lines_reset_trailing_whitespace_to_the_paragraph_level() {
    let text = format!("{ALEF}{BEH} abc  def");
    let i = info(&text, BaseDirection::Rtl);
    let whole = i.line_levels(0..text.len());
    // Break after the two spaces following "abc".
    let split = text.find("def").unwrap();
    let first = i.line_levels(0..split);
    let second = i.line_levels(split..text.len());
    assert_eq!(first.len() + second.len(), text.len());
    // Trailing spaces of line 1 reset to the paragraph level; inside the
    // paragraph (whole line) they were part of an LTR run.
    assert_eq!(&first[first.len() - 2..], &[1, 1]);
    assert_eq!(whole[split - 1], 2);
    // Characters other than the trailing whitespace keep their levels.
    assert_eq!(&first[..first.len() - 2], &whole[..split - 2]);
    assert_eq!(&second[..], &whole[split..]);
}

#[test]
fn trailing_whitespace_and_separators_reset_before_tabs_and_line_end() {
    let text = format!("abc {ALEF}\t {BEH} ");
    let i = info(&text, BaseDirection::Ltr);
    let lv = i.line_levels(0..text.len());
    let tab = text.find('\t').unwrap();
    assert_eq!(lv[tab], 0);
    assert_eq!(lv[tab - 1], 1); // alef
    assert_eq!(*lv.last().unwrap(), 0); // trailing space
}

#[test]
fn visual_runs_partition_each_line_in_logical_byte_ranges() {
    let text = format!("ab {ALEF}{BEH} cd {ALEF}");
    let i = info(&text, BaseDirection::Auto);
    for line in [0..text.len(), 0..6, 3..text.len()] {
        if !text.is_char_boundary(line.start) || !text.is_char_boundary(line.end) {
            continue;
        }
        let runs = i.visual_runs(line.clone());
        let mut covered = vec![false; text.len()];
        for r in &runs {
            assert!(text.is_char_boundary(r.range.start) && text.is_char_boundary(r.range.end));
            for b in r.range.clone() {
                assert!(!covered[b], "overlap at {b}");
                covered[b] = true;
            }
        }
        assert!(covered[line.clone()].iter().all(|&c| c));
        assert_eq!(covered.iter().filter(|&&c| c).count(), line.len());
    }
}

#[test]
fn byte_levels_are_uniform_inside_multibyte_characters() {
    let text = format!("a{ALEF}b\u{1F600}{BEH}");
    let i = info(&text, BaseDirection::Auto);
    for (start, ch) in text.char_indices() {
        let lv = &i.levels()[start..start + ch.len_utf8()];
        assert!(lv.iter().all(|&l| l == lv[0]), "{ch:?}");
        let cls = &i.classes()[start..start + ch.len_utf8()];
        assert!(cls.iter().all(|&c| c == bidi_class(ch)));
    }
}

#[test]
fn l4_mirrors_only_at_odd_levels() {
    assert_eq!(l4_mirror('(', 1), Some(')'));
    assert_eq!(l4_mirror('(', 0), None);
    assert_eq!(l4_mirror('(', 2), None);
    assert_eq!(l4_mirror('<', 3), Some('>'));
    assert_eq!(l4_mirror('a', 1), None);
    assert_eq!(l4_mirror('[', 1), Some(']'));
}

#[test]
fn reorder_visual_matches_l2_examples() {
    assert_eq!(reorder_visual(&[]), Vec::<usize>::new());
    assert_eq!(reorder_visual(&[0, 0, 0]), vec![0, 1, 2]);
    assert_eq!(reorder_visual(&[1, 1, 1]), vec![2, 1, 0]);
    assert_eq!(reorder_visual(&[0, 1, 1, 0]), vec![0, 2, 1, 3]);
    assert_eq!(reorder_visual(&[1, 2, 2, 1]), vec![3, 1, 2, 0]);
}

#[test]
fn class_lookup_covers_supported_scripts() {
    assert_eq!(bidi_class('a'), BidiClass::L);
    assert_eq!(bidi_class(ALEF), BidiClass::AL);
    assert_eq!(bidi_class('\u{05D0}'), BidiClass::R);
    assert_eq!(bidi_class('\u{0661}'), BidiClass::AN);
    assert_eq!(bidi_class('1'), BidiClass::EN);
    assert_eq!(bidi_class('\u{064B}'), BidiClass::NSM);
    assert_eq!(bidi_class('\u{10FFFF}'), BidiClass::BN);
}
