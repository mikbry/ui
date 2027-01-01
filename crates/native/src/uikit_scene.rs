//! What the UIKit window decides without UIKit, so that its tests run on every
//! host.

use std::time::Instant;

/// Seconds no timer lives to see. A timer that does not repeat is gone once it
/// fires, so the one timer repeats this far apart and is moved instead.
pub(crate) const NEVER: f64 = 1.0e10;

/// The seconds from `now` to `at` for the timer. `None` is no wake.
pub(crate) fn delay(at: Option<Instant>, now: Instant) -> f64 {
    at.map_or(NEVER, |at| {
        at.saturating_duration_since(now).as_secs_f64().min(NEVER)
    })
}

/// The scene that the window shows. The system can still speak of a scene that
/// another one replaced, and that must change nothing.
#[derive(Clone, Copy, Default)]
pub(crate) struct ShownScene {
    /// The address of the scene, only compared and never followed.
    id: Option<usize>,
    foreground: bool,
}

impl ShownScene {
    /// Show the scene `id`. A scene can connect in the background, so only its
    /// return puts it in the foreground.
    pub(crate) fn connect(&mut self, id: usize) {
        *self = Self {
            id: Some(id),
            foreground: false,
        };
    }

    pub(crate) fn left(&mut self, id: usize) {
        if self.id == Some(id) {
            self.foreground = false;
        }
    }

    /// Whether `id` is the shown scene, which is now in the foreground.
    pub(crate) fn returned(&mut self, id: usize) -> bool {
        let shown = self.id == Some(id);
        if shown {
            self.foreground = true;
        }
        shown
    }

    /// Whether `id` was the shown scene. No scene is shown then.
    pub(crate) fn disconnected(&mut self, id: usize) -> bool {
        let shown = self.id == Some(id);
        if shown {
            *self = Self::default();
        }
        shown
    }

    pub(crate) fn is_foreground(&self) -> bool {
        self.foreground
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_return_and_not_a_connect_is_the_foreground() {
        let mut scene = ShownScene::default();
        scene.connect(1);
        assert!(!scene.is_foreground());
        assert!(scene.returned(1));
        assert!(scene.is_foreground());
        scene.left(1);
        assert!(!scene.is_foreground());
    }

    #[test]
    fn a_late_disconnect_of_the_old_scene_changes_nothing() {
        let mut scene = ShownScene::default();
        scene.connect(1);
        scene.connect(2);
        assert!(scene.returned(2));
        assert!(!scene.disconnected(1));
        assert!(scene.is_foreground());
    }

    #[test]
    fn a_disconnect_of_the_shown_scene_ends_it() {
        let mut scene = ShownScene::default();
        scene.connect(1);
        assert!(scene.returned(1));
        assert!(scene.disconnected(1));
        assert!(!scene.is_foreground());
        assert!(!scene.returned(1));
        assert!(!scene.is_foreground());
    }

    #[test]
    fn a_scene_can_connect_again() {
        let mut scene = ShownScene::default();
        scene.connect(1);
        assert!(scene.disconnected(1));
        scene.connect(1);
        assert!(!scene.is_foreground());
        assert!(scene.returned(1));
        assert!(scene.is_foreground());
    }

    #[test]
    fn a_foreign_scene_does_not_leave_or_return() {
        let mut scene = ShownScene::default();
        scene.connect(1);
        assert!(!scene.returned(2));
        assert!(!scene.is_foreground());
        assert!(scene.returned(1));
        scene.left(2);
        assert!(scene.is_foreground());
    }

    #[test]
    fn the_delay_of_a_wake() {
        let now = Instant::now();
        let second = Duration::from_secs(1);
        assert_eq!(delay(None, now), NEVER);
        assert_eq!(delay(Some(now), now + second), 0.0);
        assert_eq!(delay(Some(now + second), now), 1.0);
        let far = Duration::from_secs(20_000_000_000);
        assert_eq!(delay(Some(now + far), now), NEVER);
    }
}
