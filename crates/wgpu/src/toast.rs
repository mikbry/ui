//! Bounded, native projection of a shared Custom Toast viewport.
//!
//! Retained native applications use [`crate::WgpuApp::push_toast`].
//! For a caller-owned scene, the host draws this after page content and before modal surfaces. Route
//! input through [`InputRouter::route_with_toast`](crate::input_router::InputRouter::route_with_toast)
//! with the same projection. On change, repaint from the current tree.
//! Before routing input, call [`WgpuToastStack::expire`] and rebuild if rows
//! expired so the remaining hit regions match their new positions. Use
//! [`WgpuToastStack::next_deadline`] to wake an otherwise idle event loop.

use std::sync::{Arc, Weak};
use std::time::Instant;

use mikui_core::components::{ToastPlacement, ToastViewport};
use mikui_core::headless::toast::{ToastId, ToastStack, ToastTarget, ToastVariant};
use mikui_runtime::{AppTree, NodeId};

use crate::{components::toast_rows, PanelLayout, Point, Rect, Scene, Size, WgpuTheme};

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
    layout: PanelLayout<ToastTarget>,
}

impl WgpuToastStack {
    /// Bind to a `ToastViewport` Custom node in the host tree.
    pub fn new(tree: &AppTree, mount: NodeId) -> Option<Self> {
        ToastViewport::placement(tree, mount)?;
        Some(Self {
            mount,
            tree: tree.identity(),
            life: Arc::new(()),
            stack: ToastStack::new(),
            deadlines: Vec::new(),
            layout: PanelLayout::default(),
        })
    }

    pub(crate) fn mounted(&self, tree: &AppTree) -> bool {
        self.tree.ptr_eq(&tree.identity()) && ToastViewport::placement(tree, self.mount).is_some()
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
        if let Some(deadline) = deadline {
            self.deadlines.push((id, deadline));
        }
        id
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

        let width = (viewport.width - 2.0 * GUTTER).clamp(0.0, WIDTH);
        let height = (viewport.height - 2.0 * GUTTER).max(0.0);
        let region = Rect::new(
            Point::new(viewport.width - GUTTER - width, GUTTER),
            Size::new(width, height),
        );
        toast_rows(
            scene,
            &mut self.layout,
            region,
            self.stack.active().iter().rev().take(VISIBLE_CAP),
            theme,
            |target| target,
            placement == ToastPlacement::BottomRight,
        );
    }

    /// Pointer regions in paint order. Later entries win when regions overlap.
    pub fn layout(&self) -> &PanelLayout<ToastTarget> {
        &self.layout
    }

    pub(crate) fn clear_hits(&mut self) {
        self.layout.hit_regions.clear();
    }

    pub(crate) fn hit(&self, cursor: Point) -> Option<ToastTarget> {
        self.layout.hit(cursor).map(|hit| hit.target)
    }
}

/// Keep the owner token alive across frames. Row IDs are local to one stack.
#[derive(Debug)]
pub(crate) struct ToastPress {
    life: Arc<()>,
    target: ToastTarget,
}

impl ToastPress {
    pub(crate) fn new(stack: &WgpuToastStack, target: ToastTarget) -> Self {
        Self {
            life: Arc::clone(&stack.life),
            target,
        }
    }

    pub(crate) fn matches(&self, stack: &WgpuToastStack, target: ToastTarget) -> bool {
        self.target == target && Arc::ptr_eq(&self.life, &stack.life)
    }
}

#[cfg(test)]
mod tests;
