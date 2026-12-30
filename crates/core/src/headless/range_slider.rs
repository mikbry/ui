//! Two thumbs on one stepped scale: the two-thumb case of [`SliderValues`].
use super::{SliderTrack, SliderValues};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RangeSlider {
    min: f32,
    max: f32,
    step: f32,
    values: [f32; 2],
    active: Option<usize>,
    held: Option<(usize, f32)>,
}

impl RangeSlider {
    pub fn new(min: f32, max: f32, step: f32, values: [f32; 2]) -> Self {
        let model = SliderValues::new(min, max, step, &values);
        Self {
            min: model.min(),
            max: model.max(),
            step: model.step(),
            values: [model.values()[0], model.values()[1]],
            active: None,
            held: None,
        }
    }
    fn model(&self) -> SliderValues {
        let mut model = SliderValues::new(self.min, self.max, self.step, &self.values);
        model.resume(&self.values, self.active, self.held);
        model
    }
    fn keep(&mut self, model: &SliderValues) {
        self.values = [model.values()[0], model.values()[1]];
        self.active = model.last_used();
        self.held = model.held();
    }
    pub fn values(&self) -> [f32; 2] {
        self.values
    }
    pub fn bounds(&self) -> [f32; 2] {
        [self.min, self.max]
    }
    /// The thumb used last.
    pub fn active(&self) -> usize {
        self.active.unwrap_or(0)
    }
    pub fn fractions(&self) -> [f32; 2] {
        self.values.map(|v| (v - self.min) / (self.max - self.min))
    }
    /// A pointer at `fraction` of the whole track, with thumbs `handle_fraction`
    /// of it long: a press when `start`, else a drag of the thumb it took.
    pub fn drag(&mut self, fraction: f32, handle_fraction: f32, start: bool) {
        if !(0.0..1.0).contains(&handle_fraction) {
            return;
        }
        let track = SliderTrack {
            length: 1.0,
            thumb: handle_fraction,
            reach: handle_fraction / 2.0,
        };
        let mut model = self.model();
        let moved = if start {
            model.press(fraction, track)
        } else {
            model.drag(fraction, track)
        };
        if moved.is_some() {
            self.keep(&model);
        }
    }
    pub fn key(&mut self, endpoint: usize, key: &str) -> bool {
        let mut model = self.model();
        let known = model.key(endpoint, key, false);
        if known {
            self.keep(&model);
        }
        known
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn coincident_endpoints_part_and_a_drag_pushes() {
        let mut range = RangeSlider::new(0., 100., 1., [0., 0.]);
        // On both hit areas: the later thumb, which can move up.
        range.drag(0.02, 0.04, true);
        assert_eq!(range.active(), 1);
        range.drag(0.6, 0.04, false);
        assert_eq!(range.values(), [0., 60.]);
        assert!(range.key(1, "End"));
        range.drag(0.97, 0.04, true);
        assert_eq!(range.values(), [0., 100.]);
        assert_eq!(range.active(), 1);
    }
    #[test]
    fn a_drag_pushes_the_other_endpoint_and_keys_stop_at_it() {
        let mut range = RangeSlider::new(0., 1000., 10., [800., 200.]);
        range.drag(0.334, 0., true);
        assert_eq!(range.values(), [330., 800.]);
        range.drag(1., 0., false);
        assert_eq!(range.values(), [1000., 1000.]);
        range.drag(0.5, 0., false);
        assert_eq!(range.values(), [500., 1000.]);
        assert!(range.key(1, "Home"));
        assert_eq!(range.values(), [500., 500.]);
        assert!(range.key(1, "PageUp"));
        assert!(range.key(0, "ArrowLeft"));
        assert_eq!(range.values(), [490., 600.]);
        assert!(!range.key(2, "Home"));
        assert!(!range.key(1, "Tab"));
    }
}
