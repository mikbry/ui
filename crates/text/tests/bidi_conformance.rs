//! Official Unicode 16.0.0 conformance data for the owned UAX #9 resolver:
//! `BidiTest.txt`, `BidiCharacterTest.txt`, and an independent re-parse of the
//! property files used to generate `src/bidi/tables.rs`.
//!
//! The two large official files are not checked in. Small unmodified samples
//! (`tests/fixtures/bidi_*_sample.txt`) always run. The full official files run
//! when present in the cache directory `$MIKUI_UNICODE_DATA_DIR`, else
//! `$XDG_CACHE_HOME/mikui/unicode-16.0.0`, else
//! `$HOME/.cache/mikui/unicode-16.0.0`; fetch them with
//! `crates/text/tools/fetch_unicode_test_data.sh`. Cached files are checked
//! against `data/unicode-16.0.0/SHA256SUMS` and a mismatch fails the test.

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

fn fixture(name: &str) -> String {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn cache_dir() -> Option<std::path::PathBuf> {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty());
    if let Some(d) = var("MIKUI_UNICODE_DATA_DIR") {
        return Some(d.into());
    }
    let base = match var("XDG_CACHE_HOME") {
        Some(x) => std::path::PathBuf::from(x),
        None => std::path::PathBuf::from(var("HOME")?).join(".cache"),
    };
    Some(base.join("mikui").join("unicode-16.0.0"))
}

/// The full official file from the cache, SHA-256 checked against the
/// manifest, or `None` (after printing why) when it has not been fetched.
fn full_data(name: &str) -> Option<String> {
    let dir = cache_dir();
    let path = dir.as_ref().map(|d| d.join(name));
    let Some(bytes) = path.as_ref().and_then(|p| fs::read(p).ok()) else {
        println!(
            "SKIPPED full {name}: not found in {} (set MIKUI_UNICODE_DATA_DIR, or run \
             crates/text/tools/fetch_unicode_test_data.sh to download BidiTest.txt and \
             BidiCharacterTest.txt into $XDG_CACHE_HOME/mikui/unicode-16.0.0 or \
             $HOME/.cache/mikui/unicode-16.0.0)",
            dir.map_or("<no cache directory: HOME unset>".into(), |d| d
                .display()
                .to_string())
        );
        return None;
    };
    let want = manifest_digest(name);
    assert_eq!(
        sha256(&bytes),
        want,
        "{} differs from the pinned {name}; re-run tools/fetch_unicode_test_data.sh",
        path.unwrap().display()
    );
    Some(String::from_utf8(bytes).expect("UTF-8"))
}

fn manifest_digest(name: &str) -> String {
    data("SHA256SUMS")
        .lines()
        .filter_map(|l| l.split_once("  "))
        .find(|(_, n)| *n == name)
        .unwrap_or_else(|| panic!("{name} missing from SHA256SUMS"))
        .0
        .to_string()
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
    assert!(fixture("bidi_test_sample.txt").starts_with("# BidiTest-16.0.0.txt"));
    assert!(fixture("bidi_character_test_sample.txt").starts_with("# BidiCharacterTest-16.0.0.txt"));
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

fn check_bidi_test(text: &str) -> usize {
    let mut levels = Vec::new();
    let mut order = Vec::new();
    let mut cases = 0usize;
    for line in text.lines() {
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
    cases
}

fn check_bidi_character_test(text: &str) -> usize {
    let mut cases = 0;
    for line in text.lines() {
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
    cases
}

#[test]
fn bidi_test_sample() {
    let cases = check_bidi_test(&fixture("bidi_test_sample.txt"));
    assert!(cases > 200, "only {cases} cases ran");
}

#[test]
fn bidi_character_test_sample() {
    let cases = check_bidi_character_test(&fixture("bidi_character_test_sample.txt"));
    assert!(cases > 100, "only {cases} cases ran");
}

#[test]
fn bidi_test_txt_full() {
    let Some(text) = full_data("BidiTest.txt") else {
        return;
    };
    assert!(text.starts_with("# BidiTest-16.0.0.txt"));
    let cases = check_bidi_test(&text);
    assert!(cases > 490_000, "only {cases} cases ran");
    println!("FULL BidiTest.txt: {cases} cases passed");
}

#[test]
fn bidi_character_test_txt_full() {
    let Some(text) = full_data("BidiCharacterTest.txt") else {
        return;
    };
    assert!(text.starts_with("# BidiCharacterTest-16.0.0.txt"));
    let cases = check_bidi_character_test(&text);
    assert!(cases > 90_000, "only {cases} cases ran");
    println!("FULL BidiCharacterTest.txt: {cases} cases passed");
}

/// Minimal SHA-256 (FIPS 180-4) so the manifest check needs no dependency.
fn sha256(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for block in msg.chunks(64) {
        let mut w = [0u32; 64];
        for (i, c) in block.chunks(4).enumerate() {
            w[i] = u32::from_be_bytes([c[0], c[1], c[2], c[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7]
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let t2 = s0.wrapping_add(maj);
            v = [
                t1.wrapping_add(t2),
                v[0],
                v[1],
                v[2],
                v[3].wrapping_add(t1),
                v[4],
                v[5],
                v[6],
            ];
        }
        for (a, b) in h.iter_mut().zip(v) {
            *a = a.wrapping_add(b);
        }
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}

#[test]
fn sha256_implementation_matches_known_vectors() {
    assert_eq!(
        sha256(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        sha256(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
}

#[test]
fn pinned_inputs_match_checksum_manifest() {
    // The two official test files are listed in the manifest but fetched into
    // the cache (checked by `full_data`), not stored in the repository.
    const FETCHED: [&str; 2] = ["BidiTest.txt", "BidiCharacterTest.txt"];
    let manifest = data("SHA256SUMS");
    let mut seen = 0;
    let mut fetched = 0;
    for line in manifest.lines().filter(|l| !l.trim().is_empty()) {
        let (digest, name) = line.split_once("  ").expect("`digest  name` format");
        if FETCHED.contains(&name) {
            fetched += 1;
            continue;
        }
        let path = format!("{}/data/unicode-16.0.0/{name}", env!("CARGO_MANIFEST_DIR"));
        let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        assert_eq!(
            sha256(&bytes),
            digest,
            "{name} differs from the reviewed input"
        );
        seen += 1;
    }
    assert_eq!(seen, 4, "every checked-in pinned input must be listed");
    assert_eq!(fetched, 2, "both fetched test files must be pinned");
}
