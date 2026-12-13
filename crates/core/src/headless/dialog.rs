//! Generic modal lifecycle, independent of destructive AlertDialog and Sheet.
//! The host mounts/names the panel, traps Tab using the shared overlay ownership,
//! and supplies live focus eligibility. No input routing or application action
//! runs here. Consume transition/focus results before invoking application code.
use mikui_runtime::NodeId;

use crate::{
    geometry::{Point, Rect},
    overlay::{DismissOn, OverlayEntry, OverlayStack},
};

/// A trigger records the actual opener, not a component's default trigger.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogOpenReason {
    Trigger(NodeId),
    /// Optional focus captured by the host before opening without a trigger.
    Programmatic {
        return_focus: Option<NodeId>,
    },
}

impl DialogOpenReason {
    fn return_focus(self) -> Option<NodeId> {
        match self {
            Self::Trigger(node) => Some(node),
            Self::Programmatic { return_focus } => return_focus,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogCloseReason {
    CloseControl(NodeId),
    Cancel(NodeId),
    Confirm(NodeId),
    Escape,
    OutsidePress,
    Programmatic,
    Unmount,
}

/// The host explicitly assigns Close/Cancel/Confirm meaning to a live control.
/// Ordinary content activation, Enter, Escape and backdrop presses never imply
/// confirmation. A request is made only after any application validation passes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DialogCloseRequest {
    CloseControl(NodeId),
    Cancel(NodeId),
    Confirm(NodeId),
    Escape,
    /// A fresh primary press, already hit-tested by the host. Consume its entire
    /// gesture even when the close exposes another overlay/background control.
    OutsidePress {
        point: Point,
        hit: Option<NodeId>,
    },
    Programmatic,
    Unmount,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DialogOpened {
    pub reason: DialogOpenReason,
    /// First eligible owned control, or the panel identity for empty content.
    /// The host must make the panel programmatically focusable in that case.
    pub focus: NodeId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DialogClosed {
    pub reason: DialogCloseReason,
    /// Validated against live host eligibility AND the surviving top overlay.
    /// Apply immediately, before callbacks; never retain across a reopen or
    /// other tree/stack mutation. None means no valid restoration destination.
    pub refocus: Option<NodeId>,
}

/// One retained generic Dialog with a unique, host-mounted panel identity.
///
/// All lifecycle operations for this identity go through this owner. Other
/// overlays may share/mutate the stack; do not independently remove this entry.
/// Eligibility means mounted, visible, enabled, focusable and not inert, checked
/// by exact generational identity. The host refreshes ownership when it changes.
/// Tab/Shift+Tab stay within current eligible `owned` controls (panel fallback
/// when empty); actual focus, held-key/release ownership and paint remain host
/// responsibilities. There is deliberately no callback that can reenter a
/// half-completed transition. Returned reasons are notifications, not actions.
#[derive(Debug)]
pub struct Dialog {
    node: NodeId,
    opened: Option<DialogOpenReason>,
}

impl Dialog {
    pub fn new(node: NodeId) -> Self {
        Self { node, opened: None }
    }

    pub fn is_open(&self) -> bool {
        self.opened.is_some()
    }

    pub fn open_reason(&self) -> Option<DialogOpenReason> {
        self.opened
    }

    pub(super) fn is_topmost(&self, stack: &OverlayStack) -> bool {
        stack.top_node() == Some(self.node)
    }

    /// Idempotent: reopening an open Dialog does not replace its opener, reorder
    /// the stack or reset focus. A user trigger must be eligible and belong to
    /// the current top overlay when one exists. Programmatic opening bypasses
    /// that trigger gate and supports an absent/disabled original trigger.
    pub fn open(
        &mut self,
        stack: &mut OverlayStack,
        reason: DialogOpenReason,
        rect: Rect,
        owned: Vec<NodeId>,
        eligible: impl Fn(NodeId) -> bool,
    ) -> Option<DialogOpened> {
        if self.is_open() || !valid_rect(rect) {
            return None;
        }
        if let DialogOpenReason::Trigger(trigger) = reason {
            if !eligible(trigger) || stack.top().is_some_and(|top| !top.owned.contains(&trigger)) {
                return None;
            }
        }
        let owned = live_owned(owned, &eligible);
        let focus = owned.first().copied().unwrap_or(self.node);
        stack.push(self.entry(rect, owned, reason.return_focus().filter(|n| eligible(*n))));
        self.opened = Some(reason);
        Some(DialogOpened { reason, focus })
    }

    /// Refresh geometry/eligible ownership in place, including while covered.
    /// No transition/focus reset. Shared stack invalidation prevents a vanished
    /// parent control from being resurrected as this Dialog's return target.
    /// Invalid bounds leave the prior entry intact; unmount explicitly instead.
    pub fn refresh(
        &self,
        stack: &mut OverlayStack,
        rect: Rect,
        owned: Vec<NodeId>,
        eligible: impl Fn(NodeId) -> bool,
    ) -> bool {
        let Some(reason) = self.opened else {
            return false;
        };
        if !valid_rect(rect) {
            return false;
        }
        stack.push(self.entry(rect, live_owned(owned, &eligible), reason.return_focus()));
        true
    }

    /// User dismissal/actions only affect the topmost Dialog. Control requests
    /// require current ownership and live eligibility. Programmatic close and
    /// unmount can remove a covered entry by identity, without stealing focus.
    /// Close commits before returning; the host then restores focus and may
    /// dispatch the explicit Cancel/Confirm action exactly once. Rejected and
    /// duplicate requests return None and must not dispatch an action.
    pub fn close(
        &mut self,
        stack: &mut OverlayStack,
        request: DialogCloseRequest,
        eligible: impl Fn(NodeId) -> bool,
    ) -> Option<DialogClosed> {
        if !self.is_open() {
            return None;
        }
        let topmost = self.is_topmost(stack);
        let reason = match request {
            DialogCloseRequest::Programmatic => DialogCloseReason::Programmatic,
            DialogCloseRequest::Unmount => DialogCloseReason::Unmount,
            _ if !topmost => return None,
            DialogCloseRequest::CloseControl(node)
            | DialogCloseRequest::Cancel(node)
            | DialogCloseRequest::Confirm(node) => {
                if !stack.top_owned().contains(&node) || !eligible(node) {
                    return None;
                }
                match request {
                    DialogCloseRequest::CloseControl(_) => DialogCloseReason::CloseControl(node),
                    DialogCloseRequest::Cancel(_) => DialogCloseReason::Cancel(node),
                    _ => DialogCloseReason::Confirm(node),
                }
            }
            DialogCloseRequest::Escape => {
                if stack.escape_target() != Some(self.node) {
                    return None;
                }
                DialogCloseReason::Escape
            }
            DialogCloseRequest::OutsidePress { point, hit } => {
                if !stack.outside_press_dismisses(point, hit) {
                    return None;
                }
                DialogCloseReason::OutsidePress
            }
        };
        let removed = stack.remove(self.node);
        self.opened = None;
        let refocus = removed
            .and_then(|entry| {
                entry
                    .trigger
                    .filter(|n| *n != self.node && !entry.owned.contains(n))
            })
            .filter(|target| {
                topmost
                    && eligible(*target)
                    && stack.top().is_none_or(|top| top.owned.contains(target))
            });
        Some(DialogClosed { reason, refocus })
    }

    fn entry(&self, rect: Rect, owned: Vec<NodeId>, trigger: Option<NodeId>) -> OverlayEntry {
        OverlayEntry {
            node: self.node,
            rect,
            owned,
            trigger,
            modal: true,
            dismiss: DismissOn::modal(),
        }
    }
}

fn live_owned(owned: Vec<NodeId>, eligible: &impl Fn(NodeId) -> bool) -> Vec<NodeId> {
    let mut live = Vec::new();
    for node in owned {
        if eligible(node) && !live.contains(&node) {
            live.push(node);
        }
    }
    live
}

fn valid_rect(rect: Rect) -> bool {
    [rect.origin.x, rect.origin.y, rect.right(), rect.bottom()]
        .iter()
        .all(|n| n.is_finite())
        && rect.size.width > 0.0
        && rect.size.height > 0.0
}
