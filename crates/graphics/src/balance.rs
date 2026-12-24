//! Balanced lines: the narrowest wrapping width that keeps the number of lines
//! the full width gives. The text keeps its box, and its lines are aligned in
//! the full width.

use std::cell::RefCell;
use std::collections::HashMap;

use mikui_text::{LayoutRun, LayoutSpec, TextSystem};

/// Searches remembered before the cache starts again.
const CAPACITY: usize = 512;
/// Width, in pixels, at which the search stops.
const PRECISION_PX: f32 = 0.25;

/// What a result depends on: the fonts, their metrics, the width, the line
/// limit and the text.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct Key {
    /// The text system's font revision and the layout spec.
    font: String,
    width: u32,
    max_lines: usize,
    text: String,
}

impl Key {
    /// `None` for a text system that does not track its fonts, whose results
    /// are then not remembered.
    pub fn new(
        system: &dyn TextSystem,
        spec: &LayoutSpec,
        width: f32,
        max_lines: usize,
        text: String,
    ) -> Option<Self> {
        let revision = system.font_registry_revision()?;
        Some(Self {
            font: format!("{revision:?} {spec:?}"),
            width: width.to_bits(),
            max_lines,
            text,
        })
    }
}

thread_local! {
    static CACHE: RefCell<HashMap<Key, Option<f32>>> = RefCell::default();
}

fn count_layout() {
    #[cfg(test)]
    counter::LAYOUTS.with(|layouts| layouts.set(layouts.get() + 1));
}

/// Layouts the searches on this thread have asked for.
#[cfg(test)]
pub(crate) mod counter {
    thread_local! {
        pub(crate) static LAYOUTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }
}

/// The width to wrap at, or `None` to keep `width`: for one line, and for more
/// than `max_lines`, where a browser stops balancing. `lines` counts the lines
/// at a width and `floor` is the widest part that may not be broken.
pub(crate) fn wrap_width(
    key: Option<Key>,
    width: f32,
    max_lines: usize,
    floor: impl FnOnce() -> f32,
    lines: impl Fn(f32) -> usize,
) -> Option<f32> {
    if let Some(found) = key
        .as_ref()
        .and_then(|key| CACHE.with(|cache| cache.borrow().get(key).copied()))
    {
        return found;
    }
    let found = search(width, max_lines, floor, lines);
    if let Some(key) = key {
        CACHE.with(|cache| {
            let mut cache = cache.borrow_mut();
            if cache.len() >= CAPACITY {
                cache.clear();
            }
            cache.insert(key, found);
        });
    }
    found
}

fn search(
    width: f32,
    max_lines: usize,
    floor: impl FnOnce() -> f32,
    lines: impl Fn(f32) -> usize,
) -> Option<f32> {
    if !(width.is_finite() && width > 0.0) {
        return None;
    }
    let lines = |width| {
        count_layout();
        lines(width)
    };
    let count = lines(width);
    if count < 2 || count > max_lines {
        return None;
    }
    // `high` always keeps the count; a layout may round, so it is returned.
    // The floor comes from a layout of its own.
    count_layout();
    let mut low = (floor() + 0.01).min(width);
    let mut high = width;
    if lines(low) == count {
        return Some(low);
    }
    while high - low > PRECISION_PX {
        let middle = (low + high) * 0.5;
        if lines(middle) <= count {
            high = middle;
        } else {
            low = middle;
        }
    }
    (high < width).then_some(high)
}

/// The number of visual lines of a layout. One line may hold several runs.
pub(crate) fn line_count(runs: &[LayoutRun]) -> usize {
    let mut baselines: Vec<f32> = Vec::new();
    for run in runs {
        if !baselines
            .iter()
            .any(|b| (*b - run.line_y_baseline_px).abs() < f32::EPSILON)
        {
            baselines.push(run.line_y_baseline_px);
        }
    }
    baselines.len()
}

/// The widest part of `text` with no break opportunity, from the glyphs of its
/// unwrapped layout. Balancing narrower than this would split a word.
pub(crate) fn widest_word(text: &str, runs: &[LayoutRun]) -> f32 {
    let mut advances = vec![0.0_f32; text.chars().count()];
    for glyph in runs.iter().flat_map(|run| &run.glyphs) {
        if let Some(advance) = advances.get_mut(glyph.cluster as usize) {
            *advance += glyph.x_advance_px;
        }
    }
    let (mut widest, mut word) = (0.0_f32, 0.0_f32);
    for (ch, advance) in text.chars().zip(advances) {
        if ch.is_whitespace() {
            word = 0.0;
            continue;
        }
        word += advance;
        widest = widest.max(word);
        // The wrappers break at spaces only, not after a hyphen. Between
        // ideographs their split of a long word is a break like any other.
        if ch >= '\u{2e80}' {
            word = 0.0;
        }
    }
    widest
}

#[cfg(test)]
mod tests {
    use super::*;

    // Ten words 10 wide with no space: the lines at a width.
    fn lines(width: f32) -> usize {
        10_usize.div_ceil((width / 10.0).floor().max(1.0) as usize)
    }

    #[test]
    fn narrowest_width_that_keeps_the_line_count() {
        // Greedy at 80: 8 + 2. Two lines need 5 words a line.
        let found = wrap_width(None, 80.0, 6, || 10.0, lines).unwrap();
        assert!((50.0..50.25).contains(&found), "{found}");
        assert_eq!(lines(found), lines(80.0));
        assert_eq!(lines(found - PRECISION_PX), 3);
    }

    #[test]
    fn a_width_the_caller_rejects_is_not_chosen() {
        // As for rich text that is taller at the narrower width.
        let rejecting = |width| {
            if width < 65.0 {
                usize::MAX
            } else {
                lines(width)
            }
        };
        let found = wrap_width(None, 80.0, 6, || 10.0, rejecting).unwrap();
        assert!((65.0..65.25).contains(&found), "{found}");
    }

    #[test]
    fn one_line_and_more_than_the_limit_are_left_alone() {
        assert_eq!(wrap_width(None, 100.0, 6, || 10.0, lines), None);
        assert_eq!(wrap_width(None, 10.0, 6, || 10.0, lines), None);
        assert_eq!(wrap_width(None, 40.0, 2, || 10.0, lines), None);
    }

    #[test]
    fn the_search_does_not_go_below_the_widest_word() {
        assert_eq!(wrap_width(None, 80.0, 6, || 60.0, lines), Some(60.01));
    }
}
