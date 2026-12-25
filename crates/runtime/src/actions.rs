//! Action plumbing — the single shared callback table.
//!
//! Every action a node can fire (button press, future toggle change, …) is
//! stored once in [`ActionRegistry`] and addressed by [`ActionId`] from the
//! node. This decouples action storage from node storage in two important
//! ways:
//!
//! 1. **FFI portability.** C and Python cannot hold a `Box<dyn Fn>` directly.
//!    The bindings own their own callback tables keyed by `ActionId`; the
//!    runtime only sees the id. Rust hosts can register a local closure
//!    through [`ActionRegistry::register_local`] and skip the dance.
//! 2. **Generation reservation.** [`ActionId`] carries a `generation` field
//!    alongside its `index` so a stale id can be rejected (returning `None`)
//!    rather than firing a recycled slot's callback. [`ActionRegistry::remove`]
//!    bumps a slot's generation and returns it to the `free` pool, so a
//!    later lookup with the pre-removal id is rejected even after the slot
//!    is recycled by a later registration (#83, building on the reservation
//!    laid down by #70).
//!
//! The registry is intentionally **not** `Send + Sync`. mikui has no
//! multithreaded runtime today, and adding the bounds prematurely would force
//! every binding to thread them through closures that never cross threads.
//! See the crate-level docs.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use serde::{Deserialize, Serialize};

use crate::tree::{AppTree, NodeId};

/// Opaque action handle. The `index` points into [`ActionRegistry`]'s slot
/// vector; `generation` distinguishes a recycled slot from the id that
/// originally occupied it (#83) — [`ActionRegistry::remove`] bumps it, so
/// an id minted before a remove+reuse cycle is rejected by
/// [`ActionRegistry::get`] after the slot is recycled.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub struct ActionId {
    index: u32,
    generation: u32,
}

impl ActionId {
    /// Names no registered action.
    pub(crate) const NONE: Self = Self {
        index: u32::MAX,
        generation: u32::MAX,
    };

    pub fn index(&self) -> u32 {
        self.index
    }

    pub fn generation(&self) -> u32 {
        self.generation
    }

    /// Build an `ActionId` from raw parts. Exposed for FFI/test code that
    /// carries an `ActionId` across a non-Rust boundary as two `u32`s.
    pub fn from_raw(index: u32, generation: u32) -> Self {
        Self { index, generation }
    }
}

/// Locally-stored action closure. The `RefCell` permits in-place mutation
/// of captured state from inside the closure; the `Rc` lets the same closure
/// be referenced from multiple ActionIds (e.g. two buttons sharing a handler)
/// without forcing the caller to clone the underlying logic.
pub type LocalAction = Rc<RefCell<dyn FnMut(&mut RuntimeCtx)>>;

/// Hook type for [`ActionRegistry::set_remote_hook`] — see its docs. Takes
/// `&mut AppTree` (not just the firing `ActionId`) so a binding whose
/// `AppTree` has moved into another owner (e.g. the console loop) can give
/// a reentrant FFI call — the callback calling back into `mikui_app_remove_node`,
/// say — something live to operate on, instead of whatever placeholder the
/// binding's own handle is left holding (#562 follow-up).
type RemoteHook = Box<dyn FnMut(&mut AppTree, ActionId)>;

/// Single-threaded action table. Slots are addressed by `ActionId`. Each slot
/// carries a `generation` so a stale id can be rejected on lookup;
/// [`ActionRegistry::remove`] bumps it and returns the slot to `free` so a
/// later registration can recycle it (#83).
#[derive(Default)]
pub struct ActionRegistry {
    slots: Vec<Slot>,
    /// Indices of removed slots, available for reuse by the next
    /// `register_local_action`/`register_remote` call (#83).
    free: Vec<u32>,
    // Record ownership at registration time. A nested builder can then
    // transfer an outer action without waiting for either scope to exit.
    pub(crate) allocation_owner: Option<NodeId>,
    node_actions: HashMap<NodeId, Vec<ActionId>>,
    // Belongs to the edit or renderer borrow, never swapped into live slots.
    pub(crate) retired: Option<crate::tree::Retired>,
    /// Optional hook [`fire`](Self::fire) calls for a live *remote* slot
    /// (#562) — see [`set_remote_hook`](Self::set_remote_hook).
    remote_hook: RefCell<Option<RemoteHook>>,
    born: u64,
}

#[derive(Clone)]
struct Slot {
    /// Bumped by [`ActionRegistry::remove`] every time this slot is freed,
    /// so a pre-removal `ActionId` is rejected once the slot is recycled.
    generation: u32,
    action: Option<LocalAction>,
    owner: Option<NodeId>,
    /// What the action is for, where no property name says it.
    purpose: Option<&'static str>,
    /// Counts registrations, so that the later ones can be found.
    born: u64,
    /// The nodes that name this action in a press or a declared property, as
    /// their index and generation. A write through `AppTree::get_mut` is not
    /// seen here.
    namers: BTreeSet<(u32, u32)>,
}

impl ActionRegistry {
    pub(crate) fn stage_allocations(&self) -> Self {
        Self {
            slots: self.slots.clone(),
            free: self.free.clone(),
            allocation_owner: self.allocation_owner,
            node_actions: self.node_actions.clone(),
            retired: Some(Default::default()),
            born: self.born,
            // Dispatch hooks belong to the live owner, never the draft.
            remote_hook: RefCell::new(None),
        }
    }

    pub(crate) fn swap_allocations(&mut self, other: &mut Self) {
        std::mem::swap(&mut self.slots, &mut other.slots);
        std::mem::swap(&mut self.free, &mut other.free);
        std::mem::swap(&mut self.allocation_owner, &mut other.allocation_owner);
        std::mem::swap(&mut self.node_actions, &mut other.node_actions);
        std::mem::swap(&mut self.born, &mut other.born);
    }

    pub fn new() -> Self {
        Self::default()
    }

    /// Register a local Rust closure and return its `ActionId`.
    pub fn register_local<F>(&mut self, f: F) -> ActionId
    where
        F: FnMut(&mut RuntimeCtx) + 'static,
    {
        self.register_local_action(Rc::new(RefCell::new(f)))
    }

    /// Register an externally-supplied `LocalAction`. The binding layer uses
    /// this when it needs to wrap a foreign callback (Python `PyObject`,
    /// C function pointer) in an Rc<RefCell<...>> first.
    pub fn register_local_action(&mut self, action: LocalAction) -> ActionId {
        self.alloc_slot(Some(action))
    }

    /// Register an `ActionId` with no local handler — used by FFI bindings
    /// that own their own callback table and only need the runtime to
    /// allocate a stable id.
    pub fn register_remote(&mut self) -> ActionId {
        self.alloc_slot(None)
    }

    /// Install a hook [`AppTree::fire_action`] invokes instead of no-opping
    /// when the target `id` names a live remote slot (one allocated by
    /// [`register_remote`](Self::register_remote), with no local closure
    /// to run). A binding whose `AppTree` gets handed to another owner —
    /// e.g. `mikui-c`'s `mikui_app_run_console` moving the tree into the
    /// console loop via `mikui_core::components::Mikui::with_tree` — can
    /// use this to still learn about a real interactive dispatch and route
    /// it to its own foreign-callback table, without the runtime knowing
    /// anything about that table's shape (#562). Replaces any
    /// previously-installed hook; `AppTree::actions_mut()` reaches this
    /// before the tree moves, so the hook travels with it.
    /// A remote slot does not receive the action's value yet.
    ///
    /// Not consulted by [`fire`](Self::fire) — that method only has
    /// `&self`, and the hook needs `&mut AppTree` (see `RemoteHook`).
    /// Use [`AppTree::fire_action`] wherever a remote action must actually
    /// reach this hook; real interactive dispatch (console today) does.
    pub fn set_remote_hook<F>(&mut self, hook: F)
    where
        F: FnMut(&mut AppTree, ActionId) + 'static,
    {
        *self.remote_hook.borrow_mut() = Some(Box::new(hook));
    }

    /// Take the installed remote hook out, if any, so a caller holding
    /// `&mut AppTree` can invoke it with that access and put it back
    /// afterward (see [`AppTree::fire_action`]). Crate-internal: nothing
    /// outside `mikui_runtime` needs the hook itself, only the ability to
    /// fire through it.
    pub(crate) fn take_remote_hook(&self) -> Option<RemoteHook> {
        self.remote_hook.borrow_mut().take()
    }

    /// Restore a hook previously removed by [`take_remote_hook`](Self::take_remote_hook).
    pub(crate) fn restore_remote_hook(&self, hook: RemoteHook) {
        *self.remote_hook.borrow_mut() = Some(hook);
    }

    /// Shared allocation path for `register_local_action`/`register_remote`:
    /// reuse a freed slot (its generation already bumped by
    /// [`ActionRegistry::remove`]) if one is available, otherwise append a
    /// fresh slot at `generation == 0`.
    fn alloc_slot(&mut self, action: Option<LocalAction>) -> ActionId {
        self.born += 1;
        let born = self.born;
        let id = if let Some(index) = self.free.pop() {
            let slot = &mut self.slots[index as usize];
            slot.action = action;
            slot.owner = self.allocation_owner;
            slot.purpose = None;
            slot.born = born;
            slot.namers.clear();
            ActionId {
                index,
                generation: slot.generation,
            }
        } else {
            let index = self.slots.len() as u32;
            self.slots.push(Slot {
                generation: 0,
                action,
                owner: self.allocation_owner,
                purpose: None,
                born,
                namers: BTreeSet::new(),
            });
            ActionId {
                index,
                generation: 0,
            }
        };
        if let Some(owner) = self.allocation_owner {
            self.node_actions.entry(owner).or_default().push(id);
        }
        id
    }

    pub(crate) fn set_owner(&mut self, id: ActionId, owner: NodeId) -> bool {
        if !self.contains(id) {
            return false;
        }
        if self.slots[id.index as usize].owner == Some(owner) {
            return true;
        }
        self.detach_owner(id);
        self.slots[id.index as usize].owner = Some(owner);
        self.node_actions.entry(owner).or_default().push(id);
        true
    }

    fn detach_owner(&mut self, id: ActionId) {
        if let Some(owner) = self.slots[id.index as usize].owner.take() {
            if let Some(ids) = self.node_actions.get_mut(&owner) {
                ids.retain(|&other| other != id);
            }
        }
    }

    pub(crate) fn remove_owned(&mut self, owner: NodeId) {
        if let Some(ids) = self.node_actions.remove(&owner) {
            for id in ids {
                self.remove(id);
            }
        }
    }

    /// The actions `node` owns, in the order they were given to it. A host
    /// that offers a node's press compares these, and their handlers, to tell
    /// whether the component registered others since.
    pub fn owned(&self, node: NodeId) -> &[ActionId] {
        self.node_actions.get(&node).map_or(&[], Vec::as_slice)
    }

    pub(crate) fn purpose(&self, id: ActionId) -> Option<&'static str> {
        self.contains(id)
            .then(|| self.slots[id.index as usize].purpose)
            .flatten()
    }

    pub(crate) fn set_purpose(&mut self, id: ActionId, purpose: &'static str) {
        if self.contains(id) {
            self.slots[id.index as usize].purpose = Some(purpose);
        }
    }

    /// Note that `node` names `id`.
    pub(crate) fn add_namer(&mut self, id: ActionId, node: NodeId) {
        if self.contains(id) {
            let namers = &mut self.slots[id.index as usize].namers;
            namers.insert((node.index(), node.generation()));
        }
    }

    /// Note that `node` no longer names `id`.
    pub(crate) fn forget_namer(&mut self, id: ActionId, node: NodeId) {
        if self.contains(id) {
            let namers = &mut self.slots[id.index as usize].namers;
            namers.remove(&(node.index(), node.generation()));
        }
    }

    pub(crate) fn namers(&self, id: ActionId) -> impl Iterator<Item = NodeId> + '_ {
        let slot = self.contains(id).then(|| &self.slots[id.index as usize]);
        let namers = slot.into_iter().flat_map(|slot| &slot.namers);
        namers.map(|&(index, generation)| NodeId::from_raw(index, generation))
    }

    /// The node that owns `id`.
    pub(crate) fn owner(&self, id: ActionId) -> Option<NodeId> {
        self.contains(id)
            .then(|| self.slots[id.index as usize].owner)
            .flatten()
    }

    /// Take the list of what `owner` owns. The caller gives each of them a new
    /// owner or removes it.
    pub(crate) fn take_owned(&mut self, owner: NodeId) -> Vec<ActionId> {
        self.node_actions.remove(&owner).unwrap_or_default()
    }

    /// How many registrations there have been.
    pub(crate) fn born(&self) -> u64 {
        self.born
    }

    /// Remove what was registered after `mark`.
    pub(crate) fn remove_born_after(&mut self, mark: u64) {
        let later: Vec<_> = self
            .live_ids()
            .filter(|id| self.slots[id.index as usize].born > mark)
            .collect();
        for id in later {
            self.remove(id);
        }
    }

    /// Every id that currently names a slot.
    pub(crate) fn live_ids(&self) -> impl Iterator<Item = ActionId> + '_ {
        let mut freed = vec![false; self.slots.len()];
        for &index in &self.free {
            freed[index as usize] = true;
        }
        self.slots
            .iter()
            .zip(freed)
            .enumerate()
            .filter(|(_, (_, freed))| !freed)
            .map(|(index, (slot, _))| ActionId {
                index: index as u32,
                generation: slot.generation,
            })
    }

    /// Put a newer closure behind a live id. The old one is retired.
    pub(crate) fn replace(&mut self, id: ActionId, action: LocalAction) {
        if !self.contains(id) {
            return;
        }
        let old = self.slots[id.index as usize].action.replace(action);
        if let Some(retired) = &mut self.retired {
            retired.keep(old);
        }
    }

    /// Remove `id`'s action: bump the slot's generation and return its index
    /// to the `free` pool so a later registration can recycle it. Returns
    /// the previously-stored action, or `None` if the slot was already
    /// empty (an FFI-only registration) or `id` is stale/missing — removal
    /// is idempotent, a double `remove` on the same id is a no-op the
    /// second time.
    pub fn remove(&mut self, id: ActionId) -> Option<LocalAction> {
        let slot = self.slots.get_mut(id.index as usize)?;
        if slot.generation != id.generation {
            return None;
        }
        let action = slot.action.take();
        if let (Some(retired), Some(local)) = (&mut self.retired, &action) {
            retired.keep(Rc::clone(local));
        }
        slot.generation = slot.generation.wrapping_add(1);
        self.detach_owner(id);
        self.free.push(id.index);
        action
    }

    /// Whether `id` still names a live slot — `true` if the index is in
    /// range and the generation matches, regardless of whether the slot
    /// holds a local closure. Unlike [`ActionRegistry::get`], this also
    /// answers `true` for a live FFI-only (`register_remote`) slot, so a
    /// binding's own foreign-callback table (keyed by the same `ActionId`)
    /// can check liveness after a [`ActionRegistry::remove`] without the
    /// registry handing back a payload it was never given (#83).
    pub fn contains(&self, id: ActionId) -> bool {
        self.slots
            .get(id.index as usize)
            .is_some_and(|slot| slot.generation == id.generation)
    }

    /// Look up a registered local action by id. Returns `None` if the slot
    /// is empty (FFI-only registration) or if the id's `generation` does not
    /// match the slot — either a forged/out-of-band id, or one minted before
    /// a [`ActionRegistry::remove`] + recycle cycle (#83).
    pub fn get(&self, id: ActionId) -> Option<&LocalAction> {
        let slot = self.slots.get(id.index as usize)?;
        if slot.generation != id.generation {
            return None;
        }
        slot.action.as_ref()
    }

    /// Fire the local action for `id` (no-op if the slot is FFI-only or the
    /// id is stale). Returns the [`RuntimeCtx`] the action populated so the
    /// caller can observe dirty + emitted signals.
    ///
    /// Bindings that own their own callback table do **not** route through
    /// this method — they look up the id in their own table and fire from
    /// there. The runtime stays callback-source-agnostic.
    ///
    /// This does **not** consult [`set_remote_hook`](Self::set_remote_hook)
    /// — it only has `&self`, and the hook needs `&mut AppTree` to be of
    /// any use to a reentrant FFI call (#562 follow-up). Real interactive
    /// dispatch must go through [`AppTree::fire_action`] instead, which
    /// does.
    pub fn fire(&self, id: ActionId) -> RuntimeCtx {
        self.fire_in(id, RuntimeCtx::default())
    }

    /// [`fire`](Self::fire) with a value for the handler.
    pub fn fire_with(&self, id: ActionId, value: ActionValue) -> RuntimeCtx {
        self.fire_in(id, RuntimeCtx::with_value(value))
    }

    fn fire_in(&self, id: ActionId, mut ctx: RuntimeCtx) -> RuntimeCtx {
        if let Some(action) = self.get(id) {
            (action.borrow_mut())(&mut ctx);
        }
        ctx
    }

    /// Number of registered slots, including FFI-only slots with no local
    /// handler. Used by parity tests + diagnostics.
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }
}

impl std::fmt::Debug for ActionRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ActionRegistry")
            .field("slots", &self.slots.len())
            .finish()
    }
}

/// A value an action carries to its handler.
///
/// `Debug` says that a text is there and never prints it, since it can be a
/// password.
#[derive(Clone, PartialEq)]
#[non_exhaustive]
pub enum ActionValue {
    Bool(bool),
    Index(usize),
    Number(f64),
    Text(String),
}

impl std::fmt::Debug for ActionValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Bool(value) => f.debug_tuple("Bool").field(value).finish(),
            Self::Index(value) => f.debug_tuple("Index").field(value).finish(),
            Self::Number(value) => f.debug_tuple("Number").field(value).finish(),
            Self::Text(_) => f.write_str("Text(..)"),
        }
    }
}

/// Context passed to a firing action. Actions mark the tree dirty and emit
/// `RuntimeSignal`s; they do **not** reach for renderer APIs directly.
/// Renderers observe the signals on the next frame.
#[derive(Debug, Default)]
pub struct RuntimeCtx {
    dirty: bool,
    emitted: Vec<RuntimeSignal>,
    value: Option<ActionValue>,
}

impl RuntimeCtx {
    /// A context that carries `value` to the action.
    pub fn with_value(value: ActionValue) -> Self {
        Self {
            value: Some(value),
            ..Self::default()
        }
    }

    /// The value this action was fired with, if any.
    pub fn value(&self) -> Option<&ActionValue> {
        self.value.as_ref()
    }

    /// Take the value out, so a handler can own it.
    pub fn take_value(&mut self) -> Option<ActionValue> {
        self.value.take()
    }

    /// Mark the tree dirty so the next render redraws.
    pub fn mark_dirty(&mut self) {
        self.dirty = true;
        self.emitted.push(RuntimeSignal::RequestRedraw);
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn emit(&mut self, signal: RuntimeSignal) {
        self.emitted.push(signal);
    }

    pub fn drain_emitted(&mut self) -> Vec<RuntimeSignal> {
        std::mem::take(&mut self.emitted)
    }

    pub fn emitted(&self) -> &[RuntimeSignal] {
        &self.emitted
    }
}

/// Signal an action can ask the renderer to observe.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
#[serde(rename_all = "snake_case")]
pub enum RuntimeSignal {
    /// Renderer should schedule a redraw on the next frame.
    RequestRedraw,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn register_local_returns_unique_ids() {
        let mut reg = ActionRegistry::new();
        let a = reg.register_local(|_| {});
        let b = reg.register_local(|_| {});
        assert_ne!(a.index(), b.index());
    }

    #[test]
    fn register_remote_returns_an_id_without_a_handler() {
        let mut reg = ActionRegistry::new();
        let id = reg.register_remote();
        assert!(
            reg.get(id).is_none(),
            "remote-only registration must not produce a local closure"
        );
    }

    #[test]
    fn fire_invokes_the_registered_closure_and_collects_signals() {
        let mut reg = ActionRegistry::new();
        let count = Rc::new(Cell::new(0u32));
        let count_in = Rc::clone(&count);
        let id = reg.register_local(move |ctx| {
            count_in.set(count_in.get() + 1);
            ctx.mark_dirty();
        });

        let ctx = reg.fire(id);
        assert_eq!(count.get(), 1);
        assert!(ctx.is_dirty());
        assert_eq!(ctx.emitted(), &[RuntimeSignal::RequestRedraw]);
    }

    #[test]
    fn fire_with_wrong_generation_is_noop() {
        // Build an id that points at a real slot but with the wrong
        // generation — a forged/out-of-band id, independent of removal.
        let mut reg = ActionRegistry::new();
        let real = reg.register_local(|ctx| ctx.mark_dirty());
        let stale = ActionId::from_raw(real.index(), real.generation().wrapping_add(1));
        let ctx = reg.fire(stale);
        assert!(!ctx.is_dirty(), "stale id must not fire");
    }

    #[test]
    fn fire_on_a_remote_slot_with_no_hook_is_still_a_noop() {
        // Baseline (unchanged behavior): a remote slot with nothing
        // installed must not panic and must not mark the ctx dirty.
        let mut reg = ActionRegistry::new();
        let id = reg.register_remote();
        let ctx = reg.fire(id);
        assert!(!ctx.is_dirty());
    }

    #[test]
    fn fire_never_invokes_the_remote_hook_even_when_one_is_installed() {
        // #562 follow-up: `fire(&self, ..)` cannot hand the hook `&mut
        // AppTree`, which a reentrant FFI call needs to be any use (see
        // that follow-up's root-cause note on `AppTree::fire_action`,
        // `crates/runtime/src/tree.rs`) — so `fire` must never call it,
        // even though one is installed. `AppTree::fire_action`'s own
        // tests (`crates/runtime/src/tree.rs`) cover the hook actually
        // firing.
        let mut reg = ActionRegistry::new();
        let id = reg.register_remote();
        let called = Rc::new(Cell::new(false));
        let called_in = Rc::clone(&called);
        reg.set_remote_hook(move |_tree, _id| called_in.set(true));

        let ctx = reg.fire(id);

        assert!(!called.get(), "fire() must not consult the remote hook");
        assert!(!ctx.is_dirty());
    }

    #[test]
    fn remove_returns_the_previously_stored_action() {
        let mut reg = ActionRegistry::new();
        let id = reg.register_local(|_| {});
        assert!(reg.get(id).is_some());

        let removed = reg.remove(id);
        assert!(removed.is_some(), "remove must hand back the stored action");
        assert!(
            reg.get(id).is_none(),
            "the removed id must no longer resolve"
        );
    }

    #[test]
    fn remove_on_an_ffi_only_slot_returns_none_but_still_frees_it() {
        let mut reg = ActionRegistry::new();
        let id = reg.register_remote();
        assert!(reg.remove(id).is_none(), "no local action was ever stored");
        assert!(reg.get(id).is_none());
    }

    #[test]
    fn remove_on_a_stale_id_is_a_noop() {
        let mut reg = ActionRegistry::new();
        let stale = ActionId::from_raw(99, 0);
        assert!(reg.remove(stale).is_none());
    }

    #[test]
    fn remove_twice_on_the_same_id_is_idempotent() {
        let mut reg = ActionRegistry::new();
        let id = reg.register_local(|_| {});
        assert!(reg.remove(id).is_some());
        assert!(
            reg.remove(id).is_none(),
            "a second remove on the same (now-stale) id must be a no-op"
        );
    }

    #[test]
    fn contains_is_true_for_a_live_remote_slot_even_though_get_is_none() {
        // `register_remote` slots never carry a local closure, so `get`
        // always returns `None` for them. `contains` must still report
        // them live — a binding's foreign-callback table (C/Py) uses this
        // to detect removal, and `get` alone can't distinguish "live,
        // FFI-only" from "removed" (#83).
        let mut reg = ActionRegistry::new();
        let id = reg.register_remote();
        assert!(reg.get(id).is_none());
        assert!(reg.contains(id));

        reg.remove(id);
        assert!(!reg.contains(id), "removed id must no longer be contained");
    }

    #[test]
    fn removed_slot_is_recycled_with_a_bumped_generation() {
        let mut reg = ActionRegistry::new();
        let first = reg.register_local(|_| {});
        reg.remove(first);

        let second = reg.register_local(|_| {});
        assert_eq!(
            second.index(),
            first.index(),
            "the freed slot must be reused"
        );
        assert_ne!(
            second.generation(),
            first.generation(),
            "the recycled slot must carry a new generation"
        );

        // The pre-removal id must not resolve to the new occupant's action.
        assert!(reg.get(first).is_none());
        assert!(reg.get(second).is_some());
    }
}
