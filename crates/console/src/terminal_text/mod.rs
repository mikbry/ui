//! Terminal column measurements and cluster-safe clipping for Console.
//!
//! Boundaries use Unicode 17.0 extended graphemes. Column widths use the
//! narrow interpretation of East Asian Ambiguous characters. Callers still
//! decide how to sanitize controls before printing.

mod grapheme;
mod tables;
mod width;

fn lookup<T: Copy>(ch: char, ranges: &[(u32, u32, T)]) -> Option<T> {
    let ch = ch as u32;
    let index = ranges.partition_point(|&(_, end, _)| end < ch);
    ranges
        .get(index)
        .filter(|&&(start, _, _)| start <= ch)
        .map(|&(_, _, value)| value)
}

fn contains(ch: char, ranges: &[(u32, u32)]) -> bool {
    let ch = ch as u32;
    let index = ranges.partition_point(|&(_, end)| end < ch);
    ranges.get(index).is_some_and(|&(start, _)| start <= ch)
}

pub(crate) fn grapheme_indices(text: &str) -> impl Iterator<Item = (usize, &str)> {
    grapheme::GraphemeIndices::new(text)
}

pub(crate) fn graphemes(text: &str) -> impl Iterator<Item = &str> {
    grapheme_indices(text).map(|(_, cluster)| cluster)
}

pub(crate) use width::cluster_width;

/// Measures printable text in terminal columns, using the renderer's width
/// policy. Sanitize or remove terminal controls before displaying the text.
pub fn column_width(text: &str) -> usize {
    graphemes(text).map(cluster_width).sum()
}

/// Returns the longest leading run of whole graphemes within `columns`.
/// Sanitize or remove terminal controls before displaying the result.
pub fn clip_to_columns(text: &str, columns: usize) -> &str {
    prefix(text, columns, cluster_width).0
}

/// Keep the longest whole-grapheme suffix that fits before a visible caret.
pub(crate) fn suffix_to_columns(text: &str, columns: usize) -> &str {
    let mut remaining = column_width(text);
    for (offset, cluster) in grapheme_indices(text) {
        if remaining <= columns {
            return &text[offset..];
        }
        remaining -= cluster_width(cluster);
    }
    ""
}

/// Table and sidebar layout retains its permissive emoji-join policy.
pub(crate) fn display_width(text: &str) -> usize {
    graphemes(text).map(width::layout_cluster_width).sum()
}

pub(crate) fn fit_to_width(text: &str, columns: usize) -> String {
    fit(text, columns, width::layout_cluster_width)
}

/// Pad or ellipsize a painted row using the same cells as the presenter.
pub(crate) fn fit_to_columns(text: &str, columns: usize) -> String {
    fit(text, columns, cluster_width)
}

fn fit(text: &str, columns: usize, width: fn(&str) -> usize) -> String {
    let natural: usize = graphemes(text).map(width).sum();
    if natural <= columns {
        return format!("{text}{}", " ".repeat(columns - natural));
    }
    if columns == 0 {
        return String::new();
    }
    let (clipped, used) = prefix(text, columns - 1, width);
    format!("{clipped}{}…", " ".repeat(columns - 1 - used))
}

fn prefix(text: &str, columns: usize, width: fn(&str) -> usize) -> (&str, usize) {
    let mut used = 0;
    for (offset, cluster) in grapheme_indices(text) {
        let next = width(cluster);
        if next > columns - used {
            return (&text[..offset], used);
        }
        used += next;
    }
    (text, used)
}

#[cfg(test)]
mod tests;
