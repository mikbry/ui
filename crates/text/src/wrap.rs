//! Line breaking for text with variable glyph advances.

use std::ops::Range;

pub(crate) fn is_nonbreaking_space(ch: char) -> bool {
    matches!(ch, '\u{00a0}' | '\u{202f}' | '\u{2007}')
}

/// Whitespace that can be trimmed or used as a wrap opportunity in rich text.
pub fn is_rich_wrap_whitespace(ch: char) -> bool {
    ch.is_whitespace() && !is_nonbreaking_space(ch)
}

/// Word-wrap one paragraph (no `'\n'`) spanning `chars[start..end]` at
/// `max_width_px`, using each character's advance
/// instead of a fixed per-glyph advance. Mirrors
/// the bitmap wrapper char-for-char (skip leading whitespace,
/// break at the last whitespace in range, hard-break mid-word with at least
/// one character per line) but width- rather than count-bounded. An
/// unbounded (`None`/non-finite/non-positive) width never wraps — the whole
/// paragraph is one line, matching the bitmap lane's `None`-width contract.
// allow: a single-element `Vec<Range<usize>>` (one unbroken line) is the
// correct result here, not a range of indices to collect — clippy's own
// suggested rewrite would change the element type.
#[allow(clippy::single_range_in_vec_init)]
fn wrap_paragraph_by_width(
    chars: &[char],
    advance_in: impl Fn(usize, Range<usize>) -> f32,
    start: usize,
    end: usize,
    max_width_px: Option<f32>,
    keep_nonbreaking_spaces: bool,
) -> Vec<Range<usize>> {
    if start >= end {
        return Vec::new();
    }
    let Some(max_width) = max_width_px.filter(|w| w.is_finite() && *w > 0.0) else {
        return vec![start..end];
    };

    let breakable_space = if keep_nonbreaking_spaces {
        is_rich_wrap_whitespace
    } else {
        char::is_whitespace
    };
    let can_hard_break = |at: usize| {
        !keep_nonbreaking_spaces
            || (!is_nonbreaking_space(chars[at - 1]) && !is_nonbreaking_space(chars[at]))
    };
    let mut lines = Vec::new();
    let mut pos = start;
    while pos < end {
        while pos < end && breakable_space(chars[pos]) {
            pos += 1;
        }
        if pos >= end {
            break;
        }

        let mut cursor = pos;
        let mut width = 0.0f32;
        let mut last_break: Option<usize> = None;
        while cursor < end {
            // The line's end is still open here; only its start is known.
            let advance = advance_in(cursor, pos..end);
            if width + advance > max_width && cursor > pos {
                break;
            }
            width += advance;
            if breakable_space(chars[cursor]) {
                last_break = Some(cursor);
            }
            cursor += 1;
        }

        if cursor >= end {
            lines.push(pos..end);
            break;
        }
        // The character the loop stopped on (`cursor`) is the one that
        // didn't fit — it was never added to `width` and so never got a
        // chance to be recorded as `last_break`. When that very character is
        // whitespace, the content before it already fits exactly as-is: break
        // here directly rather than falling back to an earlier (shorter)
        // `last_break`, which would wrap a word that actually fit onto the
        // next line.
        if breakable_space(chars[cursor]) {
            lines.push(pos..cursor);
            pos = cursor + 1;
            continue;
        }
        match last_break {
            Some(idx) if idx > pos => {
                lines.push(pos..idx);
                pos = idx + 1;
            }
            _ => {
                // Prefer a fitting boundary. If the glued group starts the
                // line and cannot fit, keep it together even if it overflows.
                // Ending here can change the advances, as in a cut ligature.
                let fits = |at: usize| {
                    let line = pos..at;
                    let width: f32 = line.clone().map(|i| advance_in(i, line.clone())).sum();
                    width <= max_width
                };
                let hard_end = (pos + 1..=cursor)
                    .rev()
                    .find(|&at| can_hard_break(at) && (at == pos + 1 || fits(at)))
                    .unwrap_or_else(|| {
                        (cursor + 1..end)
                            .find(|&at| breakable_space(chars[at]) || can_hard_break(at))
                            .unwrap_or(end)
                    });
                lines.push(pos..hard_end);
                pos = hard_end;
            }
        }
    }
    lines
}

/// Break text into lines using the advance returned for each character index.
/// Newlines always break the line. The result contains up to `max_lines`
/// source ranges and a flag indicating whether the caller should ellipsize
/// the final line. A zero line limit yields no ranges.
pub fn wrap_width_based(
    chars: &[char],
    advance_at: impl Fn(usize) -> f32,
    max_width_px: Option<f32>,
    max_lines: usize,
) -> (Vec<Range<usize>>, bool) {
    wrap_width_based_inner(chars, |i, _| advance_at(i), max_width_px, max_lines, false)
}

/// [`wrap_width_based`] for advances that depend on the line: `advance_in`
/// gets a character index and the range of the line that holds it.
pub(crate) fn wrap_line_dependent(
    chars: &[char],
    advance_in: impl Fn(usize, Range<usize>) -> f32,
    max_width_px: Option<f32>,
    max_lines: usize,
) -> (Vec<Range<usize>>, bool) {
    wrap_width_based_inner(chars, advance_in, max_width_px, max_lines, false)
}

/// Wrap rich text while retaining nonbreaking spaces and keeping the
/// characters on either side together, including during mid-word wrapping.
pub fn wrap_rich_width_based(
    chars: &[char],
    advance_at: impl Fn(usize) -> f32,
    max_width_px: Option<f32>,
) -> Vec<Range<usize>> {
    wrap_width_based_inner(chars, |i, _| advance_at(i), max_width_px, usize::MAX, true).0
}

fn wrap_width_based_inner(
    chars: &[char],
    advance_in: impl Fn(usize, Range<usize>) -> f32,
    max_width_px: Option<f32>,
    max_lines: usize,
    keep_nonbreaking_spaces: bool,
) -> (Vec<Range<usize>>, bool) {
    if max_lines == 0 {
        return (Vec::new(), !chars.is_empty());
    }

    let n = chars.len();
    let mut lines: Vec<Range<usize>> = Vec::new();
    let mut truncated = false;
    let mut para_start = 0usize;
    loop {
        let mut para_end = para_start;
        while para_end < n && chars[para_end] != '\n' {
            para_end += 1;
        }
        let para_lines = wrap_paragraph_by_width(
            chars,
            &advance_in,
            para_start,
            para_end,
            max_width_px,
            keep_nonbreaking_spaces,
        );
        if para_lines.is_empty() {
            lines.push(para_start..para_start);
        } else {
            lines.extend(para_lines);
        }
        if lines.len() > max_lines {
            truncated = true;
            lines.truncate(max_lines);
            break;
        }
        if para_end >= n {
            break;
        }
        para_start = para_end + 1;
    }
    (lines, truncated)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nonbreaking_spaces_glue_rich_text_and_keep_legacy_plain_wraps() {
        for space in ['\u{00a0}', '\u{202f}', '\u{2007}'] {
            let chars = ['A', space, 'B'];
            assert_eq!(
                wrap_rich_width_based(&chars, |_| 1.0, Some(1.0)),
                std::slice::from_ref(&(0..3))
            );
            assert_eq!(
                wrap_width_based(&chars, |_| 1.0, Some(1.0), usize::MAX),
                (vec![0..1, 2..3], false)
            );
            let leading = [space, 'B'];
            assert_eq!(
                wrap_rich_width_based(&leading, |_| 1.0, Some(1.0)),
                std::slice::from_ref(&(0..2))
            );
            assert_eq!(
                wrap_width_based(&leading, |_| 1.0, Some(1.0), usize::MAX).0,
                std::slice::from_ref(&(1..2))
            );
        }
    }
}
