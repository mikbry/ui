//! Bounded, native projection of a shared Custom Toast viewport.
//!
//! Retained native applications use [`crate::WgpuApp::push_toast`].
//! For a caller-owned scene, the host draws this after page content and before modal surfaces. Route
//! input through [`InputRouter::route_with_toast`](crate::input_router::InputRouter::route_with_toast)
//! with the same projection. On change, repaint from the current tree.
//! Before routing input, call [`WgpuToastStack::expire`] and rebuild if rows
//! expired so the remaining hit regions match their new positions. Use
//! [`WgpuToastStack::next_deadline`] to wake an otherwise idle event loop.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Weak};
use std::time::Instant;

use mikui_core::components::{ToastPlacement, ToastViewport};
use mikui_core::headless::toast::{ToastId, ToastStack, ToastTarget, ToastVariant};
use mikui_runtime::{AppTree, NodeId};

use crate::walker::text_smoothing;
use crate::{components::toast_rows, HitRegion, PanelLayout, Point, Rect, Scene, Size, WgpuTheme};

const ACTIVE_CAP: usize = 8;
const VISIBLE_CAP: usize = 3;
const WIDTH: f32 = 320.0;
const GUTTER: f32 = 12.0;

/// One Toast viewport with stable targets and optional per-toast deadlines.
pub struct WgpuToastStack {
    pub(crate) mount: NodeId,
    tree: Weak<()>,
    life: Arc<()>,
    stack: ToastStack,
    deadlines: Vec<(ToastId, Instant)>,
    // Each live toast's accessibility key.
    keys: Vec<(ToastId, u32)>,
    placement: ToastPlacement,
    layout: PanelLayout<ToastTarget>,
    // The place in the scene where the last paint of the rows starts.
    painted_at: usize,
}

impl WgpuToastStack {
    /// Bind to a `ToastViewport` Custom node in the host tree.
    pub fn new(tree: &AppTree, mount: NodeId) -> Option<Self> {
        Some(Self {
            placement: ToastViewport::placement(tree, mount)?,
            mount,
            tree: tree.identity(),
            life: Arc::new(()),
            stack: ToastStack::new(),
            deadlines: Vec::new(),
            keys: Vec::new(),
            layout: PanelLayout::default(),
            painted_at: 0,
        })
    }

    pub(crate) fn mounted(&self, tree: &AppTree) -> bool {
        self.tree.ptr_eq(&tree.identity()) && ToastViewport::placement(tree, self.mount).is_some()
    }

    /// Names one toast among all, for as long as it lives.
    #[allow(dead_code)] // Read where an accessibility host is compiled.
    pub(crate) fn key(&self, toast: ToastId) -> Option<u32> {
        let found = self.keys.iter().find(|&&(id, _)| id == toast);
        found.map(|&(_, key)| key)
    }

    pub fn stack(&self) -> &ToastStack {
        &self.stack
    }

    /// Enqueue a toast. At capacity, dismiss the oldest active toast.
    pub fn push(
        &mut self,
        variant: ToastVariant,
        message: impl Into<String>,
        deadline: Option<Instant>,
    ) -> ToastId {
        if self.stack.active().len() == ACTIVE_CAP {
            self.apply(ToastTarget::Dismiss(self.stack.active()[0].id));
        }
        let id = self.stack.push(variant, message);
        // No two toasts share one, and it is not reused: an id restarts with
        // each stack, and a hash of it can repeat.
        static NEXT_KEY: AtomicU32 = AtomicU32::new(0);
        let key = NEXT_KEY.fetch_add(1, Ordering::Relaxed);
        let active = self.stack.active();
        self.keys
            .retain(|&(kept, _)| active.iter().any(|toast| toast.id == kept));
        self.keys.push((id, key));
        if let Some(deadline) = deadline {
            self.deadlines.push((id, deadline));
        }
        id
    }

    /// Capture a row action for later dispatch by [`crate::WgpuApp::apply_toast`].
    /// Capture it while this stack owns the row, before queuing the action.
    pub fn action(&self, target: ToastTarget) -> WgpuToastAction {
        WgpuToastAction {
            life: Arc::clone(&self.life),
            target,
        }
    }

    pub fn apply(&mut self, target: ToastTarget) -> bool {
        let changed = self.stack.apply(target);
        if let ToastTarget::Dismiss(id) = target {
            self.deadlines.retain(|(pending, _)| *pending != id);
            self.layout
                .hit_regions
                .retain(|region| match region.target {
                    ToastTarget::Dismiss(row)
                    | ToastTarget::ToggleMinimise(row)
                    | ToastTarget::MarkRead(row) => row != id,
                });
        }
        changed
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        self.deadlines.iter().map(|(_, deadline)| *deadline).min()
    }

    /// Dismiss due toasts through their original IDs. Returns whether to repaint.
    pub fn expire(&mut self, now: Instant) -> bool {
        let mut changed = false;
        while let Some(index) = self
            .deadlines
            .iter()
            .position(|(_, deadline)| *deadline <= now)
        {
            changed |= self.apply(ToastTarget::Dismiss(self.deadlines[index].0));
        }
        changed
    }

    /// Paint at most three rows and replace the pointer regions for this frame.
    /// A hidden or removed Custom node contributes no paint or input.
    pub fn paint(&mut self, tree: &AppTree, scene: &mut Scene, theme: &WgpuTheme) {
        self.clear_hits();
        if !self.tree.ptr_eq(&tree.identity()) {
            return;
        }
        let viewport = scene.viewport;
        let Some(placement) = ToastViewport::placement(tree, self.mount) else {
            return;
        };
        if self.stack.active().is_empty() || tree.is_hidden_at_viewport(self.mount, viewport.width)
        {
            return;
        }

        self.placement = placement;
        let width = (viewport.width - 2.0 * GUTTER).clamp(0.0, WIDTH);
        let height = (viewport.height - 2.0 * GUTTER).max(0.0);
        let region = Rect::new(
            Point::new(viewport.width - GUTTER - width, GUTTER),
            Size::new(width, height),
        );
        self.painted_at = scene.primitives.len();
        let part = text_smoothing::open(scene, tree.get(self.mount));
        toast_rows(
            scene,
            &mut self.layout,
            region,
            self.stack.active().iter().rev().take(VISIBLE_CAP),
            theme,
            |target| target,
            placement == ToastPlacement::BottomRight,
        );
        text_smoothing::close(scene, part);
    }

    #[allow(dead_code)] // Read where an accessibility host is compiled.
    pub(crate) fn painted_at(&self) -> usize {
        self.painted_at
    }

    /// Pointer regions in paint order. Later entries win when regions overlap.
    pub fn layout(&self) -> &PanelLayout<ToastTarget> {
        &self.layout
    }

    pub(crate) fn clear_hits(&mut self) {
        self.layout.hit_regions.clear();
    }

    pub(crate) fn press(&self, hit: &HitRegion<ToastTarget>) -> ToastPress {
        ToastPress {
            action: self.action(hit.target),
            rect: hit.rect,
            placement: self.placement,
        }
    }
}

/// A typed row action bound to the stack that issued it. Mount and row IDs
/// can both recur after tree replacement. This token retains neither tree nor rows.
#[derive(Clone, Debug)]
pub struct WgpuToastAction {
    life: Arc<()>,
    pub(crate) target: ToastTarget,
}

impl WgpuToastAction {
    pub(crate) fn belongs_to(&self, stack: &WgpuToastStack) -> bool {
        Arc::ptr_eq(&self.life, &stack.life)
    }
}

impl PartialEq for WgpuToastAction {
    fn eq(&self, other: &Self) -> bool {
        self.target == other.target && Arc::ptr_eq(&self.life, &other.life)
    }
}

/// A pointer gesture also depends on the geometry seen at press time.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ToastPress {
    pub(crate) action: WgpuToastAction,
    pub(crate) rect: Rect,
    placement: ToastPlacement,
}

#[cfg(test)]
mod tests;
