use super::*;

const GRAPHEME_BREAK_TEST: &str = include_str!("../../tests/data/GraphemeBreakTest-17.0.0.txt");

#[test]
fn unicode_17_grapheme_boundaries() {
    let mut cases = 0;
    for (line_number, line) in GRAPHEME_BREAK_TEST.lines().enumerate() {
        let case = line.split('#').next().unwrap().trim();
        if case.is_empty() {
            continue;
        }
        let mut text = String::new();
        let mut expected = Vec::new();
        for token in case.split_whitespace() {
            match token {
                "÷" => expected.push(text.len()),
                "×" => {}
                hex => text.push(char::from_u32(u32::from_str_radix(hex, 16).unwrap()).unwrap()),
            }
        }
        let actual: Vec<_> = grapheme_indices(&text)
            .map(|(offset, cluster)| {
                assert_eq!(cluster, &text[offset..offset + cluster.len()]);
                offset
            })
            .chain(std::iter::once(text.len()))
            .collect();
        assert_eq!(actual, expected, "fixture line {}: {case}", line_number + 1);
        cases += 1;
    }
    assert_eq!(cases, 766);
}

#[test]
fn cluster_slices_use_utf8_offsets_and_keep_complex_sequences_intact() {
    let clusters = ["a", "e\u{301}", "界", "🇫🇷", "🇩", "👩🏽‍💻", "한", "क्ष", "\r\n"];
    let text = clusters.concat();
    let mut offset = 0;
    let expected: Vec<_> = clusters
        .iter()
        .map(|&cluster| {
            let start = offset;
            offset += cluster.len();
            (start, cluster)
        })
        .collect();
    assert_eq!(grapheme_indices(&text).collect::<Vec<_>>(), expected);
    assert_eq!(graphemes("").next(), None);
}

#[test]
fn terminal_width_compatibility() {
    for (text, render, layout) in [
        ("", 0, 0),
        ("ASCII", 5, 5),
        ("\t\r\n\u{85}", 3, 0),
        ("\u{200B}\u{2060}", 0, 0),
        ("\u{301}", 0, 0),
        ("e\u{301}", 1, 1),
        ("─…Ω", 3, 3),
        ("界Ｘｶ", 5, 5),
        ("กำका", 4, 4),
        ("한한", 4, 4),
        ("क्ष", 2, 2),
        ("क्‍ष", 2, 2),
        ("ស្ត្រី", 2, 3),
        ("ស្\u{034F}ត", 1, 2),
        ("𖵪𖵪", 2, 4),
        ("♥︎♥️", 3, 3),
        ("⚽︎⚽️", 3, 3),
        ("1⃣1️⃣", 3, 3),
        ("a\u{fe0f}", 1, 2),
        ("a\u{200d}", 1, 2),
        ("a🏽", 3, 2),
        ("👍🏽", 2, 2),
        ("☝🏽", 2, 2),
        ("☝️🏽", 4, 2),
        ("👩‍💻", 2, 2),
        ("👨‍👩‍👧‍👦", 2, 2),
        ("❤‍🔥", 3, 2),
        ("❤️‍🔥", 2, 2),
        ("🇫🇷🇩", 3, 3),
        (
            "🏴\u{E0067}\u{E0062}\u{E0065}\u{E006E}\u{E0067}\u{E007F}",
            2,
            2,
        ),
    ] {
        assert_eq!(column_width(text), render, "renderer width of {text:?}");
        assert_eq!(display_width(text), layout, "layout width of {text:?}");
    }
}

#[test]
fn clipping_never_splits_a_cluster() {
    let row = "e\u{301}👩🏽‍💻🇫🇷界क्षz";
    for (columns, expected) in [
        (0, ""),
        (1, "e\u{301}"),
        (2, "e\u{301}"),
        (3, "e\u{301}👩🏽‍💻"),
        (4, "e\u{301}👩🏽‍💻"),
        (6, "e\u{301}👩🏽‍💻🇫🇷"),
        (8, "e\u{301}👩🏽‍💻🇫🇷界"),
        (9, "e\u{301}👩🏽‍💻🇫🇷界क्ष"),
        (10, row),
    ] {
        assert_eq!(clip_to_columns(row, columns), expected);
    }
    assert_eq!(fit_to_width(row, 0), "");
    assert_eq!(fit_to_width(row, 3), "e\u{301} …");
    assert_eq!(fit_to_width(row, 4), "e\u{301}👩🏽‍💻…");
    assert_eq!(fit_to_width("界", 3), "界 ");
}
