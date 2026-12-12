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

use mikui_core::input::Key;
use mikui_core::overlay::{DismissOn, OverlayMenu};
use mikui_runtime::NodeId;

use crate::input_router::InputRouter;
use crate::types::Rect;

/// Binds one overlay's `NodeId`/trigger identity to [`InputRouter`]'s
/// stack — see the module doc for why this exists.
pub struct OverlayBinding {
    node: NodeId,
    trigger: NodeId,
}

/// What [`OverlayBinding::sync_after_route`] found when this binding's
/// own entry was dismissed by the router on its own — the dismissal
/// itself, reported separately from where (if anywhere) focus should
/// land, so a caller can't conflate "nothing of mine was dismissed"
/// (the outer `Option`, [`OverlayBinding::sync_after_route`]'s own
/// `None`) with "dismissed, but there's genuinely nowhere valid to
/// refocus" (`refocus: None` here).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RouteDismissal {
    /// Where to move focus, if anywhere identifiable. `None` when a
    /// cascade dismissed this entry and every entry above it that
    /// recorded a trigger, all the way down to one pushed without one
    /// ([`InputRouter::push_overlay`], not
    /// [`InputRouter::push_overlay_with_trigger`]) — there is nowhere
    /// valid left to land focus, not even this binding's own original
    /// trigger: that control can itself belong to an entry the very
    /// same cascade also just removed, so it's just as gone. The caller
    /// closes its headless state either way; it refocuses only when
    /// this is `Some`.
    pub refocus: Option<NodeId>,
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
    /// state. `Some(_)` when this binding's own entry was the one
    /// dismissed: the caller must close its headless state; `None`
    /// otherwise, nothing of this binding's was dismissed this event.
    ///
    /// The returned [`RouteDismissal::refocus`] is *not necessarily this
    /// binding's own trigger* — a Tab press that dismisses this entry
    /// can, in that same event, go on to land the router's own Tab-trap
    /// further along (a dialog's own next control, once the popover
    /// opened from its previous one is dismissed and that same Tab press
    /// keeps cycling the now-topmost dialog forward), or find nowhere
    /// valid at all (review, this round: a parent pushed via
    /// [`InputRouter::push_overlay`], with no recorded trigger of its
    /// own, dismissed in the same cascade as a child opened from inside
    /// it — the child's own trigger sits inside that now-also-closed
    /// parent, so it's just as gone; falling back to it anyway, as this
    /// used to, hands the host a removed control to refocus). Reporting
    /// the dismissal itself (the outer `Option`) separately from the
    /// optional destination ([`RouteDismissal::refocus`]) lets the
    /// caller close the headless state in that case without refocusing
    /// anything.
    ///
    /// Claims only this binding's own node via
    /// [`InputRouter::take_dismissed_for`] — a cascading Tab press (two
    /// stacked non-modal entries, each with nothing focusable) can
    /// dismiss more than one entry in a single event, each belonging to a
    /// *different* `OverlayBinding`; this must not drain or answer for
    /// some other binding's own queued entry, or that binding's own later
    /// call here would wrongly see nothing even though its own entry
    /// really was dismissed. When a cascade like that dismisses more than
    /// one entry, every one of them reports the *same* returned
    /// `refocus` regardless of which binding's own call claims it first
    /// — the router already resolved this to one shared destination
    /// before any binding gets to ask
    /// (`InputRouter::canonicalize_cascade_dismissal_triggers`), since an
    /// inner entry's own naive trigger can itself be a control that only
    /// existed inside an outer entry dismissed in the very same cascade,
    /// and so is just as gone.
    /// [`InputRouter`]'s own queue still bounds staleness (cleared every
    /// event a caller doesn't claim from), so a skipped sync still can't
    /// resurface several events later.
    pub fn sync_after_route(&self, router: &mut InputRouter) -> Option<RouteDismissal> {
        // `take_dismissed_for` already returns the *final* destination,
        // not this entry's own naive trigger — review, this round:
        // that used to only be true here, via a second check this
        // method ran on top of the router's own answer
        // (`trapped_focus_node().or(trigger)`), so a caller using
        // `InputRouter::take_dismissed`/`take_dismissed_for` directly
        // instead of this method saw the stale, pre-cascade trigger.
        // `InputRouter::canonicalize_cascade_dismissal_triggers` now
        // does that same preference once, at the source, so every
        // caller agrees without each needing its own copy of this
        // logic.
        let refocus = router.take_dismissed_for(self.node)?;
        Some(RouteDismissal { refocus })
    }

    /// Call after forwarding a key into the headless state closed it on
    /// its own (`confirm()`, typically, rather than a router-decided
    /// dismissal) — removes the now-stale router entry and returns the
    /// trigger to restore focus to. `None` when this binding's own node
    /// isn't on the stack at all (it wasn't pushed, or `sync_after_route`/
    /// an earlier call here already removed it this same event) —
    /// nothing of this binding's is left to remove.
    ///
    /// Removes this binding's own entry by identity
    /// ([`InputRouter::remove_overlay_with_trigger`]), not only when
    /// it's topmost (review, this round): a caller closing *this*
    /// binding's headless state while a *different* overlay — opened
    /// from a control inside it, say — is stacked above and still open
    /// used to find this entry isn't topmost and give up, leaving it
    /// stranded underneath. Once that other overlay later closed too,
    /// this now-topmost-but-already-closed entry would claim every key
    /// and pointer input with nothing visibly open to show for it. The
    /// still-open overlay above keeps its own Tab-cycle state untouched
    /// either way — only removing the genuinely topmost entry ever
    /// resets that.
    ///
    /// `.flatten()`, not `.map(|trigger| trigger.unwrap_or(self.trigger))`
    /// (review, this round): `remove_overlay_with_trigger`'s own inner
    /// `None` means the router already cleared this entry's trigger
    /// because the control it named was removed along with a parent
    /// entry (a submenu's trigger sitting inside a parent menu item,
    /// with the parent closed directly while the submenu stayed open)
    /// — falling back to `self.trigger`, this binding's own separately
    /// recorded copy of that exact same now-vanished control, silently
    /// resurrected it, defeating that cleanup. `self.trigger` otherwise
    /// never differs from the router's own entry.trigger anyway
    /// ([`Self::open`] always pushes `Some(self.trigger)`), so
    /// flattening changes nothing in the ordinary case and correctly
    /// reports no refocus destination in the dangling one.
    pub fn sync_after_close(&self, router: &mut InputRouter) -> Option<NodeId> {
        router.remove_overlay_with_trigger(self.node).flatten()
    }

    /// Forwards `key` into an already-open `menu`, then syncs a
    /// resulting confirm-driven close back onto `router`
    /// ([`Self::sync_after_close`]) — the production version of
    /// "forward the key, then notice it closed itself", rather than each
    /// caller re-deriving that sequence. Mirrors
    /// [`mikui_core::overlay::OverlayBinding::confirm_key`]'s own shape,
    /// but syncs against [`InputRouter`] instead of a plain
    /// `OverlayStack` — the router's *own* dismissal paths (Escape, an
    /// outside press, a non-modal Tab boundary) stay in
    /// [`Self::sync_after_route`], since those are decided autonomously
    /// by `InputRouter` between events, not by this call. `None` when
    /// this binding's entry isn't the router's topmost (a covered
    /// entry's `menu` is never forwarded the key at all), when `menu` is
    /// still open after `key` (nothing to sync yet), or when
    /// `sync_after_close` finds nothing of this binding's left to pop.
    pub fn confirm_key(
        &self,
        router: &mut InputRouter,
        menu: &mut impl OverlayMenu,
        key: Key,
    ) -> Option<NodeId> {
        // Only the router's topmost entry is ever live (#271 acceptance
        // criterion #4) — a covered entry's `menu` must not see the key
        // at all, not even to navigate it.
        if router.top_modal() != Some(self.node) {
            return None;
        }
        // `as_str_in`, not `as_str` — see `mikui_core::overlay::
        // OverlayBinding::confirm_key`'s own doc on why: `as_str` drops
        // a typed non-ASCII character silently instead of forwarding it.
        let mut key_buf = [0u8; 4];
        if let Some(key_str) = key.as_str_in(&mut key_buf) {
            menu.handle_key_down(key_str);
        }
        if menu.is_open() {
            return None;
        }
        self.sync_after_close(router)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input_router::RouterKey;
    use crate::types::{CornerRadii, Point, Size};
    use crate::walker::HitTestEntry;

    fn rect() -> Rect {
        Rect::new(Point::new(0.0, 0.0), Size::new(60.0, 40.0))
    }

    fn button(idx: u32, rect: Rect) -> HitTestEntry {
        HitTestEntry {
            disabled: false,
            rect,
            node: NodeId::from_raw(idx, 0),
            action: None,
            corner_radii: CornerRadii::all(0.0),
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
        }
    }

    #[test]
    fn open_pushes_a_popover_scoped_entry_with_the_trigger_recorded() {
        let mut router = InputRouter::new();
        let binding = OverlayBinding::new(NodeId::from_raw(1, 0), NodeId::from_raw(5, 0));
        binding.open(&mut router, rect(), vec![]);
        assert_eq!(router.top_modal(), Some(NodeId::from_raw(1, 0)));
    }

    #[test]
    fn opening_an_already_open_binding_again_does_not_leave_a_duplicate_entry_behind() {
        // Review (#271): same hazard as `mikui_core::overlay`'s own
        // `OverlayBinding::open` — `InputRouter::push_overlay_entry`
        // pushes into the same `OverlayStack` type, so a caller calling
        // `open` twice before any dismissal used to leave a stale
        // duplicate entry behind here too, popped only once by the one
        // real Escape.
        let mut router = InputRouter::new();
        let binding = OverlayBinding::new(NodeId::from_raw(1, 0), NodeId::from_raw(5, 0));
        binding.open(&mut router, rect(), vec![]);
        binding.open(&mut router, rect(), vec![]);

        router.route_key(
            winit::keyboard::PhysicalKey::Code(winit::keyboard::KeyCode::Escape),
            winit::event::ElementState::Pressed,
            false,
        );
        assert_eq!(
            router.top_modal(),
            None,
            "one Escape must fully close it, not just pop a duplicate"
        );

        let after = router.route_key(
            winit::keyboard::PhysicalKey::Code(winit::keyboard::KeyCode::ArrowDown),
            winit::event::ElementState::Pressed,
            false,
        );
        assert!(
            !after.routed.is_consumed(),
            "nothing is open — a stale duplicate must not still claim this key"
        );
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
            Some(RouteDismissal {
                refocus: Some(NodeId::from_raw(5, 0))
            })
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
    fn syncing_the_wrong_binding_first_does_not_eat_the_right_ones_dismissal() {
        // Regression guard: the old single-slot `last_dismissed` let
        // whichever binding called `sync_after_route` first drain the
        // *one* queued dismissal regardless of whose node it actually
        // belonged to — so even though only `upper`'s entry was ever
        // dismissed here, `lower.sync_after_route` (called first, same as
        // a host syncing bindings in some arbitrary order) would eat it,
        // and `upper.sync_after_route`'s own later call would then find
        // nothing. Each binding must claim only its own node now.
        let mut router = InputRouter::new();
        let lower = OverlayBinding::new(NodeId::from_raw(1, 0), NodeId::from_raw(5, 0));
        let upper = OverlayBinding::new(NodeId::from_raw(2, 0), NodeId::from_raw(6, 0));
        lower.open(&mut router, rect(), vec![]);
        upper.open(&mut router, rect(), vec![]);

        // Escape only ever dismisses the topmost entry (`upper`) — not a
        // cascade, just two bindings sharing one router.
        router.route_key(
            winit::keyboard::PhysicalKey::Code(winit::keyboard::KeyCode::Escape),
            winit::event::ElementState::Pressed,
            false,
        );

        assert_eq!(
            lower.sync_after_route(&mut router),
            None,
            "lower's own entry was never dismissed"
        );
        assert_eq!(
            upper.sync_after_route(&mut router),
            Some(RouteDismissal {
                refocus: Some(NodeId::from_raw(6, 0))
            }),
            "upper's dismissal must still be there after lower's own \
             (non-matching) sync call"
        );
    }

    #[test]
    fn a_tab_cascade_through_two_empty_entries_notifies_both_bindings() {
        // Both entries have nothing focusable in their `owned` set — the
        // exact shape a real `Dropdown`/`Select`/`Combobox` binding opens
        // with (`open(..., vec![])`, since keyboard nav is driven by
        // `handle_key_down`, not Tab-focusable rows). One Tab press pops
        // both in `decide_tab_press`'s own cascade loop; the old
        // single-slot `last_dismissed` kept only the last hop, so
        // `lower`'s own menu would never learn it was dismissed.
        //
        // Both report `lower`'s own trigger (5), not each its own: for
        // `upper` to have been stacked on `lower` at all without an
        // intervening dismissal, its trigger must have been reached
        // through `lower`'s own open content — the only way to activate
        // it without first closing `lower` — so once this one Tab press
        // closes both, `upper`'s own trigger (6) is gone right along with
        // it. `canonicalize_cascade_dismissal_triggers` is what makes
        // both bindings converge on the one surviving destination
        // (`lower`'s, since it's dismissed last) regardless of which one
        // a host happens to sync first — see its own doc.
        let mut router = InputRouter::new();
        let lower = OverlayBinding::new(NodeId::from_raw(1, 0), NodeId::from_raw(5, 0));
        let upper = OverlayBinding::new(NodeId::from_raw(2, 0), NodeId::from_raw(6, 0));
        lower.open(&mut router, rect(), vec![]);
        upper.open(&mut router, rect(), vec![]);

        router.route_key(
            winit::keyboard::PhysicalKey::Code(winit::keyboard::KeyCode::Tab),
            winit::event::ElementState::Pressed,
            false,
        );

        assert_eq!(
            upper.sync_after_route(&mut router),
            Some(RouteDismissal {
                refocus: Some(NodeId::from_raw(5, 0))
            }),
            "upper was dismissed first in the cascade, but lower's trigger \
             survives the whole thing closing, not upper's own"
        );
        assert_eq!(
            lower.sync_after_route(&mut router),
            Some(RouteDismissal {
                refocus: Some(NodeId::from_raw(5, 0))
            }),
            "lower's own hop must survive upper's own sync call"
        );
        assert!(router.top_modal().is_none());
    }

    #[test]
    fn sync_after_route_returns_the_tab_cascades_own_further_landing_not_the_stale_trigger() {
        // A dialog with Tab-focusable controls A and B, and a popover
        // opened from A. Tab dismisses the popover (it has nothing of
        // its own to cycle through) *and*, in the very same
        // `decide_tab_press` call, continues cycling the now-topmost
        // dialog forward onto B — `router.trapped_focus_node()` already
        // reports B right after the press. `sync_after_route` must
        // report that, not the dismissal's own queued trigger (A,
        // captured at the moment the popover was popped, before the
        // cascade had a chance to move further).
        let mut router = InputRouter::new();
        let a = NodeId::from_raw(10, 0);
        let t = NodeId::from_raw(11, 0);
        let b = NodeId::from_raw(12, 0);
        router.push_modal(NodeId::from_raw(1, 0), rect(), vec![a, t, b]);
        let popover = OverlayBinding::new(NodeId::from_raw(2, 0), t);
        popover.open(&mut router, rect(), vec![]);

        let entries = [
            button(10, Rect::new(Point::new(10.0, 10.0), Size::new(20.0, 20.0))),
            button(11, Rect::new(Point::new(40.0, 10.0), Size::new(20.0, 20.0))),
            button(12, Rect::new(Point::new(70.0, 10.0), Size::new(20.0, 20.0))),
        ];
        router.route_keyboard(RouterKey::Tab, true, false, &entries);

        assert_eq!(
            router.trapped_focus_node(),
            Some(b),
            "the same Tab press must land the dialog's own trap on B, \
             one step past the restored trigger T"
        );
        assert_eq!(
            popover.sync_after_route(&mut router),
            Some(RouteDismissal { refocus: Some(b) }),
            "sync_after_route must report the Tab cascade's own \
             completed landing (B), not the stale trigger (T) the \
             popover was opened from"
        );
    }

    #[test]
    fn sync_after_route_converges_on_the_outermost_trigger_when_a_tab_cascade_empties_nested_popovers_regardless_of_sync_order(
    ) {
        // A page-level trigger `a` opens popover `parent`; a control `b`
        // *inside* `parent`'s own content opens popover `child`, nested on
        // top of it. Neither has anything Tab-focusable of its own, so one
        // Tab press cascades through both and empties the whole stack —
        // `child` first (it's topmost), then `parent`. `b` itself no
        // longer exists once `parent` is also gone, so `child`'s own
        // naive answer (refocus `b`) is stale the instant `parent` closes
        // too; the only destination that's still alive is `a`, the one
        // trigger that predates the whole chain.
        //
        // A host doesn't control which binding's `sync_after_route` it
        // calls first — it owns both bindings and iterates them however
        // its own tree happens to order them — so both orders must agree
        // on `a`.
        let a = NodeId::from_raw(10, 0);
        let b = NodeId::from_raw(11, 0);

        for parent_synced_first in [true, false] {
            let mut router = InputRouter::new();
            let parent = OverlayBinding::new(NodeId::from_raw(1, 0), a);
            parent.open(&mut router, rect(), vec![]);
            let child = OverlayBinding::new(NodeId::from_raw(2, 0), b);
            child.open(&mut router, rect(), vec![]);

            router.route_keyboard(RouterKey::Tab, true, false, &[]);
            assert!(router.top_modal().is_none(), "the whole stack must empty");

            let (first, second) = if parent_synced_first {
                (&parent, &child)
            } else {
                (&child, &parent)
            };
            assert_eq!(
                first.sync_after_route(&mut router),
                Some(RouteDismissal { refocus: Some(a) }),
                "parent_synced_first={parent_synced_first}: first sync_after_route call"
            );
            assert_eq!(
                second.sync_after_route(&mut router),
                Some(RouteDismissal { refocus: Some(a) }),
                "parent_synced_first={parent_synced_first}: second sync_after_route call \
                 must agree with the first, not fall back to its own now-dead trigger"
            );
        }
    }

    #[test]
    fn sync_after_route_converges_on_the_outermost_trigger_when_focus_loss_empties_nested_popovers_regardless_of_sync_order(
    ) {
        // Same scenario as the Tab-cascade version above, but the whole
        // window losing focus is the other path that can dismiss more
        // than one stacked entry in a single event
        // (`InputRouter::route_focus_lost`'s own cascading loop).
        let a = NodeId::from_raw(10, 0);
        let b = NodeId::from_raw(11, 0);

        for parent_synced_first in [true, false] {
            let mut router = InputRouter::new();
            let parent = OverlayBinding::new(NodeId::from_raw(1, 0), a);
            parent.open(&mut router, rect(), vec![]);
            let child = OverlayBinding::new(NodeId::from_raw(2, 0), b);
            child.open(&mut router, rect(), vec![]);

            router.route_focus_lost();
            assert!(router.top_modal().is_none(), "the whole stack must empty");

            let (first, second) = if parent_synced_first {
                (&parent, &child)
            } else {
                (&child, &parent)
            };
            assert_eq!(
                first.sync_after_route(&mut router),
                Some(RouteDismissal { refocus: Some(a) }),
                "parent_synced_first={parent_synced_first}: first sync_after_route call"
            );
            assert_eq!(
                second.sync_after_route(&mut router),
                Some(RouteDismissal { refocus: Some(a) }),
                "parent_synced_first={parent_synced_first}: second sync_after_route call \
                 must agree with the first, not fall back to its own now-dead trigger"
            );
        }
    }

    #[test]
    fn sync_after_route_reports_no_destination_when_a_cascade_removes_a_childs_trigger_along_with_its_triggerless_parent(
    ) {
        // Review, this round: a parent pushed via
        // `InputRouter::push_overlay` — not `..._with_trigger` — records
        // no trigger of its own, with its own `owned` set including `t`,
        // the control a child popover was opened from. Window focus
        // loss dismisses the child first (topmost), then the parent
        // (now topmost), in the very same cascade:
        // `canonicalize_cascade_dismissal_triggers` rewrites both
        // entries' queued triggers to the *last*-dismissed (outermost)
        // one, the parent's own `None` — the right call, since `t` lived
        // inside that parent and is just as gone the instant it closes
        // too. `sync_after_route` must report that `None` as the
        // dismissal's own considered answer, not paper over it with
        // this binding's own `self.trigger` (`t`, captured once at
        // construction, pointing at the very control the cascade just
        // removed).
        let t = NodeId::from_raw(10, 0);
        let mut router = InputRouter::new();
        router.push_overlay(
            NodeId::from_raw(1, 0),
            rect(),
            vec![t],
            DismissOn::popover(),
        );
        let child = OverlayBinding::new(NodeId::from_raw(2, 0), t);
        child.open(&mut router, rect(), vec![]);

        router.route_focus_lost();
        assert!(router.top_modal().is_none(), "the whole stack must empty");

        assert_eq!(
            child.sync_after_route(&mut router),
            Some(RouteDismissal { refocus: None }),
            "dismissed, but nothing valid survived the cascade to refocus — \
             not Some(t), t belonged to the now-also-closed parent"
        );
    }

    #[test]
    fn sync_after_route_converges_on_the_surviving_trigger_when_a_tab_cascade_stops_at_a_dialog_with_nothing_yet_focusable(
    ) {
        // Same hazard as the two tests above, but the cascade doesn't
        // empty the whole stack this time — it stops at a dialog `m`
        // (owning `x`) once `p1`'s own trigger (`x`) is restored onto
        // it. With no real hit-testable entries this press, `m`'s own
        // "nothing focusable yet" branch resets `trapped_focus_node()`
        // back to `None` anyway (`decide_tab_press`'s
        // `focusable.is_empty() && modal` arm) — so the stack ends up
        // non-empty, but `p1`/`p2`'s own naive triggers are just as
        // order-dependent as the whole-stack-empties case:
        // `canonicalize_cascade_dismissal_triggers` must run on *every*
        // exit from `decide_tab_press`, not only the one where the stack
        // ends up empty.
        let x = NodeId::from_raw(10, 0);
        let b = NodeId::from_raw(11, 0);

        for p1_synced_first in [true, false] {
            let mut router = InputRouter::new();
            router.push_modal(NodeId::from_raw(1, 0), rect(), vec![x]);
            let p1 = OverlayBinding::new(NodeId::from_raw(2, 0), x);
            p1.open(&mut router, rect(), vec![]);
            let p2 = OverlayBinding::new(NodeId::from_raw(3, 0), b);
            p2.open(&mut router, rect(), vec![]);

            router.route_keyboard(RouterKey::Tab, true, false, &[]);
            assert_eq!(
                router.top_modal(),
                Some(NodeId::from_raw(1, 0)),
                "the dialog must survive"
            );
            assert_eq!(
                router.trapped_focus_node(),
                None,
                "nothing hit-testable this press"
            );

            let (first, second) = if p1_synced_first {
                (&p1, &p2)
            } else {
                (&p2, &p1)
            };
            assert_eq!(
                first.sync_after_route(&mut router),
                Some(RouteDismissal { refocus: Some(x) }),
                "p1_synced_first={p1_synced_first}: first sync_after_route call"
            );
            assert_eq!(
                second.sync_after_route(&mut router),
                Some(RouteDismissal { refocus: Some(x) }),
                "p1_synced_first={p1_synced_first}: second sync_after_route call must agree"
            );
        }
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

    #[test]
    fn sync_after_close_removes_a_covered_entry_without_disturbing_the_one_still_open_above_it() {
        // Review, this round: menu B opened on top of menu A (from a
        // control inside it, say). The host closes A's own headless
        // state directly (not shown here — this test only covers the
        // router side) and calls `A.sync_after_close()` — before this
        // round, that found A wasn't the router's topmost entry (B is)
        // and gave up, leaving A's entry stranded underneath B. Once B
        // later closed too, A — already closed from the host's own
        // perspective — would become topmost again and silently claim
        // every key/pointer input with nothing visibly open to show
        // for it.
        //
        // Review, a later round: A's own refocus destination (its
        // trigger) used to be returned regardless — correct once A was
        // genuinely topmost and in control of focus, wrong here, since
        // B is still open above it and active. A covered removal must
        // report no refocus destination at all, leaving focus with B.
        let item = NodeId::from_raw(20, 0);
        let mut router = InputRouter::new();
        let a = OverlayBinding::new(NodeId::from_raw(1, 0), NodeId::from_raw(5, 0));
        let b = OverlayBinding::new(NodeId::from_raw(2, 0), NodeId::from_raw(6, 0));
        a.open(&mut router, rect(), vec![]);
        b.open(&mut router, rect(), vec![item]);
        router.route_keyboard(RouterKey::Tab, true, false, &[button(20, rect())]);
        assert_eq!(
            router.trapped_focus_node(),
            Some(item),
            "B's own Tab cycle enters its one control"
        );

        assert_eq!(
            a.sync_after_close(&mut router),
            None,
            "A's own entry is removed by identity even though it isn't \
             topmost, but B is still active above it — no refocus \
             destination, not A's own now-irrelevant trigger"
        );
        assert_eq!(
            router.top_modal(),
            Some(NodeId::from_raw(2, 0)),
            "B must still be open and still topmost — untouched by A's own removal"
        );
        assert_eq!(
            router.trapped_focus_node(),
            Some(item),
            "B's own Tab-cycle position must survive A's removal, since A \
             was never the topmost entry it belongs to"
        );

        // B now closes on its own too — nothing stale from A resurfaces.
        assert_eq!(
            b.sync_after_close(&mut router),
            Some(NodeId::from_raw(6, 0)),
            "B was genuinely topmost when it closed — its own trigger is \
             the real refocus destination"
        );
        assert!(
            router.top_modal().is_none(),
            "nothing left open — A's removal didn't just hide behind B"
        );
    }

    #[test]
    fn sync_after_close_does_not_resurrect_a_vanished_parent_item_as_the_childs_refocus_target() {
        // Review, this round: a submenu (child) opened from its own
        // parent menu's item. The parent closes directly (`A.
        // sync_after_close()`, not a pop) while the submenu stays open
        // above it — `remove_overlay_with_trigger` already clears the
        // submenu's own router entry trigger since the item it named
        // is gone along with its container. This binding's own
        // `sync_after_close` used to fall back to `self.trigger`, its
        // own separately-recorded copy of that exact same vanished
        // item, resurrecting it as the refocus destination anyway.
        //
        // Review, a later round: even the parent's *own* trigger (99,
        // not the vanished item) is no longer a valid refocus
        // destination here, since the parent wasn't topmost when it
        // closed — the child is still open above it and active. A
        // covered removal must report no refocus destination at all.
        let item = NodeId::from_raw(20, 0);
        let mut router = InputRouter::new();
        let parent = OverlayBinding::new(NodeId::from_raw(1, 0), NodeId::from_raw(99, 0));
        let child = OverlayBinding::new(NodeId::from_raw(2, 0), item);
        parent.open(&mut router, rect(), vec![item]);
        child.open(&mut router, rect(), vec![]);

        assert_eq!(
            parent.sync_after_close(&mut router),
            None,
            "the parent's own entry is removed by identity, but the \
             child above it is still active — no refocus destination, \
             not the parent's own now-irrelevant trigger"
        );

        assert_eq!(
            child.sync_after_close(&mut router),
            None,
            "the parent's own item is gone along with it — nowhere \
             valid to land focus, not this binding's own stale copy of \
             that trigger"
        );
        assert!(router.top_modal().is_none());
    }

    #[test]
    fn open_refreshing_a_still_open_entry_does_not_resurrect_a_trigger_invalidated_by_a_parents_closure(
    ) {
        // Review, this round: sibling of the test above, but the
        // submenu *refreshes* (its own rect/controls changing, nothing
        // to do with its now-invalidated trigger) instead of closing
        // right away. `OverlayBinding::open` always re-pushes with its
        // own constant `self.trigger`, oblivious to the invalidation
        // `remove_overlay_with_trigger` already applied — before this
        // round, that refresh replaced the stack entry wholesale,
        // silently resurrecting the exact control the parent's closure
        // had just cleared.
        let item = NodeId::from_raw(20, 0);
        let mut router = InputRouter::new();
        let parent = OverlayBinding::new(NodeId::from_raw(1, 0), NodeId::from_raw(99, 0));
        let child = OverlayBinding::new(NodeId::from_raw(2, 0), item);
        parent.open(&mut router, rect(), vec![item]);
        child.open(&mut router, rect(), vec![]);

        assert_eq!(parent.sync_after_close(&mut router), None);

        // The submenu refreshes while still open.
        child.open(&mut router, rect(), vec![]);

        assert_eq!(
            child.sync_after_close(&mut router),
            None,
            "the parent's own item is still gone — refreshing the \
             submenu must not resurrect it as a refocus destination"
        );
    }

    #[test]
    fn confirm_key_returns_none_while_the_menu_stays_open() {
        let mut router = InputRouter::new();
        let binding = OverlayBinding::new(NodeId::from_raw(1, 0), NodeId::from_raw(5, 0));
        let mut dropdown = mikui_core::headless::Dropdown::builder()
            .item("A")
            .item("B")
            .build();
        dropdown.open();
        binding.open(&mut router, rect(), vec![]);

        assert_eq!(
            binding.confirm_key(&mut router, &mut dropdown, Key::Down),
            None
        );
        assert!(dropdown.is_open());
        assert_eq!(router.top_modal(), Some(NodeId::from_raw(1, 0)));
    }

    #[test]
    fn confirm_key_forwards_a_non_ascii_character_into_a_comboboxs_query() {
        // Regression guard, same bug as `mikui_core::overlay::
        // OverlayBinding::confirm_key`'s own test: `Key::as_str` can't
        // represent 'é' as a `&'static str` and returns `None`, so
        // `confirm_key` used to skip `handle_key_down` entirely and the
        // typed character never reached the query.
        let mut router = InputRouter::new();
        let binding = OverlayBinding::new(NodeId::from_raw(1, 0), NodeId::from_raw(5, 0));
        let mut combobox = mikui_core::headless::Combobox::builder()
            .item("Café")
            .item("Bistro")
            .build();
        combobox.open();
        binding.open(&mut router, rect(), vec![]);

        assert_eq!(
            binding.confirm_key(&mut router, &mut combobox, Key::Char('é')),
            None,
            "still open: nothing to sync"
        );
        assert_eq!(combobox.query(), "é");
    }

    #[test]
    fn confirm_key_does_not_forward_the_key_when_covered_by_another_entry() {
        let mut router = InputRouter::new();
        let binding = OverlayBinding::new(NodeId::from_raw(1, 0), NodeId::from_raw(5, 0));
        let mut dropdown = mikui_core::headless::Dropdown::builder()
            .item("A")
            .item("B")
            .build();
        dropdown.open();
        binding.open(&mut router, rect(), vec![]);
        // Something else got pushed on top — not this binding's turn.
        router.push_modal(NodeId::from_raw(2, 0), rect(), vec![]);

        let selected_before = dropdown.selected_index();
        assert_eq!(
            binding.confirm_key(&mut router, &mut dropdown, Key::Enter),
            None
        );
        assert_eq!(
            dropdown.selected_index(),
            selected_before,
            "a covered entry's menu must not even see the key"
        );
        assert!(dropdown.is_open(), "a covered entry must not fire/close");
        assert_eq!(router.top_modal(), Some(NodeId::from_raw(2, 0)));
    }

    #[test]
    fn confirm_key_pops_the_router_entry_once_the_menu_confirms_and_closes() {
        let mut router = InputRouter::new();
        let binding = OverlayBinding::new(NodeId::from_raw(1, 0), NodeId::from_raw(5, 0));
        let mut dropdown = mikui_core::headless::Dropdown::builder()
            .item("A")
            .item("B")
            .build();
        dropdown.open();
        binding.open(&mut router, rect(), vec![]);

        assert_eq!(
            binding.confirm_key(&mut router, &mut dropdown, Key::Enter),
            Some(NodeId::from_raw(5, 0))
        );
        assert!(!dropdown.is_open());
        assert!(router.top_modal().is_none());
    }
}
