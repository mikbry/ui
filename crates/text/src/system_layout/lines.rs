//! Where lines break. Glyphs are not shaped again after a break.

use std::collections::HashSet;
use std::ops::Range;

use super::chars::{breaks_around, never_ends_line, never_starts_line};
use super::units::Unit;
use crate::wrap::is_nonbreaking_space;

/// A text measured here must fit the width it was measured at, though its
/// advances are summed there in visual order and here in source order.
const FIT_SLACK_PX: f32 = 0.01;

fn first_char(text: &str, unit: &Unit) -> char {
    text[unit.bytes.clone()].chars().next().unwrap_or(' ')
}

pub(super) fn is_space(text: &str, unit: &Unit) -> bool {
    crate::wrap::is_rich_wrap_whitespace(first_char(text, unit))
}

/// Whether a line may break between a cluster that starts with `previous` and
/// one that starts with `next`. `given`: the system says it may.
///
/// Public for rich text, as [`wrap_clusters`] is.
pub fn may_break_before(previous: char, next: char, given: bool) -> bool {
    // A no-break space holds both neighbors, whatever else allows a break.
    let glued = is_nonbreaking_space(previous) || is_nonbreaking_space(next);
    crate::wrap::is_rich_wrap_whitespace(previous)
        || (!glued
            && (given
                || ((breaks_around(previous) || breaks_around(next))
                    && !never_ends_line(previous)
                    && !never_starts_line(next))))
}

/// The lines of one paragraph of `count` clusters, as ranges of them.
/// `first` is a cluster's first character, and `given` says whether the system
/// lets a line break before it.
///
/// Public for rich text, which shapes its styles one by one and wraps them
/// together.
pub fn wrap_clusters(
    count: usize,
    first: impl Fn(usize) -> char,
    advance: impl Fn(usize) -> f32,
    given: impl Fn(usize) -> bool,
    max_width: Option<f32>,
) -> Vec<Range<usize>> {
    let max_width = max_width.filter(|width| width.is_finite() && *width > 0.0);
    let Some(max_width) = max_width.filter(|_| count > 0) else {
        return std::iter::once(0..count).collect();
    };
    let space = |at: usize| crate::wrap::is_rich_wrap_whitespace(first(at));
    let may_break = |at: usize| may_break_before(first(at - 1), first(at), given(at));
    let may_cut =
        |at: usize| !is_nonbreaking_space(first(at - 1)) && !is_nonbreaking_space(first(at));
    let mut lines = Vec::new();
    let mut from = 0;
    while from < count {
        while from < count && space(from) {
            from += 1;
        }
        if from == count {
            break;
        }
        let mut to = from;
        let mut width = 0.0;
        while to < count && (to == from || width + advance(to) <= max_width + FIT_SLACK_PX) {
            width += advance(to);
            to += 1;
        }
        // A space that did not fit is a break by itself. A word wider than
        // the box is cut between clusters, but not beside a no-break space:
        // what such spaces hold together overflows.
        if to < count && !space(to) {
            to = (from + 1..=to)
                .rev()
                .find(|&at| may_break(at))
                .or_else(|| (from + 1..=to).rev().find(|&at| may_cut(at)))
                .or_else(|| (to + 1..count).find(|&at| space(at) || may_cut(at)))
                .unwrap_or(count);
        }
        let mut end = to;
        while to < count && end > from && space(end - 1) {
            end -= 1;
        }
        lines.push(from..end);
        from = to;
    }
    if lines.is_empty() {
        lines.push(0..0);
    }
    lines
}

/// `range` without the spaces at its end.
pub(super) fn trim(text: &str, units: &[Unit], mut range: Range<usize>) -> Range<usize> {
    while range.end > range.start && is_space(text, &units[range.end - 1]) {
        range.end -= 1;
    }
    range
}

/// The lines of one paragraph, `units[paragraph]`, as ranges of units.
pub(super) fn wrap_paragraph(
    text: &str,
    units: &[Unit],
    paragraph: Range<usize>,
    given: &[usize],
    max_width: Option<f32>,
) -> Vec<Range<usize>> {
    let part = &units[paragraph.clone()];
    let start = part.first().map_or(0, |unit| unit.bytes.start);
    let given: HashSet<usize> = given.iter().copied().collect();
    wrap_clusters(
        part.len(),
        |at| first_char(text, &part[at]),
        |at| part[at].advance(),
        |at| given.contains(&(part[at].bytes.start - start)),
        max_width,
    )
    .into_iter()
    .map(|line| paragraph.start + line.start..paragraph.start + line.end)
    .collect()
}
