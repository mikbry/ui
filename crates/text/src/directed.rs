//! The order of text in a given base direction, for the layouts that place a
//! glyph for each character.

use std::ops::Range;
use std::sync::Arc;

use crate::bidi::{bidi_class, reorder_visual, BaseDirection, BidiClass, BidiInfo};
use crate::{LayoutRun, TextCluster};

pub(crate) struct Directed {
    /// Of the text, or of the source that it is a part of.
    info: Arc<BidiInfo>,
    /// The byte in `info` of each character of the text, and of its end.
    at: Vec<usize>,
}

impl Directed {
    /// `None` if the text is laid out as it is written.
    pub(crate) fn of(text: &str, base: BaseDirection) -> Option<Self> {
        let reorders = |c| {
            use BidiClass::{AL, AN, FSI, R, RLE, RLI, RLO};
            matches!(bidi_class(c), R | AL | AN | RLE | RLO | RLI | FSI)
        };
        match base {
            BaseDirection::Auto => None,
            BaseDirection::Ltr if !text.chars().any(reorders) => None,
            _ => Some(Self::over(
                Arc::new(BidiInfo::new(text, base)),
                0..text.len(),
            )),
        }
    }

    /// The part at `bytes` of this text, with the levels it has here.
    pub(crate) fn part(&self, bytes: Range<usize>) -> Self {
        let start = self.at[0];
        Self::over(
            Arc::clone(&self.info),
            start + bytes.start..start + bytes.end,
        )
    }

    /// The text at `bytes` of the source of `info`.
    fn over(info: Arc<BidiInfo>, bytes: Range<usize>) -> Self {
        let at = info.text()[bytes.clone()]
            .char_indices()
            .map(|(at, _)| bytes.start + at)
            .chain([bytes.end])
            .collect();
        Self { info, at }
    }

    /// The level of the character `index`, before the rules of its line.
    pub(crate) fn level(&self, index: usize) -> u8 {
        self.info.levels()[self.at[index]]
    }

    /// The levels of a line of characters.
    fn line_levels(&self, chars: Range<usize>) -> Vec<u8> {
        let mut levels = Vec::with_capacity(chars.len());
        let mut start = chars.start;
        // Only a line feed ends a line here; other separators end paragraphs.
        while start < chars.end {
            let paragraph = self.info.paragraph_at(self.at[start]);
            let paragraph_end = paragraph.expect("a character of the text").range.end;
            let end = (start + 1..chars.end)
                .find(|&at| self.at[at] >= paragraph_end)
                .unwrap_or(chars.end);
            let bytes = self.info.line_levels(self.at[start]..self.at[end]);
            levels.extend((start..end).map(|at| bytes[self.at[at] - self.at[start]]));
            start = end;
        }
        levels
    }

    /// The glyphs of a line from left to right. `glyphs` has one for each of
    /// `kept` characters from `first`, then those of an ellipsis.
    pub(crate) fn reorder<T: Copy>(&self, first: usize, kept: usize, glyphs: &[T]) -> Vec<T> {
        let mut levels = self.line_levels(first..first + kept);
        let paragraph = self.info.paragraph_at(self.at[first]);
        levels.resize(glyphs.len(), paragraph.map_or(0, |p| p.level));
        reorder_visual(&levels)
            .into_iter()
            .map(|at| glyphs[at])
            .collect()
    }

    /// `clusters` of the text, one for each character if `None`, with the
    /// levels they have on the lines of `runs`.
    pub(crate) fn clusters(
        &self,
        runs: &[LayoutRun],
        clusters: Option<Arc<[TextCluster]>>,
    ) -> Arc<[TextCluster]> {
        let count = self.at.len() - 1;
        let mut levels: Vec<u8> = (0..count).map(|at| self.level(at)).collect();
        for line in runs.chunk_by(|a, b| a.line_y_baseline_px == b.line_y_baseline_px) {
            let shown = || {
                line.iter()
                    .flat_map(|run| &run.glyphs)
                    .map(|glyph| glyph.cluster as usize)
                    .filter(|&at| at < count)
            };
            if let (Some(first), Some(last)) = (shown().min(), shown().max()) {
                levels[first..=last].copy_from_slice(&self.line_levels(first..last + 1));
            }
        }
        let start = self.at[0];
        match clusters {
            Some(clusters) => clusters
                .iter()
                .map(|cluster| {
                    let at = self
                        .at
                        .partition_point(|&at| at < start + cluster.bytes.start);
                    TextCluster {
                        bytes: cluster.bytes.clone(),
                        level: levels.get(at).copied().unwrap_or(cluster.level),
                    }
                })
                .collect(),
            None => levels
                .into_iter()
                .enumerate()
                .map(|(at, level)| TextCluster {
                    bytes: self.at[at] - start..self.at[at + 1] - start,
                    level,
                })
                .collect(),
        }
    }
}
