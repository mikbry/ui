//! Retained Dialog and Drawer ownership in the router’s shared overlay stack.
use std::{fmt, sync::Arc};

use mikui_core::headless::{
    Dialog, DialogCloseRequest, DialogClosed, DialogOpenReason, DialogOpened,
};
use mikui_runtime::NodeId;

use super::{drawer::OpenDrawer, to_core_rect, HitTestEntry, InputRouter, Rect};
use crate::drawer::WgpuDrawerDismissal;

/// Identifies one opening of a Dialog or Drawer in one router. Capture it before
/// application validation or deferred work. Reopening invalidates old tokens.
#[derive(Clone, Debug)]
pub struct WgpuDialogGeneration {
    node: NodeId,
    life: Arc<()>,
}

/// Explicit application dismissal. Ordinary button activation has no
/// cancellation or confirmation meaning until the application requests it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WgpuDialogCloseRequest {
    CloseControl(NodeId),
    Cancel(NodeId),
    Confirm(NodeId),
    Programmatic,
    Unmount,
}

pub(super) enum ModalModel {
    Dialog(Dialog),
    Drawer(OpenDrawer),
}

pub(super) struct OpenModal {
    pub(super) model: ModalModel,
    life: Arc<()>,
}

impl fmt::Debug for OpenModal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("OpenModal").finish_non_exhaustive()
    }
}

impl InputRouter {
    /// Opens a generic Dialog with a unique, mounted panel identity. Supply the
    /// panel's painted bounds and its controls in desired Tab order. The hit
    /// list must contain the live focusable controls (including the opener),
    /// omitting hidden, unmounted or inert controls and flagging disabled ones.
    /// Use the same identity and fresh hits for routing and refresh. Panel
    /// chrome itself needs no hit entry.
    pub fn open_dialog(
        &mut self,
        node: NodeId,
        reason: DialogOpenReason,
        rect: Rect,
        owned: Vec<NodeId>,
        hits: &[HitTestEntry],
    ) -> Option<DialogOpened> {
        self.open_owned_modal(
            node,
            ModalModel::Dialog(Dialog::new(node)),
            reason,
            rect,
            owned,
            hits,
        )
    }

    pub(super) fn open_owned_modal(
        &mut self,
        node: NodeId,
        mut model: ModalModel,
        reason: DialogOpenReason,
        bounds: Rect,
        owned: Vec<NodeId>,
        hits: &[HitTestEntry],
    ) -> Option<DialogOpened> {
        if self.modal_stack.get(node).is_some() {
            return None;
        }
        let is_eligible = |id| id != node && eligible(hits, id);
        let reason = match reason {
            DialogOpenReason::Programmatic { return_focus } => DialogOpenReason::Programmatic {
                return_focus: return_focus.filter(|id| is_eligible(*id)),
            },
            reason => reason,
        };
        let bounds = to_core_rect(bounds);
        let opened = match &mut model {
            ModalModel::Dialog(dialog) => {
                dialog.open(&mut self.modal_stack, reason, bounds, owned, is_eligible)
            }
            ModalModel::Drawer(drawer) => {
                drawer
                    .model
                    .open(&mut self.modal_stack, reason, bounds, owned, is_eligible)
            }
        }?;
        self.owned_modals.insert(
            node,
            OpenModal {
                model,
                life: Arc::new(()),
            },
        );
        self.last_dismissed.retain(|(id, _)| *id != node);
        self.dialog_dismissed = None;
        self.drawer_dismissed = None;
        self.cancel_drawer_drag();
        #[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
        self.cancel_toast_press();
        self.pointer.cancel();
        self.blur_text();
        self.trap_focus = (opened.focus != node).then_some(opened.focus);
        self.boundary_crossed = false;
        Some(opened)
    }

    /// Updates bounds and eligibility without moving the Dialog in the stack.
    /// Refresh covered panels as well so their removed controls cannot regain
    /// focus. Invalid bounds leave the prior entry intact. Unmount through
    /// `close_dialog` before dropping the host's panel.
    pub fn refresh_dialog(
        &mut self,
        node: NodeId,
        rect: Rect,
        owned: Vec<NodeId>,
        hits: &[HitTestEntry],
    ) -> bool {
        self.refresh_owned_modal(node, rect, owned, hits, false)
    }

    pub(super) fn refresh_owned_modal(
        &mut self,
        node: NodeId,
        bounds: Rect,
        owned: Vec<NodeId>,
        hits: &[HitTestEntry],
        is_drawer: bool,
    ) -> bool {
        let Some(dialog) = self.owned_modals.get_mut(&node) else {
            return false;
        };
        let prior = self
            .modal_stack
            .get(node)
            .expect("mounted modal entry")
            .owned
            .clone();
        let was_top = self.modal_stack.top_node() == Some(node);
        let is_eligible = |id| id != node && eligible(hits, id);
        let rect = to_core_rect(bounds);
        let refreshed = match &mut dialog.model {
            ModalModel::Dialog(dialog) if !is_drawer => {
                dialog.refresh(&mut self.modal_stack, rect, owned, is_eligible)
            }
            ModalModel::Drawer(drawer) if is_drawer => {
                let viewport_changed = drawer.viewport != bounds;
                let refreshed =
                    drawer
                        .model
                        .refresh(&mut self.modal_stack, rect, owned, is_eligible);
                if refreshed {
                    drawer.viewport = bounds;
                }
                if viewport_changed && was_top {
                    self.cancel_drawer_drag();
                    self.pointer.cancel();
                }
                refreshed
            }
            _ => false,
        };
        if !refreshed {
            return false;
        }
        let current = &self
            .modal_stack
            .get(node)
            .expect("refreshed Dialog entry")
            .owned;
        let dropped: Vec<_> = prior
            .into_iter()
            .filter(|id| !current.contains(id))
            .collect();
        self.reconcile_overlay_push(node, was_top, &dropped);
        if was_top {
            self.trap_focus = self.dialog_focus(hits).filter(|focus| *focus != node);
        }
        true
    }

    /// Capture the current opening of a Dialog or Drawer for an explicit close.
    pub fn dialog_generation(&self, node: NodeId) -> Option<WgpuDialogGeneration> {
        let dialog = self.owned_modals.get(&node)?;
        Some(WgpuDialogGeneration {
            node,
            life: dialog.life.clone(),
        })
    }

    /// Keyboard focus within the topmost Dialog or Drawer, with panel fallback.
    /// After pointer activation, use `notify_focus_moved` to update the router.
    pub fn dialog_focus(&self, hits: &[HitTestEntry]) -> Option<NodeId> {
        let node = self.top_owned_modal()?;
        let owned = self.modal_stack.top_owned();
        self.trap_focus
            .filter(|focus| owned.contains(focus) && eligible(hits, *focus))
            .or_else(|| owned.iter().copied().find(|id| eligible(hits, *id)))
            .or(Some(node))
    }

    /// Commits an explicit request and returns its typed reason and validated
    /// focus destination. Apply focus before invoking application callbacks.
    pub fn close_dialog(
        &mut self,
        generation: &WgpuDialogGeneration,
        request: WgpuDialogCloseRequest,
        hits: &[HitTestEntry],
    ) -> Option<DialogClosed> {
        let node = generation.node;
        if !Arc::ptr_eq(&self.owned_modals.get(&node)?.life, &generation.life) {
            return None;
        }
        let request = match request {
            WgpuDialogCloseRequest::CloseControl(id) => DialogCloseRequest::CloseControl(id),
            WgpuDialogCloseRequest::Cancel(id) => DialogCloseRequest::Cancel(id),
            WgpuDialogCloseRequest::Confirm(id) => DialogCloseRequest::Confirm(id),
            WgpuDialogCloseRequest::Programmatic => DialogCloseRequest::Programmatic,
            WgpuDialogCloseRequest::Unmount => DialogCloseRequest::Unmount,
        };
        self.close_owned_modal(node, request, hits)
    }

    /// Takes a generic Dialog’s typed Escape or backdrop dismissal for the last event.
    /// Consume it immediately, before changing the stack or routing more input.
    pub fn take_dialog_dismissed(&mut self) -> Option<(NodeId, DialogClosed)> {
        self.dialog_dismissed.take()
    }

    pub(super) fn top_owned_modal(&self) -> Option<NodeId> {
        self.top_modal()
            .filter(|id| self.owned_modals.contains_key(id))
    }

    pub(super) fn dismiss_owned_modal(
        &mut self,
        request: DialogCloseRequest,
        hits: &[HitTestEntry],
    ) {
        if let Some(node) = self.top_owned_modal() {
            let is_drawer = matches!(self.owned_modals[&node].model, ModalModel::Drawer(_));
            if let Some(closed) = self.close_owned_modal(node, request, hits) {
                if is_drawer {
                    self.drawer_dismissed = Some((node, WgpuDrawerDismissal::Modal(closed)));
                } else {
                    self.dialog_dismissed = Some((node, closed));
                }
            }
        }
    }

    fn close_owned_modal(
        &mut self,
        node: NodeId,
        request: DialogCloseRequest,
        hits: &[HitTestEntry],
    ) -> Option<DialogClosed> {
        let was_top = self.top_modal() == Some(node);
        let dialog = self.owned_modals.get_mut(&node)?;
        let owned = self.modal_stack.get(node)?.owned.clone();
        let is_eligible = |id| eligible(hits, id);
        let closed = match &mut dialog.model {
            ModalModel::Dialog(dialog) => dialog.close(&mut self.modal_stack, request, is_eligible),
            ModalModel::Drawer(drawer) => {
                drawer
                    .model
                    .close(&mut self.modal_stack, request, is_eligible)
            }
        }?;
        self.finish_owned_modal_close(node, was_top, &owned, closed.refocus);
        Some(closed)
    }

    pub(super) fn finish_owned_modal_close(
        &mut self,
        node: NodeId,
        was_top: bool,
        owned: &[NodeId],
        refocus: Option<NodeId>,
    ) {
        self.owned_modals.remove(&node);
        if was_top {
            self.cancel_drawer_drag();
        }
        self.reconcile_overlay_removal(was_top, owned, refocus);
    }
}

pub(super) fn eligible(hits: &[HitTestEntry], node: NodeId) -> bool {
    hits.iter()
        .any(|entry| entry.node == node && !entry.disabled)
}

#[cfg(test)]
mod tests;
