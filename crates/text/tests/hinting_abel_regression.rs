//! #261 real-glyph regression: `hint_outline` must keep the baseline and
//! cap-height *consistent across glyphs* at a given size, and must never
//! let an isolated thin stroke collapse — the two defects synthetic unit
//! tests (a single simple contour, or two contours shaped by hand) didn't
//! catch, but sweeping the real Abel-Regular face did.
//!
//! History (see `hinting.rs`'s own module docs for the algorithm this
//! guards): an early version rendering "Checkpoint 2480" at 13px visibly
//! mangled several glyphs (on-curve/off-curve touch bug). Fixed, a second
//! version cascaded every collision upward through the rest of the glyph,
//! so 'B' (9 touched levels packed into ~5.6px at 8px) rendered its cap-
//! height one or two rows taller than 'H'’s — a whole line of hinted HUD
//! text would look uneven rather than crisper. Neither defect reliably
//! reproduces from hand-built synthetic geometry; this sweeps the real
//! font instead.

use std::sync::Arc;

use mikui_text::{GlyphOutline, HintingMode, OutlineBounds, OutlineCommand, SfntFace};

const ABEL: &[u8] = include_bytes!("fixtures/abel/Abel-Regular.ttf");

fn face() -> SfntFace {
    SfntFace::parse(Arc::from(ABEL.to_vec().into_boxed_slice()), 0).expect("Abel decodes")
}

/// Every on-curve point's y in traversal order (off-curve `QuadTo` control
/// points are skipped — never touch candidates, see `hinting.rs`'s module
/// docs). `hint_outline` never adds, removes, or reorders commands, so this
/// sequence lines up index-for-index between an outline and its hinted
/// counterpart.
fn on_curve_ys(outline: &GlyphOutline) -> Vec<f32> {
    outline
        .commands
        .iter()
        .filter_map(|cmd| match *cmd {
            OutlineCommand::MoveTo { y, .. }
            | OutlineCommand::LineTo { y, .. }
            | OutlineCommand::QuadTo { y, .. } => Some(y),
            OutlineCommand::Close => None,
            _ => unreachable!("outline decoder only ever emits the four variants above"),
        })
        .collect()
}

/// Fractional sizes are deliberately interleaved with integer ones, not
/// appended separately — a bug that only shows up at a non-integer size
/// (the `snap_levels` give-up-fallback inversion a 2026-12 review caught at
/// Abel 'e' 11.5px, invisible at every integer size in this same list) must
/// be caught by every test below that sweeps `SIZES_PX`, not just a
/// dedicated fractional-only test that could itself go stale. `8.125` and
/// `8.578125` are a second 2026-12 review's own exact repro sizes for a
/// *separate* failure mode at the same `snap_levels` give-up fallback — not
/// an inversion this time, but a collapse of two genuinely distinct touched
/// levels onto the same row (Lato Regular `'*'`/`'#'`) — caught by the same
/// sweep once punctuation joins the swept glyph set below.
const SIZES_PX: [f32; 22] = [
    8.0, 8.125, 8.3, 8.578125, 9.0, 10.0, 11.0, 11.5, 12.0, 13.0, 13.7, 16.0, 20.0, 20.6, 24.0,
    28.0, 32.0, 40.0, 48.0, 48.2, 64.0, 96.0,
];

/// Every non-[`HintingMode::None`] mode — every one of them must keep the
/// cap-height/baseline and pairwise non-collapse invariants below, not just
/// `Light`: `Normal`/`Full`/`Autohint` build on the same per-glyph pin (see
/// `hinting.rs`'s own `snap_levels`), just with stem pairing (and, for
/// `Full`/`Autohint`, more) layered on top.
const HINTED_MODES: [HintingMode; 4] = [
    HintingMode::Light,
    HintingMode::Normal,
    HintingMode::Full,
    HintingMode::Autohint,
];

/// Every one of these capitals shares Abel-Regular's exact cap-height
/// (1434 font units) and baseline (0 font units) with no overshoot —
/// confirmed once, offline, against every capital letter's own decoded
/// `ink_bounds` (the rounder letters — C/G/O/Q/S/U — all overshoot both
/// ends by design and are deliberately excluded here).
const FLAT_CAPITALS: &str = "HIELFTDBPRNMAVWXYZ";

#[test]
fn hinting_keeps_every_flat_capitals_cap_height_and_baseline_on_the_same_row_as_h() {
    let face = face();
    let units_per_em = face.units_per_em() as f32;
    let zones = face.blue_zones();

    for mode in HINTED_MODES {
        for &size_px in &SIZES_PX {
            let scale = size_px / units_per_em;
            let h_outline = face
                .glyph_outline(face.glyph_index('H').expect("Abel has H"))
                .expect("H decodes");
            let h_hinted =
                mikui_text::hint_outline_with_zones(&h_outline, scale, mode, Some(zones));
            let h_ys = on_curve_ys(&h_hinted);
            let h_top = h_ys.iter().cloned().fold(f32::MIN, f32::max);
            let h_bottom = h_ys.iter().cloned().fold(f32::MAX, f32::min);

            for ch in FLAT_CAPITALS.chars() {
                let glyph_id = face
                    .glyph_index(ch)
                    .unwrap_or_else(|| panic!("Abel must map {ch:?}"));
                let outline = face
                    .glyph_outline(glyph_id)
                    .unwrap_or_else(|e| panic!("{ch:?} must decode: {e}"));
                let hinted =
                    mikui_text::hint_outline_with_zones(&outline, scale, mode, Some(zones));
                let ys = on_curve_ys(&hinted);
                let top = ys.iter().cloned().fold(f32::MIN, f32::max);
                let bottom = ys.iter().cloned().fold(f32::MAX, f32::min);

                assert!(
                    (top - h_top).abs() < 1e-3,
                    "{mode:?} {ch:?} at {size_px}px: cap-height hinted to {top}, \
                     but 'H'’s own cap-height hinted to {h_top} — a line of \
                     hinted text must put every flat capital's top on the \
                     same row"
                );
                assert!(
                    (bottom - h_bottom).abs() < 1e-3,
                    "{mode:?} {ch:?} at {size_px}px: baseline hinted to {bottom}, \
                     but 'H'’s own baseline hinted to {h_bottom}"
                );
            }
        }
    }
}

/// Two touched heights within this many **device pixels** of each other
/// (measured between their original, unsnapped positions) are the same
/// visual feature under `hinting.rs`'s own `MERGE_DISTANCE_PX` contract —
/// mirrors that constant's value exactly (re-derived here, not imported,
/// so this stays an independent check of the contract, not a tautological
/// call into the function under test).
const MERGE_DISTANCE_PX: f32 = 0.3;

/// Every on-curve point's y, in traversal order, alongside whether
/// `hinting.rs`'s own `touched_on_curve` would touch it — mirrors
/// [`touched_ys`] but keeps each point's position (so a pairwise check can
/// read the *same* point back out of a hinted outline — `hint_outline`
/// never adds, removes, or reorders commands, so position is stable across
/// the hint) instead of only the flat, order-losing list of touched values.
fn on_curve_ys_with_touched(outline: &GlyphOutline) -> Vec<(f32, bool)> {
    // `(y, x, touched)` — `x` rides along only so the closing-repeat check
    // below can compare a full point, not just this axis's coordinate;
    // dropped before returning.
    let mut points: Vec<(f32, f32, bool)> = Vec::new();
    let mut contour_start = 0usize;
    let flush = |points: &mut Vec<(f32, f32, bool)>, contour_start: usize| {
        let total = points.len() - contour_start;
        if total == 0 {
            return;
        }
        // Mirrors `hinting.rs`'s own `touched_on_curve`: a decoded contour's
        // trailing on-curve point(s) can be an exact repeat of its own
        // start (`emit_contour` closes a contour by re-emitting the
        // start's own coordinates as one last on-curve point before
        // `Close`) — drop every trailing repeat before computing cyclic
        // neighbours, then give each dropped repeat the same touched
        // status as the start. A repeat must match the start on *both*
        // axes — matching only this function's own axis isn't enough to
        // tell a genuine repeat from two unrelated points that happen to
        // share one coordinate.
        let (first_y, first_x, _) = points[contour_start];
        let mut n = total;
        while n > 1 {
            let (y, x, _) = points[contour_start + n - 1];
            if y != first_y || x != first_x {
                break;
            }
            n -= 1;
        }
        if n == 1 {
            points[contour_start].2 = true;
        } else {
            let ys: Vec<f32> = points[contour_start..contour_start + n]
                .iter()
                .map(|&(y, _, _)| y)
                .collect();
            for i in 0..n {
                let prev = ys[(i + n - 1) % n];
                let next = ys[(i + 1) % n];
                let y = ys[i];
                points[contour_start + i].2 = (y >= prev && y >= next) || (y <= prev && y <= next);
            }
        }
        for i in n..total {
            points[contour_start + i].2 = points[contour_start].2;
        }
    };
    for cmd in &outline.commands {
        match *cmd {
            OutlineCommand::MoveTo { x, y } => {
                flush(&mut points, contour_start);
                contour_start = points.len();
                points.push((y, x, false));
            }
            OutlineCommand::LineTo { x, y } | OutlineCommand::QuadTo { x, y, .. } => {
                points.push((y, x, false));
            }
            OutlineCommand::Close => {}
            _ => unreachable!("outline decoder only ever emits the four variants above"),
        }
    }
    flush(&mut points, contour_start);
    points
        .into_iter()
        .map(|(y, _, touched)| (y, touched))
        .collect()
}

/// For every pair of touched points more than [`MERGE_DISTANCE_PX`] apart in
/// their *original* positions (independent features, not an overshoot/same-
/// feature merge), hinting must (a) never invert their order and (b) never
/// collapse their gap to (near) zero. This is the exact invariant an
/// earlier version of `snap_levels` violated two different ways: letting
/// collisions cascade onto every later level (fixed by pinning the
/// lowest/highest height and resolving the rest locally — see
/// [`light_hinting_keeps_every_flat_capitals_cap_height_and_baseline_on_the_same_row_as_h`]
/// above), and letting a resolved height's own collision-avoidance move
/// sail straight past an already-gave-up (unsnapped) neighbour, inverting
/// it (fixed by comparing against that neighbour's *effective*, not just
/// resolved, position). A test that only checks the glyph's own lowest and
/// highest touched height (pinned by construction, so trivially never
/// collapse under *any* implementation) would not have caught either bug —
/// this checks every pair instead.
#[test]
fn hinting_never_collapses_or_inverts_two_touched_heights() {
    let face = face();
    let units_per_em = face.units_per_em() as f32;
    let zones = face.blue_zones();

    for mode in HINTED_MODES {
        for ch in ('A'..='Z')
            .chain('a'..='z')
            .chain('0'..='9')
            .chain(['*', '#'])
        {
            let Some(glyph_id) = face.glyph_index(ch) else {
                continue;
            };
            let outline = face
                .glyph_outline(glyph_id)
                .unwrap_or_else(|e| panic!("{ch:?} must decode: {e}"));
            let original = on_curve_ys_with_touched(&outline);
            let touched_indices: Vec<usize> = original
                .iter()
                .enumerate()
                .filter(|&(_, &(_, touched))| touched)
                .map(|(i, _)| i)
                .collect();

            for &size_px in &SIZES_PX {
                let scale = size_px / units_per_em;
                let hinted =
                    mikui_text::hint_outline_with_zones(&outline, scale, mode, Some(zones));
                let hinted_ys = on_curve_ys(&hinted);
                assert_eq!(
                    original.len(),
                    hinted_ys.len(),
                    "{mode:?} {ch:?} at {size_px}px: hinting must not add/remove/reorder \
                     on-curve points"
                );

                for (a, &i) in touched_indices.iter().enumerate() {
                    for &j in &touched_indices[a + 1..] {
                        let (orig_i, _) = original[i];
                        let (orig_j, _) = original[j];
                        let orig_gap_px = (orig_i - orig_j) * scale;
                        if orig_gap_px.abs() <= MERGE_DISTANCE_PX {
                            continue;
                        }
                        let hinted_gap_px = (hinted_ys[i] - hinted_ys[j]) * scale;
                        assert!(
                            orig_gap_px.signum() == hinted_gap_px.signum(),
                            "{mode:?} {ch:?} at {size_px}px: touched heights {orig_i}/{orig_j} \
                             (original gap {orig_gap_px}px) inverted order post-hint \
                             (hinted gap {hinted_gap_px}px)"
                        );
                        assert!(
                            hinted_gap_px.abs() > 0.1,
                            "{mode:?} {ch:?} at {size_px}px: touched heights {orig_i}/{orig_j} \
                             (original gap {orig_gap_px}px, above MERGE_DISTANCE_PX) \
                             collapsed to {hinted_gap_px}px apart post-hint"
                        );
                    }
                }
            }
        }
    }
}

/// `Normal`/`Full`/`Autohint` pair touched edges into stems and snap each
/// pair's width as a whole number of device pixels, instead of letting
/// `Light`'s independent per-point rounding leave the gap wherever it
/// happens to land. These four (glyph, size, stem) fixtures were found by
/// sweeping Abel-Regular's capitals across a size range and diffing
/// `Light` against `Normal`'s output (see `hinting.rs`'s own
/// `snap_stems_and_edges` docs for the algorithm): at `H` 20px, `Light`
/// independently rounds the crossbar's two edges two whole rows apart — a
/// visibly thicker crossbar than the ~1.2px-wide stroke it actually is —
/// while `Normal` preserves it as the single, correctly-rounded row;
/// `F`/`E`/`Z` 24px show the same defect on their own top-bar-to-cap-height
/// stem instead. This is the real test for item 2 of #261's follow-up
/// scope: proving `Normal` differs from `Light` by actually preserving a
/// stem's width, not merely by producing *some* different number.
#[test]
fn normal_mode_preserves_stem_width_where_light_independently_rounds_it_wrong() {
    let face = face();
    let units_per_em = face.units_per_em() as f32;

    // `B`'s own 8px/9px fixtures (the two cases the #261 follow-up scope
    // named directly) no longer belong here: a later review found that
    // every one of `B`'s three contours closes by re-emitting its own
    // start point's coordinates as a trailing on-curve repeat, and each
    // repeat spuriously touched its contour's start (352, 465, and 1081 —
    // fixed in `touched_on_curve`, see its own doc comment). Those three
    // spurious levels happened to be exactly what crowded `B`'s 8px/9px
    // axes enough to make `Light`'s independent rounding fail — so,
    // post-fix, `Light` now resolves both fixtures correctly on its own
    // and neither demonstrates `Normal`'s benefit any more (`B`'s 8px/9px
    // cases are still checked below, just without that no-longer-true
    // claim). `e`'s 9px and `9`'s 7.9px fixtures replace them here:
    // genuine 96/123 font-unit stems where `Light` still gives up on one
    // touched height (leaving it at its raw, un-snapped position) rather
    // than risk a collision, while `Normal`'s stem pairing resolves both
    // ends to the same preserved width.
    let cases: [(char, f32, f32, f32); 6] = [
        ('H', 20.0, 655.0, 778.0),
        ('F', 24.0, 1311.0, 1434.0),
        ('E', 24.0, 1311.0, 1434.0),
        ('Z', 24.0, 1311.0, 1434.0),
        ('e', 9.0, 502.0, 598.0),
        ('9', 7.9, 569.0, 692.0),
    ];

    for (ch, size_px, bottom_y, top_y) in cases {
        let scale = size_px / units_per_em;
        let glyph_id = face
            .glyph_index(ch)
            .unwrap_or_else(|| panic!("Abel must map {ch:?}"));
        let outline = face
            .glyph_outline(glyph_id)
            .unwrap_or_else(|e| panic!("{ch:?} must decode: {e}"));
        let true_width_px = (top_y - bottom_y) * scale;
        let expected_width_px = true_width_px.round().max(1.0);

        let light = mikui_text::hint_outline(&outline, scale, HintingMode::Light);
        let normal = mikui_text::hint_outline(&outline, scale, HintingMode::Normal);
        let light_ys = on_curve_ys(&light);
        let normal_ys = on_curve_ys(&normal);
        assert_ne!(
            light_ys, normal_ys,
            "{ch:?} at {size_px}px: expected Normal's stem pairing to differ from \
             Light's independent rounding for this fixture"
        );

        let original_ys = on_curve_ys(&outline);
        let bottom_idx = original_ys
            .iter()
            .position(|&y| (y - bottom_y).abs() < 1e-3)
            .unwrap_or_else(|| panic!("{ch:?}: expected {bottom_y} among its own on-curve points"));
        let top_idx = original_ys
            .iter()
            .position(|&y| (y - top_y).abs() < 1e-3)
            .unwrap_or_else(|| panic!("{ch:?}: expected {top_y} among its own on-curve points"));

        // This fixture's own stem specifically must be the thing that
        // differs — not just *some* other point elsewhere in the glyph —
        // so `Light`'s own gap for this exact pair must itself fail to
        // match the preserved width.
        let light_gap_px = (light_ys[top_idx] - light_ys[bottom_idx]).abs() * scale;
        assert!(
            (light_gap_px - expected_width_px).abs() > 1e-3,
            "{ch:?} at {size_px}px: expected Light's own gap for this stem \
             ({light_gap_px}px) to differ from the preserved width \
             ({expected_width_px}px) — this fixture doesn't test what it claims to"
        );

        let normal_gap_px = (normal_ys[top_idx] - normal_ys[bottom_idx]).abs() * scale;
        assert!(
            (normal_gap_px - expected_width_px).abs() < 1e-3,
            "{ch:?} at {size_px}px: Normal's stem gap is {normal_gap_px}px, expected \
             exactly {expected_width_px}px (max(1, round({true_width_px})))"
        );
    }

    // `B`'s own 8px (0, 123) and 9px (1311, 1434) fixtures — the two
    // cases the #261 follow-up scope named directly — no longer belong in
    // the loop above (see its own comment for why), but `Normal` must
    // still preserve their stem width even though `Light` now does too.
    for (size_px, bottom_y, top_y) in [(8.0_f32, 0.0, 123.0), (9.0, 1311.0, 1434.0)] {
        let scale = size_px / units_per_em;
        let glyph_id = face.glyph_index('B').expect("Abel must map 'B'");
        let outline = face.glyph_outline(glyph_id).expect("'B' must decode");
        let true_width_px = (top_y - bottom_y) * scale;
        let expected_width_px = true_width_px.round().max(1.0);

        let normal = mikui_text::hint_outline(&outline, scale, HintingMode::Normal);
        let normal_ys = on_curve_ys(&normal);
        let original_ys = on_curve_ys(&outline);
        let bottom_idx = original_ys
            .iter()
            .position(|&y| (y - bottom_y).abs() < 1e-3)
            .unwrap_or_else(|| panic!("'B': expected {bottom_y} among its own on-curve points"));
        let top_idx = original_ys
            .iter()
            .position(|&y| (y - top_y).abs() < 1e-3)
            .unwrap_or_else(|| panic!("'B': expected {top_y} among its own on-curve points"));

        let normal_gap_px = (normal_ys[top_idx] - normal_ys[bottom_idx]).abs() * scale;
        assert!(
            (normal_gap_px - expected_width_px).abs() < 1e-3,
            "'B' at {size_px}px: Normal's stem gap is {normal_gap_px}px, expected \
             exactly {expected_width_px}px (max(1, round({true_width_px})))"
        );
    }
}

// ---- `Autohint` — #261 follow-up scope item 3: blue zones -------------

fn hinted_top(
    face: &SfntFace,
    ch: char,
    scale: f32,
    mode: HintingMode,
    zones: &mikui_text::BlueZones,
) -> f32 {
    let glyph_id = face
        .glyph_index(ch)
        .unwrap_or_else(|| panic!("Abel must map {ch:?}"));
    let outline = face
        .glyph_outline(glyph_id)
        .unwrap_or_else(|e| panic!("{ch:?} must decode: {e}"));
    let hinted = mikui_text::hint_outline_with_zones(&outline, scale, mode, Some(zones));
    on_curve_ys(&hinted)
        .iter()
        .cloned()
        .fold(f32::MIN, f32::max)
        * scale
}

/// `x`/`z` share Abel-Regular's own flat x-height, with no overshoot;
/// `o`/`e` share its own x-height *overshoot* reference instead — the
/// lowercase mirror of `FLAT_CAPITALS`/the cap-height overshoot pair
/// (`O`/`C`) above, confirmed the same way, offline, against each
/// glyph's own decoded `ink_bounds`. Both families' own overshoot (the
/// x-height pair's and the cap-height pair's) are the same 20 font units
/// in this real face — confirmed once, offline, against `compute_blue_
/// zones`'s own computed `BlueZones` for it.
const FLAT_XHEIGHT: [char; 2] = ['x', 'z'];
const OVERSHOOT_XHEIGHT: [char; 2] = ['o', 'e'];
const OVERSHOOT_CAPS: [char; 2] = ['O', 'C'];
const OVERSHOOT_FONT_UNITS: f32 = 20.0;

/// `apply_blue_zones`'s own stem-aware move (see `hinting.rs`) makes this
/// an *exact* claim, not just a loose bound: every overshoot glyph's own
/// top lands exactly `round(OVERSHOOT_FONT_UNITS · scale)` device pixels
/// above its flat family's own top, at every size — real cross-glyph
/// consistency, the actual claim item 3 makes, as opposed to each glyph
/// independently rounding its own, individually-slightly-different true
/// height the way `Normal` does. Covers both families blue zones define
/// for this face: x-height (`x`/`z` flat, `o`/`e` overshoot) and cap-height
/// (`H`/flat capitals flat, `O`/`C` overshoot).
#[test]
fn autohint_keeps_every_overshoot_family_an_exact_zone_distance_from_its_flat_family() {
    let face = face();
    let units_per_em = face.units_per_em() as f32;
    let zones = face.blue_zones();

    for &size_px in &SIZES_PX {
        let scale = size_px / units_per_em;
        let expected_gap_px = (OVERSHOOT_FONT_UNITS * scale).round();

        for (flat_family, overshoot_family) in [
            (FLAT_XHEIGHT, OVERSHOOT_XHEIGHT),
            (['H', 'H'], OVERSHOOT_CAPS),
        ] {
            let flat: Vec<f32> = flat_family
                .iter()
                .map(|&ch| hinted_top(&face, ch, scale, HintingMode::Autohint, zones))
                .collect();
            let overshoot: Vec<f32> = overshoot_family
                .iter()
                .map(|&ch| hinted_top(&face, ch, scale, HintingMode::Autohint, zones))
                .collect();
            for &f in &flat[1..] {
                assert!(
                    (f - flat[0]).abs() < 1e-3,
                    "Autohint: {flat_family:?} disagree at {size_px}px ({flat:?})"
                );
            }
            for &o in &overshoot[1..] {
                assert!(
                    (o - overshoot[0]).abs() < 1e-3,
                    "Autohint: {overshoot_family:?} disagree at {size_px}px ({overshoot:?})"
                );
            }
            assert!(
                (overshoot[0] - flat[0] - expected_gap_px).abs() < 1e-3,
                "Autohint: {overshoot_family:?}'s own top ({0}px) must be exactly \
                 {expected_gap_px}px above {flat_family:?}'s own top ({1}px) at {size_px}px",
                overshoot[0],
                flat[0]
            );
        }
    }
}

/// The concrete case blue zones exist to fix: at 73.3px specifically,
/// `Normal`'s own independent, per-glyph rounding happens to collapse
/// `'o'`'s true (small but real) overshoot above `'x'`'s x-height onto
/// the exact same row — losing the feature entirely, the opposite of
/// crisper — while `Autohint`'s font-wide zone restores the real,
/// whole-device-pixel overshoot. Found by sweeping every size between 8px
/// and 128px and diffing `Normal` against `Autohint`'s own output for this
/// pair (see `hinting.rs`'s own `apply_blue_zones` docs for the mechanism).
#[test]
fn autohint_restores_an_overshoot_normal_independently_collapses() {
    let face = face();
    let units_per_em = face.units_per_em() as f32;
    let zones = face.blue_zones();
    let size_px = 73.3_f32;
    let scale = size_px / units_per_em;

    let x_normal = hinted_top(&face, 'x', scale, HintingMode::Normal, zones);
    let o_normal = hinted_top(&face, 'o', scale, HintingMode::Normal, zones);
    let x_autohint = hinted_top(&face, 'x', scale, HintingMode::Autohint, zones);
    let o_autohint = hinted_top(&face, 'o', scale, HintingMode::Autohint, zones);

    assert!(
        (o_normal - x_normal).abs() < 1e-3,
        "fixture no longer demonstrates what it claims: expected Normal's own \
         independent rounding to collapse 'o'’s true overshoot onto 'x'’s row \
         at {size_px}px (o={o_normal}px, x={x_normal}px)"
    );
    assert!(
        (o_autohint - x_autohint - 1.0).abs() < 1e-3,
        "Autohint must restore 'o'’s real overshoot one whole device pixel above \
         'x'’s row at {size_px}px (o={o_autohint}px, x={x_autohint}px)"
    );
}

// ---- `Full` — #261 follow-up scope item 1: x-axis grid-fitting --------

/// Every on-curve point's x, in traversal order — the x-axis mirror of
/// [`on_curve_ys`]. `Full`'s x-axis pass never adds, removes, or reorders
/// commands (see `hinting.rs`'s own `hint_x_axis`/`swap_xy`), so this lines
/// up index-for-index the same way [`on_curve_ys`] does.
fn on_curve_xs(outline: &GlyphOutline) -> Vec<f32> {
    outline
        .commands
        .iter()
        .filter_map(|cmd| match *cmd {
            OutlineCommand::MoveTo { x, .. }
            | OutlineCommand::LineTo { x, .. }
            | OutlineCommand::QuadTo { x, .. } => Some(x),
            OutlineCommand::Close => None,
            _ => unreachable!("outline decoder only ever emits the four variants above"),
        })
        .collect()
}

/// Every on-curve point's x, alongside whether it is a local x extremum
/// relative to its contour's nearest on-curve neighbours — the x-axis
/// mirror of [`on_curve_ys_with_touched`].
fn on_curve_xs_with_touched(outline: &GlyphOutline) -> Vec<(f32, bool)> {
    // `(x, y, touched)` — `y` rides along only so the closing-repeat check
    // below can compare a full point, not just this axis's coordinate;
    // dropped before returning.
    let mut points: Vec<(f32, f32, bool)> = Vec::new();
    let mut contour_start = 0usize;
    let flush = |points: &mut Vec<(f32, f32, bool)>, contour_start: usize| {
        let total = points.len() - contour_start;
        if total == 0 {
            return;
        }
        // Mirrors `hinting.rs`'s own `touched_on_curve` — see the y-axis
        // [`on_curve_ys_with_touched`] above for why the trailing repeat
        // of the contour's own start (matched on *both* axes) must be
        // dropped before computing cyclic neighbours.
        let (first_x, first_y, _) = points[contour_start];
        let mut n = total;
        while n > 1 {
            let (x, y, _) = points[contour_start + n - 1];
            if x != first_x || y != first_y {
                break;
            }
            n -= 1;
        }
        if n == 1 {
            points[contour_start].2 = true;
        } else {
            let xs: Vec<f32> = points[contour_start..contour_start + n]
                .iter()
                .map(|&(x, _, _)| x)
                .collect();
            for i in 0..n {
                let prev = xs[(i + n - 1) % n];
                let next = xs[(i + 1) % n];
                let x = xs[i];
                points[contour_start + i].2 = (x >= prev && x >= next) || (x <= prev && x <= next);
            }
        }
        for i in n..total {
            points[contour_start + i].2 = points[contour_start].2;
        }
    };
    for cmd in &outline.commands {
        match *cmd {
            OutlineCommand::MoveTo { x, y } => {
                flush(&mut points, contour_start);
                contour_start = points.len();
                points.push((x, y, false));
            }
            OutlineCommand::LineTo { x, y } | OutlineCommand::QuadTo { x, y, .. } => {
                points.push((x, y, false));
            }
            OutlineCommand::Close => {}
            _ => unreachable!("outline decoder only ever emits the four variants above"),
        }
    }
    flush(&mut points, contour_start);
    let points: Vec<(f32, bool)> = points
        .into_iter()
        .map(|(x, _, touched)| (x, touched))
        .collect();
    points
}

/// The x-axis mirror of [`hinting_never_collapses_or_inverts_two_touched_heights`]:
/// `Full`'s own x-axis pass ([`hinting.rs`]'s `hint_x_axis`) must hold the
/// exact same collapse/inversion contract in x that every mode already
/// holds in y — it reuses the identical validated pipeline via a
/// transpose, but that reuse is exactly what this test actually checks,
/// rather than assumes.
#[test]
fn full_mode_never_collapses_or_inverts_two_touched_x_extrema() {
    let face = face();
    let units_per_em = face.units_per_em() as f32;

    for ch in ('A'..='Z')
        .chain('a'..='z')
        .chain('0'..='9')
        .chain(['*', '#'])
    {
        let Some(glyph_id) = face.glyph_index(ch) else {
            continue;
        };
        let outline = face
            .glyph_outline(glyph_id)
            .unwrap_or_else(|e| panic!("{ch:?} must decode: {e}"));
        let original = on_curve_xs_with_touched(&outline);
        let touched_indices: Vec<usize> = original
            .iter()
            .enumerate()
            .filter(|&(_, &(_, touched))| touched)
            .map(|(i, _)| i)
            .collect();

        for &size_px in &SIZES_PX {
            let scale = size_px / units_per_em;
            let hinted = mikui_text::hint_outline(&outline, scale, HintingMode::Full);
            let hinted_xs = on_curve_xs(&hinted);
            assert_eq!(
                original.len(),
                hinted_xs.len(),
                "Full {ch:?} at {size_px}px: hinting must not add/remove/reorder \
                 on-curve points"
            );

            for (a, &i) in touched_indices.iter().enumerate() {
                for &j in &touched_indices[a + 1..] {
                    let (orig_i, _) = original[i];
                    let (orig_j, _) = original[j];
                    let orig_gap_px = (orig_i - orig_j) * scale;
                    if orig_gap_px.abs() <= MERGE_DISTANCE_PX {
                        continue;
                    }
                    let hinted_gap_px = (hinted_xs[i] - hinted_xs[j]) * scale;
                    assert!(
                        orig_gap_px.signum() == hinted_gap_px.signum(),
                        "Full {ch:?} at {size_px}px: touched x-extrema {orig_i}/{orig_j} \
                         (original gap {orig_gap_px}px) inverted order post-hint \
                         (hinted gap {hinted_gap_px}px)"
                    );
                    assert!(
                        hinted_gap_px.abs() > 0.1,
                        "Full {ch:?} at {size_px}px: touched x-extrema {orig_i}/{orig_j} \
                         (original gap {orig_gap_px}px, above MERGE_DISTANCE_PX) \
                         collapsed to {hinted_gap_px}px apart post-hint"
                    );
                }
            }
        }
    }
}

// ---- #261 follow-up scope item 1: every mode pair is distinct ---------

/// Every one of the 10 distinct pairs among `{None, Light, Normal, Full,
/// Autohint}` must produce a measurably different hinted outline for at
/// least one real fixture — the actual acceptance test for item 1, not
/// just "some non-`None` mode differs from `None`" (already covered many
/// times over above). `'s'` at 48.2px was found by sweeping every capital
/// and lowercase letter across a fine-grained size range and keeping the
/// first fixture where all 10 pairs happened to differ simultaneously
/// (compared by magnitude, not bit-for-bit — a `0.0`/`-0.0` signed-zero
/// mismatch alone doesn't count as "measurably different"): `None` vs.
/// every hinted mode (grid-fitting at all), `Light` vs. `Normal`/`Full`/
/// `Autohint` (stem pairing), `Normal` vs. `Full` (`Full`'s own x-axis
/// pass), and `Normal`/`Full` vs. `Autohint` (blue zones).
#[test]
fn every_hinting_mode_pair_produces_a_measurably_different_outline() {
    let face = face();
    let units_per_em = face.units_per_em() as f32;
    let zones = face.blue_zones();
    let size_px = 48.2_f32;
    let scale = size_px / units_per_em;
    let glyph_id = face.glyph_index('s').expect("Abel has s");
    let outline = face.glyph_outline(glyph_id).expect("s decodes");

    let modes = [
        ("None", HintingMode::None),
        ("Light", HintingMode::Light),
        ("Normal", HintingMode::Normal),
        ("Full", HintingMode::Full),
        ("Autohint", HintingMode::Autohint),
    ];
    let outputs: Vec<(&str, Vec<f32>)> = modes
        .iter()
        .map(|&(name, mode)| {
            let hinted = mikui_text::hint_outline_with_zones(&outline, scale, mode, Some(zones));
            let mut combined = on_curve_ys(&hinted);
            combined.extend(on_curve_xs(&hinted));
            (name, combined)
        })
        .collect();

    for i in 0..outputs.len() {
        for j in i + 1..outputs.len() {
            let measurably_different = outputs[i]
                .1
                .iter()
                .zip(outputs[j].1.iter())
                .any(|(a, b)| (a - b).abs() > 1e-4);
            assert!(
                measurably_different,
                "{:?} and {:?} must produce measurably different hinted output for \
                 's' at {size_px}px — #261 follow-up scope item 1",
                outputs[i].0, outputs[j].0
            );
        }
    }
}

/// A fourth review's own repro: `'0'`'s inner bowl has two symmetric
/// points — left and right, both at the same original height — and
/// `'0'`'s own glyf contours each close by re-emitting their start
/// point's coordinates as one last on-curve point before `Close` (see
/// `hinting.rs`'s own `touched_on_curve` doc comment). Treated as a
/// second, genuinely distinct cyclic neighbour instead of a repeat of the
/// start, that closing point could corrupt which of its contour's real
/// points registered as a touched extremum, so the left and right bowl
/// points — nominally the exact same height — resolved to two different
/// snapped rows instead of staying tied.
#[test]
fn hinting_keeps_a_symmetric_inner_bowl_pair_tied() {
    let face = face();
    let units_per_em = face.units_per_em() as f32;
    let size_px = 16.0_f32;
    let scale = size_px / units_per_em;
    let glyph_id = face.glyph_index('0').expect("Abel has '0'");
    let outline = face.glyph_outline(glyph_id).expect("'0' decodes");

    let original_xs = on_curve_xs(&outline);
    let original_ys = on_curve_ys(&outline);
    // '0' has outer-contour points at the same height too (the 'O' shape's
    // own left/right top), plus the inner bowl's own closing-duplicate
    // repeat of its start (see this test's own doc comment) — narrow down
    // to the inner bowl's left (x=272) and right (x=780) points
    // specifically, by their first (non-duplicate) occurrence.
    let bowl_indices: Vec<usize> = [272.0_f32, 780.0_f32]
        .iter()
        .map(|&bowl_x| {
            original_xs
                .iter()
                .zip(original_ys.iter())
                .position(|(&x, &y)| x == bowl_x && (y - 1102.0).abs() < 1e-3)
                .unwrap_or_else(|| {
                    panic!("expected an on-curve point at (x={bowl_x}, y=1102) in Abel's '0'")
                })
        })
        .collect();

    // The right bowl point's own contour closes by re-emitting it as a
    // trailing on-curve repeat before `Close` — find that repeat (the
    // next x=780/y=1102 point after the one already found above) to
    // confirm the fix's other half: closure is preserved, so the repeat
    // must still land exactly where the point it repeats does.
    let right_repeat_idx = original_xs
        .iter()
        .zip(original_ys.iter())
        .enumerate()
        .skip(bowl_indices[1] + 1)
        .find(|&(_, (&x, &y))| x == 780.0 && (y - 1102.0).abs() < 1e-3)
        .map(|(i, _)| i)
        .expect("expected '0's inner bowl to close with a repeat of its own start");

    let hinted = mikui_text::hint_outline(&outline, scale, HintingMode::Normal);
    let hinted_ys = on_curve_ys(&hinted);
    let (left, right) = (hinted_ys[bowl_indices[0]], hinted_ys[bowl_indices[1]]);
    assert!(
        (left - right).abs() < 1e-3,
        "'0' at {size_px}px, Normal: inner bowl's symmetric points (originally \
         both at y=1102) hinted to {left} and {right} — a {}px asymmetry that \
         shouldn't exist",
        (left - right).abs() * scale
    );
    assert_eq!(
        hinted_ys[right_repeat_idx], right,
        "'0' at {size_px}px, Normal: the inner bowl's closing repeat of its \
         own start must stay tied to the point it repeats"
    );
}

/// A fifth review's own repro: a contour's trailing repeat of its own
/// start corrupts not just extrema detection (`hinting_keeps_a_symmetric_inner_bowl_pair_tied`
/// above) but `edges_of_contour`'s own edge-direction `dx` too — two
/// copies of the same point produce a `dx` of exactly zero, losing that
/// edge's ink-side classification and, with it, its stem pairing.
/// Abel-Regular's `'*'` at 10px, `Normal`, is the reviewer's own repro: the
/// center point (where four of the star's own points meet) pairs with the
/// top spike's own tip into a stem whose true width (2.251px) should round
/// to 2px, but — with the center point's own edge unclassifiable — came
/// out 3px instead.
///
/// Builds, for every glyph with at least one contour-closing repeat, a
/// geometrically-equivalent copy of its outline with every one of those
/// repeats removed outright (relying on the implicit wrap-around to close
/// instead of a literal repeated point — never a closing `QuadTo`, which
/// carries a real control point and would change the curve if dropped),
/// then asserts hinting the two produces identical commands, command for
/// command, across the full swept character/size/mode space — the fix
/// must be provably invariant to whether the redundant point is even
/// there, not just correct for this one specific repro.
#[test]
fn hinting_is_unaffected_by_a_contour_s_own_closing_repeat() {
    let face = face();
    let units_per_em = face.units_per_em() as f32;
    let zones = face.blue_zones();
    let mut exercised_the_anchor_case = false;

    for mode in HINTED_MODES {
        for ch in ('A'..='Z')
            .chain('a'..='z')
            .chain('0'..='9')
            .chain(['*', '#'])
        {
            let Some(glyph_id) = face.glyph_index(ch) else {
                continue;
            };
            let outline = face
                .glyph_outline(glyph_id)
                .unwrap_or_else(|e| panic!("{ch:?} must decode: {e}"));
            let (deduped, kept_indices) = drop_closing_repeats_from_outline(&outline);
            if kept_indices.len() == outline.commands.len() {
                continue; // no closing repeat in this glyph at all
            }

            for &size_px in &SIZES_PX {
                let scale = size_px / units_per_em;
                let hinted =
                    mikui_text::hint_outline_with_zones(&outline, scale, mode, Some(zones));
                let hinted_deduped =
                    mikui_text::hint_outline_with_zones(&deduped, scale, mode, Some(zones));
                if ch == '*' && size_px == 10.0 && mode == HintingMode::Normal {
                    exercised_the_anchor_case = true;
                }
                for (deduped_idx, &orig_idx) in kept_indices.iter().enumerate() {
                    assert_eq!(
                        hinted.commands[orig_idx], hinted_deduped.commands[deduped_idx],
                        "{mode:?} {ch:?} at {size_px}px: hinting with vs. without a \
                         contour's own closing repeat must produce identical results \
                         (original command index {orig_idx})"
                    );
                }
            }
        }
    }
    assert!(
        exercised_the_anchor_case,
        "expected '*' at 10px, Normal (the reviewer's own named repro) to be part \
         of this sweep"
    );
}

/// Build a geometrically-equivalent copy of `outline` with every contour's
/// own trailing repeat(s) of its start removed (see `drop_closing_repeats`'s
/// doc comment in `hinting.rs` for why a decoded contour can have one —
/// never a closing `QuadTo`, which carries a real control point and would
/// change the curve if dropped). Returns the deduped outline plus, for
/// each kept command, its original command index — so a caller can
/// compare hinted commands index-for-index without matching by coordinate,
/// which can collide with an unrelated point elsewhere in the glyph.
fn drop_closing_repeats_from_outline(outline: &GlyphOutline) -> (GlyphOutline, Vec<usize>) {
    // `kept` stays strictly parallel to the eventual command list: one
    // `(orig_idx, cmd)` entry per command actually kept, `Close` included,
    // so `kept[i].0` always names which original command index produced
    // the deduped outline's own command at position `i`.
    let mut kept: Vec<(usize, OutlineCommand)> = Vec::new();
    let mut contour_start: Option<(f32, f32)> = None;
    let mut contour: Vec<(usize, OutlineCommand)> = Vec::new();
    for (idx, &cmd) in outline.commands.iter().enumerate() {
        match cmd {
            OutlineCommand::MoveTo { x, y } => {
                contour_start = Some((x, y));
                contour.clear();
                contour.push((idx, cmd));
            }
            OutlineCommand::LineTo { .. } | OutlineCommand::QuadTo { .. } => {
                contour.push((idx, cmd));
            }
            OutlineCommand::Close => {
                while let Some(&(_, last_cmd)) = contour.last() {
                    let last_xy = match last_cmd {
                        OutlineCommand::LineTo { x, y } => Some((x, y)),
                        _ => None, // never pop a closing QuadTo
                    };
                    if contour.len() <= 1 || last_xy != contour_start {
                        break;
                    }
                    contour.pop();
                }
                kept.append(&mut contour);
                kept.push((idx, cmd));
            }
            _ => unreachable!("outline decoder only ever emits the four variants above"),
        }
    }
    let kept_indices: Vec<usize> = kept.iter().map(|&(orig_idx, _)| orig_idx).collect();
    let deduped_commands: Vec<OutlineCommand> = kept.into_iter().map(|(_, cmd)| cmd).collect();
    (
        GlyphOutline {
            units_per_em: outline.units_per_em,
            ink_bounds: outline.ink_bounds,
            commands: deduped_commands,
        },
        kept_indices,
    )
}

/// A sixth review's own repro: `edges_of_contour`'s fallback start — "the
/// first non-touched on-curve point, else index 0" — depended on where in
/// the raw `glyf` data a contour happened to start, not on the contour's
/// own geometry. When every on-curve point is touched (no non-touched
/// point exists to rotate to — Abel's `'H'` is exactly this: every corner
/// is a local y-extremum), the walk always fell back to raw index 0,
/// splitting whichever touched run happened to straddle that fixed seam
/// into two separate, narrower (sometimes zero-width) edges — purely an
/// artifact of array order. Rotating `'H'`'s own single contour to start
/// at `(293, 655)` (one endpoint of its own crossbar-bottom edge) splits
/// that edge in exactly this way, changing the crossbar's hinted width at
/// 20px, `Normal`, from 1px to 2px, with no change to the glyph's actual
/// shape.
///
/// Fixed by starting at a genuine run boundary (a point whose predecessor
/// is untouched, or touched at a measurably different height) instead of
/// only ever a non-touched point — and, since the *set* of edges a contour
/// produces is now rotation-invariant but their *order* still depended on
/// where the walk started, by sorting the glyph-wide edge list once by
/// pure geometry (`y`, `x_min`, `x_max`, ink side) right after collecting
/// it, so every order-sensitive consumer downstream (stem pairing, level
/// snapping, blue-zone matching) breaks ties the same way regardless of
/// rotation.
///
/// Builds, for every contour with at least 3 on-curve points, a
/// geometrically-equivalent copy rotated to start at every one of that
/// contour's own on-curve vertices in turn (never an off-curve control
/// point — a `QuadTo`'s own control point always travels with its
/// endpoint) and asserts hinting produces the exact same commands,
/// index-for-index, as the un-rotated original — the fix must be invariant
/// to *where* a contour starts, not just correct for the one named repro.
#[test]
fn hinting_is_unaffected_by_which_on_curve_vertex_a_contour_starts_at() {
    let face = face();
    let units_per_em = face.units_per_em() as f32;
    let zones = face.blue_zones();
    // Trimmed from the full `SIZES_PX`/`HINTED_MODES` sweep to keep this
    // fast in a debug build — `Light` is excluded too: it never calls
    // `edges_of_contour`, so it's rotation-invariant by construction and
    // has nothing to exercise here.
    let sizes: [f32; 6] = [8.0, 9.0, 13.7, 20.0, 32.0, 48.2];
    let modes = [
        HintingMode::Normal,
        HintingMode::Full,
        HintingMode::Autohint,
    ];
    let mut exercised_the_anchor_case = false;

    for ch in ('A'..='Z')
        .chain('a'..='z')
        .chain('0'..='9')
        .chain(['*', '#'])
    {
        let Some(glyph_id) = face.glyph_index(ch) else {
            continue;
        };
        let outline = face
            .glyph_outline(glyph_id)
            .unwrap_or_else(|e| panic!("{ch:?} must decode: {e}"));
        let contours = contours_as_points_and_segments(&outline);

        for (contour_idx, (points, segments)) in contours.iter().enumerate() {
            if points.len() < 3 {
                continue;
            }
            for &size_px in &sizes {
                let scale = size_px / units_per_em;
                for mode in modes {
                    let base_outline = build_with_one_contour_rotated(
                        outline.units_per_em,
                        outline.ink_bounds,
                        &contours,
                        contour_idx,
                        0,
                    );
                    let base_hinted = mikui_text::hint_outline_with_zones(
                        &base_outline,
                        scale,
                        mode,
                        Some(zones),
                    );
                    let base_segs = &hinted_segments_by_contour(&base_hinted)[contour_idx];

                    for (rot, &point) in points.iter().enumerate() {
                        let rotated_outline = build_with_one_contour_rotated(
                            outline.units_per_em,
                            outline.ink_bounds,
                            &contours,
                            contour_idx,
                            rot,
                        );
                        if ch == 'H'
                            && mode == HintingMode::Normal
                            && size_px == 20.0
                            && point == (293.0, 655.0)
                        {
                            exercised_the_anchor_case = true;
                        }
                        let hinted = mikui_text::hint_outline_with_zones(
                            &rotated_outline,
                            scale,
                            mode,
                            Some(zones),
                        );
                        let rotated_segs = &hinted_segments_by_contour(&hinted)[contour_idx];
                        for (j, rotated_seg) in rotated_segs.iter().enumerate().take(segments.len())
                        {
                            let orig_j = (j + rot) % segments.len();
                            assert_eq!(
                                *rotated_seg, base_segs[orig_j],
                                "{mode:?} {ch:?} at {size_px}px, contour {contour_idx} rotated \
                                 to start at vertex {rot}: hinting must be unaffected by which \
                                 on-curve vertex a contour starts at (original segment index \
                                 {orig_j})"
                            );
                        }
                    }
                }
            }
        }
    }
    assert!(
        exercised_the_anchor_case,
        "expected 'H' at 20px, Normal, rotated to start at (293, 655) (the reviewer's own \
         named repro) to be part of this sweep"
    );
}

/// A contour's own on-curve points, paired with the segment — a `LineTo`
/// or `QuadTo` — ending at each one, cyclically, so `segments[i]` always
/// connects `points[i]` to `points[(i + 1) % points.len()]`. See
/// [`contours_as_points_and_segments`] for how this is built, and
/// [`hinted_segments_by_contour`] for the hinted-output counterpart it's
/// compared against.
type RotatableContour = (Vec<(f32, f32)>, Vec<OutlineCommand>);

/// Every point (on-curve and off-curve alike), in traversal order, split
/// into contours, each represented as a [`RotatableContour`] — a shape
/// that can be rotated by rotating both arrays by the same amount without
/// ever splitting a `QuadTo` from its own control point. Used by
/// [`hinting_is_unaffected_by_which_on_curve_vertex_a_contour_starts_at`].
///
/// If a contour's raw data already has a literal trailing repeat of its
/// own start (see `hinting.rs`'s own `drop_closing_repeats`), that
/// repeat's own segment already *is* the wraparound edge once the
/// duplicate point itself is dropped — and if there's more than one such
/// repeat, only the *last* one popped (the first encountered in traversal
/// order, closest to the real shape) is kept; every repeat beyond that is
/// a zero-length self-loop contributing nothing. Otherwise the wraparound
/// edge is implicit (`Close`, no stored command) and is added back
/// explicitly as a `LineTo` — either way, every contour ends up with
/// exactly as many segments as points.
fn contours_as_points_and_segments(outline: &GlyphOutline) -> Vec<RotatableContour> {
    let mut contours = Vec::new();
    let mut points: Vec<(f32, f32)> = Vec::new();
    let mut segments: Vec<OutlineCommand> = Vec::new();
    for &cmd in &outline.commands {
        match cmd {
            OutlineCommand::MoveTo { x, y } => {
                if !points.is_empty() {
                    contours.push((std::mem::take(&mut points), std::mem::take(&mut segments)));
                }
                points.push((x, y));
            }
            OutlineCommand::LineTo { x, y } => {
                points.push((x, y));
                segments.push(cmd);
            }
            OutlineCommand::QuadTo { x, y, .. } => {
                points.push((x, y));
                segments.push(cmd);
            }
            OutlineCommand::Close => {}
            _ => unreachable!("outline decoder only ever emits the four variants above"),
        }
    }
    if !points.is_empty() {
        contours.push((points, segments));
    }
    for (points, segments) in &mut contours {
        let mut closing_segment = None;
        while points.len() > 1 && points.last() == points.first() {
            points.pop();
            closing_segment = segments.pop();
        }
        segments.push(closing_segment.unwrap_or_else(|| {
            let (x, y) = points[0];
            OutlineCommand::LineTo { x, y }
        }));
        assert_eq!(
            points.len(),
            segments.len(),
            "canonicalization must yield equal lengths"
        );
    }
    contours
}

/// Rebuild a full (possibly multi-contour) outline from each contour's own
/// canonical (points, segments) — see
/// [`contours_as_points_and_segments`] — with contour `rotate_ci`'s own
/// points and segments rotated left by `rot`; every other contour is
/// rebuilt unrotated, so a multi-contour glyph's own rotation sensitivity
/// can be tested one contour at a time.
fn build_with_one_contour_rotated(
    units_per_em: u16,
    ink_bounds: OutlineBounds,
    contours: &[RotatableContour],
    rotate_ci: usize,
    rot: usize,
) -> GlyphOutline {
    let mut commands = Vec::new();
    for (ci, (points, segments)) in contours.iter().enumerate() {
        let (mut pts, mut segs) = (points.clone(), segments.clone());
        if ci == rotate_ci {
            pts.rotate_left(rot);
            segs.rotate_left(rot);
        }
        commands.push(OutlineCommand::MoveTo {
            x: pts[0].0,
            y: pts[0].1,
        });
        commands.extend(segs);
        commands.push(OutlineCommand::Close);
    }
    GlyphOutline {
        units_per_em,
        ink_bounds,
        commands,
    }
}

/// Every segment command (a `LineTo` or `QuadTo`, never the leading
/// `MoveTo`), contour by contour, matching
/// [`contours_as_points_and_segments`]'s own per-contour segment order —
/// comparing whole commands, control points included, is what actually
/// catches a rotation-dependent *curve* (an interpolated `cx`/`cy` that a
/// plain on-curve-point comparison would miss entirely). A caller that
/// rotated contour `ci` by `rot` can un-rotate index `j` back to `(j +
/// rot) % len` before comparing against an unrotated baseline; the
/// `MoveTo` itself needs no separate check, since segment `j - 1`'s own
/// endpoint already *is* point `j` (cyclically), so every on-curve point
/// is covered as some segment's endpoint.
fn hinted_segments_by_contour(hinted: &GlyphOutline) -> Vec<Vec<OutlineCommand>> {
    let mut out = Vec::new();
    let mut cur = Vec::new();
    for &cmd in &hinted.commands {
        match cmd {
            OutlineCommand::MoveTo { .. } => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            OutlineCommand::LineTo { .. } | OutlineCommand::QuadTo { .. } => cur.push(cmd),
            OutlineCommand::Close => {}
            _ => unreachable!("outline decoder only ever emits the four variants above"),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}
