//! #534 (follow-up to #532): item 532's original report flagged a ~2px
//! Input run-width delta between the WebGPU canvas pane and shadcn's real
//! DOM reference on the fixed-value "disabled@example.com" field
//! ([`examples/shadcn-parity`]'s `inputs()`), left unexplained. Re-measured
//! here (see `examples/shadcn-parity/measure-input-text.mjs` and
//! `README.md`'s "Input text re-measurement" section), that delta is **not
//! reproducible** against this pane as it ships today — both panes land on
//! an identical ink bounding box in both themes.
//!
//! Chasing a root cause for the *original* report did turn up a real,
//! independently-confirmed gap, pinned by this test: `SfntFace::kerning`
//! (`crate::sfnt`) only ever reads the legacy OpenType `kern` table — there
//! is no `GPOS` pair-positioning support anywhere in this crate. The
//! shipped Lato fixture carries a real `GPOS` table (a browser's own
//! shaper, e.g. HarfBuzz/CoreText, consults it under the default
//! `font-kerning: normal`) but **no `kern` table at all**, so every pair in
//! a Lato run kerns to exactly `0` here regardless of what the font itself
//! says two glyphs should do. **This is real, but it is not the
//! explanation for item 532's reported delta**: measured directly (a real
//! browser's own kerned vs. unkerned `measureText` for this exact string),
//! Lato's own `GPOS` kerning closes "disabled@example.com" up by only
//! 0.22px — two orders of magnitude too small to be a ~2px gap, and small
//! enough to round away entirely once text lands on discrete device
//! pixels.
//!
//! This test doesn't re-derive the missing `GPOS` pairs (that needs a real
//! OpenType `GPOS` parser, a separate feature out of this issue's
//! re-measurement scope) — it pins the one fact a future fix would have to
//! change: every adjacent pair in "disabled@example.com" kerns to `0` under
//! this crate's current decoder, so
//! [`mikui_text::CompositeTextSystem`]'s laid-out run width is exactly the
//! unkerned sum of Lato's own `hmtx` advances for this string.

use std::sync::Arc;

use mikui_text::{CompositeTextSystem, LayoutSpec, SfntFace, TextSystem};

const LATO: &[u8] = include_bytes!("fixtures/lato/Lato-Regular.ttf");
const INPUT_TEXT: &str = "disabled@example.com";

fn face() -> SfntFace {
    SfntFace::parse(Arc::from(LATO.to_vec().into_boxed_slice()), 0).expect("Lato decodes")
}

/// Every adjacent glyph pair in the fixed Input value kerns to `0` — this
/// crate's decoder never consults Lato's real `GPOS` table, and the fixture
/// has no legacy `kern` table for `SfntFace::kerning` to fall back to.
#[test]
fn lato_has_no_kern_table_entries_for_the_disabled_input_value() {
    let face = face();
    let gids: Vec<u16> = INPUT_TEXT
        .chars()
        .map(|ch| {
            face.glyph_index(ch)
                .unwrap_or_else(|| panic!("Lato should map {ch:?}"))
        })
        .collect();
    for pair in gids.windows(2) {
        assert_eq!(
            face.kerning(pair[0], pair[1]),
            0,
            "expected no kern-table entry for Lato glyph pair ({}, {})",
            pair[0],
            pair[1],
        );
    }
}

/// The laid-out run width for "disabled@example.com" equals the plain,
/// unkerned sum of each glyph's own `hmtx` advance — confirming the
/// previous test's consequence end-to-end through `CompositeTextSystem`,
/// not just at the raw `SfntFace::kerning` level. 14px is shadcn's real
/// computed `font-size` for this field at the fixture's desktop (1280px,
/// `md:text-sm`) viewport — see `examples/shadcn-parity/shadcn.html`'s
/// `.parity-input-disabled` class string.
#[test]
fn run_width_is_the_unkerned_advance_sum_at_input_font_size() {
    let mut sys = CompositeTextSystem::new();
    let font_id = sys
        .register_sfnt_face(Arc::from(LATO.to_vec().into_boxed_slice()), 0)
        .expect("Lato registers");
    let face = face();

    const FONT_SIZE_PX: f32 = 14.0;
    let spec = LayoutSpec {
        font_id,
        font_size_px: FONT_SIZE_PX,
        line_height_px: FONT_SIZE_PX * 1.5,
        ..Default::default()
    };
    let runs = sys.layout(INPUT_TEXT, &spec, None);
    assert_eq!(
        runs.len(),
        1,
        "every char of {INPUT_TEXT:?} maps in Lato — one run expected"
    );
    let run = &runs[0];
    assert_eq!(run.glyphs.len(), INPUT_TEXT.chars().count());

    let scale = FONT_SIZE_PX / face.units_per_em() as f32;
    let expected_width: f32 = INPUT_TEXT
        .chars()
        .map(|ch| {
            let gid = face.glyph_index(ch).expect("mapped above");
            face.advance_width(gid) as f32 * scale
        })
        .sum();
    let run_width = run
        .glyphs
        .iter()
        .map(|g| g.x_px + g.x_advance_px)
        .fold(0.0_f32, f32::max);

    assert!(
        (run_width - expected_width).abs() < 0.01,
        "run width {run_width} should equal the unkerned advance sum {expected_width} — a \
         mismatch would mean something *other* than missing GPOS kerning is at play",
    );
}
