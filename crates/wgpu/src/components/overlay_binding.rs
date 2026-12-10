//! Sync glue between a headless overlay component's own open/closed state
//! ([`mikui_core::overlay::PopoverState`], via `Dropdown`/`Select`/
//! `Combobox`) and [`InputRouter`]'s `OverlayStack` entry for it (#271).
//!
//! The two have no way to see each other without this: the router can
//! dismiss its entry on its own (Escape, an outside press, a non-modal
//! Tab boundary) with nothing to tell the headless state it happened; the
//! headless state can close itself on its own (`confirm()`, typically)
//! with nothing to tell the router its entry is now stale. Left unsynced
//! in either direction, the stale side either traps input nothing is
//! really using (a stale router entry still topmost, still consuming
//! every key — see [`InputRouter::decide_key_press`]'s doc) or shows the
//! host state that disagrees with what's actually interactive (a headless
//! state that still thinks it's open).
//!
//! [`OverlayBinding`] is deliberately *not* generic over the headless
//! component's own type — it knows nothing about `Dropdown`/`Select`/
//! `Combobox` specifically, only the one `NodeId`/trigger identity every
//! one of them pushes onto the router the same way. A caller owning the
//! headless state calls `close()`/`handle_key_down` on it directly,
//! wherever this module's own doc says to; this module never reaches into
//! it.

use mikui_core::overlay::DismissOn;
use mikui_runtime::NodeId;

use crate::input_router::InputRouter;
use crate::types::Rect;

/// Binds one overlay's `NodeId`/trigger identity to [`InputRouter`]'s
/// stack — see the module doc for why this exists.
pub struct OverlayBinding {
    node: NodeId,
    trigger: NodeId,
}

impl OverlayBinding {
    pub fn new(node: NodeId, trigger: NodeId) -> Self {
        Self { node, trigger }
    }

    /// Pushes this overlay onto `router` as a non-modal
    /// [`DismissOn::popover`] entry with this binding's trigger recorded
    /// — call this at the same point the caller opens its own headless
    /// state (`Dropdown::open`, etc.), with the same `rect`/`owned` the
    /// caller's paint pass just placed it at.
    pub fn open(&self, router: &mut InputRouter, rect: Rect, owned: Vec<NodeId>) {
        router.push_overlay_with_trigger(
            self.node,
            rect,
            owned,
            DismissOn::popover(),
            self.trigger,
        );
    }

    /// Call once after every [`InputRouter::route`]/`route_key_with_hits`
    /// call — syncs a dismissal the router decided on its own (Escape, an
    /// outside press, a non-modal Tab boundary) back onto the headless
    /// state. `Some(trigger)` when this binding's own entry was the one
    /// dismissed: the caller must close its headless state and restore
    /// focus/cursor to the returned node. `None` otherwise — including
    /// when something *else* was dismissed, since [`InputRouter::take_dismissed`]
    /// is drained unconditionally either way (its own doc explains why:
    /// an explicit `pop_overlay`/`pop_overlay_with_trigger` call elsewhere
    /// never clears it, so a caller that skipped a drain could act on a
    /// stale dismissal from several events ago).
    pub fn sync_after_route(&self, router: &mut InputRouter) -> Option<NodeId> {
        match router.take_dismissed() {
            Some((node, trigger)) if node == self.node => Some(trigger.unwrap_or(self.trigger)),
            _ => None,
        }
    }

    /// Call after forwarding a key into the headless state closed it on
    /// its own (`confirm()`, typically, rather than a router-decided
    /// dismissal) — pops the now-stale router entry and returns the
    /// trigger to restore focus to. `None` when the router's topmost
    /// entry isn't this binding's own node (it wasn't pushed, something
    /// else is now on top, or `sync_after_route` already popped it this
    /// same event) — nothing of this binding's is left to pop.
    pub fn sync_after_close(&self, router: &mut InputRouter) -> Option<NodeId> {
        if router.top_modal() != Some(self.node) {
            return None;
        }
        router
            .pop_overlay_with_trigger()
            .map(|(_, trigger)| trigger.unwrap_or(self.trigger))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Point, Size};

    fn rect() -> Rect {
        Rect::new(Point::new(0.0, 0.0), Size::new(60.0, 40.0))
    }

    #[test]
    fn open_pushes_a_popover_scoped_entry_with_the_trigger_recorded() {
        let mut router = InputRouter::new();
        let binding = OverlayBinding::new(NodeId::from_raw(1, 0), NodeId::from_raw(5, 0));
        binding.open(&mut router, rect(), vec![]);
        assert_eq!(router.top_modal(), Some(NodeId::from_raw(1, 0)));
    }

    #[test]
    fn sync_after_route_closes_on_a_router_decided_dismissal() {
        // A plain `pop_modal()` doesn't set `last_dismissed` — only the
        // *internal* dismissal paths do (Escape, outside-press, Tab). Go
        // through a real one (Escape, via `route_key`) so this proves the
        // actual wiring rather than a pop that would never come from
        // `route` in the first place.
        let mut router = InputRouter::new();
        let binding = OverlayBinding::new(NodeId::from_raw(1, 0), NodeId::from_raw(5, 0));
        binding.open(&mut router, rect(), vec![]);
        router.route_key(
            winit::keyboard::PhysicalKey::Code(winit::keyboard::KeyCode::Escape),
            winit::event::ElementState::Pressed,
            false,
        );
        assert_eq!(
            binding.sync_after_route(&mut router),
            Some(NodeId::from_raw(5, 0))
        );
    }

    #[test]
    fn sync_after_route_ignores_a_dismissal_that_belongs_to_a_different_entry() {
        let mut router = InputRouter::new();
        let binding = OverlayBinding::new(NodeId::from_raw(1, 0), NodeId::from_raw(5, 0));
        router.push_modal(NodeId::from_raw(2, 0), rect(), vec![]); // unrelated dialog
        router.route_key(
            winit::keyboard::PhysicalKey::Code(winit::keyboard::KeyCode::Escape),
            winit::event::ElementState::Pressed,
            false,
        );
        assert_eq!(binding.sync_after_route(&mut router), None);
    }

    #[test]
    fn sync_after_close_pops_a_stale_entry_left_behind_by_a_headless_confirm() {
        let mut router = InputRouter::new();
        let binding = OverlayBinding::new(NodeId::from_raw(1, 0), NodeId::from_raw(5, 0));
        binding.open(&mut router, rect(), vec![]);
        // The headless state closed itself (confirm) — the router was
        // never told, so its entry is still topmost here.
        assert_eq!(router.top_modal(), Some(NodeId::from_raw(1, 0)));

        assert_eq!(
            binding.sync_after_close(&mut router),
            Some(NodeId::from_raw(5, 0))
        );
        assert!(router.top_modal().is_none());
    }

    #[test]
    fn sync_after_close_is_a_no_op_when_this_binding_was_never_pushed() {
        let mut router = InputRouter::new();
        let binding = OverlayBinding::new(NodeId::from_raw(1, 0), NodeId::from_raw(5, 0));
        assert_eq!(binding.sync_after_close(&mut router), None);
    }
}
