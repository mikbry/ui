//! A finger on the content of a Scroll Area. What it pans is asked from
//! [`crate::scroll_input`]. A finger presses no control here but a member of a
//! marked group of views, and that only on a completed tap, so a pan has
//! nothing to take back.

use mikui_runtime::NodeId;
use winit::event::WindowEvent;

use super::{LeftPress, WgpuApp};
use crate::platform::{DeviceId, Touch, TouchPhase};
use crate::scroll_input::Pan;
use crate::types::Point;

/// The finger that may pan, and what it has done.
pub(super) type FingerPan = ((DeviceId, u64), Pan);
/// The finger that may tap, and the member it went down on.
pub(super) type FingerTap = ((DeviceId, u64), NodeId);

impl WgpuApp {
    /// Returns whether the event is of a finger that pans.
    pub(super) fn route_touch_pan(&mut self, event: &WindowEvent) -> bool {
        match event {
            WindowEvent::Touch(touch) => {
                let panned = self.touch_to_pan(touch);
                self.touch_to_tap(touch, panned);
                panned
            }
            WindowEvent::Focused(false) => {
                self.touch_pan = None;
                self.member_tap = None;
                false
            }
            _ => false,
        }
    }

    fn touch_to_pan(&mut self, touch: &Touch) -> bool {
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

    /// A tap is a click on the member that the finger went down and up on,
    /// with no pan and no second finger in between.
    fn touch_to_tap(&mut self, touch: &Touch, panned: bool) {
        self.bind_interaction();
        let finger = (touch.device_id, touch.id);
        let point = self.resizable_point(touch.location);
        if touch.phase == TouchPhase::Started {
            self.member_tap = match self.member_tap {
                Some((held, _)) if held != finger => None,
                _ => self.member_at(point).map(|member| (finger, member)),
            };
            return;
        }
        let Some((_, member)) = self.member_tap.filter(|&(held, _)| held == finger) else {
            return;
        };
        if panned || touch.phase == TouchPhase::Cancelled {
            self.member_tap = None;
            return;
        }
        if touch.phase != TouchPhase::Ended {
            return;
        }
        self.member_tap = None;
        // A held mouse button keeps the press to itself.
        if self.left_press != LeftPress::Idle || self.member_at(point) != Some(member) {
            return;
        }
        self.handle_mouse_press(point, self.clock.now());
        self.rebuild_scene_from_tree();
        self.handle_mouse_release(point);
        self.rebuild_scene_from_tree();
        self.redraw_window();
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
        self.redraw_window();
    }
}
