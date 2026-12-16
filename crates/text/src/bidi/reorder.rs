//! L2 reordering and visual level runs.

use std::ops::Range;

/// A maximal same-level run of a line, as UTF-8 byte offsets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LevelRun {
    pub range: Range<usize>,
    pub level: u8,
}

/// Rule L2: visual-to-logical permutation for per-item `levels`.
pub fn reorder_visual(levels: &[u8]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..levels.len()).collect();
    let Some(&max) = levels.iter().max() else {
        return order;
    };
    let Some(min_odd) = levels.iter().copied().filter(|l| l % 2 == 1).min() else {
        return order;
    };
    for level in (min_odd..=max).rev() {
        let mut p = 0;
        while p < order.len() {
            if levels[order[p]] >= level {
                let s = p;
                while p < order.len() && levels[order[p]] >= level {
                    p += 1;
                }
                order[s..p].reverse();
            } else {
                p += 1;
            }
        }
    }
    order
}

pub(super) fn visual_runs(text: &str, line: Range<usize>, levels: &[u8]) -> Vec<LevelRun> {
    let mut runs: Vec<LevelRun> = Vec::new();
    for (i, c) in text[line.clone()].char_indices() {
        let level = levels[i];
        let range = line.start + i..line.start + i + c.len_utf8();
        match runs.last_mut() {
            Some(last) if last.level == level => last.range.end = range.end,
            _ => runs.push(LevelRun { range, level }),
        }
    }
    let run_levels: Vec<u8> = runs.iter().map(|r| r.level).collect();
    reorder_visual(&run_levels)
        .into_iter()
        .map(|i| runs[i].clone())
        .collect()
}
