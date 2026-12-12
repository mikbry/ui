//! Line breaking for text with variable glyph advances.

use std::ops::Range;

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
    advance_at: impl Fn(usize) -> f32,
    start: usize,
    end: usize,
    max_width_px: Option<f32>,
) -> Vec<Range<usize>> {
    if start >= end {
        return Vec::new();
    }
    let Some(max_width) = max_width_px.filter(|w| w.is_finite() && *w > 0.0) else {
        return vec![start..end];
    };

    let mut lines = Vec::new();
    let mut pos = start;
    while pos < end {
        while pos < end && chars[pos].is_whitespace() {
            pos += 1;
        }
        if pos >= end {
            break;
        }

        let mut cursor = pos;
        let mut width = 0.0f32;
        let mut last_break: Option<usize> = None;
        while cursor < end {
            let advance = advance_at(cursor);
            if width + advance > max_width && cursor > pos {
                break;
            }
            width += advance;
            if chars[cursor].is_whitespace() {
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
        if chars[cursor].is_whitespace() {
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
                let hard_end = cursor.max(pos + 1);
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
        let para_lines =
            wrap_paragraph_by_width(chars, &advance_at, para_start, para_end, max_width_px);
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
