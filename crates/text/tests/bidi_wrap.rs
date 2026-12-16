//! Width-driven wrapping of mixed Arabic/Latin paragraphs with paragraph
//! context preserved, HarfRust shaping, and shared caret/hit/selection
//! geometry. Real Amiri face; invariants are checked against the unwrapped
//! plan and the owned resolver, not copied output.
#![cfg(feature = "opentype-shaping")]

use std::ops::Range;
use std::sync::Arc;

use mikui_text::bidi::{Affinity, BaseDirection, BidiInfo};
use mikui_text::shaping::opentype::bidi::{plan_bidi_text, ParagraphDirection};
use mikui_text::shaping::opentype::{plan_wrapped_bidi_text, ShapeError, WrappedBidiPlan};
use mikui_text::shaping::Direction;
use mikui_text::{CompositeTextSystem, FontId};

const AMIRI: &[u8] = include_bytes!("fixtures/amiri/Amiri-Regular.ttf");
const SIZE: f32 = 20.0;
// "abc سلام 123 def (سلام) z"
const MIXED: &str =
    "abc \u{0633}\u{0644}\u{0627}\u{0645} 123 def (\u{0633}\u{0644}\u{0627}\u{0645}) z";

fn system() -> (CompositeTextSystem, FontId) {
    let mut s = CompositeTextSystem::new();
    let f = s.register_sfnt_face(Arc::from(AMIRI), 0).unwrap();
    (s, f)
}

fn total_width(sys: &CompositeTextSystem, f: FontId, text: &str, dir: ParagraphDirection) -> f32 {
    plan_wrapped_bidi_text(sys, text, SIZE, &[f], dir, 1.0e6)
        .unwrap()
        .lines()
        .iter()
        .map(|l| l.width_px())
        .fold(0.0, f32::max)
}

fn wrap(text: &str, dir: ParagraphDirection, fraction: f32) -> (WrappedBidiPlan, f32) {
    let (sys, f) = system();
    let max = total_width(&sys, f, text, dir) * fraction;
    (
        plan_wrapped_bidi_text(&sys, text, SIZE, &[f], dir, max).unwrap(),
        max,
    )
}

fn line_texts(p: &WrappedBidiPlan) -> Vec<&str> {
    p.lines().iter().map(|l| &p.source()[l.bytes()]).collect()
}

#[test]
fn lines_partition_the_source_respect_width_and_keep_paragraph_context() {
    for fraction in [0.2, 0.35, 0.5, 0.75] {
        let (plan, max) = wrap(MIXED, ParagraphDirection::Auto, fraction);
        assert!(plan.lines().len() >= 2, "fraction {fraction}");
        let mut end = 0;
        for line in plan.lines() {
            let b = line.bytes();
            assert_eq!(b.start, end);
            assert!(b.end > b.start);
            end = b.end;
            assert!(
                line.width_px() <= max + 0.001 || line.cluster_count() == 1,
                "{fraction}: {} > {max}",
                line.width_px()
            );
            // Paragraph direction survives wrapping (the snapshot's lone
            // final fragment flipped to RTL; a wrapped line must not).
            assert_eq!(line.paragraph_direction(), Direction::Ltr);
        }
        assert_eq!(end, MIXED.len());
        // Levels are the whole-paragraph levels with L1 applied per line.
        let info = BidiInfo::new(MIXED, BaseDirection::Auto);
        for line in plan.lines() {
            let want = info.line_levels(line.bytes());
            for (i, level) in line.cluster_levels().iter().enumerate() {
                let at = line.cluster_bytes(i).start - line.bytes().start;
                assert_eq!(*level, want[at], "fraction {fraction} cluster {i}");
            }
        }
    }
}

#[test]
fn final_fragment_keeps_ltr_context_instead_of_resolving_alone() {
    // Make "(سلام) z" its own line and compare with planning it in isolation.
    let (sys, f) = system();
    let tail_start = MIXED.find('(').unwrap();
    let alone = plan_bidi_text(
        &sys,
        &MIXED[tail_start..],
        SIZE,
        &[f],
        ParagraphDirection::Auto,
    )
    .unwrap();
    assert_eq!(
        alone.paragraphs()[0].direction,
        Direction::Rtl,
        "alone it flips"
    );

    let (plan, _) = wrap(MIXED, ParagraphDirection::Auto, 0.3);
    let last = plan.lines().last().unwrap();
    assert_eq!(last.paragraph_direction(), Direction::Ltr);
    // The brackets stay at level 0 around the Arabic, and "z" is the visual
    // right edge of an LTR line.
    let text = &plan.source()[last.bytes()];
    if let Some(open) = text.find('(') {
        let i = (0..last.cluster_count())
            .find(|&i| last.cluster_bytes(i).start == last.bytes().start + open)
            .unwrap();
        assert_eq!(last.cluster_levels()[i], 0);
    }
    let placed = last.place();
    let rightmost = placed.last().unwrap().logical_index;
    assert!(plan.source()[last.cluster_bytes(rightmost)].starts_with(['z', ' ']));
}

#[test]
fn wrapped_clusters_shape_like_the_unwrapped_plan() {
    let (sys, f) = system();
    let whole = plan_bidi_text(&sys, MIXED, SIZE, &[f], ParagraphDirection::Auto).unwrap();
    let want: Vec<(Range<usize>, Vec<u32>)> = whole
        .clusters()
        .iter()
        .map(|c| {
            (
                c.bytes.clone(),
                c.glyphs.iter().map(|g| g.glyph_id).collect(),
            )
        })
        .collect();
    let (plan, _) = wrap(MIXED, ParagraphDirection::Auto, 0.4);
    let mut got = Vec::new();
    for line in plan.lines() {
        for (i, c) in line.clusters().iter().enumerate() {
            got.push((
                line.cluster_bytes(i),
                c.glyphs.iter().map(|g| g.glyph_id).collect::<Vec<_>>(),
            ));
        }
    }
    // Same glyph IDs per source range; only the paragraph's one-line cluster
    // boundaries around the break may differ.
    let ids = |v: &[(Range<usize>, Vec<u32>)]| -> Vec<u32> {
        v.iter().flat_map(|(_, g)| g.iter().copied()).collect()
    };
    let mut a = ids(&want);
    let mut b = ids(&got);
    a.sort_unstable();
    b.sort_unstable();
    assert_eq!(a, b);
}

#[test]
fn explicit_rtl_wraps_latin_text_with_rtl_paragraph_lines() {
    let text = "alpha beta gamma delta epsilon zeta";
    let (plan, _) = wrap(text, ParagraphDirection::Rtl, 0.4);
    assert!(plan.lines().len() >= 2);
    for line in plan.lines() {
        assert_eq!(line.paragraph_direction(), Direction::Rtl);
        // Latin words stay left-to-right inside the RTL paragraph.
        assert!(line.cluster_levels().iter().all(|&l| l == 2 || l == 1));
    }
    // The paragraph-direction line start (Upstream at offset 0) is the right
    // edge; Downstream attaches to the first Latin word, which sits left of it
    // because the hanging space takes the far left.
    let first = &plan.lines()[0];
    let edge = first
        .caret_x(first.bytes().start, Affinity::Upstream)
        .unwrap();
    assert!((edge - first.advance_px()).abs() < 0.01);
    let word = first
        .caret_x(first.bytes().start, Affinity::Downstream)
        .unwrap();
    assert!(word < edge - 1.0);
}

#[test]
fn trailing_spaces_hang_past_the_width_and_take_the_paragraph_level() {
    let text = "alpha  beta";
    let (sys, f) = system();
    let alpha = total_width(&sys, f, "alpha", ParagraphDirection::Ltr);
    let plan = plan_wrapped_bidi_text(&sys, text, SIZE, &[f], ParagraphDirection::Ltr, alpha + 0.5)
        .unwrap();
    assert_eq!(line_texts(&plan), vec!["alpha  ", "beta"]);
    let l = &plan.lines()[0];
    assert!(l.advance_px() > l.width_px());
    assert!((l.width_px() - alpha).abs() < 0.01);
}

#[test]
fn overlong_words_break_between_clusters_and_always_make_progress() {
    let text = "abcdefghijklmnop";
    let (plan, _) = wrap(text, ParagraphDirection::Ltr, 0.3);
    assert!(plan.lines().len() >= 3);
    assert_eq!(line_texts(&plan).concat(), text);
    // A width below any single glyph still advances one cluster per line.
    let (sys, f) = system();
    let tiny =
        plan_wrapped_bidi_text(&sys, "abc", SIZE, &[f], ParagraphDirection::Ltr, 0.01).unwrap();
    assert_eq!(line_texts(&tiny), vec!["a", "b", "c"]);
}

#[test]
fn separators_split_paragraphs_with_independent_direction_and_hit_tests() {
    let text = "abc def\n\u{0633}\u{0644}\u{0627}\u{0645} \u{0633}\u{0644}";
    let (plan, _) = wrap(text, ParagraphDirection::Auto, 0.6);
    let dirs: Vec<_> = plan
        .lines()
        .iter()
        .map(|l| (l.paragraph(), l.paragraph_direction()))
        .collect();
    assert!(dirs.contains(&(0, Direction::Ltr)) && dirs.contains(&(1, Direction::Rtl)));
    for line in plan.lines() {
        let b = line.bytes();
        assert!(!text[b].trim_end_matches('\n').contains('\n'));
    }
    assert_eq!(plan.line_at(0), Some(0));
    assert_eq!(plan.line_at(text.len()), Some(plan.lines().len() - 1));
}

#[test]
fn slots_hit_testing_and_selection_share_one_geometry() {
    let (plan, _) = wrap(MIXED, ParagraphDirection::Auto, 0.45);
    for line in plan.lines() {
        let xs = line.slot_positions();
        assert_eq!(xs.len(), line.caret().slot_count());
        assert!(xs.windows(2).all(|w| w[0] <= w[1] + 0.001), "{xs:?}");
        assert!((xs[0]).abs() < 0.001);
        assert!((xs.last().unwrap() - line.advance_px()).abs() < 0.01);
        // A click exactly on a slot lands on an offset drawn at that x.
        for (slot, &x) in xs.iter().enumerate() {
            let (offset, aff) = line.hit_test(x);
            let drawn = line.caret_x(offset, aff).unwrap();
            assert!((drawn - x).abs() < 0.01, "slot {slot}: {drawn} vs {x}");
        }
        // Selecting every cluster gives one rectangle spanning all visible ink.
        let rects = line.selection_rects(line.bytes()).unwrap();
        let covered: f32 = rects.iter().map(|(a, b)| b - a).sum();
        assert!((covered - line.advance_px()).abs() < 0.01);
        // Prefix selections never exceed the line and are ordered, disjoint.
        let b = line.bytes();
        for i in 1..line.cluster_count() {
            let cut = line.cluster_bytes(i).start;
            let rects = line.selection_rects(b.start..cut).unwrap();
            let mut last = f32::MIN;
            for (x0, x1) in rects {
                assert!(x0 >= last - 0.001 && x1 >= x0 && x1 <= line.advance_px() + 0.01);
                last = x1;
            }
        }
    }
}

#[test]
fn mixed_run_selection_is_discontiguous_on_screen() {
    // "ab <seen><lam> cd": visual order a b sp <lam><seen> sp c d. Logical
    // selection "b", space, <seen> (bytes 1..5) skips <lam> on screen: two
    // highlights with a gap exactly as wide as <lam>.
    let text = "ab \u{0633}\u{0644} cd";
    let (sys, f) = system();
    let plan =
        plan_wrapped_bidi_text(&sys, text, SIZE, &[f], ParagraphDirection::Ltr, 1.0e6).unwrap();
    assert_eq!(plan.lines().len(), 1);
    let line = &plan.lines()[0];
    let rects = line.selection_rects(1..5).unwrap();
    assert_eq!(rects.len(), 2, "{rects:?}");
    let lam = line.selection_rects(5..7).unwrap();
    assert_eq!(lam.len(), 1);
    let gap = rects[1].0 - rects[0].1;
    assert!(
        (gap - (lam[0].1 - lam[0].0)).abs() < 0.01,
        "gap {gap} vs lam {lam:?}"
    );
    // Both Arabic letters together are one highlight.
    assert_eq!(line.selection_rects(3..7).unwrap().len(), 1);
    // The caret has two drawn positions at the Latin/Arabic boundary (offset
    // 3): after the space on the left, or at the start (right edge) of <seen>.
    let up = line.caret_x(3, Affinity::Upstream).unwrap();
    let down = line.caret_x(3, Affinity::Downstream).unwrap();
    assert!(down > up + 1.0, "{up} {down}");
}

#[test]
fn refusals_never_return_partial_plans() {
    let (sys, f) = system();
    let p =
        |t: &str, w: f32| plan_wrapped_bidi_text(&sys, t, SIZE, &[f], ParagraphDirection::Auto, w);
    assert_eq!(p("abc", 0.0).unwrap_err(), ShapeError::Size);
    assert_eq!(p("abc", f32::NAN).unwrap_err(), ShapeError::Size);
    assert_eq!(
        p("abc \u{4e2d}", 100.0).unwrap_err(),
        ShapeError::UnsupportedSource
    );
    assert_eq!(p(&"a".repeat(5000), 100.0).unwrap_err(), ShapeError::Limit);
    let empty = p("", 100.0).unwrap();
    assert!(empty.lines().is_empty() && empty.font().is_none());
}
