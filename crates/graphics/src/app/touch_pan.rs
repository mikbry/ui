//! A finger on the content of a Scroll Area. What it pans is asked from
//! [`crate::scroll_input`]. A finger presses a control only once it is lifted, see
//! [`super::touch_tap`], so a pan has nothing to take back.

use mikui_runtime::NodeId;
#[cfg(winit_shell)]
use winit::event::WindowEvent;

use super::WgpuApp;
use crate::platform::{DeviceId, Touch, TouchPhase};
use crate::scroll_input::Pan;
use crate::types::Point;

/// The finger that may pan, and what it has done.
pub(super) type FingerPan = ((DeviceId, u64), Pan);

impl WgpuApp {
    /// A touch of a host that has no window events of winit.
    #[cfg(any(uikit_shell, test))]
    pub(super) fn handle_touch(&mut self, touch: &Touch) {
        self.bind_interaction();
        self.note_finger(touch);
        if self.route_toast_touch(touch) || self.route_resizable_touch(touch) {
            self.finger_taken(touch);
        } else {
            self.route_finger(touch);
        }
    }

    /// Returns whether the event is of a finger that pans.
    #[cfg(winit_shell)]
    pub(super) fn route_touch(&mut self, event: &WindowEvent) -> bool {
        match event {
            WindowEvent::Touch(touch) => self.route_finger(touch),
            WindowEvent::Focused(false) => {
                self.forget_fingers();
                false
            }
            _ => false,
        }
    }

    /// The window or its surface left, and the ends of its fingers may never
    /// come.
    pub(super) fn forget_fingers(&mut self) {
        self.touch_pan = None;
        self.fingers_down.clear();
        self.drop_tap();
        self.end_brief_look();
    }

    /// Whether `finger`, down at `point`, could go on to scroll something.
    pub(super) fn finger_can_scroll(&self, finger: (DeviceId, u64), point: Point) -> bool {
        let Some(core) = &self.core else { return false };
        // On a bar and on a built-in panel no finger pans.
        self.touch_pan.is_some_and(|(held, _)| held == finger)
            && self
                .scroll_model(core.borrow().tree())
                .can_pan(point, |id| self.pan_allowed(id, point))
    }

    /// A Toast or a divider took the touch, and the content does not see it. One
    /// that goes down there ends the tap of the finger before it, and its pan
    /// if that has not begun.
    ///
    /// A divider that is dragged takes every touch, also the end of a finger
    /// that went down on the content. That finger is gone, and pressed nothing.
    pub(super) fn finger_taken(&mut self, touch: &Touch) {
        if touch.phase == TouchPhase::Started {
            self.end_tap_of_first();
            if let Some((_, pan)) = self.touch_pan.as_mut().filter(|(_, pan)| !pan.panning()) {
                pan.refuse();
            }
        }
        if matches!(touch.phase, TouchPhase::Ended | TouchPhase::Cancelled) {
            let finger = (touch.device_id, touch.id);
            self.touch_pan = self.touch_pan.filter(|&(held, _)| held != finger);
            if self.touch_tap.is_some_and(|tap| tap.is_of(finger)) {
                self.drop_tap();
            }
        }
    }

    pub(super) fn touch_to_pan(&mut self, touch: &Touch) -> bool {
        let finger = (touch.device_id, touch.id);
        let point = self.resizable_point(touch.location);
        if touch.phase == TouchPhase::Started {
            match self.touch_pan {
                // A second finger does not pan, and before the first one does
                // it is a pinch.
                Some((held, mut pan)) if held != finger => {
                    if !pan.panning() {
                        pan.refuse();
                        self.touch_pan = Some((held, pan));
                    }
                }
                _ => self.touch_pan = self.pan_under(point).map(|pan| (finger, pan)),
            }
            return false;
        }
        let Some((_, mut pan)) = self.touch_pan.filter(|&(held, _)| held == finger) else {
            return false;
        };
        // A cancelled pan stays where it is.
        if touch.phase != TouchPhase::Cancelled {
            self.move_pan(&mut pan, point);
        }
        let ended = matches!(touch.phase, TouchPhase::Ended | TouchPhase::Cancelled);
        self.touch_pan = (!ended).then_some((finger, pan));
        pan.panning()
    }

    fn pan_under(&mut self, point: Point) -> Option<Pan> {
        self.bind_interaction();
        if self.under_popup(point) {
            return None;
        }
        let core = self.core.as_ref()?.borrow();
        self.scroll_model(core.tree()).pan_at(
            point,
            |id| self.pan_allowed(id, point),
            |id| self.bar_allowed(id, point),
        )
    }

    /// Behind an open alert dialog nothing pans: content has no hit entry
    /// for the dialog's gate to find.
    fn pan_allowed(&self, id: NodeId, point: Point) -> bool {
        use mikui_core::components::alert_dialog;
        let Some(core) = &self.core else { return false };
        let core = core.borrow();
        let open = alert_dialog::open_trigger_ids(core.tree());
        self.bar_allowed(id, point)
            && (open.is_empty()
                || alert_dialog::trigger_for(core.tree(), id)
                    .is_some_and(|trigger| open.contains(&trigger)))
    }

    fn move_pan(&mut self, pan: &mut Pan, point: Point) {
        self.bind_interaction();
        let start = pan.start();
        let panned = {
            let Some(core) = &self.core else { return };
            let core = core.borrow();
            self.scroll_model(core.tree())
                .pan(pan, point, |id| self.pan_allowed(id, start))
        };
        let Some(panned) = panned else { return };
        if let Some((id, offset)) = panned.x {
            self.interaction.scroll_offsets_x.insert(id, offset);
        }
        if let Some((id, offset)) = panned.y {
            self.interaction.scroll_offsets.insert(id, offset);
            self.list_wheeled();
        }
        self.rebuild_scene_from_tree();
        self.request_redraw();
    }
}
