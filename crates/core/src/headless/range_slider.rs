//! Two ordered endpoints on one stepped scale. Keep the chosen endpoint
//! for the entire drag, even when it reaches the other endpoint.
use super::{
    traits::{HeadlessComponent, KeyboardInteractable},
    Slider, SliderState,
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RangeSlider {
    endpoints: [SliderState; 2],
    active: usize,
}

impl RangeSlider {
    pub fn new(min: f32, max: f32, step: f32, values: [f32; 2]) -> Self {
        let mut endpoints = values.map(|v| {
            *Slider::builder()
                .min(min)
                .max(max)
                .step(step)
                .value(v)
                .build()
                .state()
        });
        if endpoints[0].value > endpoints[1].value {
            endpoints.swap(0, 1);
        }
        Self {
            endpoints,
            active: 0,
        }
    }
    pub fn values(&self) -> [f32; 2] {
        self.endpoints.map(|e| e.value)
    }
    pub fn bounds(&self) -> [f32; 2] {
        [self.endpoints[0].min, self.endpoints[0].max]
    }
    pub fn active(&self) -> usize {
        self.active
    }
    pub fn fractions(&self) -> [f32; 2] {
        self.endpoints.map(|e| (e.value - e.min) / (e.max - e.min))
    }
    fn update(&mut self, mutate: impl FnOnce(&mut Slider)) {
        let e = self.endpoints[self.active];
        let mut slider = Slider::builder()
            .min(e.min)
            .max(e.max)
            .step(e.step)
            .value(e.value)
            .build();
        mutate(&mut slider);
        let [lo, hi] = self.values();
        self.endpoints[self.active].value = if self.active == 0 {
            slider.value().min(hi)
        } else {
            slider.value().max(lo)
        };
    }
    pub fn drag(&mut self, fraction: f32, start: bool) {
        if !fraction.is_finite() {
            return;
        }
        if start {
            let [lo, hi] = self.fractions();
            self.active = usize::from(fraction >= (lo + hi) * 0.5);
        }
        self.update(|slider| slider.set_fraction(fraction));
    }
    pub fn key(&mut self, endpoint: usize, key: &str) -> bool {
        if endpoint > 1
            || !matches!(
                key,
                "ArrowRight"
                    | "ArrowLeft"
                    | "ArrowUp"
                    | "ArrowDown"
                    | "PageUp"
                    | "PageDown"
                    | "Home"
                    | "End"
            )
        {
            return false;
        }
        self.active = endpoint;
        self.update(|s| s.handle_key_down(key));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drag_preserves_identity_and_keys_respect_other_endpoint() {
        let mut range = RangeSlider::new(0., 1000., 10., [800., 200.]);
        range.drag(0.334, true);
        assert_eq!(range.values(), [330., 800.]);
        range.drag(1., false);
        assert_eq!(range.values(), [800., 800.]);
        range.drag(0.5, false);
        assert_eq!(range.values(), [500., 800.]);
        assert!(range.key(1, "Home"));
        assert_eq!(range.values(), [500., 500.]);
        assert!(range.key(1, "PageUp"));
        assert!(range.key(0, "ArrowLeft"));
        assert_eq!(range.values(), [490., 600.]);
        assert!(!range.key(2, "Home"));
        assert!(!range.key(1, "Tab"));
    }
}
