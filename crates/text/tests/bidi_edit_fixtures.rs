//! Mixed Arabic/Latin fixtures for the normal retained-label and editable
//! paths: line order, logical clusters, caret movement and selection spans.
//!
//! Default features only; no fonts, shaping or renderer. Every expectation was
//! derived by hand from UAX #9 (levels, then L2) and the slot model in
//! `bidi::caret`, not copied from output. Notation: `A`=U+0627, `B`=U+0628
//! (Arabic letters, 2 bytes each); lowercase letters are Latin.
//!
//! This is the interface the shaping lane consumes: `BidiInfo` + a wrapped
//! line range + the shaper's logical cluster boundaries -> `CaretLine`.

use mikui_text::bidi::{
    cluster_boundaries, Affinity, BaseDirection, BidiInfo, CaretLine, ClusterError, Move,
};

const A: char = '\u{0627}';
const B: char = '\u{0628}';

fn line(text: &str, base: BaseDirection, range: std::ops::Range<usize>) -> (BidiInfo, CaretLine) {
    let info = BidiInfo::new(text, base);
    let bounds = cluster_boundaries(&info, range.clone());
    let l = CaretLine::new(&info, range, &bounds).unwrap();
    (info, l)
}

fn one(r: std::ops::Range<usize>) -> Vec<std::ops::Range<usize>> {
    vec![r]
}

/// Offsets reached by pressing Right from the first slot to the last.
fn right_path(l: &CaretLine) -> Vec<usize> {
    (0..l.slot_count())
        .map(|s| l.offset_for_slot(s).unwrap().0)
        .collect()
}

#[test]
fn latin_line_with_arabic_run_orders_clusters_and_splits_the_caret() {
    let t = format!("ab {A}{B} cd");
    assert_eq!(t.len(), 10);
    let (_, l) = line(&t, BaseDirection::Auto, 0..10);
    assert_eq!(l.clusters().len(), 8);
    assert_eq!(l.levels(), &[0, 0, 0, 1, 1, 0, 0, 0]);
    assert_eq!(l.visual_order(), &[0, 1, 2, 4, 3, 5, 6, 7]);
    assert_eq!(
        l.visual_clusters(),
        vec![0..1, 1..2, 2..3, 5..7, 3..5, 7..8, 8..9, 9..10]
    );
    // Split caret on both sides of the Arabic run.
    assert_eq!(l.slot_for_offset(3, Affinity::Upstream), Some(3));
    assert_eq!(l.slot_for_offset(3, Affinity::Downstream), Some(5));
    assert_eq!(l.slot_for_offset(7, Affinity::Upstream), Some(3));
    assert_eq!(l.slot_for_offset(7, Affinity::Downstream), Some(5));
    // Inside the run both neighbours agree.
    assert_eq!(l.slot_for_offset(5, Affinity::Upstream), Some(4));
    assert_eq!(l.slot_for_offset(5, Affinity::Downstream), Some(4));
    // Visual Right enters the Arabic run at its logical end and leaves at its start.
    assert_eq!(right_path(&l), vec![0, 1, 2, 7, 5, 3, 8, 9, 10]);
    assert_eq!(l.offset_for_slot(3), Some((7, Affinity::Upstream)));
    assert_eq!(l.offset_for_slot(5), Some((3, Affinity::Downstream)));
    // Walking with move_visual reproduces the path in both directions.
    let (mut off, mut aff) = (0, Affinity::Downstream);
    let mut walked = vec![off];
    while let Some((o, a)) = l.move_visual(off, aff, Move::Right) {
        walked.push(o);
        (off, aff) = (o, a);
    }
    assert_eq!(walked, vec![0, 1, 2, 7, 5, 3, 8, 9, 10]);
    let mut back = vec![off];
    while let Some((o, a)) = l.move_visual(off, aff, Move::Left) {
        back.push(o);
        (off, aff) = (o, a);
    }
    assert_eq!(back, vec![10, 9, 8, 3, 5, 7, 2, 1, 0]);
}

#[test]
fn selection_spans_split_where_logical_ranges_leave_the_visual_run() {
    let t = format!("ab {A}{B} cd");
    let (_, l) = line(&t, BaseDirection::Auto, 0..10);
    // "b", space and the first Arabic letter: two visual pieces.
    let sel = l.selection(1..5).unwrap();
    assert_eq!(sel.len(), 2);
    assert_eq!(
        (sel[0].slots.clone(), sel[0].bytes.clone()),
        (1..3, one(1..3))
    );
    assert_eq!(
        (sel[1].slots.clone(), sel[1].bytes.clone()),
        (4..5, one(3..5))
    );
    // The whole Arabic word is one piece whose bytes read logically.
    let sel = l.selection(3..7).unwrap();
    assert_eq!(sel.len(), 1);
    assert_eq!(
        (sel[0].slots.clone(), sel[0].bytes.clone()),
        (3..5, one(3..7))
    );
    // Not on a cluster boundary, and an empty selection.
    assert_eq!(l.selection(4..7), None);
    assert_eq!(l.selection(2..2), Some(vec![]));
}

#[test]
fn rtl_paragraph_with_embedded_latin_orders_runs_and_line_end_positions() {
    let t = format!("{A}{B} cd");
    assert_eq!(t.len(), 7);
    let (info, l) = line(&t, BaseDirection::Auto, 0..7);
    assert_eq!(info.paragraphs()[0].level, 1);
    assert_eq!(l.levels(), &[1, 1, 1, 2, 2]);
    assert_eq!(l.visual_order(), &[3, 4, 2, 1, 0]);
    assert_eq!(l.visual_clusters(), vec![5..6, 6..7, 4..5, 2..4, 0..2]);
    assert_eq!(right_path(&l), vec![5, 6, 7, 4, 2, 0]);
    // Logical start of an RTL line is at the right edge, its end at the left.
    assert_eq!(l.slot_for_offset(0, Affinity::Upstream), Some(5));
    assert_eq!(l.slot_for_offset(0, Affinity::Downstream), Some(5));
    assert_eq!(l.slot_for_offset(7, Affinity::Downstream), Some(0));
    // The same offset after the Latin run sits to its right.
    assert_eq!(l.slot_for_offset(7, Affinity::Upstream), Some(2));
    assert_eq!(l.slot_for_offset(5, Affinity::Downstream), Some(0));
    assert_eq!(l.slot_for_offset(5, Affinity::Upstream), Some(2));
    // B, space, c: a left piece (c) and a right piece (space + B).
    let sel = l.selection(2..6).unwrap();
    assert_eq!(sel.len(), 2);
    assert_eq!(
        (sel[0].slots.clone(), sel[0].bytes.clone()),
        (0..1, one(5..6))
    );
    assert_eq!(
        (sel[1].slots.clone(), sel[1].bytes.clone()),
        (2..4, one(2..5))
    );
}

#[test]
fn wrapped_rtl_paragraph_lines_keep_independent_order_caret_and_selection() {
    let t = format!("{A}{B} {A}{B} cd {A}{B}");
    assert_eq!(t.len(), 17);
    let info = BidiInfo::new(&t, BaseDirection::Auto);
    assert_eq!(info.paragraphs()[0].level, 1);
    let mk = |r: std::ops::Range<usize>| {
        let b = cluster_boundaries(&info, r.clone());
        CaretLine::new(&info, r, &b).unwrap()
    };
    let (l1, l2) = (mk(0..10), mk(10..17));

    // Line 1 is one RTL run: fully reversed, trailing space at the far left.
    assert_eq!(
        l1.visual_clusters(),
        vec![9..10, 7..9, 5..7, 4..5, 2..4, 0..2]
    );
    // Line 2: "cd" stays left-to-right inside the RTL line.
    assert_eq!(
        l2.visual_clusters(),
        vec![15..17, 13..15, 12..13, 10..11, 11..12]
    );
    assert_eq!(right_path(&l2), vec![17, 15, 13, 10, 11, 12]);
    assert_eq!(l2.slot_for_offset(17, Affinity::Downstream), Some(0));
    assert_eq!(l2.slot_for_offset(10, Affinity::Upstream), Some(5));

    // Selection pieces inside line 2.
    let s = l2.selection(12..15).unwrap();
    assert_eq!(
        (s[0].slots.clone(), s[0].bytes.clone()),
        (1..3, one(12..15))
    );
    let s = l2.selection(11..13).unwrap();
    assert_eq!(s.len(), 2);
    assert_eq!(
        (s[0].slots.clone(), s[0].bytes.clone()),
        (2..3, one(12..13))
    );
    assert_eq!(
        (s[1].slots.clone(), s[1].bytes.clone()),
        (4..5, one(11..12))
    );

    // A selection crossing the wrap point clips to each line.
    let s1 = l1.selection(7..12).unwrap();
    assert_eq!(
        (s1[0].slots.clone(), s1[0].bytes.clone()),
        (0..2, one(7..10))
    );
    let s2 = l2.selection(7..12).unwrap();
    assert_eq!(
        (s2[0].slots.clone(), s2[0].bytes.clone()),
        (3..5, one(10..12))
    );
    // A line the selection does not touch has no pieces.
    assert_eq!(l1.selection(10..17), Some(vec![]));
}

#[test]
fn wrap_point_trailing_space_takes_the_paragraph_level_on_its_line() {
    let t = format!("{A}{B} cd ef");
    let info = BidiInfo::new(&t, BaseDirection::Auto);
    // In the whole paragraph the space after "cd" sits in the Latin run.
    assert_eq!(info.levels()[7], 2);
    let b = cluster_boundaries(&info, 0..8);
    let l = CaretLine::new(&info, 0..8, &b).unwrap();
    assert_eq!(l.levels(), &[1, 1, 1, 2, 2, 1]);
    assert_eq!(
        l.visual_clusters(),
        vec![7..8, 5..6, 6..7, 4..5, 2..4, 0..2]
    );
    // Second line starts after the wrapped space.
    let b2 = cluster_boundaries(&info, 8..10);
    let l2 = CaretLine::new(&info, 8..10, &b2).unwrap();
    assert_eq!(l2.levels(), &[2, 2]);
    assert_eq!(l2.visual_clusters(), vec![8..9, 9..10]);
}

#[test]
fn explicit_rtl_paragraph_keeps_latin_order_and_line_ends_on_the_rtl_side() {
    let (_, l) = line("ab cd", BaseDirection::Rtl, 0..5);
    assert_eq!(l.levels(), &[2, 2, 2, 2, 2]);
    assert_eq!(l.visual_clusters(), vec![0..1, 1..2, 2..3, 3..4, 4..5]);
    assert_eq!(right_path(&l), vec![0, 1, 2, 3, 4, 5]);
    // Offset 0 is the logical start: right edge in an RTL paragraph.
    assert_eq!(l.slot_for_offset(0, Affinity::Upstream), Some(5));
    assert_eq!(l.slot_for_offset(5, Affinity::Downstream), Some(0));
    assert_eq!(l.slot_for_offset(5, Affinity::Upstream), Some(5));
}

#[test]
fn brackets_follow_n0_in_ltr_and_rtl_paragraphs() {
    let t = format!("ab ({A}{B}) cd");
    assert_eq!(t.len(), 12);
    let (_, l) = line(&t, BaseDirection::Ltr, 0..12);
    // Brackets pair around Arabic but the context before is Latin: LTR brackets.
    assert_eq!(l.levels(), &[0, 0, 0, 0, 1, 1, 0, 0, 0, 0]);
    assert_eq!(
        l.visual_clusters(),
        vec![
            0..1,
            1..2,
            2..3,
            3..4,
            6..8,
            4..6,
            8..9,
            9..10,
            10..11,
            11..12
        ]
    );
    // Explicit RTL: the same pair resolves to the paragraph direction.
    let (_, r) = line(&t, BaseDirection::Rtl, 0..12);
    assert_eq!(r.levels(), &[2, 2, 1, 1, 1, 1, 1, 1, 2, 2]);
    assert_eq!(
        r.visual_clusters(),
        vec![
            10..11,
            11..12,
            9..10,
            8..9,
            6..8,
            4..6,
            3..4,
            2..3,
            0..1,
            1..2
        ]
    );
}

#[test]
fn isolates_keep_their_content_out_of_the_surrounding_order() {
    let t = format!("ab \u{2067}{A}{B}\u{2069} cd");
    assert_eq!(t.len(), 16);
    let (_, l) = line(&t, BaseDirection::Ltr, 0..16);
    assert_eq!(l.levels(), &[0, 0, 0, 0, 1, 1, 0, 0, 0, 0]);
    assert_eq!(
        l.visual_clusters(),
        vec![
            0..1,
            1..2,
            2..3,
            3..6,
            8..10,
            6..8,
            10..13,
            13..14,
            14..15,
            15..16
        ]
    );
}

#[test]
fn nonspacing_marks_stay_inside_their_base_cluster() {
    let t = format!("{A}\u{064E}{B}");
    let (info, l) = line(&t, BaseDirection::Auto, 0..6);
    assert_eq!(cluster_boundaries(&info, 0..6), vec![0, 4, 6]);
    assert_eq!(l.clusters(), &[0..4, 4..6]);
    assert_eq!(l.levels(), &[1, 1]);
    assert_eq!(l.visual_clusters(), vec![4..6, 0..4]);
}

#[test]
fn invalid_cluster_boundaries_are_rejected() {
    let t = format!("ab {A}{B} cd");
    let info = BidiInfo::new(&t, BaseDirection::Auto);
    // Missing the end boundary, unsorted, inside a character, empty line.
    assert_eq!(
        CaretLine::new(&info, 0..10, &[0, 5]).unwrap_err(),
        ClusterError::Boundaries
    );
    assert_eq!(
        CaretLine::new(&info, 0..10, &[0, 5, 3, 10]).unwrap_err(),
        ClusterError::Boundaries
    );
    assert_eq!(
        CaretLine::new(&info, 0..10, &[0, 4, 10]).unwrap_err(),
        ClusterError::Boundaries
    );
    assert_eq!(
        CaretLine::new(&info, 3..3, &[3]).unwrap_err(),
        ClusterError::Boundaries
    );
    // A cluster straddling the Latin/Arabic level change is refused.
    assert_eq!(
        CaretLine::new(&info, 0..10, &[0, 3, 10]).unwrap_err(),
        ClusterError::SplitsRun
    );
}

#[test]
fn empty_text_and_trailing_newline_have_a_defined_contract() {
    // No paragraphs, no levels, no runs, and no panic.
    let empty = BidiInfo::new("", BaseDirection::Auto);
    assert!(empty.paragraphs().is_empty());
    assert!(empty.line_levels(0..0).is_empty());
    assert!(empty.visual_runs(0..0).is_empty());
    let caret = CaretLine::empty(0, 0);
    assert_eq!(caret.slot_count(), 1);
    assert_eq!(caret.slot_for_offset(0, Affinity::Upstream), Some(0));
    assert_eq!(caret.slot_for_offset(0, Affinity::Downstream), Some(0));
    assert_eq!(caret.offset_for_slot(0).map(|p| p.0), Some(0));
    assert_eq!(
        caret.move_visual(0, Affinity::Downstream, Move::Right),
        None
    );
    assert_eq!(caret.selection(0..0), Some(vec![]));

    // "ab\n": the separator is part of line 1; the caret after it sits on an
    // empty last line that has no paragraph of its own.
    let info = BidiInfo::new("ab\n", BaseDirection::Auto);
    assert_eq!(info.paragraphs().len(), 1);
    assert!(info.line_levels(3..3).is_empty());
    let after = CaretLine::empty(3, info.paragraphs()[0].level);
    assert_eq!(after.offset_for_slot(0).map(|p| p.0), Some(3));
    // A blank paragraph is just its separator: one invisible cluster, one slot.
    let blank = BidiInfo::new("\n", BaseDirection::Rtl);
    let l = CaretLine::with_visibility(&blank, 0..1, &[0, 1], &[false]).unwrap();
    assert_eq!(l.slot_count(), 1);
    assert_eq!(l.slot_for_offset(1, Affinity::Downstream), Some(0));
    assert_eq!(l.slot_for_offset(0, Affinity::Upstream), Some(0));
}

#[test]
fn zero_width_isolate_controls_own_no_slot_and_no_selection_geometry() {
    let t = format!("ab \u{2067}{A}{B}\u{2069} cd");
    let info = BidiInfo::new(&t, BaseDirection::Ltr);
    let bounds = cluster_boundaries(&info, 0..16);
    // RLI (3..6) and PDI (10..13) are clusters 3 and 6; they have no advance.
    let visible: Vec<bool> = bounds
        .windows(2)
        .map(|w| !matches!(&t[w[0]..w[1]], "\u{2067}" | "\u{2069}"))
        .collect();
    assert_eq!(visible.iter().filter(|&&v| !v).count(), 2);
    let l = CaretLine::with_visibility(&info, 0..16, &bounds, &visible).unwrap();
    // 8 visible clusters => 9 slots (the all-visible model had 11).
    assert_eq!(l.slot_count(), 9);
    // Visual order is unchanged: the controls keep their place.
    assert_eq!(
        l.visual_clusters(),
        vec![
            0..1,
            1..2,
            2..3,
            3..6,
            8..10,
            6..8,
            10..13,
            13..14,
            14..15,
            15..16
        ]
    );
    // The offsets either side of the RLI share a slot: no stop on the control.
    assert_eq!(
        l.slot_for_offset(3, Affinity::Upstream),
        l.slot_for_offset(6, Affinity::Upstream).map(|_| 3)
    );
    assert_eq!(l.slot_for_offset(3, Affinity::Upstream), Some(3));
    // Visual walk never reports an offset strictly inside a control.
    let walked: Vec<usize> = (0..l.slot_count())
        .map(|s| l.offset_for_slot(s).unwrap().0)
        .collect();
    assert!(walked
        .iter()
        .all(|&o| o != 4 && o != 5 && o != 11 && o != 12));
    // Selecting only the controls yields no geometry; selecting across them
    // yields geometry for the visible clusters only.
    assert_eq!(l.selection(3..6), Some(vec![]));
    let sel = l.selection(2..8).unwrap();
    assert!(sel
        .iter()
        .all(|s| s.bytes.iter().all(|b| b.end - b.start != 3)));
}
