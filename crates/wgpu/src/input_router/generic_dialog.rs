//! Retained generic Dialogs in the same stack as the router's other overlays.
use std::sync::Arc;

use mikui_core::headless::{
    Dialog, DialogCloseRequest, DialogClosed, DialogOpenReason, DialogOpened,
};
use mikui_runtime::NodeId;

use super::{to_core_rect, HitTestEntry, InputRouter, Rect};

/// Identifies one opening of one Dialog in one router. Capture it before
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

#[derive(Debug)]
pub(super) struct OpenDialog {
    model: Dialog,
    life: Arc<()>,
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
        let mut model = Dialog::new(node);
        let opened = model.open(
            &mut self.modal_stack,
            reason,
            to_core_rect(rect),
            owned,
            is_eligible,
        )?;
        self.dialogs.insert(
            node,
            OpenDialog {
                model,
                life: Arc::new(()),
            },
        );
        self.last_dismissed.retain(|(id, _)| *id != node);
        self.dialog_dismissed = None;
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
        let Some(dialog) = self.dialogs.get(&node) else {
            return false;
        };
        let prior = self
            .modal_stack
            .get(node)
            .expect("mounted Dialog entry")
            .owned
            .clone();
        let was_top = self.top_modal() == Some(node);
        if !dialog
            .model
            .refresh(&mut self.modal_stack, to_core_rect(rect), owned, |id| {
                id != node && eligible(hits, id)
            })
        {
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

    pub fn dialog_generation(&self, node: NodeId) -> Option<WgpuDialogGeneration> {
        let dialog = self.dialogs.get(&node)?;
        Some(WgpuDialogGeneration {
            node,
            life: dialog.life.clone(),
        })
    }

    /// Keyboard focus within the topmost generic Dialog, with panel fallback.
    /// After pointer activation, use `notify_focus_moved` to update the router.
    pub fn dialog_focus(&self, hits: &[HitTestEntry]) -> Option<NodeId> {
        let node = self.top_dialog()?;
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
        if !Arc::ptr_eq(&self.dialogs.get(&node)?.life, &generation.life) {
            return None;
        }
        let request = match request {
            WgpuDialogCloseRequest::CloseControl(id) => DialogCloseRequest::CloseControl(id),
            WgpuDialogCloseRequest::Cancel(id) => DialogCloseRequest::Cancel(id),
            WgpuDialogCloseRequest::Confirm(id) => DialogCloseRequest::Confirm(id),
            WgpuDialogCloseRequest::Programmatic => DialogCloseRequest::Programmatic,
            WgpuDialogCloseRequest::Unmount => DialogCloseRequest::Unmount,
        };
        self.close_dialog_model(node, request, hits)
    }

    /// Takes the typed Escape or backdrop dismissal for the last routed event.
    /// Consume it immediately, before changing the stack or routing more input.
    pub fn take_dialog_dismissed(&mut self) -> Option<(NodeId, DialogClosed)> {
        self.dialog_dismissed.take()
    }

    pub(super) fn top_dialog(&self) -> Option<NodeId> {
        self.top_modal().filter(|id| self.dialogs.contains_key(id))
    }

    pub(super) fn dismiss_dialog(&mut self, request: DialogCloseRequest, hits: &[HitTestEntry]) {
        if let Some(node) = self.top_dialog() {
            if let Some(closed) = self.close_dialog_model(node, request, hits) {
                self.dialog_dismissed = Some((node, closed));
            }
        }
    }

    fn close_dialog_model(
        &mut self,
        node: NodeId,
        request: DialogCloseRequest,
        hits: &[HitTestEntry],
    ) -> Option<DialogClosed> {
        let was_top = self.top_modal() == Some(node);
        let dialog = self.dialogs.get_mut(&node)?;
        let owned = self.modal_stack.get(node)?.owned.clone();
        let closed = dialog
            .model
            .close(&mut self.modal_stack, request, |id| eligible(hits, id))?;
        self.dialogs.remove(&node);
        self.reconcile_overlay_removal(was_top, &owned, closed.refocus);
        Some(closed)
    }
}

pub(super) fn eligible(hits: &[HitTestEntry], node: NodeId) -> bool {
    hits.iter()
        .any(|entry| entry.node == node && !entry.disabled)
}

#[cfg(test)]
mod tests;
