use super::*;
use mikui_style::motion::Easing;
use std::sync::{Mutex, MutexGuard};

const EASE: Easing = [0.4, 0., 0.2, 1.];

const ALL: Transition = Transition {
    properties: &["all"],
    duration: Duration::from_millis(150),
    delay: Duration::ZERO,
    easing: EASE,
};

/// The motion preference is one for the whole process.
pub(crate) fn preference() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

struct Scene {
    tree: AppTree,
    store: Transitions,
}

impl Scene {
    fn new() -> Self {
        Self {
            tree: AppTree::new(),
            store: Transitions::default(),
        }
    }

    fn channel(&self, property: &'static str) -> Channel {
        Channel::new(&self.tree, self.tree.root(), "part", property)
    }

    /// What a frame at `millis` shows for `target`.
    fn frame(&mut self, millis: u64, target: f32) -> f32 {
        let channel = self.channel("opacity");
        self.store.begin(Duration::from_millis(millis));
        let shown = self.store.number(channel, target, &ALL);
        self.store.commit();
        shown
    }
}

fn close(found: f32, expected: f32) {
    assert!(
        (found - expected).abs() < 1e-4,
        "{found}, expected {expected}"
    );
}

fn eased(millis: u64) -> f32 {
    ALL.progress(Duration::from_millis(millis))
}

#[test]
fn the_first_frame_and_a_node_that_appears_are_still() {
    let _lock = preference();
    let mut scene = Scene::new();
    assert_eq!(scene.frame(0, 1.), 1.);
    assert!(!scene.store.running());
    // A frame that paints nothing of it forgets it.
    scene.store.begin(Duration::from_millis(10));
    scene.store.commit();
    assert_eq!(scene.frame(20, 0.), 0.);
    assert!(!scene.store.running());
}

#[test]
fn a_change_moves_and_ends() {
    let _lock = preference();
    let mut scene = Scene::new();
    scene.frame(0, 0.);
    assert_eq!(scene.frame(1000, 1.), 0.);
    assert!(scene.store.running());
    close(scene.frame(1075, 1.), eased(75));
    assert_eq!(scene.frame(1150, 1.), 1.);
    assert!(!scene.store.running());
}

#[test]
fn only_the_walk_that_shows_starts_a_move() {
    let _lock = preference();
    let mut scene = Scene::new();
    scene.frame(0, 0.);
    let channel = scene.channel("opacity");
    scene.store.begin(Duration::from_millis(100));
    scene.store.number(channel, 1., &ALL);
    // The same frame walked again, with the first value.
    scene.store.begin(Duration::from_millis(100));
    scene.store.number(channel, 0., &ALL);
    scene.store.commit();
    assert!(!scene.store.running());
    // A walk outside a frame shows the target and keeps nothing.
    assert_eq!(scene.store.number(channel, 1., &ALL), 1.);
    assert_eq!(scene.frame(200, 0.), 0.);
    assert!(!scene.store.running());
}

#[test]
fn a_return_in_the_middle_is_shorter_by_what_was_left() {
    let _lock = preference();
    let mut scene = Scene::new();
    scene.frame(0, 0.);
    scene.frame(1000, 1.);
    let at = scene.frame(1060, 0.);
    close(at, eased(60));
    // The way back takes the share of the duration that the way there got.
    let back = ALL.duration.mul_f32(at);
    let half = Transition {
        duration: back,
        ..ALL
    };
    close(
        scene.frame(1080, 0.),
        at * (1. - half.progress(Duration::from_millis(20))),
    );
    assert_eq!(scene.frame(1060 + back.as_millis() as u64 + 1, 0.), 0.);
    assert!(!scene.store.running());
}

#[test]
fn another_target_starts_where_the_value_is_and_takes_the_whole_time() {
    let _lock = preference();
    let mut scene = Scene::new();
    scene.frame(0, 0.);
    scene.frame(1000, 1.);
    let at = scene.frame(1060, 3.);
    close(at, eased(60));
    close(scene.frame(1135, 3.), at + (3. - at) * eased(75));
    assert_eq!(scene.frame(1210, 3.), 3.);
}

#[test]
fn reduced_motion_shows_the_end_also_in_the_middle() {
    let _lock = preference();
    let mut scene = Scene::new();
    scene.frame(0, 0.);
    scene.frame(1000, 1.);
    mikui_runtime::animation::set_reduced_motion(true);
    let shown = scene.frame(1060, 1.);
    let running = scene.store.running();
    let next = scene.frame(1070, 0.);
    mikui_runtime::animation::set_reduced_motion(false);
    assert_eq!((shown, running, next), (1., false, 0.));
    // What was skipped does not come back.
    assert_eq!(scene.frame(1080, 0.), 0.);
    assert!(!scene.store.running());
}

#[test]
fn a_property_the_transition_does_not_list_jumps() {
    let _lock = preference();
    let mut scene = Scene::new();
    let colours = Transition {
        properties: &["color"],
        ..ALL
    };
    let channel = scene.channel("box-shadow");
    for (millis, target) in [(0, 0.), (10, 1.)] {
        scene.store.begin(Duration::from_millis(millis));
        assert_eq!(scene.store.number(channel, target, &colours), target);
        scene.store.commit();
    }
    assert!(!scene.store.running());
}

/// Halfway colours as Chrome 140 computes them for the reference's Switch and
/// ring: mixed in Oklab, multiplied by alpha.
#[test]
fn colours_mix_in_oklab_with_their_alpha() {
    let oklab = |l: f32, alpha: f32| {
        let c = Oklch::with_alpha(l, 0., 0., alpha).to_srgb();
        Color::rgba(c.r, c.g, c.b, c.a)
    };
    let mix = |from: Color, to: Color, share: f32| {
        let (from, to) = (to_value(from), to_value(to));
        from_value(std::array::from_fn(|i| from[i] + (to[i] - from[i]) * share))
    };
    let near = |found: Color, expected: Color| {
        for (a, b) in [
            (found.r, expected.r),
            (found.g, expected.g),
            (found.b, expected.b),
            (found.a, expected.a),
        ] {
            assert!((a - b).abs() < 2e-3, "{found:?}, expected {expected:?}");
        }
    };
    // The track from `--input` to `--primary` at half its time.
    let share = ALL.progress(Duration::from_millis(75));
    near(
        mix(oklab(0.922, 1.), oklab(0.205, 1.), share),
        oklab(0.365923, 1.),
    );
    // A ring that fades in keeps its hue: transparent has none to give.
    near(
        mix(Color::TRANSPARENT, oklab(0.708, 0.5), share),
        oklab(0.708, 0.387781),
    );
}

#[test]
fn every_value_asked_for_is_counted_with_or_without_a_frame() {
    let mut scene = Scene::new();
    let channel = scene.channel("opacity");
    scene.store.number(channel, 1., &ALL);
    assert_eq!(scene.store.asked(), 1);
    scene.frame(0, 1.);
    assert_eq!(scene.store.asked(), 2);
}
