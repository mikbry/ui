//! A finger that taps. The press waits until the finger is lifted, as only then
//! is it no pan: until then the control under it just looks pressed. A tap then
//! goes the way of a click, and leaves no pointer behind that would hover.

use mikui_runtime::NodeId;

use super::combobox::PopupRow;
use super::{LeftPress, WgpuApp};
use crate::platform::{DeviceId, Touch, TouchPhase};
use crate::pointer::PressTarget;
use crate::scroll_input::PAN_SLOP_PX;
use crate::types::Point;

/// The control and its part under a finger, and the row of a Combobox popup,
/// which is no control of the tree.
#[derive(Clone, Copy, PartialEq)]
struct Under {
    part: Option<(NodeId, PressTarget)>,
    row: Option<PopupRow>,
}

/// The first finger on the content, until it is lifted.
#[derive(Clone, Copy)]
pub(super) struct FingerTap {
    finger: (DeviceId, u64),
    start: Point,
    /// What was under the finger when it went down.
    on: Under,
    /// It moved, a second finger came, or the mouse holds something: it presses
    /// nothing.
    refused: bool,
    /// It was lifted, and its press is on the way.
    presses: bool,
}

impl FingerTap {
    pub(super) fn is_of(&self, finger: (DeviceId, u64)) -> bool {
        self.finger == finger
    }
}

impl WgpuApp {
    /// A finger that no Toast and no divider took. Returns whether it pans.
    pub(super) fn route_finger(&mut self, touch: &Touch) -> bool {
        let pans = self.touch_to_pan(touch);
        self.touch_to_tap(touch, pans);
        pans
    }

    /// Every touch comes here first, whoever takes it: a finger on a Toast or a
    /// divider is down too.
    #[cfg(any(winit_shell, uikit_shell, test))]
    pub(super) fn note_finger(&mut self, touch: &Touch) {
        // Only a start puts a finger down: on Windows a pen that hovers moves too.
        if touch.phase == TouchPhase::Moved {
            return;
        }
        let finger = (touch.device_id, touch.id);
        // A contact can start again after a lost end.
        self.fingers_down.retain(|down| *down != finger);
        if touch.phase == TouchPhase::Started {
            self.fingers_down.push(finger);
        }
    }

    /// Let the finger go without a press.
    pub(super) fn drop_tap(&mut self) {
        if self.touch_tap.take().is_some() {
            self.show_finger_on(None);
        }
    }

    /// The finger stays, and presses nothing any more: another tree can use the
    /// same ids.
    pub(super) fn refuse_tap(&mut self) {
        if let Some(tap) = &mut self.touch_tap {
            tap.refused = true;
        }
    }

    /// Another finger went down: the first one presses nothing, and the control
    /// under it looks pressed no more.
    pub(super) fn end_tap_of_first(&mut self) {
        if self.touch_tap.is_some() {
            self.refuse_tap();
            self.show_finger_on(None);
        }
    }

    /// Whether the press that is handled now is of a finger, not of a mouse.
    pub(super) fn finger_presses(&self) -> bool {
        self.touch_tap.is_some_and(|tap| tap.presses)
    }

    fn touch_to_tap(&mut self, touch: &Touch, pans: bool) {
        self.bind_interaction();
        let finger = (touch.device_id, touch.id);
        let point = self.resizable_point(touch.location);
        if touch.phase == TouchPhase::Started {
            // Also when the first finger is gone and another is still down.
            if self.fingers_down.iter().any(|down| *down != finger) {
                self.end_tap_of_first();
                return;
            }
            let tap = FingerTap {
                finger,
                start: point,
                on: self.under(point),
                refused: self.mouse_holds(),
                presses: false,
            };
            self.touch_tap = Some(tap);
            self.show_finger_on((!tap.refused).then_some(point));
            return;
        }
        let Some(mut tap) = self.touch_tap.filter(|held| held.finger == finger) else {
            return;
        };
        // A finger trembles, and one that goes further is no tap.
        let moved = (point.x - tap.start.x).hypot(point.y - tap.start.y) > PAN_SLOP_PX;
        tap.refused |= pans || moved || touch.phase == TouchPhase::Cancelled || self.mouse_holds();
        // Nor is it a tap on what came under the finger since.
        let taps = !tap.refused && self.under(tap.start) == tap.on;
        if touch.phase == TouchPhase::Moved {
            self.touch_tap = Some(tap);
            self.show_finger_on(taps.then_some(tap.start));
            return;
        }
        self.drop_tap();
        if taps {
            self.touch_tap = Some(FingerTap {
                presses: true,
                ..tap
            });
            self.tap(tap.start);
            self.touch_tap = None;
        } else if !self.mouse_holds() {
            // On X11 the pointer went with the finger.
            self.finger_left();
        }
    }

    fn under(&self, point: Point) -> Under {
        let core = self.core.as_ref().map(|core| core.borrow());
        let tree = core.as_ref().map(|core| core.tree());
        Under {
            part: crate::pointer::part_at(&self.hit_tests, point, tree),
            row: self.combobox_row(point),
        }
    }

    /// Whether a mouse button is down: a finger does not end what it holds.
    fn mouse_holds(&self) -> bool {
        self.left_press == LeftPress::Active
    }

    /// Give the control at `point` its pressed look, or take it away.
    fn show_finger_on(&mut self, point: Option<Point>) {
        if self.mouse_holds() {
            return;
        }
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
        let mouse = self.pointer;
        let scale = self.cursor_scale_factor();
        self.pointer
            .update_cursor_raw(f64::from(point.x) * scale, f64::from(point.y) * scale);
        // What the press closed or moved is laid out before the release.
        if self.handle_mouse_press(point, self.clock.now()) {
            self.rebuild_scene_from_tree();
        }
        self.handle_mouse_release(point);
        self.focused_by_finger();
        self.finger_left();
        // A mouse that rests elsewhere clicks there, not where the finger was.
        self.pointer.restore_position(mouse);
        self.rebuild_scene_from_tree();
        self.request_redraw();
    }

    /// The finger is gone, and with it what hovered.
    fn finger_left(&mut self) {
        if self.handle_cursor_left() {
            self.rebuild_scene_from_tree();
            self.request_redraw();
        }
    }
}
