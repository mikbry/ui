#![cfg(feature = "opentype-shaping")]
//! Differential comparison of the owned shaper with HarfRust over bounded
//! corpora on the real pinned Lato and Amiri fonts. Glyph IDs, original byte
//! clusters, advances and offsets must be identical.

use std::sync::Arc;

use harfrust::{
    Buffer, BufferFlags, ClusterLevel, Font, Script as HbScript, ShapeOptions, ShaperFont,
};
use mikui_text::shaping::owned::{shape_span, OwnedShapeError, Script};
use mikui_text::shaping::Direction;
use mikui_text::{CompositeTextSystem, FontId};

type Row = (u32, u32, i32, i32, i32);

struct Fixture {
    name: &'static str,
    data: &'static [u8],
    system: CompositeTextSystem,
    id: FontId,
    upem: f32,
}

fn fixture(name: &'static str, data: &'static [u8]) -> Fixture {
    let mut system = CompositeTextSystem::new();
    let id = system.register_sfnt_face(Arc::from(data), 0).unwrap();
    let upem = f32::from(ttf_parser::Face::parse(data, 0).unwrap().units_per_em());
    Fixture {
        name,
        data,
        system,
        id,
        upem,
    }
}

fn reference(font: &Font, text: &str, rtl: bool, script: HbScript) -> Option<Vec<Row>> {
    let shaper = ShaperFont::new(font);
    let mut b = Buffer::new();
    b.push_str(text);
    b.set_direction(if rtl {
        harfrust::Direction::RightToLeft
    } else {
        harfrust::Direction::LeftToRight
    });
    b.set_script(Some(script));
    b.set_language(Some("und".parse().ok()?));
    b.set_cluster_level(ClusterLevel::MonotoneGraphemes);
    b.set_flags(BufferFlags::BEGINNING_OF_TEXT | BufferFlags::END_OF_TEXT);
    harfrust::shape(&shaper, &mut b, ShapeOptions::default()).ok()?;
    Some(
        b.glyph_infos()
            .iter()
            .zip(b.glyph_positions())
            .map(|(i, p)| (i.glyph_id, i.cluster, p.x_advance, p.x_offset, p.y_offset))
            .collect(),
    )
}

fn owned(f: &Fixture, text: &str, rtl: bool, script: Script) -> Result<Vec<Row>, OwnedShapeError> {
    let dir = if rtl { Direction::Rtl } else { Direction::Ltr };
    let line = shape_span(&f.system, text, f.upem, &[f.id], dir, script)?;
    let mut rows = Vec::new();
    for p in line.place() {
        let c = &line.clusters()[p.logical_index];
        for g in &c.glyphs {
            rows.push((
                g.glyph_id,
                c.bytes.start as u32,
                g.advance_px.round() as i32,
                g.offset_x_px.round() as i32,
                (-g.offset_y_px).round() as i32,
            ));
        }
    }
    Ok(rows)
}

#[derive(Default)]
struct Tally {
    compared: usize,
    skipped: usize,
    mismatches: Vec<String>,
}

fn compare(f: &Fixture, font: &Font, t: &mut Tally, text: &str, rtl: bool, script: Script) {
    let hb_script = match script {
        Script::Latin => HbScript::LATIN,
        Script::Arabic => HbScript::ARABIC,
    };
    // Only compare where the HarfRust adapter's own acceptance rules hold:
    // the owned shaper must then agree exactly, or fail the same whole span.
    let want = reference(font, text, rtl, hb_script);
    let got = owned(f, text, rtl, script);
    let ok_ref = want
        .as_ref()
        .is_some_and(|w| !w.is_empty() && w.iter().all(|r| r.0 != 0));
    match (ok_ref, got) {
        (true, Ok(got)) => {
            t.compared += 1;
            if Some(&got) != want.as_ref() {
                t.mismatches.push(format!(
                    "{} {text:?} rtl={rtl}\n got {got:?}\nwant {want:?}",
                    f.name
                ));
            }
        }
        (true, Err(OwnedShapeError::UnsupportedSource)) => t.skipped += 1,
        (true, Err(e)) => t
            .mismatches
            .push(format!("{} {text:?}: owned failed {e:?}", f.name)),
        (false, _) => t.skipped += 1,
    }
}

struct Lcg(u64);
impl Lcg {
    fn next(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) as usize) % n
    }
}

fn finish(t: Tally) {
    assert!(t.compared > 1000, "corpus too small: {}", t.compared);
    assert!(
        t.mismatches.is_empty(),
        "{} of {} differ; first:\n{}",
        t.mismatches.len(),
        t.compared,
        t.mismatches
            .iter()
            .take(5)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
    eprintln!("compared {} (skipped {})", t.compared, t.skipped);
}

const LATIN_POOL: &[&str] = &[
    "a", "e", "f", "i", "l", "o", "q", "t", "A", "T", "V", "W", "Y", "y", "é", "ñ", "Æ", "œ", "ǆ",
    "ff", "fi", "fl", "ffi", "ffl", " ", "1", "-", ".", ",", "(", "\u{301}", "\u{300}", "\u{308}",
    "\u{323}", "\u{327}", "\u{338}",
];

#[test]
fn latin_matches_harfrust_on_all_pinned_faces() {
    let faces = [
        fixture(
            "Lato-Regular",
            include_bytes!("fixtures/lato/Lato-Regular.ttf"),
        ),
        fixture(
            "Lato-Medium",
            include_bytes!("fixtures/lato/Lato-Medium.ttf"),
        ),
        fixture("Lato-Bold", include_bytes!("fixtures/lato/Lato-Bold.ttf")),
        fixture(
            "Lato-Italic",
            include_bytes!("fixtures/lato/Lato-Italic.ttf"),
        ),
        fixture(
            "Amiri-Regular",
            include_bytes!("fixtures/amiri/Amiri-Regular.ttf"),
        ),
    ];
    let mut t = Tally::default();
    for f in &faces {
        let backing: Arc<dyn AsRef<[u8]> + Send + Sync> = Arc::new(f.data);
        let font = Font::new(backing, 0).unwrap();
        for a in LATIN_POOL {
            for b in LATIN_POOL {
                compare(f, &font, &mut t, &format!("{a}{b}"), false, Script::Latin);
                // Triples over a reduced pool keep the debug-profile run short;
                // the pair product and random strings cover the full pool.
                for c in LATIN_POOL.iter().step_by(3) {
                    compare(
                        f,
                        &font,
                        &mut t,
                        &format!("{a}{b}{c}"),
                        false,
                        Script::Latin,
                    );
                }
            }
        }
        let mut rng = Lcg(7);
        for _ in 0..1500 {
            let n = 2 + rng.next(10);
            let s: String = (0..n)
                .map(|_| LATIN_POOL[rng.next(LATIN_POOL.len())])
                .collect();
            compare(f, &font, &mut t, &s, false, Script::Latin);
        }
    }
    finish(t);
}

const ARABIC_LETTERS: &str = "ءآأؤإئابةتثجحخدذرزسشصضطظعغـفقكلمنهوىي";
const ARABIC_MARKS: &str = "\u{64b}\u{64c}\u{64d}\u{64e}\u{64f}\u{650}\u{651}\u{652}\u{670}";

#[test]
fn arabic_matches_harfrust_pairs_triples_marks_and_random_runs() {
    let f = fixture(
        "Amiri-Regular",
        include_bytes!("fixtures/amiri/Amiri-Regular.ttf"),
    );
    let backing: Arc<dyn AsRef<[u8]> + Send + Sync> = Arc::new(f.data);
    let font = Font::new(backing, 0).unwrap();
    let letters: Vec<char> = ARABIC_LETTERS.chars().collect();
    let marks: Vec<char> = ARABIC_MARKS.chars().collect();
    let mut t = Tally::default();
    for &a in &letters {
        compare(&f, &font, &mut t, &a.to_string(), true, Script::Arabic);
        for &b in &letters {
            compare(&f, &font, &mut t, &format!("{a}{b}"), true, Script::Arabic);
            compare(
                &f,
                &font,
                &mut t,
                &format!("{a}\u{64e}{b}"),
                true,
                Script::Arabic,
            );
            compare(
                &f,
                &font,
                &mut t,
                &format!("{a}{b}\u{651}\u{64f}"),
                true,
                Script::Arabic,
            );
        }
    }
    // Triples over a representative joining subset (all dual-joining shapes,
    // right-joiners, lam-alef and hamza forms).
    let subset: Vec<char> = "بتجحدرسعفكلمنهويا ةءأـ".chars().collect();
    for &a in &subset {
        for &b in &subset {
            for &c in &subset {
                compare(
                    &f,
                    &font,
                    &mut t,
                    &format!("{a}{b}{c}"),
                    true,
                    Script::Arabic,
                );
            }
        }
    }
    let mut rng = Lcg(11);
    let punct: Vec<char> = " ()،؛؟٠١٢٣ .-".chars().collect();
    for _ in 0..4000 {
        let n = 2 + rng.next(12);
        let mut s = String::new();
        let mut prev_base = false;
        for _ in 0..n {
            match rng.next(10) {
                0..=5 => {
                    s.push(letters[rng.next(letters.len())]);
                    prev_base = true;
                }
                6 | 7 if prev_base => s.push(marks[rng.next(marks.len())]),
                _ => {
                    s.push(punct[rng.next(punct.len())]);
                    prev_base = false;
                }
            }
        }
        compare(&f, &font, &mut t, &s, true, Script::Arabic);
    }
    finish(t);
}

/// Candidate selection: with Abel primary and Lato secondary, the owned
/// shaper must pick the same face as the HarfRust adapter, or fail the same.
#[test]
fn whole_span_fallback_matches_harfrust_adapter() {
    use mikui_text::shaping::opentype::{shape_latin_span, ShapeError};
    let mut system = CompositeTextSystem::new();
    let abel = system
        .register_sfnt_face(
            Arc::from(&include_bytes!("fixtures/abel/Abel-Regular.ttf")[..]),
            0,
        )
        .unwrap();
    let lato = system
        .register_sfnt_face(
            Arc::from(&include_bytes!("fixtures/lato/Lato-Regular.ttf")[..]),
            0,
        )
        .unwrap();
    let mut seen = [0usize; 3];
    for text in [
        "abc",
        "éffi",
        "e\u{301}",
        "q\u{301} fi",
        "ǆ",
        "Ɓ",
        "ạ",
        "a\u{323}",
        "z",
    ] {
        for cands in [&[abel, lato][..], &[lato, abel][..], &[abel][..]] {
            let hb = shape_latin_span(&system, text, 16.0, cands);
            let own = shape_span(&system, text, 16.0, cands, Direction::Ltr, Script::Latin);
            match (hb, own) {
                (Ok(h), Ok(o)) => {
                    assert_eq!(h.clusters()[0].font_id, o.clusters()[0].font_id, "{text}");
                    seen[0] += 1;
                }
                (Err(ShapeError::NoUsableFace), Err(OwnedShapeError::NoUsableFace)) => seen[1] += 1,
                (Err(ShapeError::UnsupportedSource), Err(OwnedShapeError::UnsupportedSource)) => {
                    seen[2] += 1
                }
                (h, o) => panic!("{text:?}: harfrust {:?} owned {:?}", h.is_ok(), o.is_ok()),
            }
        }
    }
    // Both the fallback and the exhaustion paths were exercised.
    assert!(seen[0] > 0 && seen[1] > 0 && seen[2] > 0, "{seen:?}");
}
