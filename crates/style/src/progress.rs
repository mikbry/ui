//! Shared appearance of an ordinary progress track and its optional labels.
use crate::element::{InlineRadii, Paint, Paragraph, Surface};
use crate::motion::cubic_bezier;

pub struct ProgressRecipe {
    pub root: &'static str,
    pub compact_frame: &'static str,
    pub compact_percent: u8,
    pub controls: &'static str,
    pub max_width: u32,
    pub row: &'static str,
    pub label: &'static str,
    pub value: &'static str,
    pub caption_rhythm: Paragraph,
    pub track: &'static str,
    pub part: &'static str,
    pub height: u32,
    pub gap: u32,
    pub background: Surface,
    pub indicator: Surface,
}

impl ProgressRecipe {
    /// Match the logical outer edge of the clipped track. The moving
    /// interior edge stays straight until the range is complete.
    pub fn indicator_radii(&self, complete: bool) -> InlineRadii {
        InlineRadii {
            start: self.background.radius,
            end: if complete {
                self.background.radius
            } else {
                self.indicator.radius
            },
        }
    }
}

pub fn progress() -> ProgressRecipe {
    ProgressRecipe {
        root: "flex flex-col",
        compact_frame: "flex items-center",
        compact_percent: 60,
        controls: "flex flex-col w-full max-w-96 gap-4",
        max_width: 384,
        row: "flex items-center",
        label: "text-sm font-medium",
        value: "text-sm text-muted-foreground",
        caption_rhythm: Paragraph {
            line_height_em: 20. / 14.,
            balance: false,
        },
        track: "flex items-center",
        part: "flex",
        height: 4,
        gap: 12,
        background: Surface {
            fill: Paint::Muted,
            radius: 2.,
            stroke: None,
        },
        indicator: Surface {
            fill: Paint::Primary,
            radius: 0.,
            stroke: None,
        },
    }
}

/// The indicator interpolates independently from the accessible value.
#[derive(Clone, Copy, PartialEq)]
pub struct FillTransition {
    start: f32,
    end: f32,
    elapsed: std::time::Duration,
}

impl FillTransition {
    const DURATION: std::time::Duration = std::time::Duration::from_millis(150);

    pub fn new(start: f32, end: f32) -> Self {
        Self {
            start,
            end,
            elapsed: std::time::Duration::ZERO,
        }
    }

    pub fn next_frame(self) -> std::time::Duration {
        (Self::DURATION - self.elapsed).min(std::time::Duration::from_millis(16))
    }

    pub fn advance(&mut self, elapsed: std::time::Duration) -> bool {
        self.elapsed = self.elapsed.saturating_add(elapsed).min(Self::DURATION);
        self.elapsed < Self::DURATION
    }

    pub fn fraction(self) -> f32 {
        if self.elapsed.is_zero() {
            return self.start;
        }
        if self.elapsed == Self::DURATION {
            return self.end;
        }
        let time = self.elapsed.as_secs_f32() / Self::DURATION.as_secs_f32();
        // CSS transition-timing-function cubic-bezier(.4, 0, .2, 1).
        self.start + (self.end - self.start) * cubic_bezier([0.4, 0., 0.2, 1.], time)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The curve written out as its polynomials for these control points.
    #[test]
    fn the_fill_keeps_its_curve() {
        for millis in 0..=150 {
            let time = millis as f32 / 150.;
            let (mut lo, mut hi) = (0., 1.);
            for _ in 0..15 {
                let t = (lo + hi) * 0.5;
                if t * (1.2 + t * (-1.8 + 1.6 * t)) < time {
                    lo = t;
                } else {
                    hi = t;
                }
            }
            let t: f32 = (lo + hi) * 0.5;
            let mut fill = FillTransition::new(20., 70.);
            fill.advance(std::time::Duration::from_millis(millis));
            let expected = 20. + 50. * t * t * (3. - 2. * t);
            assert!((fill.fraction() - expected).abs() < 1e-3, "{millis} ms");
        }
    }
}
