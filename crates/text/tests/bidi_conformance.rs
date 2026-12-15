//! Official Unicode 16.0.0 conformance data for the owned UAX #9 resolver:
//! `BidiTest.txt`, `BidiCharacterTest.txt`, and an independent re-parse of the
//! property files used to generate `src/bidi/tables.rs`.

use mikui_text::bidi::{
    bidi_class, is_mirrored, mirroring_glyph, paired_bracket, reorder_visual, BaseDirection,
    BidiClass, BidiInfo, UNICODE_VERSION,
};
use std::collections::HashMap;
use std::fs;

fn data(name: &str) -> String {
    let path = format!("{}/data/unicode-16.0.0/{name}", env!("CARGO_MANIFEST_DIR"));
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn class_from_short(s: &str) -> BidiClass {
    use BidiClass::*;
    match s {
        "L" => L,
        "R" => R,
        "AL" => AL,
        "EN" => EN,
        "ES" => ES,
        "ET" => ET,
        "AN" => AN,
        "CS" => CS,
        "NSM" => NSM,
        "BN" => BN,
        "B" => B,
        "S" => S,
        "WS" => WS,
        "ON" => ON,
        "LRE" => LRE,
        "LRO" => LRO,
        "RLE" => RLE,
        "RLO" => RLO,
        "PDF" => PDF,
        "LRI" => LRI,
        "RLI" => RLI,
        "FSI" => FSI,
        "PDI" => PDI,
        other => panic!("unknown class {other}"),
    }
}

fn class_from_long(s: &str) -> BidiClass {
    class_from_short(match s {
        "Left_To_Right" => "L",
        "Right_To_Left" => "R",
        "Arabic_Letter" => "AL",
        "European_Number" => "EN",
        "European_Separator" => "ES",
        "European_Terminator" => "ET",
        "Arabic_Number" => "AN",
        "Common_Separator" => "CS",
        "Nonspacing_Mark" => "NSM",
        "Boundary_Neutral" => "BN",
        "Paragraph_Separator" => "B",
        "Segment_Separator" => "S",
        "White_Space" => "WS",
        "Other_Neutral" => "ON",
        other => panic!("unknown long class {other}"),
    })
}

fn range(s: &str) -> (u32, u32) {
    let (a, b) = s.split_once("..").unwrap_or((s, s));
    (
        u32::from_str_radix(a.trim(), 16).unwrap(),
        u32::from_str_radix(b.trim(), 16).unwrap(),
    )
}

fn content(line: &str) -> &str {
    line.split('#').next().unwrap().trim()
}

#[test]
fn pinned_release_is_16_0_0() {
    assert_eq!(UNICODE_VERSION, "16.0.0");
    assert!(data("DerivedBidiClass.txt").starts_with("# DerivedBidiClass-16.0.0.txt"));
    assert!(data("BidiTest.txt").starts_with("# BidiTest-16.0.0.txt"));
    assert!(data("BidiCharacterTest.txt").starts_with("# BidiCharacterTest-16.0.0.txt"));
}

#[test]
fn class_table_matches_pinned_derived_bidi_class_for_every_scalar() {
    let text = data("DerivedBidiClass.txt");
    let mut expect = vec![None; 0x110000];
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("# @missing:") {
            let (r, v) = rest.split_once(';').unwrap();
            let (a, b) = range(r);
            for cp in a..=b {
                expect[cp as usize] = Some(class_from_long(v.trim()));
            }
        }
    }
    for line in text.lines() {
        let line = content(line);
        if line.is_empty() {
            continue;
        }
        let (r, v) = line.split_once(';').unwrap();
        let (a, b) = range(r);
        for cp in a..=b {
            expect[cp as usize] = Some(class_from_short(v.trim()));
        }
    }
    let mut checked = 0;
    for (cp, want) in expect.iter().enumerate() {
        if let Some(c) = char::from_u32(cp as u32) {
            assert_eq!(bidi_class(c), want.unwrap(), "U+{cp:04X}");
            checked += 1;
        }
    }
    assert_eq!(checked, 0x110000 - 0x800);
}

#[test]
fn bracket_and_mirroring_tables_match_pinned_files() {
    let mut brackets = HashMap::new();
    for line in data("BidiBrackets.txt").lines() {
        let line = content(line);
        if line.is_empty() {
            continue;
        }
        let f: Vec<_> = line.split(';').map(str::trim).collect();
        brackets.insert(
            u32::from_str_radix(f[0], 16).unwrap(),
            (u32::from_str_radix(f[1], 16).unwrap(), f[2] == "o"),
        );
    }
    let mut mirror = HashMap::new();
    for line in data("BidiMirroring.txt").lines() {
        let line = content(line);
        if line.is_empty() {
            continue;
        }
        let (a, b) = line.split_once(';').unwrap();
        mirror.insert(
            u32::from_str_radix(a.trim(), 16).unwrap(),
            u32::from_str_radix(b.trim(), 16).unwrap(),
        );
    }
    let mut mirrored = vec![false; 0x110000];
    for line in data("DerivedBinaryProperties.txt").lines() {
        let line = content(line);
        if line.ends_with("Bidi_Mirrored") {
            let (a, b) = range(line.split(';').next().unwrap());
            for cp in a..=b {
                mirrored[cp as usize] = true;
            }
        }
    }
    for cp in 0..0x110000u32 {
        let Some(c) = char::from_u32(cp) else {
            continue;
        };
        assert_eq!(
            paired_bracket(c).map(|(p, o)| (p as u32, o)),
            brackets.get(&cp).copied(),
            "bracket U+{cp:04X}"
        );
        assert_eq!(
            mirroring_glyph(c).map(|m| m as u32),
            mirror.get(&cp).copied(),
            "bmg U+{cp:04X}"
        );
        assert_eq!(
            is_mirrored(c),
            mirrored[cp as usize],
            "Bidi_Mirrored U+{cp:04X}"
        );
    }
    assert_eq!(brackets.len(), 128);
}

fn representative(class: BidiClass) -> char {
    use BidiClass::*;
    let c = match class {
        L => 'a',
        R => '\u{05D0}',
        AL => '\u{0627}',
        EN => '0',
        ES => '+',
        ET => '$',
        AN => '\u{0660}',
        CS => ',',
        NSM => '\u{0300}',
        BN => '\u{00AD}',
        B => '\u{2029}',
        S => '\t',
        WS => ' ',
        ON => '!',
        LRE => '\u{202A}',
        LRO => '\u{202D}',
        RLE => '\u{202B}',
        RLO => '\u{202E}',
        PDF => '\u{202C}',
        LRI => '\u{2066}',
        RLI => '\u{2067}',
        FSI => '\u{2068}',
        PDI => '\u{2069}',
    };
    assert_eq!(bidi_class(c), class);
    c
}

/// Resolve one single-line paragraph; returns (paragraph level, per-char
/// level with `None` for X9-removed characters, visual order of the rest).
fn run(text: &str, base: BaseDirection) -> (u8, Vec<Option<u8>>, Vec<usize>) {
    let info = BidiInfo::new(text, base);
    assert_eq!(info.paragraphs().len(), 1, "{text:?}");
    let para = &info.paragraphs()[0];
    let line = info.line_levels(0..text.len());
    let mut levels = Vec::new();
    for (i, c) in text.char_indices() {
        let removed = bidi_class(c).removed_by_x9();
        levels.push((!removed).then_some(line[i]));
    }
    let kept: Vec<usize> = (0..levels.len()).filter(|&i| levels[i].is_some()).collect();
    let kept_levels: Vec<u8> = kept.iter().map(|&i| levels[i].unwrap()).collect();
    let order = reorder_visual(&kept_levels)
        .into_iter()
        .map(|p| kept[p])
        .collect();
    (para.level, levels, order)
}

fn parse_levels(s: &str) -> Vec<Option<u8>> {
    s.split_whitespace()
        .map(|t| {
            if t == "x" {
                None
            } else {
                Some(t.parse().unwrap())
            }
        })
        .collect()
}

#[test]
fn bidi_test_txt() {
    let mut levels = Vec::new();
    let mut order = Vec::new();
    let mut cases = 0usize;
    for line in data("BidiTest.txt").lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(r) = line.strip_prefix("@Levels:") {
            levels = parse_levels(r);
        } else if let Some(r) = line.strip_prefix("@Reorder:") {
            order = r
                .split_whitespace()
                .map(|t| t.parse::<usize>().unwrap())
                .collect::<Vec<_>>();
        } else if line.starts_with('@') {
            continue;
        } else {
            let (types, bits) = line.split_once(';').unwrap();
            let text: String = types
                .split_whitespace()
                .map(|t| representative(class_from_short(t)))
                .collect();
            let bits: u32 = bits.trim().parse().unwrap();
            for (bit, base) in [
                (1, BaseDirection::Auto),
                (2, BaseDirection::Ltr),
                (4, BaseDirection::Rtl),
            ] {
                if bits & bit == 0 {
                    continue;
                }
                let (_, got_levels, got_order) = run(&text, base);
                assert_eq!(got_levels, levels, "levels: {line} base {base:?}");
                assert_eq!(got_order, order, "order: {line} base {base:?}");
                cases += 1;
            }
        }
    }
    assert!(cases > 490_000, "only {cases} cases ran");
}

#[test]
fn bidi_character_test_txt() {
    let mut cases = 0;
    for line in data("BidiCharacterTest.txt").lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let f: Vec<_> = line.split(';').collect();
        let text: String = f[0]
            .split_whitespace()
            .map(|h| char::from_u32(u32::from_str_radix(h, 16).unwrap()).unwrap())
            .collect();
        let base = match f[1].trim() {
            "0" => BaseDirection::Ltr,
            "1" => BaseDirection::Rtl,
            "2" => BaseDirection::Auto,
            other => panic!("direction {other}"),
        };
        let (para, levels, order) = run(&text, base);
        assert_eq!(para.to_string(), f[2].trim(), "paragraph level: {line}");
        assert_eq!(levels, parse_levels(f[3]), "levels: {line}");
        let want: Vec<usize> = f[4]
            .split_whitespace()
            .map(|t| t.parse().unwrap())
            .collect();
        assert_eq!(order, want, "order: {line}");
        cases += 1;
    }
    assert!(cases > 90_000, "only {cases} cases ran");
}
