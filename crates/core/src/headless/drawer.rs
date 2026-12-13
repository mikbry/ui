//! Bounded modal Drawer: Dialog lifecycle, Sheet geometry, and the default
//! no-snap-point Vaul 1.1.2 release decision. Hosts own gesture arbitration,
//! fresh keyboard activation, mounting, actual focus and motion.
use mikui_runtime::NodeId;

use super::{Dialog, DialogCloseRequest, DialogClosed, DialogOpenReason, DialogOpened, Sheet};
use crate::{
    geometry::Rect,
    overlay::{OverlayStack, Side},
};

/// One host-approved release of a current, uncancelled drag. Normalize the
/// physical axis so positive distance points outward (down/right/up/left for
/// Bottom/Right/Top/Left). Both panel geometry and distance must use logical
/// pixels, with duration in milliseconds, for Vaul's velocity threshold.
/// Other host units require conversion of geometry and samples together.
///
/// The host excludes scrolling, editing, text selection and no-drag targets;
/// it owns capture, direction locking, cancellation and gesture/life identity.
/// Never submit a delayed release after close/reopen, resize or coverage change.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawerDrag {
    pub outward_distance: f32,
    pub duration_ms: f32,
}

/// A valid release either returns to the open position without changing focus
/// or commits a close. Rejected releases return None and change nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawerDragSettled {
    Open,
    /// Apply validated restoration immediately, before callbacks/reentry, just
    /// like DialogClosed. A drag close never implies a content action.
    Closed {
        refocus: Option<NodeId>,
    },
}

/// Retain one owner per unique mounted panel. All lifecycle operations for
/// this identity go through it. Shared Dialog requests/results deliberately
/// retain their existing meaning; there is no second modal policy or callback.
///
/// Defaults to Bottom with a fixed 320-unit extent. This is bounded geometry,
/// not shadcn's content sizing, responsive CSS or animation. Snap points,
/// nonmodal/nondismissible variants and raw event routing are not supported.
pub struct Drawer {
    dialog: Dialog,
    panel: Sheet,
}

impl Drawer {
    pub fn new(node: NodeId) -> Self {
        Self {
            dialog: Dialog::new(node),
            panel: Sheet::new().side(Side::Bottom),
        }
    }

    /// Configure before opening. Reconfiguration while open requires refresh
    /// with the current viewport and ownership before accepting further input.
    pub fn side(mut self, side: Side) -> Self {
        self.panel = self.panel.side(side);
        self
    }

    /// Same validation/clamping as Sheet; invalid values retain the extent.
    pub fn extent(mut self, extent: f32) -> Self {
        self.panel = self.panel.extent(extent);
        self
    }

    pub fn panel_rect(&self, viewport: Rect) -> Option<Rect> {
        self.panel.panel_rect(viewport)
    }

    pub fn is_open(&self) -> bool {
        self.dialog.is_open()
    }

    pub fn open_reason(&self) -> Option<DialogOpenReason> {
        self.dialog.open_reason()
    }

    /// Uses Dialog's live trigger/coverage gate, initial focus and idempotence.
    /// Host keyboard button activation submits Trigger(actual_opener); disabled
    /// state is part of `eligible`, not a cached Drawer flag. Programmatic
    /// opening supports an absent trigger. See Dialog::open for eligibility.
    pub fn open(
        &mut self,
        stack: &mut OverlayStack,
        reason: DialogOpenReason,
        viewport: Rect,
        owned: Vec<NodeId>,
        eligible: impl Fn(NodeId) -> bool,
    ) -> Option<DialogOpened> {
        self.dialog
            .open(stack, reason, self.panel_rect(viewport)?, owned, eligible)
    }

    /// Refresh geometry/ownership in place, even while covered. Invalid bounds
    /// leave the prior entry intact; explicitly Unmount if it no longer exists.
    pub fn refresh(
        &self,
        stack: &mut OverlayStack,
        viewport: Rect,
        owned: Vec<NodeId>,
        eligible: impl Fn(NodeId) -> bool,
    ) -> bool {
        self.panel_rect(viewport)
            .is_some_and(|rect| self.dialog.refresh(stack, rect, owned, eligible))
    }

    /// Delegates explicit controls, Escape, outside press, host close and
    /// Unmount to Dialog. Enter/Space in ordinary content never closes by
    /// itself. Hosts designate and validate any Close/Cancel/Confirm control.
    /// Consume the entire dismissal gesture; apply results before callbacks.
    pub fn close(
        &mut self,
        stack: &mut OverlayStack,
        request: DialogCloseRequest,
        eligible: impl Fn(NodeId) -> bool,
    ) -> Option<DialogClosed> {
        self.dialog.close(stack, request, eligible)
    }

    /// Default no-snap release policy from Vaul 1.1.2: an outward distance of
    /// at least 25% of the current visible panel extent, OR speed strictly above
    /// 0.4 logical pixels/ms, closes. Inward/zero motion returns open regardless
    /// of speed. No timers or intermediate drag position are retained.
    ///
    /// Only the topmost open Drawer accepts releases from its eligible panel or
    /// an eligible owned identity. `eligible` has Dialog's live focus semantics;
    /// the host makes the panel programmatically focusable. A disabled trigger
    /// does not disable an already-open panel. Nonfinite samples or nonpositive
    /// durations reject atomically. Use current laid-out geometry via refresh.
    pub fn settle_drag(
        &mut self,
        stack: &mut OverlayStack,
        source: NodeId,
        drag: DrawerDrag,
        eligible: impl Fn(NodeId) -> bool,
    ) -> Option<DrawerDragSettled> {
        if !self.is_open()
            || !self.dialog.is_topmost(stack)
            || !drag.outward_distance.is_finite()
            || !drag.duration_ms.is_finite()
            || drag.duration_ms <= 0.0
        {
            return None;
        }
        let top = stack.top()?;
        if (source != top.node && !top.owned.contains(&source)) || !eligible(source) {
            return None;
        }
        let extent = match self.panel.panel_side() {
            Side::Top | Side::Bottom => top.rect.size.height,
            Side::Left | Side::Right => top.rect.size.width,
        };
        if drag.outward_distance <= 0.0
            || (drag.outward_distance < extent * 0.25
                && drag.outward_distance / drag.duration_ms <= 0.4)
        {
            return Some(DrawerDragSettled::Open);
        }
        // All user gates have passed. Let Dialog perform the one atomic close
        // and validate the anchor against the surviving stack. The public drag
        // result identifies this as a drag, not a programmatic notification.
        let closed = self
            .dialog
            .close(stack, DialogCloseRequest::Programmatic, eligible)?;
        Some(DrawerDragSettled::Closed {
            refocus: closed.refocus,
        })
    }
}
