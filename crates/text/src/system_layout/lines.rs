//! Where lines break. Glyphs are not shaped again after a break.

use std::collections::HashSet;
use std::ops::Range;

use super::chars::{breaks_around, never_ends_line, never_starts_line};
use super::units::Unit;

/// A text measured here must fit the width it was measured at, though its
/// advances are summed there in visual order and here in source order.
const FIT_SLACK_PX: f32 = 0.01;

fn first_char(text: &str, unit: &Unit) -> char {
    text[unit.bytes.clone()].chars().next().unwrap_or(' ')
}

pub(super) fn is_space(text: &str, unit: &Unit) -> bool {
    crate::wrap::is_rich_wrap_whitespace(first_char(text, unit))
}

/// Whether a line may break before each unit of a paragraph. `given` holds
/// byte offsets in the paragraph, which starts at byte `start`.
fn break_points(text: &str, units: &[Unit], start: usize, given: &[usize]) -> Vec<bool> {
    let given: HashSet<usize> = given.iter().copied().collect();
    (0..units.len())
        .map(|at| {
            if at == 0 {
                return false;
            }
            let previous = first_char(text, &units[at - 1]);
            let next = first_char(text, &units[at]);
            is_space(text, &units[at - 1])
                || given.contains(&(units[at].bytes.start - start))
                || ((breaks_around(previous) || breaks_around(next))
                    && !never_ends_line(previous)
                    && !never_starts_line(next))
        })
        .collect()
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
    let max_width = max_width.filter(|width| width.is_finite() && *width > 0.0);
    let Some(max_width) = max_width.filter(|_| !paragraph.is_empty()) else {
        return std::iter::once(paragraph).collect();
    };
    let part = &units[paragraph.clone()];
    let may_break = break_points(text, part, part[0].bytes.start, given);
    let mut lines = Vec::new();
    let mut from = 0;
    while from < part.len() {
        while from < part.len() && is_space(text, &part[from]) {
            from += 1;
        }
        if from == part.len() {
            break;
        }
        let mut to = from;
        let mut width = 0.0;
        while to < part.len()
            && (to == from || width + part[to].advance() <= max_width + FIT_SLACK_PX)
        {
            width += part[to].advance();
            to += 1;
        }
        // A space that did not fit is a break by itself. A word wider than
        // the box is cut between clusters.
        if to < part.len() && !is_space(text, &part[to]) {
            to = (from + 1..=to)
                .rev()
                .find(|&at| may_break[at])
                .unwrap_or(to);
        }
        let line = if to < part.len() {
            trim(text, part, from..to)
        } else {
            from..to
        };
        lines.push(paragraph.start + line.start..paragraph.start + line.end);
        from = to;
    }
    if lines.is_empty() {
        lines.push(paragraph.start..paragraph.start);
    }
    lines
}
