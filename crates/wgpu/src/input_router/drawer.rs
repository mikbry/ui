use std::time::Instant;

use mikui_core::headless::{DialogOpenReason, DialogOpened, Drawer, DrawerDrag, DrawerDragSettled};
use mikui_runtime::NodeId;

use super::{
    from_core_rect,
    generic_dialog::{eligible, ModalModel},
    HitTestEntry, InputRouter, Rect,
};
use crate::{
    drawer::{WgpuDrawer, WgpuDrawerDismissal},
    Point,
};

pub(super) struct OpenDrawer {
    pub(super) model: Drawer,
    pub(super) viewport: Rect,
    config: WgpuDrawer,
}

#[derive(Debug)]
pub(super) struct DrawerPress {
    node: NodeId,
    start: Instant,
    origin: Point,
    scale: f64,
    axis: Option<bool>,
    outward: f32,
}

impl InputRouter {
    /// Mount a Drawer in the same stack as Dialog, Sheet and popovers.
    /// Use a unique panel identity and provide freshly laid out, clipped
    /// control hits, ordered separately by `owned` for Tab. The grip is
    /// handled by the router and needs no hit entry. Drag input comes from
    /// the host's native winit events through `route`.
    pub fn open_drawer(
        &mut self,
        node: NodeId,
        reason: DialogOpenReason,
        viewport: Rect,
        config: WgpuDrawer,
        owned: Vec<NodeId>,
        hits: &[HitTestEntry],
    ) -> Option<DialogOpened> {
        self.open_owned_modal(
            node,
            ModalModel::Drawer(OpenDrawer {
                model: config.model(node),
                viewport,
                config,
            }),
            reason,
            viewport,
            owned,
            hits,
        )
    }

    /// Refresh the mounted viewport and controls in place, even when covered.
    /// Invalid bounds preserve the prior mount. Close via `close_dialog`
    /// with `Unmount` before dropping the host's panel.
    pub fn refresh_drawer(
        &mut self,
        node: NodeId,
        viewport: Rect,
        owned: Vec<NodeId>,
        hits: &[HitTestEntry],
    ) -> bool {
        self.refresh_owned_modal(node, viewport, owned, hits, true)
    }

    /// Takes the typed dismissal from the last routed event. Programmatic
    /// requests return their result directly through `close_dialog`.
    pub fn take_drawer_dismissed(&mut self) -> Option<(NodeId, WgpuDrawerDismissal)> {
        self.drawer_dismissed.take()
    }

    pub(crate) fn drawer_presentation(
        &self,
        node: NodeId,
    ) -> Option<(WgpuDrawer, Rect, Rect, f32)> {
        let ModalModel::Drawer(drawer) = &self.owned_modals.get(&node)?.model else {
            return None;
        };
        let panel = from_core_rect(self.modal_stack.get(node)?.rect);
        let offset = self
            .drawer_press
            .as_ref()
            .filter(|press| press.node == node && press.axis == Some(true))
            .map_or(0.0, |press| {
                press.outward.clamp(0.0, drawer.config.extent_of(panel))
            });
        Some((drawer.config, drawer.viewport, panel, offset))
    }

    pub(super) fn top_drawer(&self) -> Option<NodeId> {
        let node = self.top_modal()?;
        matches!(self.owned_modals.get(&node)?.model, ModalModel::Drawer(_)).then_some(node)
    }

    pub(super) fn start_drawer_drag(&mut self, cursor: Point, scale: f64) -> bool {
        if cfg!(target_arch = "wasm32") || !scale.is_finite() || scale <= 0.0 {
            return false;
        }
        let Some(node) = self.top_drawer() else {
            return false;
        };
        let Some((config, _, panel, _)) = self.drawer_presentation(node) else {
            return false;
        };
        if !crate::types::rect_contains(config.grip_rect(panel), cursor) {
            return false;
        }
        self.drawer_press = Some(DrawerPress {
            node,
            start: Instant::now(),
            origin: cursor,
            scale,
            axis: None,
            outward: 0.0,
        });
        true
    }

    pub(super) fn sample_drawer_drag(&mut self) {
        let Some(press) = &mut self.drawer_press else {
            return;
        };
        let ModalModel::Drawer(drawer) = &self.owned_modals[&press.node].model else {
            unreachable!("grip belongs to a mounted Drawer");
        };
        let Some(cursor) = self.pointer.cursor_logical(press.scale) else {
            return;
        };
        let (outward, across) = drawer.config.distances(press.origin, cursor);
        if !outward.is_finite() || !across.is_finite() {
            press.axis = Some(false);
            return;
        }
        if press.axis.is_none() && outward.abs().max(across.abs()) >= 6.0 {
            press.axis = Some(outward.abs() > across.abs());
        }
        press.outward = outward;
    }

    pub(super) fn finish_drawer_drag(&mut self, hits: &[HitTestEntry], scale: f64) -> bool {
        let Some(press) = self.drawer_press.take() else {
            return false;
        };
        self.gesture_owned = false;
        if press.axis != Some(true) || press.scale != scale || self.top_drawer() != Some(press.node)
        {
            return true;
        }

        let node = press.node;
        let owned = self.modal_stack.top_owned().to_vec();
        let ModalModel::Drawer(drawer) =
            &mut self.owned_modals.get_mut(&node).expect("top Drawer").model
        else {
            unreachable!("top Drawer");
        };
        let settled = drawer.model.settle_drag(
            &mut self.modal_stack,
            node,
            DrawerDrag {
                outward_distance: press.outward,
                duration_ms: press.start.elapsed().as_secs_f32() * 1000.0,
            },
            |id| id == node || eligible(hits, id),
        );
        if let Some(DrawerDragSettled::Closed { refocus }) = settled {
            self.finish_owned_modal_close(node, true, &owned, refocus);
            self.drawer_dismissed = Some((node, WgpuDrawerDismissal::Drag { refocus }));
        }
        true
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests;
