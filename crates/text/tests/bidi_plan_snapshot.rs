//! Resolver-independent snapshot of `plan_bidi_text` (HarfRust shaping stays
//! enabled). The snapshot was generated with the previous `unicode-bidi`
//! resolver; the owned-resolver cutover must reproduce it byte for byte, so any
//! later change is attributable to shaping rather than to the resolver swap.
//! Regenerate deliberately with `BLESS_BIDI_SNAPSHOT=1`.
#![cfg(feature = "opentype-shaping")]

use std::fmt::Write as _;
use std::sync::Arc;

use mikui_text::shaping::opentype::bidi::{plan_bidi_text, ParagraphDirection};
use mikui_text::CompositeTextSystem;

const AMIRI: &[u8] = include_bytes!("fixtures/amiri/Amiri-Regular.ttf");

/// (name, text). Wrapped-line cases list each wrapped line separately.
fn corpus() -> Vec<(String, String)> {
    let mixed = "abc \u{0633}\u{0644}\u{0627}\u{0645} 123 def (\u{0633}\u{0644}\u{0627}\u{0645}) z";
    let mut out: Vec<(String, String)> = vec![
        ("latin".into(), "Hello world".into()),
        (
            "arabic".into(),
            "\u{0633}\u{0644}\u{0627}\u{0645} \u{0639}\u{0627}\u{0644}\u{0645}".into(),
        ),
        ("mixed".into(), mixed.into()),
        (
            "digits-rtl".into(),
            "\u{0633}\u{0644}\u{0627}\u{0645} 12.5 \u{0663}\u{0664}".into(),
        ),
        ("brackets".into(), "a [b (\u{0633}\u{0644}) c] d".into()),
        (
            "brackets-rtl-ctx".into(),
            "\u{0633} (abc) \u{0644} [12]".into(),
        ),
        (
            "isolates".into(),
            "a \u{2067}\u{0633}\u{0644}\u{2069} b \u{2066}x\u{0633}\u{2069} c".into(),
        ),
        (
            "fsi".into(),
            "\u{2068}\u{0633}\u{0644} a\u{2069} tail".into(),
        ),
        (
            "embeddings".into(),
            "a \u{202B}b \u{0633}\u{202C} \u{202E}xy\u{202C} c".into(),
        ),
        (
            "marks".into(),
            "abc\u{200F}def\u{200E}\u{0633}\u{0644}".into(),
        ),
        (
            "two-paragraphs".into(),
            "abc \u{0633}\n\u{0633}\u{0644} def".into(),
        ),
        ("trailing-space".into(), "\u{0633}\u{0644}  ".into()),
        ("leading-space".into(), "  abc \u{0633}".into()),
    ];
    // Wrapped lines: break the mixed paragraph at word boundaries.
    for (i, line) in [
        "abc \u{0633}\u{0644}\u{0627}\u{0645} ",
        "123 def ",
        "(\u{0633}\u{0644}\u{0627}\u{0645}) z",
    ]
    .into_iter()
    .enumerate()
    {
        out.push((format!("wrap-line-{i}"), line.into()));
    }
    out
}

fn dump() -> String {
    let mut system = CompositeTextSystem::new();
    let font = system.register_sfnt_face(Arc::from(AMIRI), 0).unwrap();
    let mut out = String::new();
    for (name, text) in corpus() {
        for (dname, dir) in [
            ("auto", ParagraphDirection::Auto),
            ("ltr", ParagraphDirection::Ltr),
            ("rtl", ParagraphDirection::Rtl),
        ] {
            for size in [16.0f32, 31.5] {
                writeln!(out, "## {name} {dname} {size}").unwrap();
                let plan = match plan_bidi_text(&system, &text, size, &[font], dir) {
                    Ok(p) => p,
                    Err(e) => {
                        writeln!(out, "err {e:?}").unwrap();
                        continue;
                    }
                };
                for (pi, p) in plan.paragraphs().iter().enumerate() {
                    writeln!(
                        out,
                        "para {:?} {:?} {:?} order={:?}",
                        p.bytes,
                        p.direction,
                        (),
                        p.visual_order
                    )
                    .unwrap();
                    for r in &p.runs {
                        writeln!(
                            out,
                            "  run {:?} clusters={:?} level={} {:?}",
                            r.bytes, r.clusters, r.level, r.script
                        )
                        .unwrap();
                    }
                    for placed in plan.place_paragraph(pi).unwrap() {
                        let c = &plan.clusters()[placed.logical_index];
                        let adv: f32 = c.glyphs.iter().map(|g| g.advance_px).sum();
                        let ids: Vec<u32> = c.glyphs.iter().map(|g| g.glyph_id).collect();
                        writeln!(
                            out,
                            "  cl {} bytes={:?} {:?} left={:.3} right={:.3} glyphs={:?}",
                            placed.logical_index,
                            c.bytes,
                            c.direction,
                            placed.left_px,
                            placed.left_px + adv,
                            ids
                        )
                        .unwrap();
                    }
                }
            }
        }
    }
    out
}

#[test]
fn plan_output_matches_resolver_independent_snapshot() {
    let path = format!(
        "{}/tests/fixtures/bidi_plan_snapshot.txt",
        env!("CARGO_MANIFEST_DIR")
    );
    let got = dump();
    if std::env::var_os("BLESS_BIDI_SNAPSHOT").is_some() {
        std::fs::write(&path, &got).unwrap();
        return;
    }
    let want = std::fs::read_to_string(&path).expect("snapshot missing; bless it");
    assert!(
        got == want,
        "plan snapshot changed; diff {path} after BLESS_BIDI_SNAPSHOT=1"
    );
}
