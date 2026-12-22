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
    captured: usize,
    grab_offset: f32,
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
            captured: 0,
            grab_offset: 0.,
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
    /// Handle extents and pointer positions are fractions of the entire track.
    /// Two handles occupy fixed space, so even coincident values have distinct centers.
    pub fn drag(&mut self, fraction: f32, handle_fraction: f32, start: bool) {
        if !fraction.is_finite() || !(0.0..0.5).contains(&handle_fraction) {
            return;
        }
        let travel = 1.0 - 2.0 * handle_fraction;
        let origin = |index: usize| (index as f32 + 0.5) * handle_fraction;
        if start {
            let [lo, hi] = self.fractions();
            let centers = [origin(0) + lo * travel, origin(1) + hi * travel];
            self.captured = usize::from(fraction >= (centers[0] + centers[1]) * 0.5);
            let delta = fraction - centers[self.captured];
            self.grab_offset = if delta.abs() <= handle_fraction * 0.5 {
                delta
            } else {
                0.
            };
        }
        self.active = self.captured;
        let value = (fraction - origin(self.captured) - self.grab_offset) / travel;
        self.update(|slider| slider.set_fraction(value));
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
    fn coincident_endpoints_and_interleaved_keys_preserve_drag_ownership() {
        let mut range = RangeSlider::new(0., 100., 1., [0., 0.]);
        range.drag(0.02, 0.04, true);
        assert_eq!(range.active(), 0);
        range.drag(0.6, 0.04, false);
        assert_eq!(range.values(), [0., 0.]);
        assert!(range.key(1, "End"));
        range.drag(0.48, 0.04, false);
        assert_eq!(range.values(), [50., 100.]);
        range.drag(0.97, 0.04, true);
        assert_eq!(range.values(), [50., 100.]);
        assert_eq!(range.active(), 1);
    }
    #[test]
    fn drag_preserves_identity_and_keys_respect_other_endpoint() {
        let mut range = RangeSlider::new(0., 1000., 10., [800., 200.]);
        range.drag(0.334, 0., true);
        assert_eq!(range.values(), [330., 800.]);
        range.drag(1., 0., false);
        assert_eq!(range.values(), [800., 800.]);
        range.drag(0.5, 0., false);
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
