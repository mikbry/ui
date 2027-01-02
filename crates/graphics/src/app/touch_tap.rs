//! A finger that taps. The press waits until the finger is lifted, as only then
//! is it no pan: until then the control under it just looks pressed. A tap then
//! goes the way of a click, and leaves no pointer behind that would hover.
//!
//! Where the finger can start a scroll, the look waits a moment, so that a
//! scroll does not flash the control it started on.

use std::time::{Duration, Instant};

use mikui_runtime::NodeId;

use super::combobox::PopupRow;
use super::{LeftPress, WgpuApp};
use crate::platform::{DeviceId, Touch, TouchPhase};
use crate::pointer::PressTarget;
use crate::scroll_input::PAN_SLOP_PX;
use crate::types::Point;

/// How long a finger rests where it could scroll before the control looks
/// pressed, and how long that look stays after a tap that was shorter.
pub(super) const PRESS_LOOK_DELAY: Duration = Duration::from_millis(100);

/// The control and its part under a finger, and the row of a Combobox popup,
/// which is no control of the tree.
#[derive(Clone, Copy, PartialEq)]
struct Under {
    part: Option<(NodeId, PressTarget)>,
    row: Option<PopupRow>,
}

impl Under {
    /// The control that a press here arms.
    fn control(&self) -> Option<NodeId> {
        let (id, part) = self.part?;
        (part != PressTarget::Inert).then_some(id)
    }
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
    /// Until when its look waits. `None` once the control may show it.
    look_at: Option<Instant>,
    /// Its look was cancelled, as by Escape, and does not come back.
    look_cancelled: bool,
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
    /// divider is down too, and ends the look of the tap before it.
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
            self.end_brief_look();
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

    /// What a mouse holds was cancelled, and so is the look of a finger. Its tap
    /// still presses.
    pub(super) fn cancel_finger_look(&mut self) {
        if let Some(tap) = &mut self.touch_tap {
            tap.look_at = None;
            tap.look_cancelled = true;
        }
    }

    /// Whether the finger's control must not look pressed yet. What a mouse
    /// holds looks pressed all the same.
    pub(super) fn finger_look_waits(&self) -> bool {
        !self.mouse_holds() && self.touch_tap.is_some_and(|tap| tap.look_at.is_some())
    }

    /// The part of the idle turn for the pressed look of a finger: shows it
    /// when its wait is over, and takes away the one a short tap left.
    pub(super) fn update_finger_look(&mut self, now: Instant) -> (bool, Option<Instant>) {
        let mut changed = false;
        if self.brief_look.is_some_and(|(_, end)| end <= now) {
            self.brief_look = None;
            changed = self.update_armed_node();
        }
        if let Some(mut tap) = self.touch_tap.filter(|tap| !tap.refused) {
            if tap.look_at.is_some_and(|at| at <= now) {
                tap.look_at = None;
                self.touch_tap = Some(tap);
                // Something else can have come under the finger meanwhile.
                let same = self.under(tap.start) == tap.on;
                changed |= self.arm_finger(same.then_some(tap.start));
            }
        }
        let waits = self.touch_tap.filter(|tap| !tap.refused);
        let waits = waits.and_then(|tap| tap.look_at);
        let ends = self.brief_look.map(|(_, end)| end);
        (changed, waits.into_iter().chain(ends).min())
    }

    /// Take away the look that a short tap left.
    pub(super) fn end_brief_look(&mut self) {
        if self.brief_look.take().is_some() && self.update_armed_node() {
            self.rebuild_scene_from_tree();
            self.request_redraw();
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
            let on = self.under(point);
            // Nothing wakes the window for a look that cannot show.
            let waits = on.control().is_some_and(|id| self.can_look_pressed(id))
                && self.finger_can_scroll(finger, point);
            let tap = FingerTap {
                finger,
                start: point,
                on,
                refused: self.mouse_holds(),
                presses: false,
                look_at: waits.then(|| self.clock.now() + PRESS_LOOK_DELAY),
                look_cancelled: false,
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
            self.show_finger_on((taps && !tap.look_cancelled).then_some(tap.start));
            return;
        }
        self.drop_tap();
        if taps {
            self.touch_tap = Some(FingerTap {
                presses: true,
                look_at: None,
                ..tap
            });
            self.tap(tap.start);
            // Refused by now when the press replaced the tree: its ids are gone.
            let same_tree = self.touch_tap.take().is_some_and(|tap| !tap.refused);
            // Asked from the tap: a mouse can have clicked elsewhere meanwhile.
            let id = tap.on.control();
            if let Some(id) = id.filter(|_| tap.look_at.is_some() && same_tree) {
                self.show_brief_look(id, tap.start);
            }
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

    /// Whether nothing keeps a press from what is at `point`.
    fn finger_may_press(&self, point: Point) -> bool {
        !self.under_popup(point)
            && self.mouse_input_allowed_given_open_alert_dialog(point)
            && self.overlay_allows_point(point)
    }

    /// A tap that was over before its control looked pressed: it does now, for
    /// a moment. Not kept in the pointer, which would stop a divider drag.
    fn show_brief_look(&mut self, id: NodeId, point: Point) {
        // The press can have disabled it.
        if self.mouse_holds() || !self.finger_may_press(point) || !self.can_look_pressed(id) {
            return;
        }
        self.brief_look = Some((id, self.clock.now() + PRESS_LOOK_DELAY));
        if self.update_armed_node() {
            self.rebuild_scene_from_tree();
            self.request_redraw();
        }
    }

    /// Give the control at `point` its pressed look, or take it away.
    fn show_finger_on(&mut self, point: Option<Point>) {
        if self.arm_finger(point) {
            self.rebuild_scene_from_tree();
            self.request_redraw();
        }
    }

    /// Press the pointer for the finger at `point`, or let it go. Returns
    /// whether a look changed.
    fn arm_finger(&mut self, point: Option<Point>) -> bool {
        if self.mouse_holds() {
            return false;
        }
        self.pointer.cancel();
        if let Some(point) = point.filter(|&at| self.finger_may_press(at)) {
            let core = self.core.as_ref().map(|core| core.borrow());
            self.pointer.on_press_with_tree(
                &self.hit_tests,
                point,
                core.as_ref().map(|core| core.tree()),
            );
        }
        self.update_armed_node()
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
