//! Any number of thumbs on one stepped scale, kept in ascending order. Keys
//! stop a thumb at its neighbours. A pointer pushes them along.

use mikui_runtime::view_geometry::Along;

/// The large step, in steps, unless an amount is set.
const PAGE_STEP_FACTOR: f32 = 10.0;

/// Distances this close, in pixels, are a tie.
const TIE: f32 = 1e-3;

/// What a host knows of a slider on screen, along its main axis, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliderTrack {
    pub length: f32,
    /// A thumb's length.
    pub thumb: f32,
    /// How far from a thumb's centre a press still takes hold of it.
    pub reach: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SliderValues {
    min: f32,
    max: f32,
    step: f32,
    large_step: f32,
    values: Vec<f32>,
    last_used: Option<usize>,
    /// The thumb a pointer holds, and how far past its centre.
    held: Option<(usize, f32)>,
}

impl SliderValues {
    /// Degenerate input is guarded: `max <= min` widens `max` to `min + 1`, a
    /// step that is not positive is a hundredth of the range, and no values
    /// give one thumb at `min`. Values are snapped and sorted.
    pub fn new(min: f32, max: f32, step: f32, values: &[f32]) -> Self {
        let max = if max > min { max } else { min + 1.0 };
        let step = if step > 0.0 {
            step
        } else {
            (max - min) / 100.0
        };
        let mut scale = Self {
            min,
            max,
            step,
            large_step: step * PAGE_STEP_FACTOR,
            values: Vec::new(),
            last_used: None,
            held: None,
        };
        let values = if values.is_empty() {
            &[min][..]
        } else {
            values
        };
        scale.values = values.iter().map(|&value| scale.snap(value)).collect();
        scale.values.sort_by(f32::total_cmp);
        scale
    }

    /// The amount of a large step. One that is not positive keeps the default.
    pub fn with_large_step(mut self, amount: f32) -> Self {
        if amount > 0.0 {
            self.large_step = amount;
        }
        self
    }

    /// What a user did with the thumbs, from an earlier model of the same
    /// slider. The values are snapped to this scale.
    pub(crate) fn resume(
        &mut self,
        values: &[f32],
        last_used: Option<usize>,
        held: Option<(usize, f32)>,
    ) {
        if values.len() != self.values.len() {
            return;
        }
        self.values = values.iter().map(|&value| self.snap(value)).collect();
        self.last_used = last_used.filter(|&i| i < values.len());
        self.held = held.filter(|&(i, _)| i < values.len());
    }

    pub(crate) fn held(&self) -> Option<(usize, f32)> {
        self.held
    }

    pub fn min(&self) -> f32 {
        self.min
    }

    pub fn max(&self) -> f32 {
        self.max
    }

    pub fn step(&self) -> f32 {
        self.step
    }

    pub fn large_step(&self) -> f32 {
        self.large_step
    }

    pub fn values(&self) -> &[f32] {
        &self.values
    }

    /// The thumb used last, which lies on top of one with the same value.
    pub fn last_used(&self) -> Option<usize> {
        self.last_used
    }

    /// Note that thumb `index` was used.
    pub fn mark_used(&mut self, index: usize) {
        if index < self.values.len() {
            self.last_used = Some(index);
        }
    }

    /// Thumb `index`'s value as a fraction of the range.
    pub fn fraction(&self, index: usize) -> f32 {
        let span = self.max - self.min;
        self.values
            .get(index)
            .filter(|_| span > 0.0)
            .map_or(0.0, |value| (value - self.min) / span)
    }

    /// Clamp, then take the nearest step from `min`. Both ends stay reachable
    /// when the step does not divide the range. The result has no more decimals
    /// than the step and `min`, so that no float noise is reported.
    pub fn snap(&self, value: f32) -> f32 {
        if value.is_nan() {
            return self.min;
        }
        let clamped = value.clamp(self.min, self.max);
        if clamped == self.min || clamped == self.max || self.step <= 0.0 {
            return clamped;
        }
        let steps = ((clamped - self.min) / self.step).round();
        let at = self.min + steps * self.step;
        let decimals = |x: f32| x.to_string().split_once('.').map_or(0, |(_, d)| d.len());
        let scale = 10f64.powi(decimals(self.step).max(decimals(self.min)).min(15) as i32);
        let at = ((f64::from(at) * scale).round() / scale) as f32;
        at.clamp(self.min, self.max)
    }

    /// Move thumb `index`, no further than its neighbours. True if it moved.
    pub fn set(&mut self, index: usize, value: f32) -> bool {
        let Some(&old) = self.values.get(index) else {
            return false;
        };
        let lo = index.checked_sub(1).map_or(self.min, |i| self.values[i]);
        let hi = self.values.get(index + 1).copied().unwrap_or(self.max);
        self.values[index] = self.snap(value).clamp(lo, hi);
        self.last_used = Some(index);
        self.values[index] != old
    }

    /// Move thumb `index` and push the thumbs in its way.
    fn push(&mut self, index: usize, value: f32) {
        let value = self.snap(value);
        self.values[index] = value;
        for (other, at) in self.values.iter_mut().enumerate() {
            if (other < index && *at > value) || (other > index && *at < value) {
                *at = value;
            }
        }
    }

    fn value_at(&self, position: f32, track: SliderTrack) -> f32 {
        let fraction = Along::fraction_at(position, track.length, track.thumb);
        self.min + fraction.clamp(0.0, 1.0) * (self.max - self.min)
    }

    /// A press at `fraction` of the track, from the start of the scale, not
    /// clamped. On a thumb or its hit area it takes hold and moves nothing.
    /// Elsewhere the nearest thumb comes to the pointer. Returns the thumb.
    pub fn press(&mut self, fraction: f32, track: SliderTrack) -> Option<usize> {
        if !fraction.is_finite() || !track.length.is_finite() || track.length <= 0.0 {
            return None;
        }
        let position = fraction * track.length;
        let centers: Vec<f32> = (0..self.values.len())
            .map(|i| track.thumb / 2.0 + self.fraction(i) * (track.length - track.thumb))
            .collect();
        let under: Vec<usize> = (0..centers.len())
            .filter(|&i| (position - centers[i]).abs() <= track.reach)
            .collect();
        // Under the pointer lies the thumb used last, else the last one.
        let topmost = self
            .last_used
            .filter(|i| under.contains(i))
            .or_else(|| under.last().copied());
        let index = if let Some(mut index) = topmost {
            // At the end only the first of the thumbs there can move away.
            while index > 0 && self.values[index] == self.max && self.values[index - 1] == self.max
            {
                index -= 1;
            }
            self.held = Some((index, position - centers[index]));
            index
        } else {
            let mut nearest = 0;
            for i in 1..centers.len() {
                if (position - centers[i]).abs() <= (position - centers[nearest]).abs() + TIE {
                    nearest = i;
                }
            }
            self.held = Some((nearest, 0.0));
            self.push(nearest, self.value_at(position, track));
            nearest
        };
        self.last_used = Some(index);
        Some(index)
    }

    /// The held thumb follows the pointer, at the distance it was taken at.
    pub fn drag(&mut self, fraction: f32, track: SliderTrack) -> Option<usize> {
        let (index, grab) = self.held?;
        if !fraction.is_finite() || !track.length.is_finite() || track.length <= 0.0 {
            return None;
        }
        self.push(index, self.value_at(fraction * track.length - grab, track));
        self.last_used = Some(index);
        Some(index)
    }

    /// A key, by its name, on thumb `index`. `rtl` swaps left and right.
    /// False for a key that is not the slider's.
    pub fn key(&mut self, index: usize, key: &str, rtl: bool) -> bool {
        let Some(&value) = self.values.get(index) else {
            return false;
        };
        let (shift, name) = match key.strip_prefix("Shift+") {
            Some(name) => (true, name),
            None => (false, key),
        };
        if shift && !name.starts_with("Arrow") {
            return false;
        }
        let name = match (rtl, name) {
            (true, "ArrowLeft") => "ArrowRight",
            (true, "ArrowRight") => "ArrowLeft",
            _ => name,
        };
        let amount = if shift || name.starts_with("Page") {
            self.large_step
        } else {
            self.step
        };
        let target = match name {
            "ArrowRight" | "ArrowUp" | "PageUp" => value + amount,
            "ArrowLeft" | "ArrowDown" | "PageDown" => self.back(value, amount),
            "Home" => self.min,
            "End" => self.max,
            _ => return false,
        };
        self.set(index, target);
        true
    }

    /// `amount` below `value`. From an end that is off the step grid, the short
    /// last interval counts as one step.
    fn back(&self, value: f32, amount: f32) -> f32 {
        if value != self.max {
            return value - amount;
        }
        let last = ((self.max - self.min) / self.step).floor();
        let index = if self.min + last * self.step < self.max {
            last + 1.0
        } else {
            last
        };
        self.min + (index - amount / self.step) * self.step
    }
}
