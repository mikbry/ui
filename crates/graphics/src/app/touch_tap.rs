//! A finger that taps. The press waits until the finger is lifted, as only then
//! is it no pan: until then the control under it just looks pressed. A tap then
//! goes the way of a click, and leaves no pointer behind that would hover.

use mikui_runtime::NodeId;

use super::WgpuApp;
use crate::platform::{DeviceId, Touch, TouchPhase};
use crate::scroll_input::PAN_SLOP_PX;
use crate::types::Point;

/// The first finger on the content, until it is lifted.
#[derive(Clone, Copy)]
pub(super) struct FingerTap {
    finger: (DeviceId, u64),
    start: Point,
    /// It panned, or a second finger came: it presses nothing.
    refused: bool,
}

impl WgpuApp {
    /// A finger that no Toast and no divider took. Returns whether it pans.
    pub(super) fn route_finger(&mut self, touch: &Touch) -> bool {
        let pans = self.touch_to_pan(touch);
        self.touch_to_tap(touch, pans);
        pans
    }

    /// Let the finger go without a press.
    pub(super) fn drop_tap(&mut self) {
        if self.touch_tap.take().is_some() {
            self.show_finger_on(None);
        }
    }

    fn touch_to_tap(&mut self, touch: &Touch, pans: bool) {
        self.bind_interaction();
        let finger = (touch.device_id, touch.id);
        let point = self.resizable_point(touch.location);
        if touch.phase == TouchPhase::Started {
            // A contact can start again after a lost end.
            let second = self.touch_tap.filter(|held| held.finger != finger);
            self.touch_tap = Some(match second {
                Some(held) => FingerTap {
                    refused: true,
                    ..held
                },
                None => FingerTap {
                    finger,
                    start: point,
                    refused: false,
                },
            });
            self.show_finger_on(second.is_none().then_some(point));
            return;
        }
        let Some(mut tap) = self.touch_tap.filter(|held| held.finger == finger) else {
            return;
        };
        tap.refused |= pans || touch.phase == TouchPhase::Cancelled;
        if touch.phase == TouchPhase::Moved {
            self.touch_tap = Some(tap);
            let on = !tap.refused && self.tap_at(tap.start, point).is_some();
            self.show_finger_on(on.then_some(tap.start));
            return;
        }
        self.drop_tap();
        if let Some(at) = self.tap_at(tap.start, point).filter(|_| !tap.refused) {
            self.tap(at);
        }
    }

    /// Where a finger that went down at `start` and is at `point` would tap: a
    /// finger trembles, and further away it has to be on the same control.
    fn tap_at(&self, start: Point, point: Point) -> Option<Point> {
        let node = |at| crate::pointer::hit_test(&self.hit_tests, at).map(|hit| hit.node);
        if (point.x - start.x).hypot(point.y - start.y) <= PAN_SLOP_PX {
            return Some(start);
        }
        let control: Option<NodeId> = node(start);
        (control.is_some() && control == node(point)).then_some(start)
    }

    /// Give the control at `point` its pressed look, or take it away.
    fn show_finger_on(&mut self, point: Option<Point>) {
        self.pointer.cancel();
        let free = |app: &Self, at| {
            !app.under_popup(at)
                && app.mouse_input_allowed_given_open_alert_dialog(at)
                && app.overlay_allows_point(at)
        };
        if let Some(point) = point.filter(|&at| free(self, at)) {
            let core = self.core.as_ref().map(|core| core.borrow());
            self.pointer.on_press_with_tree(
                &self.hit_tests,
                point,
                core.as_ref().map(|core| core.tree()),
            );
        }
        if self.update_armed_node() {
            self.rebuild_scene_from_tree();
            self.request_redraw();
        }
    }

    fn tap(&mut self, point: Point) {
        let scale = self.cursor_scale_factor();
        self.pointer
            .update_cursor_raw(f64::from(point.x) * scale, f64::from(point.y) * scale);
        // What the press closed or moved is laid out before the release.
        if self.handle_mouse_press(point, self.clock.now()) {
            self.rebuild_scene_from_tree();
        }
        self.handle_mouse_release(point);
        // The finger is gone.
        self.handle_cursor_left();
        self.rebuild_scene_from_tree();
        self.request_redraw();
    }
}
