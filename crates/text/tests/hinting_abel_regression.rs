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

use mikui_text::{GlyphOutline, HintingMode, OutlineCommand, SfntFace};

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
    let mut points: Vec<(f32, bool)> = Vec::new();
    let mut contour_start = 0usize;
    let flush = |points: &mut Vec<(f32, bool)>, contour_start: usize| {
        let n = points.len() - contour_start;
        if n == 0 {
            return;
        }
        if n == 1 {
            points[contour_start].1 = true;
            return;
        }
        let ys: Vec<f32> = points[contour_start..].iter().map(|&(y, _)| y).collect();
        for i in 0..n {
            let prev = ys[(i + n - 1) % n];
            let next = ys[(i + 1) % n];
            let y = ys[i];
            points[contour_start + i].1 = (y >= prev && y >= next) || (y <= prev && y <= next);
        }
    };
    for cmd in &outline.commands {
        match *cmd {
            OutlineCommand::MoveTo { y, .. } => {
                flush(&mut points, contour_start);
                contour_start = points.len();
                points.push((y, false));
            }
            OutlineCommand::LineTo { y, .. } | OutlineCommand::QuadTo { y, .. } => {
                points.push((y, false));
            }
            OutlineCommand::Close => {}
            _ => unreachable!("outline decoder only ever emits the four variants above"),
        }
    }
    flush(&mut points, contour_start);
    points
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

    // `B`'s own two fixtures are the two cases the #261 follow-up scope
    // named directly: 8px's (0, 123) is the give-up-pair case (two of
    // `B`'s nine touched heights land too close together for independent
    // rounding, so `Light` leaves one raw rather than risk a collision);
    // 9px's (1311, 1434) is the pinned/non-pinned-neighbor-drift case (the
    // non-pinned edge sits far enough from `B`'s own cap-height pin that
    // `Light`'s independent rounding doesn't preserve the stem's width).
    let cases: [(char, f32, f32, f32); 6] = [
        ('H', 20.0, 655.0, 778.0),
        ('F', 24.0, 1311.0, 1434.0),
        ('E', 24.0, 1311.0, 1434.0),
        ('Z', 24.0, 1311.0, 1434.0),
        ('B', 8.0, 0.0, 123.0),
        ('B', 9.0, 1311.0, 1434.0),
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
    let mut points: Vec<(f32, bool)> = Vec::new();
    let mut contour_start = 0usize;
    let flush = |points: &mut Vec<(f32, bool)>, contour_start: usize| {
        let n = points.len() - contour_start;
        if n == 0 {
            return;
        }
        if n == 1 {
            points[contour_start].1 = true;
            return;
        }
        let xs: Vec<f32> = points[contour_start..].iter().map(|&(x, _)| x).collect();
        for i in 0..n {
            let prev = xs[(i + n - 1) % n];
            let next = xs[(i + 1) % n];
            let x = xs[i];
            points[contour_start + i].1 = (x >= prev && x >= next) || (x <= prev && x <= next);
        }
    };
    for cmd in &outline.commands {
        match *cmd {
            OutlineCommand::MoveTo { x, .. } => {
                flush(&mut points, contour_start);
                contour_start = points.len();
                points.push((x, false));
            }
            OutlineCommand::LineTo { x, .. } | OutlineCommand::QuadTo { x, .. } => {
                points.push((x, false));
            }
            OutlineCommand::Close => {}
            _ => unreachable!("outline decoder only ever emits the four variants above"),
        }
    }
    flush(&mut points, contour_start);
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
