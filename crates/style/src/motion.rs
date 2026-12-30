//! Keyframe animations of one number as plain data. The caller owns the clock
//! and decides about reduced motion.

use std::time::Duration;

/// The control points `x1, y1, x2, y2` of a CSS `cubic-bezier()`.
pub type Easing = [f32; 4];

/// How a value moves to a new one, as CSS `transition`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transition {
    /// The CSS names of what moves, or `all`.
    pub properties: &'static [&'static str],
    pub duration: Duration,
    pub delay: Duration,
    pub easing: Easing,
}

impl Transition {
    /// Whether a change of `property`, a CSS name, moves.
    pub fn moves(&self, property: &str) -> bool {
        self.properties
            .iter()
            .any(|&name| name == "all" || name == property)
    }

    /// The eased share of the way at `elapsed` since the change, 0 through the
    /// delay.
    pub fn progress(&self, elapsed: Duration) -> f32 {
        let run = elapsed.saturating_sub(self.delay);
        if run >= self.duration {
            return if elapsed >= self.delay { 1. } else { 0. };
        }
        cubic_bezier(self.easing, run.as_secs_f32() / self.duration.as_secs_f32())
    }

    pub fn finished_at(&self, elapsed: Duration) -> bool {
        elapsed >= self.delay.saturating_add(self.duration)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Keyframe {
    /// Position in the cycle, from 0 to 1.
    pub offset: f32,
    /// `None` is the element's own value of what is animated.
    pub value: Option<f32>,
    /// Easing of the interval from this keyframe to the next one.
    pub easing: Easing,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Iterations {
    Count(f32),
    Infinite,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Animation {
    pub duration: Duration,
    pub iterations: Iterations,
    /// In order of offset, the first at 0 and the last at 1.
    pub keyframes: &'static [Keyframe],
}

impl Animation {
    /// Whether the last iteration is over at `elapsed`.
    pub fn finished_at(&self, elapsed: Duration) -> bool {
        matches!(self.iterations, Iterations::Count(count)
            if elapsed.as_secs_f64() >= self.duration.as_secs_f64() * f64::from(count))
    }

    /// The value at `elapsed` since the start, for an element whose own value
    /// is `own`. After the last iteration the value at its end stays.
    pub fn value_at(&self, elapsed: Duration, own: f32) -> f32 {
        let cycles = elapsed.as_secs_f64() / self.duration.as_secs_f64();
        let progress = match self.iterations {
            Iterations::Count(count) if cycles >= f64::from(count) => {
                let rest = f64::from(count).fract();
                if rest == 0. {
                    1.
                } else {
                    rest
                }
            }
            _ => cycles.fract(),
        } as f32;
        let next = self
            .keyframes
            .iter()
            .position(|frame| frame.offset > progress)
            .unwrap_or(self.keyframes.len() - 1);
        let (from, to) = (self.keyframes[next - 1], self.keyframes[next]);
        let time = (progress - from.offset) / (to.offset - from.offset);
        let (start, end) = (from.value.unwrap_or(own), to.value.unwrap_or(own));
        start + (end - start) * cubic_bezier(from.easing, time)
    }
}

/// The eased fraction at the given fraction of the time.
pub(crate) fn cubic_bezier([x1, y1, x2, y2]: Easing, time: f32) -> f32 {
    if time <= 0. {
        return 0.;
    }
    if time >= 1. {
        return 1.;
    }
    let at = |p1: f32, p2: f32, t: f32| {
        t * (3. * p1 + t * (3. * p2 - 6. * p1 + (1. + 3. * p1 - 3. * p2) * t))
    };
    // Solve time along the x axis before evaluating the y coordinate.
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..15 {
        let t = (lo + hi) * 0.5;
        if at(x1, x2, t) < time {
            lo = t;
        } else {
            hi = t;
        }
    }
    at(y1, y2, (lo + hi) * 0.5)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOWN: Easing = [0.3, 0.1, 0.9, 0.5];
    const UP: Easing = [0.1, 0.8, 0.2, 1.];
    const ANIMATION: Animation = Animation {
        duration: Duration::from_millis(800),
        iterations: Iterations::Infinite,
        keyframes: &[
            Keyframe {
                offset: 0.,
                value: None,
                easing: DOWN,
            },
            Keyframe {
                offset: 0.6,
                value: Some(2.),
                easing: UP,
            },
            Keyframe {
                offset: 1.,
                value: Some(10.),
                easing: DOWN,
            },
        ],
    };

    /// The curve as a fine polyline, read at `x`: no solver.
    fn sampled([x1, y1, x2, y2]: Easing, x: f64) -> f64 {
        let at = |p1: f32, p2: f32, t: f64| {
            let u = 1. - t;
            3. * u * u * t * f64::from(p1) + 3. * u * t * t * f64::from(p2) + t * t * t
        };
        let mut before = (0., 0.);
        for step in 1..=100_000 {
            let t = f64::from(step) / 100_000.;
            let point = (at(x1, x2, t), at(y1, y2, t));
            if point.0 >= x {
                let along = (x - before.0) / (point.0 - before.0);
                return before.1 + (point.1 - before.1) * along;
            }
            before = point;
        }
        1.
    }

    fn expected(progress: f64) -> f64 {
        if progress < 0.6 {
            10. - 8. * sampled(DOWN, progress / 0.6)
        } else {
            2. + 8. * sampled(UP, (progress - 0.6) / 0.4)
        }
    }

    #[test]
    fn a_transition_waits_its_delay_and_ends_after_its_duration() {
        let transition = Transition {
            properties: &["color"],
            duration: Duration::from_millis(800),
            delay: Duration::from_millis(100),
            easing: DOWN,
        };
        assert!(transition.moves("color") && !transition.moves("opacity"));
        for (millis, share) in [
            (0, 0.),
            (100, 0.),
            (300, 0.25),
            (500, 0.5),
            (900, 1.),
            (2000, 1.),
        ] {
            let found = transition.progress(Duration::from_millis(millis));
            let expected = sampled(DOWN, share);
            assert!(
                (f64::from(found) - expected).abs() < 1e-3,
                "{millis} ms: {found}"
            );
            assert_eq!(
                transition.finished_at(Duration::from_millis(millis)),
                millis >= 900
            );
        }
    }

    #[test]
    fn values_follow_the_easing_of_each_interval() {
        // Milliseconds with the progress through the cycle they stand for.
        for (millis, progress) in [
            (0, 0.),
            (100, 0.125),
            (200, 0.25),
            (300, 0.375),
            (400, 0.5),
            (480, 0.6),
            (600, 0.75),
            (800, 0.),
            (1000, 0.25),
        ] {
            let value = ANIMATION.value_at(Duration::from_millis(millis), 10.);
            let expected = expected(progress);
            assert!(
                (f64::from(value) - expected).abs() < 1e-3,
                "{millis} ms: {value}, expected {expected}"
            );
        }
    }

    #[test]
    fn a_keyframe_without_a_value_takes_the_elements_own() {
        for (own, millis) in [(4., 0), (6., 0)] {
            assert_eq!(ANIMATION.value_at(Duration::from_millis(millis), own), own);
        }
        // Halfway from the own value to 2, and from 2 to the written 10.
        let from_own = ANIMATION.value_at(Duration::from_millis(200), 4.);
        let expected_own = 4. - 2. * sampled(DOWN, 0.25 / 0.6);
        assert!((f64::from(from_own) - expected_own).abs() < 1e-3);
        let written = ANIMATION.value_at(Duration::from_millis(600), 4.);
        assert!((f64::from(written) - expected(0.75)).abs() < 1e-3);
    }

    #[test]
    fn a_counted_animation_holds_its_end() {
        for (count, progress) in [(2., 1.), (1.5, 0.5)] {
            let animation = Animation {
                iterations: Iterations::Count(count),
                ..ANIMATION
            };
            assert!(animation.finished_at(Duration::from_secs(10)));
            assert!(!animation.finished_at(Duration::from_millis(500)));
            assert!(!ANIMATION.finished_at(Duration::from_secs(10)));
            let value = animation.value_at(Duration::from_secs(10), 10.);
            assert!(
                (f64::from(value) - expected(progress)).abs() < 1e-3,
                "{count}"
            );
        }
    }
}
