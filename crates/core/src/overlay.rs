//! Shared layering, dismissal, and anchored-placement contract for overlay
//! surfaces (#271, C4 of #173).
//!
//! Focus, layering, and dismissal used to be reinvented per component:
//! dialog's backdrop/stacking (`mikui-graphics::input_router::InputRouter`'s
//! `modal_stack`, #188), menu list's own key handling, tooltip's own
//! show/hide timing. [`OverlayStack`] is the one generalized mechanism
//! underneath all of them — an explicit stack of "active overlays" so only
//! one dismissal scope is ever live at a time, and [`place_anchored`] is the
//! positioning primitive underneath a trigger-anchored surface (a popover,
//! a dropdown, a select, a combobox) without re-laying-out the rest of the
//! tree.
//!
//! For camera-projected points and displacement between multiple surfaces,
//! see [`crate::world_anchor`]. The anchoring split is the dependency named in
//! #271 precisely so this module stays the simple 2D case: a host-supplied
//! screen point, or a trigger element's rect, placed against a viewport.
//!
//! ## What migrates onto this, and what doesn't
//!
//! - `mikui-graphics::input_router::InputRouter`'s dialog modal stack migrates
//!   its storage onto [`OverlayStack`] (#271) — the Tab focus-trap cycling
//!   and the press-to-arm pointer gesture stay exactly where they are, in
//!   the backend; they are not part of the layering/dismissal *contract*,
//!   they're `InputRouter`-specific mechanics built on top of it.
//! - `mikui-graphics`'s tooltip placement (`components::tooltip_rect`)
//!   migrates onto [`place_anchored`]; `TooltipState`'s hover/focus
//!   *visibility* timing is a separate concern (when to show, not where, or
//!   how to dismiss) and is out of this issue's scope.
//! - The headless `MenuList` has no dismissal code to migrate: it already
//!   defers Tab/Escape to "a surrounding focus trap" by design (see its own
//!   module doc) — nothing here changes that.

use mikui_runtime::NodeId;

use crate::geometry::{Point, Rect, Size};
use crate::input::Key;

// ---------------------------------------------------------------------------
// Anchored placement
// ---------------------------------------------------------------------------

/// Where a placed surface is anchored: a host-supplied screen point (e.g. a
/// projected 3D position, or a raw pointer location) or a trigger element's
/// own rect (e.g. the button that opens a popover).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Anchor {
    /// A bare screen point — treated as a zero-size rect, so every
    /// [`Side`] still has a well-defined edge to place against.
    Point(Point),
    /// A trigger element's rect; the anchor's sides are the element's own
    /// edges.
    Element(Rect),
}

impl Anchor {
    fn rect(self) -> Rect {
        match self {
            Anchor::Point(p) => Rect::new(p, Size::ZERO),
            Anchor::Element(r) => r,
        }
    }
}

/// Which side of the anchor a placed surface prefers to render on.
/// [`place_anchored`] flips to the opposite side when the preferred side
/// would run off the viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Top,
    Bottom,
    Left,
    Right,
}

impl Side {
    fn flipped(self) -> Self {
        match self {
            Side::Top => Side::Bottom,
            Side::Bottom => Side::Top,
            Side::Left => Side::Right,
            Side::Right => Side::Left,
        }
    }
}

/// Compute a placed rect for `content_size` against `anchor` on the given
/// `side`, offset by `gap` pixels, flipping to the opposite side first if
/// the preferred side would run off `viewport`, then clamping the result so
/// it never draws outside `viewport` (e.g. an anchor near a corner with no
/// room on either side).
///
/// Pure geometry — no theme, no scene — ported from
/// `mikui-graphics::components::tooltip::tooltip_rect`, which now delegates
/// here (#271).
pub fn place_anchored(
    anchor: Anchor,
    content_size: Size,
    side: Side,
    gap: f32,
    viewport: Size,
) -> Rect {
    let anchor_rect = anchor.rect();
    let side = if fits(anchor_rect, content_size, side, gap, viewport) {
        side
    } else {
        side.flipped()
    };
    place_on_side(anchor_rect, content_size, side, gap, viewport)
}

pub(crate) fn place_on_side(
    anchor: Rect,
    content_size: Size,
    side: Side,
    gap: f32,
    viewport: Size,
) -> Rect {
    clamp_to_viewport(placed_rect(anchor, content_size, side, gap), viewport)
}

fn fits(anchor: Rect, content_size: Size, side: Side, gap: f32, viewport: Size) -> bool {
    match side {
        Side::Top => anchor.origin.y - gap - content_size.height >= 0.0,
        Side::Bottom => {
            anchor.origin.y + anchor.size.height + gap + content_size.height <= viewport.height
        }
        Side::Left => anchor.origin.x - gap - content_size.width >= 0.0,
        Side::Right => {
            anchor.origin.x + anchor.size.width + gap + content_size.width <= viewport.width
        }
    }
}

fn placed_rect(anchor: Rect, content_size: Size, side: Side, gap: f32) -> Rect {
    let origin = match side {
        Side::Top => Point::new(
            anchor.origin.x + (anchor.size.width - content_size.width) * 0.5,
            anchor.origin.y - gap - content_size.height,
        ),
        Side::Bottom => Point::new(
            anchor.origin.x + (anchor.size.width - content_size.width) * 0.5,
            anchor.origin.y + anchor.size.height + gap,
        ),
        Side::Left => Point::new(
            anchor.origin.x - gap - content_size.width,
            anchor.origin.y + (anchor.size.height - content_size.height) * 0.5,
        ),
        Side::Right => Point::new(
            anchor.origin.x + anchor.size.width + gap,
            anchor.origin.y + (anchor.size.height - content_size.height) * 0.5,
        ),
    };
    Rect::new(origin, content_size)
}

fn clamp_to_viewport(rect: Rect, viewport: Size) -> Rect {
    let max_x = (viewport.width - rect.size.width).max(0.0);
    let max_y = (viewport.height - rect.size.height).max(0.0);
    Rect::new(
        Point::new(
            rect.origin.x.clamp(0.0, max_x),
            rect.origin.y.clamp(0.0, max_y),
        ),
        rect.size,
    )
}

// ---------------------------------------------------------------------------
// Layering + dismissal
// ---------------------------------------------------------------------------

/// Which dismissal triggers an overlay entry opts into. The shared
/// dismissal contract (#271): click-outside, Escape, and focus-loss each
/// trigger dismissal consistently, rather than each component wiring its
/// own key/pointer handling — but not every surface wants every trigger. A
/// modal dialog traps focus instead of ever losing it, so it opts out of
/// `focus_loss`; a popover wants all three.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DismissOn {
    pub escape: bool,
    pub outside_press: bool,
    pub focus_loss: bool,
}

impl DismissOn {
    /// A modal dialog (#188): Escape and a backdrop click both dismiss, but
    /// focus can never actually *leave* it (it owns a Tab focus trap
    /// instead), so `focus_loss` never applies.
    pub const fn modal() -> Self {
        Self {
            escape: true,
            outside_press: true,
            focus_loss: false,
        }
    }

    /// A non-modal, lighter-weight surface (popover, dropdown, select,
    /// combobox): all three dismissal triggers apply.
    pub const fn popover() -> Self {
        Self {
            escape: true,
            outside_press: true,
            focus_loss: true,
        }
    }

    /// Opts out of every dismissal trigger (e.g. a surface the host closes
    /// programmatically only).
    pub const fn none() -> Self {
        Self {
            escape: false,
            outside_press: false,
            focus_loss: false,
        }
    }
}

/// One entry on an [`OverlayStack`]: the node identity Escape/backdrop-click
/// target, the rect that tells a backdrop click from an interior one, the
/// explicit set of `NodeId`s this entry owns, and which dismissal triggers
/// apply to it.
///
/// `owned` is **identity**, not geometry — the same invariant
/// `InputRouter`'s pre-#271 `ModalEntry` already relied on (see its own doc
/// comment): a lower, now-covered entry's control, or an unrelated control
/// the caller forgot to omit, can sit at any rect, including one that
/// happens to overlap this entry's. Geometric containment could silently
/// let such a control fire or gain focus; explicit ownership cannot.
#[derive(Debug, Clone, PartialEq)]
pub struct OverlayEntry {
    pub node: NodeId,
    pub rect: Rect,
    pub owned: Vec<NodeId>,
    pub dismiss: DismissOn,
    /// Whether this entry traps focus inside itself — a dialog's own Tab
    /// focus-trap cycling (#188): Tab/Shift+Tab cycle through `owned` and
    /// can never land outside it. A non-modal entry (`false`) does not
    /// trap: a backend's own Tab-cycling is free to let focus move past
    /// `owned`, and when it does, that is exactly a focus-loss — see
    /// [`OverlayStack::focus_loss_dismisses`]. Independent of [`DismissOn`]
    /// on purpose: `DismissOn::none()`'s `focus_loss: false` means "does
    /// not dismiss when focus leaves", which is a different thing from
    /// "traps focus so it never leaves" — deriving one from the other
    /// would conflate those two entries.
    pub modal: bool,
    /// The node focus should return to once this entry closes (e.g. the
    /// button/trigger that opened it) — the cross-backend conformance
    /// fixture's "focus return to the trigger" requirement. `None` when
    /// the caller has no single trigger node to return to (or doesn't
    /// track one). [`OverlayStack::pop`] hands this back on the popped
    /// entry; restoring the actual OS/DOM/cursor focus is each backend's
    /// own mechanic, same as Tab-cycling itself.
    pub trigger: Option<NodeId>,
}

/// An explicit stack of active overlays (#271): only one dismissal scope is
/// ever live at a time — whichever entry is topmost — and a new overlay
/// pushed on top correctly suspends the one below it, the same mechanism
/// `InputRouter`'s dialog stacking already needed, generalized to any
/// layered surface (dialog, popover, dropdown, select, combobox).
#[derive(Debug, Default, Clone, PartialEq)]
pub struct OverlayStack {
    entries: Vec<OverlayEntry>,
    top_revision: u64,
    /// Pairs of (an entry's own node, the *specific* trigger value that
    /// was cleared for it because the control it named vanished
    /// elsewhere — a parent's own removal, or a shrinking push —
    /// [`OverlayStack::remove`]/[`OverlayStack::push`] below), as
    /// opposed to a trigger that simply never had one to begin with.
    ///
    /// Review (#271, a prior round): the two look identical as a bare
    /// `Option<NodeId>` — both are `None` — but they need opposite
    /// answers to "may a refresh of this same open entry replace it?"
    /// A binding's own constant `self.trigger`
    /// ([`crate::OverlayBinding`]'s wgpu equivalent, same idea) must
    /// never resurrect a value this stack already decided was
    /// dangling (a submenu refreshing after its parent closed, round
    /// 14) — but a caller that genuinely never supplied one yet
    /// (`push_overlay` before `push_overlay_with_trigger` for the same
    /// still-open node, say) must still be able to establish one on a
    /// later refresh. Tracked here, not on [`OverlayEntry`] itself, so
    /// every one of its 18-odd construction sites across the crate
    /// stays untouched by an invariant only this stack's own mutating
    /// methods need to maintain.
    ///
    /// Review, this round: recording only the entry's own *node*, with
    /// no memory of *which* value was invalidated, rejected every
    /// future trigger a refresh ever supplied — including a
    /// genuinely different, still-valid one (surviving control B,
    /// supplied explicitly after dangling control A's own
    /// invalidation). Pairing the node with the exact stale value lets
    /// a refresh reject that one value specifically while accepting
    /// anything else outright. Each pair is also dropped the moment
    /// its own entry is popped or removed
    /// ([`OverlayStack::pop`]/[`OverlayStack::remove`]) rather than
    /// only when a brand new life for the same node eventually starts
    /// — a node that never comes back would otherwise accumulate here
    /// forever in a long-lived stack.
    invalidated_triggers: Vec<(NodeId, NodeId)>,
}

impl OverlayStack {
    pub(crate) fn entries(&self) -> impl DoubleEndedIterator<Item = &OverlayEntry> {
        self.entries.iter()
    }
    pub fn new() -> Self {
        Self::default()
    }

    /// Open an overlay. Escape/backdrop-click/focus-loss now target this
    /// entry before anything else observes them.
    ///
    /// At most one entry per [`OverlayEntry::node`]: a node already
    /// somewhere in the stack has its own existing entry *replaced* in
    /// place (same position, fresh `rect`/`owned`/`dismiss`/`modal`/
    /// `trigger`) rather than a second, duplicate entry appended on top
    /// of it. Review (#271): `OverlayBinding::open` pushes
    /// unconditionally on every call — a caller mistakenly calling it
    /// twice before the first life is ever dismissed used to leave that
    /// stale duplicate stuck on the stack once the one real dismissal
    /// (Escape, typically) only popped the newer of the two: the menu it
    /// belonged to had already closed, but the stack still reported this
    /// node as topmost and open, consuming the very next key meant for
    /// whatever was really underneath. Every caller that pushes —
    /// [`OverlayBinding::open`] and `mikui-graphics`'s own
    /// `InputRouter::push_overlay_entry` alike (its `modal_stack` is
    /// this same type) — goes
    /// through this one method, so the invariant holds everywhere a node
    /// can be pushed, not just the specific call site the bug was first
    /// reported against.
    /// Returns every node this push just dropped from the entry's own
    /// `owned` set — present before this call, absent from `entry`'s
    /// own, only when replacing an existing entry (a brand new one has
    /// nothing to have dropped). Empty in every other case.
    ///
    /// Review (#271, this round): replacing an entry in place can
    /// shrink its `owned` set — a dialog's own text field removed on a
    /// refresh, say — exactly the way removing the entry outright drops
    /// every control it owned. A surviving entry's own `trigger`
    /// pointing into that now-dropped portion is just as dangling as
    /// [`OverlayStack::remove`] already treats one pointing into a
    /// fully removed entry, so this clears it the same way, using the
    /// *old* `owned` set captured before `entry` replaces it. Returned
    /// too — not just handled internally — because `mikui-graphics`'s own
    /// `InputRouter::push_overlay_entry` tracks state of its own
    /// (`text_focus`, the armed pointer) that can equally reference a
    /// now-dropped control and has no other way to learn which ones.
    pub fn push(&mut self, entry: OverlayEntry) -> Vec<NodeId> {
        if let Some(existing) = self.entries.iter_mut().find(|e| e.node == entry.node) {
            let dropped: Vec<NodeId> = existing
                .owned
                .iter()
                .filter(|node| !entry.owned.contains(node))
                .copied()
                .collect();
            // Review, a prior round: once this entry's own `trigger` is
            // invalidated — right below, when a *parent* entry's
            // removal drops the control it named, say — a later
            // refresh of this same still-open entry must not resurrect
            // it. `OverlayBinding::open` always re-pushes with its own
            // constant `self.trigger`, oblivious to that invalidation
            // (it has no way to learn of it), so blindly overwriting
            // `existing.trigger` with whatever the fresh `entry` carries
            // silently undid it — a submenu's own parent closing,
            // clearing the submenu's trigger, then the submenu itself
            // refreshing resurrected the parent's now-vanished control
            // as its own refocus destination right back.
            //
            // Review, a prior round: that guarded on `existing.trigger`
            // simply *being* `None` — indistinguishable from a trigger
            // that was never supplied in the first place
            // (`push_overlay`, then a later refresh through
            // `push_overlay_with_trigger` for the same still-open node,
            // establishing one for the first time), and blocked that
            // legitimate case from ever taking effect too.
            //
            // Review, this round: rejecting *every* trigger a refresh
            // ever supplied, once this node's own entry was invalidated
            // even once, blocked a legitimate case of its own — a
            // refresh explicitly supplying a genuinely different,
            // still-valid control (surviving B) after dangling control
            // A's own invalidation must take effect, not be treated as
            // another resurrection attempt just because *some* trigger
            // was invalidated for this node once. Only a refresh
            // supplying that exact stale value back gets rejected now.
            let stale = self
                .invalidated_triggers
                .iter()
                .any(|&(node, trigger)| node == entry.node && entry.trigger == Some(trigger));
            let gained: Vec<NodeId> = entry
                .owned
                .iter()
                .filter(|node| !existing.owned.contains(node))
                .copied()
                .collect();
            *existing = entry;
            if stale {
                existing.trigger = None;
            }
            self.restore_triggers(&gained);
            if !dropped.is_empty() {
                for other in &mut self.entries {
                    if let Some(trigger) = other.trigger.filter(|trigger| dropped.contains(trigger))
                    {
                        other.trigger = None;
                        self.invalidated_triggers.push((other.node, trigger));
                    }
                }
            }
            dropped
        } else {
            // A genuinely new life (this exact node wasn't anywhere on
            // the stack, so any invalidation record for it describes a
            // *previous* life, already gone) starts with no such
            // baggage — whatever trigger the caller supplies here is
            // trusted outright, same as it always was.
            self.invalidated_triggers
                .retain(|&(node, _)| node != entry.node);
            self.entries.push(entry);
            self.top_revision += 1;
            Vec::new()
        }
    }

    /// Lifts the invalidation of every trigger in `gained`, the controls a
    /// refresh of a still-open entry owns again. A control that was only
    /// ineligible for a while (disabled, say) is not a vanished one: node
    /// identity is generational, so the same `NodeId` is the same control.
    /// An entry that got another trigger in between keeps that one.
    fn restore_triggers(&mut self, gained: &[NodeId]) {
        let entries = &mut self.entries;
        self.invalidated_triggers.retain(|&(node, trigger)| {
            if !gained.contains(&trigger) {
                return true;
            }
            if let Some(entry) = entries.iter_mut().find(|entry| entry.node == node) {
                entry.trigger.get_or_insert(trigger);
            }
            false
        });
    }

    /// Close whichever overlay is topmost (by any means — a button, a
    /// backdrop click, Escape, focus loss). Callers close overlays in
    /// last-opened-first-closed order, same as `InputRouter::pop_modal`.
    ///
    /// Review (#271, this round): also expires any invalidation record
    /// this entry's own node still carried in `invalidated_triggers` —
    /// one that's gone for good, never pushed again, would otherwise
    /// sit there forever (the review's own "distinct generational node
    /// IDs can accumulate in a long-lived stack").
    pub fn pop(&mut self) -> Option<OverlayEntry> {
        let popped = self.entries.pop()?;
        self.top_revision += 1;
        self.invalidated_triggers
            .retain(|&(node, _)| node != popped.node);
        Some(popped)
    }

    /// Remove the entry identified by `node`, wherever it sits in the
    /// stack — not only when it's topmost, unlike [`OverlayStack::pop`].
    /// `None` when no entry with this identity is on the stack at all.
    ///
    /// Review (#271, this round): a caller that owns its own headless
    /// overlay state directly (not through whatever currently sits on
    /// top) can close it on its own terms — a menu closing itself after
    /// a selection, say — while a *different* overlay is stacked above
    /// it. `pop` alone can never reach that entry (only the top can ever
    /// be popped), so a caller with nothing but `pop` available was
    /// stuck leaving a now-stale entry on the stack, underneath whatever
    /// else was open, until that one *also* closed and exposed it —
    /// consuming input for a headless state the host had already closed.
    pub fn remove(&mut self, node: NodeId) -> Option<OverlayEntry> {
        let index = self.entries.iter().position(|entry| entry.node == node)?;
        let removed = self.entries.remove(index);
        if index == self.entries.len() {
            self.top_revision += 1;
        }
        // Review, a later round: expires this entry's own invalidation
        // record the same way `pop` does, for the same reason — gone
        // for good, with nothing left to ever refresh it, it would
        // otherwise accumulate here forever.
        self.invalidated_triggers.retain(|&(n, _)| n != node);
        // Review, this round: a surviving entry can have been opened
        // from a control that belonged to the one just removed — a
        // submenu opened from a parent menu's own item, say, with the
        // parent then closed directly (by identity, not by popping)
        // while the submenu is still open on top of it. That item is
        // gone along with its own container; leaving the submenu's
        // `trigger` pointing at it would return a vanished control as
        // the focus destination whenever the submenu itself later
        // dismisses. `None` here means the same thing it already does
        // everywhere else a trigger can't be trusted (`RouteDismissal::
        // refocus`, `canonicalize_cascade_dismissal_triggers`): nowhere
        // valid to land focus, not "ask something else instead".
        for entry in &mut self.entries {
            if let Some(trigger) = entry
                .trigger
                .filter(|trigger| removed.owned.contains(trigger))
            {
                entry.trigger = None;
                // Review, a later round: recorded too, not just
                // cleared, so a later refresh of this same still-open
                // entry (`push`, above) can tell this apart from one
                // that simply never had a trigger to begin with, and
                // refuse to let *this exact value* come back — while
                // still accepting a genuinely different, still-valid
                // one the refresh might supply instead (review, this
                // round).
                self.invalidated_triggers.push((entry.node, trigger));
            }
        }
        Some(removed)
    }

    pub fn top(&self) -> Option<&OverlayEntry> {
        self.entries.last()
    }

    /// Looks up an entry by its exact identity, including covered entries.
    pub fn get(&self, node: NodeId) -> Option<&OverlayEntry> {
        self.entries.iter().find(|entry| entry.node == node)
    }

    pub fn top_node(&self) -> Option<NodeId> {
        self.top().map(|entry| entry.node)
    }

    /// Changes whenever a different overlay becomes topmost, even if the
    /// original owner regains the top before the host next samples the stack.
    pub fn top_revision(&self) -> u64 {
        self.top_revision
    }

    pub fn top_rect(&self) -> Option<Rect> {
        self.top().map(|entry| entry.rect)
    }

    /// Update the topmost entry's `rect` in place (#385) — e.g. a host
    /// recentering a dialog/overlay's panel after the canvas it's hosted
    /// on resizes. A no-op when the stack is empty. Never touches any
    /// other field: a backend's own Tab-trap focus or pointer-arming state
    /// is its own concern, not this stack's.
    pub fn set_top_rect(&mut self, rect: Rect) {
        if let Some(entry) = self.entries.last_mut() {
            entry.rect = rect;
        }
    }

    /// `NodeId`s the topmost entry explicitly owns (empty slice if the
    /// stack is empty, or the topmost entry declared no controls).
    pub fn top_owned(&self) -> &[NodeId] {
        self.top()
            .map(|entry| entry.owned.as_slice())
            .unwrap_or(&[])
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether any entry anywhere in the stack — not only the topmost
    /// one — is modal. A non-modal entry deciding whether it's safe to
    /// let a key leave it unconsumed (letting Tab fall through past an
    /// entry that opted out of focus-loss dismissal, say) needs this:
    /// the entry it's checking from is never itself modal in that case
    /// (a modal is handled before this question is even asked), so any
    /// modal this finds is necessarily stacked *beneath* it, and letting
    /// the key leak past would let it leak past that modal too.
    pub fn has_modal(&self) -> bool {
        self.entries.iter().any(|entry| entry.modal)
    }

    /// The owned set of the nearest modal entry, scanning from the top
    /// of the stack downward. A non-modal entry that doesn't trap Tab
    /// on its own (it isn't modal, and either opted out of dismissal or
    /// has nothing left of its own to cycle through) still must not let
    /// Tab leak past a modal stacked beneath it ([`Self::has_modal`]'s
    /// own doc) — but "must not leak past" needs a *reachable*
    /// destination, not just a refusal to let go, so a caller cycling
    /// Tab through that non-modal entry's own controls folds this
    /// modal's controls into the very same cycle rather than stopping
    /// at a dead end. Empty slice when no modal exists anywhere in the
    /// stack.
    pub fn nearest_modal_owned(&self) -> &[NodeId] {
        self.entries
            .iter()
            .rev()
            .find(|entry| entry.modal)
            .map(|entry| entry.owned.as_slice())
            .unwrap_or(&[])
    }

    /// Escape always targets the topmost entry, and only that entry — a
    /// lower, covered overlay is inert while anything sits on top of it,
    /// which is exactly how only one dismissal scope stays live at a time.
    /// `None` when the stack is empty or the topmost entry didn't opt into
    /// escape-dismissal.
    pub fn escape_target(&self) -> Option<NodeId> {
        let top = self.top()?;
        top.dismiss.escape.then_some(top.node)
    }

    /// Whether a primary-button press should dismiss the topmost entry: it
    /// opted into outside-press dismissal, the press didn't land on one of
    /// its own owned controls (`hit`), and it didn't land inside its rect
    /// either (a click on otherwise-inert chrome is swallowed, not treated
    /// as "outside"). `false` when the stack is empty.
    pub fn outside_press_dismisses(&self, point: Point, hit: Option<NodeId>) -> bool {
        let Some(top) = self.top() else {
            return false;
        };
        if !top.dismiss.outside_press {
            return false;
        }
        if hit.is_some_and(|hit| top.owned.contains(&hit)) {
            return false;
        }
        !top.rect.contains(point)
    }

    /// Whether focus moving to `node` (`None` = focus left every known
    /// control) should dismiss the topmost entry: it opted into
    /// focus-loss dismissal and the new focus target, if any, isn't one of
    /// its own. `false` when the stack is empty. A modal entry
    /// ([`DismissOn::modal`]) never dismisses this way because its own Tab
    /// focus trap prevents focus from leaving it in the first place.
    pub fn focus_loss_dismisses(&self, node: Option<NodeId>) -> bool {
        let Some(top) = self.top() else {
            return false;
        };
        if !top.dismiss.focus_loss {
            return false;
        }
        match node {
            Some(node) => !top.owned.contains(&node),
            None => true,
        }
    }
}

// ---------------------------------------------------------------------------
// Popover (minimal, built entirely from the above)
// ---------------------------------------------------------------------------

/// Open/closed state for a minimal popover-style surface (#271 acceptance
/// criterion #1): a new component built entirely from [`OverlayStack`] and
/// [`place_anchored`], with no layering/dismissal code of its own. Opening
/// pushes an [`OverlayEntry`] (typically [`DismissOn::popover`]) onto the
/// host's [`OverlayStack`]; closing — by any means the stack already
/// supports — pops it. `PopoverState` itself only tracks whether the
/// surface is open, the same minimal shape as every other headless
/// component's state in [`crate::headless`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PopoverState {
    open: bool,
}

impl PopoverState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn open(&mut self) {
        self.open = true;
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    pub fn toggle(&mut self) {
        self.open = !self.open;
    }
}

// ---------------------------------------------------------------------------
// Composed-menu binding (console/web share this; mikui-graphics's own
// `components::OverlayBinding` wraps `InputRouter` instead — see its doc)
// ---------------------------------------------------------------------------

/// What a headless composed-menu component ([`crate::headless::Dropdown`] /
/// [`crate::headless::Select`]) needs to expose for [`OverlayBinding`] to
/// drive it generically (#271). Promoted out of what used to be a private,
/// duplicated trait: `menu_conformance`'s own reference harness had one
/// copy, and `mikui-console`/`mikui-web`'s sync-glue modules each had a
/// second, byte-identical one wrapping their own `OverlayStack` — bespoke
/// per-backend code the shared contract is supposed to replace, not
/// reproduce three times.
pub trait OverlayMenu {
    fn is_open(&self) -> bool;
    fn selected_index(&self) -> Option<usize>;
    fn handle_key_down(&mut self, key: &str);
    fn open(&mut self);
    fn close(&mut self);
}

/// What handling one key decided, from [`OverlayBinding::handle_key`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyOutcome {
    /// Whether this key belonged to the overlay. `false` means "Escape,
    /// but it wasn't actually this entry's turn" — every other key this
    /// method sees is already known to belong to an open menu. Tab is
    /// the one key where `false` can also mean the key *did* belong to
    /// this entry: it dismissed on focus loss with no modal surviving
    /// the pop (reports `false` so the caller's own native
    /// Tab-focus-traversal runs immediately afterward instead of being
    /// swallowed), or it opted out of dismissal and isn't modal, with no
    /// modal entry anywhere else in the stack either
    /// ([`OverlayStack::has_modal`]) — stays open, but doesn't trap Tab,
    /// so native traversal runs just the same even though nothing
    /// closed. Dismissing on focus loss is unconsumed *only* when that
    /// leaves no modal behind, though: popping this entry can expose a
    /// modal it was stacked on top of, and the #188 invariant (Tab never
    /// leaks past an open modal) still applies to that modal even though
    /// this entry — not the modal itself — is the one deciding it here;
    /// a modal (this entry, or one exposed by dismissing it, or one
    /// stacked beneath an opted-out entry) always reports `true` instead
    /// (see [`OverlayBinding::handle_key`]'s own Tab branch).
    pub consumed: bool,
    /// `Some(index)` the one time this key caused the menu to confirm and
    /// close on its own (an activation key — see
    /// [`crate::input::Key::is_activation`] — that closed it); `None`
    /// otherwise, including on Escape and Tab, neither of which ever
    /// fires anything.
    pub confirmed: Option<usize>,
    /// The trigger to refocus, the one time this key closed the overlay
    /// (Escape, Tab, or a confirm); `None` on every key that leaves it
    /// open. A caller refocuses this node itself — moving the host's own
    /// keyboard focus there — rather than relying on the key that closed
    /// the overlay to land it there on its own.
    ///
    /// Usually paired with `consumed: false`: on Tab specifically, that
    /// refocus must land *before* the key is allowed to reach the host's
    /// own native focus traversal, so that traversal's own "next
    /// focusable after the current one" starts counting from the
    /// trigger, not from wherever focus was inside the now-closed menu.
    /// The one exception is Tab dismissing this entry and exposing a
    /// modal it was stacked on top of (`consumed: true` above, in that
    /// case): the trigger is still the right place to land focus — it
    /// can only ever sit inside a still-standing entry, since this call
    /// pops just the one — but the key itself stays trapped for that
    /// modal rather than ever reaching native traversal, so the caller
    /// moves focus there without expecting Tab to continue past it.
    pub refocus: Option<NodeId>,
}

/// Binds one overlay's `NodeId`/trigger identity to an [`OverlayStack`]
/// entry, and drives any [`OverlayMenu`] against it in sync with that
/// entry — the generalized shape of the state machine `mikui-console`'s
/// and `mikui-web`'s own per-backend `OverlayBinding`s used to hand-roll
/// separately, now shared. `mikui-graphics`'s own `components::OverlayBinding`
/// stays its own type (it syncs against `InputRouter`, which makes
/// dismissal decisions on its own between events — an outside press in
/// particular — that this simpler, caller-drives-everything shape has no
/// equivalent of; Escape and a non-modal Tab boundary, the other two,
/// this shape's own [`Self::handle_key`] now decides directly) but still
/// reuses
/// [`OverlayMenu`]/[`KeyOutcome`]'s own "forward a key, detect a
/// confirm-driven close" half (see that type's `confirm_key`).
pub struct OverlayBinding {
    node: NodeId,
    trigger: NodeId,
}

impl OverlayBinding {
    pub fn new(node: NodeId, trigger: NodeId) -> Self {
        Self { node, trigger }
    }

    /// Opens `menu` and pushes its `OverlayStack` entry together, so the
    /// two can never go out of sync at the moment that matters most.
    pub fn open(
        &self,
        stack: &mut OverlayStack,
        menu: &mut impl OverlayMenu,
        rect: Rect,
        owned: Vec<NodeId>,
    ) {
        menu.open();
        self.push(stack, rect, owned);
    }

    /// A free-form popover has no menu selection or menu key handling.
    pub fn open_popover(
        &self,
        stack: &mut OverlayStack,
        state: &mut PopoverState,
        rect: Rect,
        owned: Vec<NodeId>,
    ) {
        state.open();
        self.push(stack, rect, owned);
    }

    fn push(&self, stack: &mut OverlayStack, rect: Rect, owned: Vec<NodeId>) {
        stack.push(OverlayEntry {
            node: self.node,
            rect,
            owned,
            dismiss: DismissOn::popover(),
            modal: false,
            trigger: Some(self.trigger),
        });
    }

    /// Forwards one key to an already-open `menu`, keeping `stack` in
    /// sync with whatever it decides: Escape pops `stack`'s entry — but
    /// only when [`OverlayStack::escape_target`] says it's actually this
    /// entry's turn, the same "only the topmost entry is live" invariant
    /// every other dismissal path relies on — and closes `menu`; Tab,
    /// likewise, pops and closes when [`OverlayStack::
    /// focus_loss_dismisses`] says this entry doesn't trap it, but
    /// leaves the key itself unconsumed (see [`KeyOutcome::consumed`])
    /// so the caller's own native Tab-focus-traversal, starting from the
    /// refocused trigger, runs right after; any other key that makes
    /// `menu` confirm and close on its own pops the now-stale `stack`
    /// entry to match. Does **not** handle *opening* — that's the
    /// caller's own trigger-button concern, outside this contract
    /// (#601) — call [`Self::open`] for that first.
    pub fn handle_key(
        &self,
        stack: &mut OverlayStack,
        menu: &mut impl OverlayMenu,
        key: Key,
    ) -> KeyOutcome {
        // Only the topmost entry's dismissal scope is ever live (#271
        // acceptance criterion #4) — a covered menu must not react to
        // *any* key, not just Escape. Checked once, here, before either
        // branch below ever touches `menu`.
        if stack.top_node() != Some(self.node) {
            return KeyOutcome {
                consumed: false,
                confirmed: None,
                refocus: None,
            };
        }

        if matches!(key, Key::Escape) {
            if stack.escape_target() != Some(self.node) {
                // On top, but this entry didn't opt into escape-dismissal
                // (not reachable through `Self::open`, which always
                // requests `DismissOn::popover()` — kept correct anyway
                // for a caller that pushed this entry's `OverlayEntry`
                // some other way). Still consumed: the overlay owns the
                // key, it just has no reaction to it.
                return KeyOutcome {
                    consumed: true,
                    confirmed: None,
                    refocus: None,
                };
            }
            // Review, this round: `entry.trigger` is `None` only when
            // `OverlayStack::remove` has already cleared it because the
            // control it pointed at was removed along with a parent
            // entry (a submenu's trigger sitting inside a parent menu
            // item, with the parent closed directly while the submenu
            // stayed open) — falling back to `self.trigger`, this
            // binding's own separately-recorded copy of that exact same
            // now-vanished control, silently resurrected it, defeating
            // that cleanup. `self.trigger` otherwise never differs from
            // `entry.trigger` anyway ([`Self::open`] always pushes
            // `Some(self.trigger)`), so dropping the fallback changes
            // nothing in the ordinary case and reports no refocus
            // destination, correctly, in the dangling one.
            let refocus = stack.pop().and_then(|entry| entry.trigger);
            menu.close();
            return KeyOutcome {
                consumed: true,
                confirmed: None,
                refocus,
            };
        }

        if matches!(key, Key::Tab) {
            // A non-modal entry doesn't trap Tab the way a dialog's own
            // Tab focus trap does — it dismisses instead, the same
            // `focus_loss`-dismissal leg `InputRouter::decide_tab_press`
            // already implements for the wgpu backend. Without this
            // branch, Tab fell all the way through to `confirm_key`,
            // which forwards it into `menu.handle_key_down("Tab")` —
            // ignored by every
            // composed menu, so `menu.is_open()` stays true and this
            // returned `consumed: true` with the menu still open: an
            // open Dropdown that traps Tab forever, since a caller
            // honoring `consumed` never lets its own native Tab-focus-
            // traversal run either.
            //
            // `focus_loss_dismisses(None)` — not `escape_target`'s
            // `Some(self.node)` shape — is the right check: Tab leaving
            // this entry is "focus moved to parts unknown" exactly like
            // window focus loss, not a targeted dismissal of one
            // specific entry, so it's this entry's own `focus_loss` flag
            // that decides, same predicate `route_focus_lost` uses.
            // Gated on `!modal` first, though (review P2#2):
            // [`OverlayEntry::modal`] and `dismiss.focus_loss` are
            // independent fields — a modal that also opted into
            // focus-loss dismissal is a real, documented combination
            // ("a modal may dismiss on actual window blur while still
            // trapping Tab"), and *actual* window blur is not what Tab
            // moving focus internally is. A modal's own Tab trap must
            // win regardless of its focus-loss flag; only a non-modal
            // entry ever reads that flag to decide whether this Tab
            // dismisses it.
            let modal = stack.top().is_some_and(|entry| entry.modal);
            if !modal && stack.focus_loss_dismisses(None) {
                let refocus = stack.pop().and_then(|entry| entry.trigger);
                menu.close();
                // Usually NOT consumed, unlike every other key this
                // method handles: the whole point is to let the host's
                // own native Tab-focus-traversal continue immediately
                // after this entry closes, rather than swallowing the
                // key and leaving focus nowhere. "Usually" because
                // popping *this* entry can expose a modal — this one
                // call only ever pops one entry, so that modal (and
                // this entry's own `refocus` destination, which can
                // only ever sit *inside* a still-standing entry, never
                // inside the one just popped) is unaffected by the pop
                // itself; checked fresh, after popping, not cached from
                // before it. When it's there, the #188 invariant (Tab
                // never leaks past an open modal) still applies even
                // though this entry — not the modal — is the one
                // deciding it, same as the opted-out case below; `refocus`
                // still lands on this entry's own trigger regardless,
                // the same place Escape's own dismissal (above) already
                // sends it; core has no Tab-cycling state of its own to
                // land anywhere more specific *inside* that modal, so the
                // very next Tab is simply that modal's own trap to
                // decide, same as if it had been topmost from the start.
                // `refocus.or(Some(self.trigger))` used to fall back to
                // this binding's own separately-recorded trigger — the
                // same dangling-reference hazard as the Escape branch
                // above, for the same reason (review, this round).
                return KeyOutcome {
                    consumed: stack.has_modal(),
                    confirmed: None,
                    refocus,
                };
            }
            // Opted out of focus-loss dismissal (not reachable through
            // `Self::open`, which always requests `DismissOn::popover()`
            // — reachable only by pushing an `OverlayEntry` some other
            // way, same as `Self::open`'s own doc note on the Escape
            // branch above). `modal`, not `focus_loss_dismisses`, is
            // what decides whether Tab traps here:
            // [`OverlayEntry::modal`] already separates "traps focus"
            // from "closes on focus loss" as two independent axes. A
            // modal entry anywhere in the stack — this one, or one
            // stacked beneath it ([`OverlayStack::has_modal`]) — still
            // needs Tab to never leak past it even when it isn't the
            // one making this decision; a stack with no modal in it at
            // all lets the key fall through to native traversal
            // instead, same "consumed: false" shape as the dismissing
            // branch above, just without closing anything.
            return KeyOutcome {
                consumed: stack.has_modal(),
                confirmed: None,
                refocus: None,
            };
        }

        self.confirm_key(stack, menu, key)
    }

    /// The "forward a key, detect a confirm-driven close, sync the stack"
    /// half of [`Self::handle_key`] on its own — shared with
    /// `mikui-graphics::components::OverlayBinding`, whose own Escape/outside-
    /// press/Tab dismissal is decided by `InputRouter` instead of by this
    /// call. Guards the same "only the topmost entry is live" invariant
    /// [`Self::handle_key`] does — a covered entry's `menu` is never
    /// forwarded a key, even when called directly rather than through
    /// `handle_key`.
    pub fn confirm_key(
        &self,
        stack: &mut OverlayStack,
        menu: &mut impl OverlayMenu,
        key: Key,
    ) -> KeyOutcome {
        if stack.top_node() != Some(self.node) {
            return KeyOutcome {
                consumed: false,
                confirmed: None,
                refocus: None,
            };
        }

        // A menu the host closed on its own can still have its entry here:
        // the entry is dropped below, but nothing is confirmed.
        let was_open = menu.is_open();
        let selected_before = menu.selected_index();
        // `as_str_in`, not `as_str`: a typed non-ASCII character (`'é'`,
        // say) must still reach the menu's own query — `as_str` can only
        // represent printable ASCII as a `&'static str` and silently
        // skips everything else, which would drop the character from the
        // user's input even though this call still reports `consumed:
        // true` below.
        let mut key_buf = [0u8; 4];
        if let Some(key_str) = key.as_str_in(&mut key_buf) {
            menu.handle_key_down(key_str);
        }
        if menu.is_open() {
            return KeyOutcome {
                consumed: true,
                confirmed: None,
                refocus: None,
            };
        }
        // `top_node() == Some(self.node)` above guarantees this pop is
        // ours.
        let popped = stack.pop();
        let confirmed = if was_open && key.is_activation() {
            selected_before
        } else {
            None
        };
        // `.unwrap_or(self.trigger)` used to resurrect this binding's
        // own separately-recorded trigger whenever `entry.trigger` was
        // `None` — the same dangling-reference hazard the Escape/Tab
        // branches above have, for the same reason (review, this
        // round): `OverlayStack::remove` only ever clears `entry.
        // trigger` because the control it named is genuinely gone.
        KeyOutcome {
            consumed: true,
            confirmed,
            refocus: popped.and_then(|entry| entry.trigger),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(idx: u32) -> NodeId {
        NodeId::from_raw(idx, 0)
    }

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::new(Point::new(x, y), Size::new(w, h))
    }

    fn modal_entry(node: NodeId, rect: Rect, owned: Vec<NodeId>) -> OverlayEntry {
        OverlayEntry {
            node,
            rect,
            owned,
            dismiss: DismissOn::modal(),
            modal: true,
            trigger: None,
        }
    }

    fn popover_entry(node: NodeId, rect: Rect, owned: Vec<NodeId>) -> OverlayEntry {
        OverlayEntry {
            node,
            rect,
            owned,
            dismiss: DismissOn::popover(),
            modal: false,
            trigger: None,
        }
    }

    // ---- place_anchored ----

    #[test]
    fn element_anchor_top_placement_sits_above_and_centered() {
        let anchor = Anchor::Element(rect(100.0, 100.0, 40.0, 20.0));
        let content = Size::new(60.0, 24.0);
        let viewport = Size::new(400.0, 300.0);
        let placed = place_anchored(anchor, content, Side::Top, 6.0, viewport);
        assert_eq!(placed.origin.y, 100.0 - 6.0 - 24.0);
        assert_eq!(placed.origin.x, 100.0 + (40.0 - 60.0) * 0.5);
    }

    #[test]
    fn element_anchor_flips_to_bottom_when_top_would_run_off_viewport() {
        let anchor = Anchor::Element(rect(100.0, 2.0, 40.0, 20.0));
        let content = Size::new(60.0, 24.0);
        let viewport = Size::new(400.0, 300.0);
        let placed = place_anchored(anchor, content, Side::Top, 6.0, viewport);
        assert_eq!(placed.origin.y, 2.0 + 20.0 + 6.0);
    }

    #[test]
    fn element_anchor_clamps_into_viewport_when_no_side_fits() {
        let anchor = Anchor::Element(rect(10.0, 0.0, 40.0, 10.0));
        let content = Size::new(60.0, 500.0);
        let viewport = Size::new(400.0, 300.0);
        let placed = place_anchored(anchor, content, Side::Top, 6.0, viewport);
        assert_eq!(placed.origin.y, 0.0);
    }

    #[test]
    fn point_anchor_places_relative_to_a_zero_size_rect() {
        // A host-supplied screen point (#271's simpler sibling of #178's
        // camera-projected anchoring): no element extent, so the bubble
        // centers directly on the point and offsets by `gap` alone.
        let anchor = Anchor::Point(Point::new(200.0, 150.0));
        let content = Size::new(40.0, 20.0);
        let viewport = Size::new(400.0, 300.0);
        let placed = place_anchored(anchor, content, Side::Bottom, 5.0, viewport);
        assert_eq!(placed.origin.x, 200.0 + (0.0 - 40.0) * 0.5);
        assert_eq!(placed.origin.y, 150.0 + 5.0);
    }

    #[test]
    fn point_anchor_flips_and_clamps_same_as_an_element_anchor() {
        let anchor = Anchor::Point(Point::new(2.0, 2.0));
        let content = Size::new(60.0, 24.0);
        let viewport = Size::new(400.0, 300.0);
        let placed = place_anchored(anchor, content, Side::Left, 6.0, viewport);
        assert_eq!(placed.origin.x, 2.0 + 0.0 + 6.0, "must flip to the right");
        assert!(placed.origin.y >= 0.0);
    }

    // ---- OverlayStack: layering ----

    #[test]
    fn empty_stack_has_no_top_and_no_escape_target() {
        let stack = OverlayStack::new();
        assert!(stack.is_empty());
        assert_eq!(stack.top_node(), None);
        assert_eq!(stack.escape_target(), None);
    }

    #[test]
    fn push_then_pop_restores_empty_stack() {
        let mut stack = OverlayStack::new();
        stack.push(modal_entry(node(1), rect(0.0, 0.0, 10.0, 10.0), vec![]));
        assert_eq!(stack.top_node(), Some(node(1)));
        assert_eq!(stack.pop().map(|e| e.node), Some(node(1)));
        assert!(stack.is_empty());
    }

    #[test]
    fn only_the_topmost_entry_is_the_escape_target_when_overlays_stack() {
        // Acceptance criterion #4: only one dismissal scope is ever active
        // at a time when overlays stack (a popover opened on top of an
        // already-open dialog, say).
        let mut stack = OverlayStack::new();
        stack.push(modal_entry(node(1), rect(0.0, 0.0, 300.0, 200.0), vec![])); // the dialog
        stack.push(popover_entry(node(2), rect(50.0, 50.0, 80.0, 40.0), vec![])); // a popover opened from inside the dialog

        assert_eq!(
            stack.escape_target(),
            Some(node(2)),
            "Escape must target the popover, not the dialog beneath it"
        );
        assert_eq!(stack.pop().map(|e| e.node), Some(node(2)));
        assert_eq!(
            stack.escape_target(),
            Some(node(1)),
            "once the popover is gone, Escape falls through to the dialog"
        );
    }

    // ---- OverlayStack: outside-press dismissal ----

    #[test]
    fn outside_press_dismisses_when_the_press_hits_nothing_owned_and_lands_outside_the_rect() {
        let mut stack = OverlayStack::new();
        stack.push(modal_entry(
            node(1),
            rect(100.0, 100.0, 100.0, 100.0),
            vec![node(10)],
        ));
        assert!(stack.outside_press_dismisses(Point::new(0.0, 0.0), None));
    }

    #[test]
    fn press_on_an_owned_control_never_dismisses() {
        let mut stack = OverlayStack::new();
        stack.push(modal_entry(
            node(1),
            rect(100.0, 100.0, 100.0, 100.0),
            vec![node(10)],
        ));
        assert!(!stack.outside_press_dismisses(Point::new(0.0, 0.0), Some(node(10))));
    }

    #[test]
    fn press_inside_the_rect_on_nothing_owned_is_swallowed_not_dismissed() {
        let mut stack = OverlayStack::new();
        stack.push(modal_entry(
            node(1),
            rect(100.0, 100.0, 100.0, 100.0),
            vec![node(10)],
        ));
        assert!(!stack.outside_press_dismisses(Point::new(150.0, 150.0), None));
    }

    #[test]
    fn outside_press_never_dismisses_when_opted_out() {
        let mut stack = OverlayStack::new();
        stack.push(OverlayEntry {
            node: node(1),
            rect: rect(100.0, 100.0, 100.0, 100.0),
            owned: vec![],
            dismiss: DismissOn::none(),
            modal: false,
            trigger: None,
        });
        assert!(!stack.outside_press_dismisses(Point::new(0.0, 0.0), None));
    }

    #[test]
    fn outside_press_on_an_empty_stack_never_dismisses() {
        let stack = OverlayStack::new();
        assert!(!stack.outside_press_dismisses(Point::new(0.0, 0.0), None));
    }

    #[test]
    fn stacked_outside_press_only_ever_targets_the_topmost_entry() {
        let mut stack = OverlayStack::new();
        stack.push(modal_entry(node(1), rect(0.0, 0.0, 300.0, 200.0), vec![]));
        stack.push(popover_entry(node(2), rect(50.0, 50.0, 80.0, 40.0), vec![]));
        // Outside the popover's own rect, but still inside the dialog's —
        // the popover is the only thing this press can dismiss.
        assert!(stack.outside_press_dismisses(Point::new(10.0, 10.0), None));
        assert_eq!(stack.pop().map(|e| e.node), Some(node(2)));
        // The same point is now inside the (now topmost) dialog's rect, so
        // it swallows instead of dismissing.
        assert!(!stack.outside_press_dismisses(Point::new(10.0, 10.0), None));
    }

    // ---- OverlayStack: focus-loss dismissal ----

    #[test]
    fn focus_loss_dismisses_a_popover_when_focus_leaves_its_owned_set() {
        let mut stack = OverlayStack::new();
        stack.push(popover_entry(
            node(1),
            rect(0.0, 0.0, 80.0, 40.0),
            vec![node(10)],
        ));
        assert!(stack.focus_loss_dismisses(Some(node(99))));
        assert!(stack.focus_loss_dismisses(None));
        assert!(!stack.focus_loss_dismisses(Some(node(10))));
    }

    #[test]
    fn focus_loss_never_dismisses_a_modal_because_its_trap_already_prevents_it() {
        let mut stack = OverlayStack::new();
        stack.push(modal_entry(
            node(1),
            rect(0.0, 0.0, 80.0, 40.0),
            vec![node(10)],
        ));
        assert!(!stack.focus_loss_dismisses(None));
        assert!(!stack.focus_loss_dismisses(Some(node(99))));
    }

    // ---- OverlayEntry: modal + trigger ----

    #[test]
    fn modal_flag_is_independent_of_dismiss_on() {
        // modal_entry()/popover_entry() set `modal` consistently with their
        // `dismiss`, but the two fields are independent on the type itself
        // — a caller can opt a non-modal entry out of every dismissal
        // trigger (e.g. a host-closed-only sheet) without that making it
        // trap focus.
        let entry = OverlayEntry {
            node: node(1),
            rect: rect(0.0, 0.0, 10.0, 10.0),
            owned: vec![],
            dismiss: DismissOn::none(),
            modal: false,
            trigger: None,
        };
        assert!(!entry.modal);
        assert!(!entry.dismiss.focus_loss);
    }

    #[test]
    fn pop_hands_back_the_entrys_trigger_for_focus_return() {
        let mut stack = OverlayStack::new();
        stack.push(OverlayEntry {
            node: node(1),
            rect: rect(0.0, 0.0, 80.0, 40.0),
            owned: vec![],
            dismiss: DismissOn::popover(),
            modal: false,
            trigger: Some(node(42)), // the button that opened it
        });
        let popped = stack.pop().expect("entry was pushed");
        assert_eq!(popped.trigger, Some(node(42)));
    }

    #[test]
    fn remove_clears_a_surviving_entrys_trigger_when_it_pointed_into_the_removed_one() {
        // Review, this round: a submenu (node 2) opened from its own
        // parent menu's item (node 20), which belongs to the parent
        // (node 1). Removing the parent directly, by identity, while
        // the submenu is still open above it used to leave the
        // submenu's own `trigger` pointing at node 20 — gone along with
        // its own container. Dismissing the submenu afterward would
        // then hand the host a vanished control to refocus. `trigger`
        // must fall back to `None`, the same "nowhere valid to land
        // focus" answer used everywhere else a trigger can't be
        // trusted, not a dangling reference.
        let item = node(20);
        let mut stack = OverlayStack::new();
        stack.push(OverlayEntry {
            node: node(1),
            rect: rect(0.0, 0.0, 80.0, 40.0),
            owned: vec![item],
            dismiss: DismissOn::popover(),
            modal: false,
            trigger: None,
        });
        stack.push(OverlayEntry {
            node: node(2),
            rect: rect(0.0, 0.0, 80.0, 40.0),
            owned: vec![],
            dismiss: DismissOn::popover(),
            modal: false,
            trigger: Some(item),
        });

        let removed = stack.remove(node(1)).expect("parent was on the stack");
        assert_eq!(removed.node, node(1));
        assert_eq!(
            stack.top().map(|entry| entry.trigger),
            Some(None),
            "the submenu's own trigger must not survive its container's removal"
        );
    }

    #[test]
    fn push_refreshing_an_entry_does_not_resurrect_a_trigger_invalidated_by_a_removed_parent() {
        // Review (#271, this round): same setup as the test above, but
        // the submenu refreshes (a fresh `push` for the same still-open
        // node 2, mirroring `OverlayBinding::open` re-pushing with its
        // own constant trigger) *after* its parent's removal already
        // invalidated it. Blindly overwriting `existing.trigger` with
        // whatever the fresh push carries resurrected node 20 right
        // back, undoing the very invalidation the test above exists to
        // cover.
        let item = node(20);
        let mut stack = OverlayStack::new();
        stack.push(OverlayEntry {
            node: node(1),
            rect: rect(0.0, 0.0, 80.0, 40.0),
            owned: vec![item],
            dismiss: DismissOn::popover(),
            modal: false,
            trigger: None,
        });
        stack.push(OverlayEntry {
            node: node(2),
            rect: rect(0.0, 0.0, 80.0, 40.0),
            owned: vec![],
            dismiss: DismissOn::popover(),
            modal: false,
            trigger: Some(item),
        });
        stack.remove(node(1));

        stack.push(OverlayEntry {
            node: node(2),
            rect: rect(0.0, 0.0, 90.0, 40.0),
            owned: vec![],
            dismiss: DismissOn::popover(),
            modal: false,
            trigger: Some(item),
        });

        assert_eq!(
            stack.top().map(|entry| entry.trigger),
            Some(None),
            "the parent's own item is still gone — refreshing the submenu \
             must not resurrect it as a refocus destination"
        );
    }

    #[test]
    fn push_establishing_a_trigger_on_refresh_is_not_mistaken_for_a_resurrection() {
        // Review (#271, this round): a node first pushed with no
        // trigger at all (`push_overlay`, say) is not the same thing
        // as one whose trigger was invalidated — a later refresh that
        // *establishes* a trigger for the first time (`push_overlay_
        // with_trigger` for that same still-open node) must take
        // effect, not be silently discarded as if it were a
        // resurrection attempt.
        let trigger = node(5);
        let mut stack = OverlayStack::new();
        stack.push(OverlayEntry {
            node: node(2),
            rect: rect(0.0, 0.0, 80.0, 40.0),
            owned: vec![],
            dismiss: DismissOn::popover(),
            modal: false,
            trigger: None,
        });

        stack.push(OverlayEntry {
            node: node(2),
            rect: rect(0.0, 0.0, 90.0, 40.0),
            owned: vec![],
            dismiss: DismissOn::popover(),
            modal: false,
            trigger: Some(trigger),
        });

        assert_eq!(
            stack.top().map(|entry| entry.trigger),
            Some(Some(trigger)),
            "a trigger established on a refresh, never invalidated, must take effect"
        );
    }

    #[test]
    fn push_refreshing_with_a_different_surviving_trigger_is_not_mistaken_for_a_resurrection() {
        // Review (#271, this round): a child's trigger pointed at
        // control A, owned by a parent that then removed it. A later
        // refresh explicitly supplying a *different*, still-valid
        // control B as the child's trigger must take effect — the
        // invalidation only ever disqualified the specific stale value
        // (A), not every value this node could ever carry again.
        let control_a = node(20);
        let control_b = node(30);
        let mut stack = OverlayStack::new();
        stack.push(OverlayEntry {
            node: node(1),
            rect: rect(0.0, 0.0, 80.0, 40.0),
            owned: vec![control_a],
            dismiss: DismissOn::popover(),
            modal: false,
            trigger: None,
        });
        stack.push(OverlayEntry {
            node: node(2),
            rect: rect(0.0, 0.0, 80.0, 40.0),
            owned: vec![],
            dismiss: DismissOn::popover(),
            modal: false,
            trigger: Some(control_a),
        });
        stack.remove(node(1));

        stack.push(OverlayEntry {
            node: node(2),
            rect: rect(0.0, 0.0, 90.0, 40.0),
            owned: vec![],
            dismiss: DismissOn::popover(),
            modal: false,
            trigger: Some(control_b),
        });

        assert_eq!(
            stack.top().map(|entry| entry.trigger),
            Some(Some(control_b)),
            "B was never invalidated — only the stale A must be rejected"
        );

        // A still must not come back on a *later* refresh, even after
        // B was accepted — A is still the dangling value, regardless of
        // what the entry carried in between.
        stack.push(OverlayEntry {
            node: node(2),
            rect: rect(0.0, 0.0, 90.0, 40.0),
            owned: vec![],
            dismiss: DismissOn::popover(),
            modal: false,
            trigger: Some(control_a),
        });
        assert_eq!(
            stack.top().map(|entry| entry.trigger),
            Some(None),
            "A is still the dangling value this node's own invalidation named"
        );
    }

    /// A parent (node 1) owning control 20, and a child (node 2) opened from it.
    fn parent_with_child_opened_from_its_control() -> (OverlayStack, OverlayEntry, OverlayEntry) {
        let parent = popover_entry(node(1), rect(0.0, 0.0, 80.0, 40.0), vec![node(20)]);
        let child = OverlayEntry {
            trigger: Some(node(20)),
            ..popover_entry(node(2), rect(0.0, 0.0, 80.0, 40.0), vec![])
        };
        let mut stack = OverlayStack::new();
        stack.push(parent.clone());
        stack.push(child.clone());
        (stack, parent, child)
    }

    #[test]
    fn a_trigger_its_parent_owns_again_is_restored_whatever_the_refresh_order() {
        for child_refreshes in [false, true] {
            let (mut stack, parent, child) = parent_with_child_opened_from_its_control();
            stack.push(OverlayEntry {
                owned: vec![],
                ..parent.clone()
            });
            if child_refreshes {
                stack.push(child);
            }
            assert_eq!(stack.top().unwrap().trigger, None, "not owned for now");

            stack.push(parent);
            assert_eq!(stack.top().unwrap().trigger, Some(node(20)));
            assert!(stack.invalidated_triggers.is_empty());
        }
    }

    #[test]
    fn a_trigger_its_parent_owns_again_does_not_replace_a_newer_one() {
        let (mut stack, parent, child) = parent_with_child_opened_from_its_control();
        stack.push(OverlayEntry {
            owned: vec![],
            ..parent.clone()
        });
        stack.push(OverlayEntry {
            trigger: Some(node(30)),
            ..child
        });
        stack.push(parent);
        assert_eq!(stack.top().unwrap().trigger, Some(node(30)));
    }

    #[test]
    fn an_invalidation_record_does_not_outlive_its_own_entrys_removal_or_pop() {
        // Review (#271, this round): a node whose trigger was
        // invalidated, then popped/removed for good and never pushed
        // again, must not leave its own record sitting in
        // `invalidated_triggers` forever — the review's own "distinct
        // generational node IDs can accumulate in a long-lived stack."
        // Checked directly against the field itself (this test module
        // is a child of the one that defines it, so it's visible here)
        // rather than only inferred from `push`'s own later behavior,
        // since the "brand new life" branch already clears it on its
        // own — a test that only pushed again would pass whether or
        // not `remove`/`pop` themselves ever did.
        let control_a = node(20);
        let control_b = node(30);
        let mut stack = OverlayStack::new();
        stack.push(OverlayEntry {
            node: node(1),
            rect: rect(0.0, 0.0, 80.0, 40.0),
            owned: vec![control_a, control_b],
            dismiss: DismissOn::popover(),
            modal: false,
            trigger: None,
        });
        stack.push(OverlayEntry {
            node: node(2),
            rect: rect(0.0, 0.0, 80.0, 40.0),
            owned: vec![],
            dismiss: DismissOn::popover(),
            modal: false,
            trigger: Some(control_a),
        });
        stack.push(OverlayEntry {
            node: node(3),
            rect: rect(0.0, 0.0, 80.0, 40.0),
            owned: vec![],
            dismiss: DismissOn::popover(),
            modal: false,
            trigger: Some(control_b),
        });
        stack.remove(node(1));
        assert_eq!(
            stack.invalidated_triggers.len(),
            2,
            "both node(2) and node(3) had their own trigger invalidated"
        );

        stack.remove(node(2));
        assert_eq!(
            stack.invalidated_triggers.len(),
            1,
            "node(2) is gone for good — its own record must expire with it"
        );

        assert_eq!(stack.pop().map(|entry| entry.node), Some(node(3)));
        assert_eq!(
            stack.invalidated_triggers.len(),
            0,
            "node(3) is gone for good too, this time via pop — its own \
             record must expire the same way"
        );
    }

    #[test]
    fn pop_trigger_is_none_when_the_caller_tracked_none() {
        let mut stack = OverlayStack::new();
        stack.push(modal_entry(node(1), rect(0.0, 0.0, 80.0, 40.0), vec![]));
        assert_eq!(stack.pop().and_then(|e| e.trigger), None);
    }

    // ---- PopoverState ----

    #[test]
    fn popover_state_starts_closed() {
        assert!(!PopoverState::new().is_open());
    }

    #[test]
    fn popover_state_open_close_toggle() {
        let mut state = PopoverState::new();
        state.open();
        assert!(state.is_open());
        state.close();
        assert!(!state.is_open());
        state.toggle();
        assert!(state.is_open());
        state.toggle();
        assert!(!state.is_open());
    }

    // ---- OverlayBinding ----

    /// Minimal `OverlayMenu` test double — a real `Dropdown`/`Select`
    /// would pull in `crate::headless`, which this module has no other
    /// reason to depend on; a fake with a `confirms_on` setting is enough
    /// to exercise `OverlayBinding` on its own, independent of either
    /// component.
    struct FakeMenu {
        open: bool,
        selected: Option<usize>,
        confirms_on: &'static str,
        last_key: Option<String>,
    }

    impl OverlayMenu for FakeMenu {
        fn is_open(&self) -> bool {
            self.open
        }
        fn selected_index(&self) -> Option<usize> {
            self.selected
        }
        fn handle_key_down(&mut self, key: &str) {
            self.last_key = Some(key.to_string());
            if key == self.confirms_on {
                self.open = false;
            }
        }
        fn open(&mut self) {
            self.open = true;
        }
        fn close(&mut self) {
            self.open = false;
        }
    }

    fn fake_menu() -> FakeMenu {
        FakeMenu {
            open: false,
            selected: Some(0),
            confirms_on: "Enter",
            last_key: None,
        }
    }

    #[test]
    fn binding_open_opens_the_menu_and_pushes_its_entry_with_the_trigger() {
        let mut stack = OverlayStack::new();
        let mut menu = fake_menu();
        let binding = OverlayBinding::new(node(1), node(5));
        binding.open(&mut stack, &mut menu, rect(0.0, 0.0, 10.0, 10.0), vec![]);
        assert!(menu.is_open());
        assert_eq!(stack.top_node(), Some(node(1)));
        assert_eq!(stack.top().unwrap().trigger, Some(node(5)));
    }

    #[test]
    fn opening_an_already_open_binding_again_does_not_leave_a_duplicate_entry_behind() {
        // Review (#271): a caller mistakenly calling `open` twice before
        // the first life is ever dismissed used to push two entries
        // sharing the same node — one dismissal (Escape here) only
        // popped the newer one, leaving the older duplicate stuck on
        // top, still reporting itself open even though the menu it
        // belonged to had already closed.
        let mut stack = OverlayStack::new();
        let mut menu = fake_menu();
        let binding = OverlayBinding::new(node(1), node(5));
        binding.open(&mut stack, &mut menu, rect(0.0, 0.0, 10.0, 10.0), vec![]);
        binding.open(&mut stack, &mut menu, rect(0.0, 0.0, 10.0, 10.0), vec![]);
        assert_eq!(stack.len(), 1, "reopening must not duplicate the entry");

        let outcome = binding.handle_key(&mut stack, &mut menu, Key::Escape);
        assert!(outcome.consumed);
        assert!(stack.is_empty(), "one Escape must fully close it");

        let after = binding.handle_key(&mut stack, &mut menu, Key::Down);
        assert!(
            !after.consumed,
            "nothing is open — a stale duplicate must not still claim this key"
        );
    }

    #[test]
    fn an_activation_key_on_a_menu_the_host_already_closed_confirms_nothing() {
        let mut stack = OverlayStack::new();
        let mut menu = fake_menu();
        let binding = OverlayBinding::new(node(1), node(5));
        binding.open(&mut stack, &mut menu, rect(0.0, 0.0, 10.0, 10.0), vec![]);
        menu.close();

        let outcome = binding.handle_key(&mut stack, &mut menu, Key::Enter);
        assert_eq!(outcome.confirmed, None);
        assert_eq!(outcome.refocus, Some(node(5)));
        assert!(stack.is_empty(), "the stale entry is dropped");
    }

    #[test]
    fn handle_key_escape_closes_the_menu_pops_the_entry_and_refocuses_the_trigger() {
        let mut stack = OverlayStack::new();
        let mut menu = fake_menu();
        let binding = OverlayBinding::new(node(1), node(5));
        binding.open(&mut stack, &mut menu, rect(0.0, 0.0, 10.0, 10.0), vec![]);

        let outcome = binding.handle_key(&mut stack, &mut menu, Key::Escape);
        assert!(outcome.consumed);
        assert_eq!(outcome.confirmed, None);
        assert_eq!(outcome.refocus, Some(node(5)));
        assert!(!menu.is_open());
        assert!(stack.is_empty());
    }

    #[test]
    fn handle_key_escape_is_not_consumed_when_a_different_entry_is_on_top() {
        let mut stack = OverlayStack::new();
        let mut menu = fake_menu();
        let binding = OverlayBinding::new(node(1), node(5));
        binding.open(&mut stack, &mut menu, rect(0.0, 0.0, 10.0, 10.0), vec![]);
        // Something else got pushed on top — not this binding's turn.
        stack.push(popover_entry(node(2), rect(0.0, 0.0, 10.0, 10.0), vec![]));

        let outcome = binding.handle_key(&mut stack, &mut menu, Key::Escape);
        assert!(!outcome.consumed);
        assert_eq!(outcome.refocus, None);
        assert!(menu.is_open(), "the lower entry's menu must stay untouched");
        assert_eq!(stack.len(), 2, "neither entry was popped");
    }

    #[test]
    fn handle_key_tab_lets_a_non_modal_opted_out_entry_fall_through_when_nothing_else_needs_to_trap_it(
    ) {
        // `DismissOn::none()` isn't reachable through `Self::open`
        // (always requests `DismissOn::popover()`), so this pushes the
        // `OverlayEntry` directly under the binding's own node, the same
        // way the Escape-side tests above cover entries `Self::open`
        // can't produce.
        let mut stack = OverlayStack::new();
        let mut menu = fake_menu();
        menu.open();
        stack.push(OverlayEntry {
            node: node(1),
            rect: rect(0.0, 0.0, 10.0, 10.0),
            owned: vec![],
            dismiss: DismissOn::none(),
            modal: false,
            trigger: Some(node(5)),
        });
        let binding = OverlayBinding::new(node(1), node(5));

        let outcome = binding.handle_key(&mut stack, &mut menu, Key::Tab);
        assert!(
            !outcome.consumed,
            "opted out of dismissal, but not modal either — Tab must reach \
             native traversal, not be trapped"
        );
        assert_eq!(outcome.refocus, None);
        assert!(
            menu.is_open(),
            "the entry stays open; it never asked to close"
        );
        assert_eq!(stack.len(), 1, "nothing was popped");
    }

    #[test]
    fn handle_key_tab_is_consumed_rather_than_leaking_past_a_modal_stacked_beneath_an_opted_out_entry(
    ) {
        let mut stack = OverlayStack::new();
        let mut menu = fake_menu();
        menu.open();
        stack.push(modal_entry(node(1), rect(0.0, 0.0, 300.0, 200.0), vec![]));
        stack.push(OverlayEntry {
            node: node(2),
            rect: rect(0.0, 0.0, 10.0, 10.0),
            owned: vec![],
            dismiss: DismissOn::none(),
            modal: false,
            trigger: Some(node(5)),
        });
        let binding = OverlayBinding::new(node(2), node(5));

        let outcome = binding.handle_key(&mut stack, &mut menu, Key::Tab);
        assert!(
            outcome.consumed,
            "a modal is stacked beneath this entry — Tab must not leak past it"
        );
        assert!(menu.is_open(), "the entry itself still doesn't dismiss");
        assert_eq!(stack.len(), 2, "nothing was popped");
    }

    #[test]
    fn handle_key_tab_dismisses_a_popover_stacked_over_a_modal_but_stays_consumed() {
        // Review, this round: dismissing a popover stacked on top of a
        // modal must not let Tab leak past the modal it exposes. Unlike
        // the opted-out case above (nothing closes, so `has_modal`
        // alone decides), this entry *does* dismiss — `consumed` is
        // computed from `stack.has_modal()` only *after* the pop, and
        // `refocus` still lands on this entry's own trigger: this call
        // only ever pops the one entry, so that trigger (recorded by
        // `Self::open`) can't itself have just been removed.
        let mut stack = OverlayStack::new();
        let mut menu = fake_menu();
        stack.push(modal_entry(node(1), rect(0.0, 0.0, 300.0, 200.0), vec![]));
        let binding = OverlayBinding::new(node(2), node(5));
        binding.open(&mut stack, &mut menu, rect(0.0, 0.0, 10.0, 10.0), vec![]);

        let outcome = binding.handle_key(&mut stack, &mut menu, Key::Tab);
        assert!(!menu.is_open(), "the popover itself still closes");
        assert!(
            outcome.consumed,
            "the modal beneath survives the pop — Tab must not leak past it"
        );
        assert_eq!(
            outcome.refocus,
            Some(node(5)),
            "still lands on the popover's own trigger, inside the modal"
        );
        assert_eq!(stack.len(), 1, "the modal's own entry must survive");
    }

    #[test]
    fn handle_key_tab_does_not_dismiss_a_modal_that_also_opted_into_focus_loss_dismissal() {
        // Review P2#2: `modal` and `dismiss.focus_loss` are independent
        // fields on `OverlayEntry` (see
        // `modal_flag_is_independent_of_dismiss_on` above) — a modal
        // that also opted into focus-loss dismissal is a real,
        // documented combination (its own Tab trap still wins; only an
        // *actual* window-blur focus loss, outside this method
        // entirely, is what that flag is for). `focus_loss_dismisses`
        // alone can't tell Tab-moving-focus-internally apart from
        // that, so `handle_key`'s Tab branch must check `modal` first
        // rather than trusting the flag on its own.
        let mut stack = OverlayStack::new();
        let mut menu = fake_menu();
        menu.open();
        stack.push(OverlayEntry {
            node: node(1),
            rect: rect(0.0, 0.0, 10.0, 10.0),
            owned: vec![],
            dismiss: DismissOn {
                escape: true,
                outside_press: true,
                focus_loss: true,
            },
            modal: true,
            trigger: Some(node(5)),
        });
        let binding = OverlayBinding::new(node(1), node(5));

        let outcome = binding.handle_key(&mut stack, &mut menu, Key::Tab);
        assert!(
            outcome.consumed,
            "modal traps Tab regardless of its own focus-loss flag — that \
             flag is for actual window blur, not Tab moving focus internally"
        );
        assert_eq!(outcome.refocus, None);
        assert!(menu.is_open(), "must not have dismissed");
        assert_eq!(stack.len(), 1, "nothing was popped");
    }

    #[test]
    fn handle_key_does_not_forward_a_nav_key_to_a_covered_entrys_menu() {
        // Criterion #4 isn't just about Escape: ArrowDown/Enter must not
        // reach a menu that's covered by something else either, or the
        // lower entry would silently move its own highlight (or worse,
        // fire an item) while invisible underneath the top entry.
        let mut stack = OverlayStack::new();
        let mut menu = fake_menu();
        let selected_before = menu.selected;
        let binding = OverlayBinding::new(node(1), node(5));
        binding.open(&mut stack, &mut menu, rect(0.0, 0.0, 10.0, 10.0), vec![]);
        stack.push(popover_entry(node(2), rect(0.0, 0.0, 10.0, 10.0), vec![]));

        let outcome = binding.handle_key(&mut stack, &mut menu, Key::Down);
        assert!(!outcome.consumed);
        assert_eq!(outcome.confirmed, None);
        assert_eq!(outcome.refocus, None);
        assert_eq!(
            menu.selected_index(),
            selected_before,
            "a covered entry's menu must not even see the key"
        );
        assert_eq!(stack.len(), 2);
    }

    #[test]
    fn handle_key_does_not_let_a_covered_entrys_menu_confirm() {
        let mut stack = OverlayStack::new();
        let mut menu = fake_menu();
        let binding = OverlayBinding::new(node(1), node(5));
        binding.open(&mut stack, &mut menu, rect(0.0, 0.0, 10.0, 10.0), vec![]);
        stack.push(popover_entry(node(2), rect(0.0, 0.0, 10.0, 10.0), vec![]));

        let outcome = binding.handle_key(&mut stack, &mut menu, Key::Enter);
        assert!(!outcome.consumed);
        assert_eq!(outcome.confirmed, None);
        assert!(
            menu.is_open(),
            "a covered entry's own Enter must never fire/close it"
        );
        assert_eq!(stack.len(), 2, "neither entry was popped");
    }

    #[test]
    fn handle_key_forwards_a_non_confirming_key_and_leaves_everything_open() {
        let mut stack = OverlayStack::new();
        let mut menu = fake_menu();
        let binding = OverlayBinding::new(node(1), node(5));
        binding.open(&mut stack, &mut menu, rect(0.0, 0.0, 10.0, 10.0), vec![]);

        let outcome = binding.handle_key(&mut stack, &mut menu, Key::Down);
        assert!(outcome.consumed);
        assert_eq!(outcome.confirmed, None);
        assert_eq!(outcome.refocus, None);
        assert!(menu.is_open());
        assert_eq!(stack.len(), 1, "still open: nothing to pop");
    }

    #[test]
    fn handle_key_forwards_a_non_ascii_character_instead_of_dropping_it() {
        // Regression guard: `Key::as_str` can only represent printable
        // ASCII as a `&'static str` and returns `None` for anything else
        // — `confirm_key` used to skip `handle_key_down` entirely in that
        // case, silently dropping a typed character like 'é' even though
        // the key is still reported as consumed.
        let mut stack = OverlayStack::new();
        let mut menu = fake_menu();
        let binding = OverlayBinding::new(node(1), node(5));
        binding.open(&mut stack, &mut menu, rect(0.0, 0.0, 10.0, 10.0), vec![]);

        let outcome = binding.handle_key(&mut stack, &mut menu, Key::Char('é'));
        assert!(outcome.consumed);
        assert_eq!(
            menu.last_key.as_deref(),
            Some("é"),
            "the non-ASCII character must still reach the menu's own handler"
        );
        assert!(menu.is_open(), "'é' isn't this menu's confirm key");
    }

    #[test]
    fn handle_key_on_a_confirming_key_pops_the_now_stale_entry_and_refocuses() {
        let mut stack = OverlayStack::new();
        let mut menu = fake_menu();
        menu.selected = Some(2);
        let binding = OverlayBinding::new(node(1), node(5));
        binding.open(&mut stack, &mut menu, rect(0.0, 0.0, 10.0, 10.0), vec![]);

        let outcome = binding.handle_key(&mut stack, &mut menu, Key::Enter);
        assert!(outcome.consumed);
        assert_eq!(outcome.confirmed, Some(2));
        assert_eq!(outcome.refocus, Some(node(5)));
        assert!(!menu.is_open());
        assert!(stack.is_empty());
    }

    /// Shared setup for the three regression tests below (review, this
    /// round): pushes a parent menu with one item (`item`) and returns
    /// an unopened submenu binding whose own trigger *is* that item.
    /// Each test still opens the submenu and removes the parent itself
    /// — by identity, not by popping — so `OverlayStack::remove`
    /// clears the submenu's own `OverlayEntry::trigger` (since `item`
    /// is gone along with its container) right before exercising
    /// whichever of `OverlayBinding`'s own dismissal paths that test
    /// checks, instead of falling back to the binding's own
    /// separately-recorded copy of that same vanished trigger.
    fn parent_removed_leaving_an_open_child_with_a_vanished_trigger(
    ) -> (OverlayStack, OverlayBinding, impl OverlayMenu) {
        let item = node(20);
        let mut stack = OverlayStack::new();
        let mut parent_menu = fake_menu();
        let parent = OverlayBinding::new(node(1), node(99));
        parent.open(
            &mut stack,
            &mut parent_menu,
            rect(0.0, 0.0, 10.0, 10.0),
            vec![item],
        );

        let child_menu = fake_menu();
        let child = OverlayBinding::new(node(2), item);
        (stack, child, child_menu)
    }

    #[test]
    fn handle_key_escape_does_not_resurrect_a_vanished_parent_item_as_the_childs_refocus_target() {
        let (mut stack, child, mut child_menu) =
            parent_removed_leaving_an_open_child_with_a_vanished_trigger();
        child.open(
            &mut stack,
            &mut child_menu,
            rect(0.0, 0.0, 10.0, 10.0),
            vec![],
        );
        stack.remove(node(1));

        let outcome = child.handle_key(&mut stack, &mut child_menu, Key::Escape);
        assert!(outcome.consumed);
        assert_eq!(
            outcome.refocus, None,
            "the parent's own item is gone along with it — nowhere \
             valid to land focus, not this binding's own stale copy of \
             that trigger"
        );
        assert!(!child_menu.is_open());
        assert!(stack.is_empty());
    }

    #[test]
    fn handle_key_tab_does_not_resurrect_a_vanished_parent_item_as_the_childs_refocus_target() {
        let (mut stack, child, mut child_menu) =
            parent_removed_leaving_an_open_child_with_a_vanished_trigger();
        child.open(
            &mut stack,
            &mut child_menu,
            rect(0.0, 0.0, 10.0, 10.0),
            vec![],
        );
        stack.remove(node(1));

        let outcome = child.handle_key(&mut stack, &mut child_menu, Key::Tab);
        assert_eq!(
            outcome.refocus, None,
            "the parent's own item is gone along with it — nowhere \
             valid to land focus, not this binding's own stale copy of \
             that trigger"
        );
        assert!(!child_menu.is_open());
        assert!(stack.is_empty());
    }

    #[test]
    fn confirm_key_does_not_resurrect_a_vanished_parent_item_as_the_childs_refocus_target() {
        let (mut stack, child, mut child_menu) =
            parent_removed_leaving_an_open_child_with_a_vanished_trigger();
        child.open(
            &mut stack,
            &mut child_menu,
            rect(0.0, 0.0, 10.0, 10.0),
            vec![],
        );
        stack.remove(node(1));

        let outcome = child.handle_key(&mut stack, &mut child_menu, Key::Enter);
        assert!(outcome.consumed);
        assert_eq!(
            outcome.refocus, None,
            "the parent's own item is gone along with it — nowhere \
             valid to land focus, not this binding's own stale copy of \
             that trigger"
        );
        assert!(!child_menu.is_open());
        assert!(stack.is_empty());
    }

    #[test]
    fn handle_key_does_not_report_confirmed_when_the_closing_key_was_not_an_activation_key() {
        // A menu closing itself for a reason other than Enter/Space
        // (hypothetically) must not be misread as "fired".
        let mut stack = OverlayStack::new();
        let mut menu = fake_menu();
        menu.confirms_on = "Tab";
        let binding = OverlayBinding::new(node(1), node(5));
        binding.open(&mut stack, &mut menu, rect(0.0, 0.0, 10.0, 10.0), vec![]);

        let outcome = binding.handle_key(&mut stack, &mut menu, Key::Tab);
        assert_eq!(
            outcome.confirmed, None,
            "Tab is not an activation key, even though it closed the menu"
        );
        assert_eq!(outcome.refocus, Some(node(5)));
    }

    #[test]
    fn handle_key_reports_confirmed_for_a_literal_space_character_not_just_the_named_key() {
        // Review, this round: `Key::Char(' ')` reaches the menu as the
        // exact same `" "` that `Key::Space` does — `Dropdown`/`Select`'s
        // own menu confirms on it either way — but `confirm_key`'s own
        // `confirmed` field used to stay `None` for `Char(' ')` because
        // `Key::is_activation()` only recognized the dedicated `Space`
        // variant, not a typed character that happens to be one. A
        // caller relying on the returned outcome (not the menu's own
        // callback) to decide a selection happened silently missed it.
        let mut stack = OverlayStack::new();
        let mut menu = fake_menu();
        menu.confirms_on = " ";
        menu.selected = Some(2);
        let binding = OverlayBinding::new(node(1), node(5));
        binding.open(&mut stack, &mut menu, rect(0.0, 0.0, 10.0, 10.0), vec![]);

        let outcome = binding.handle_key(&mut stack, &mut menu, Key::Char(' '));
        assert!(outcome.consumed);
        assert_eq!(
            menu.last_key.as_deref(),
            Some(" "),
            "the menu's own callback must still see the space"
        );
        assert!(!menu.is_open(), "the menu confirmed and closed on its own");
        assert_eq!(
            outcome.confirmed,
            Some(2),
            "the binding's own returned outcome must agree with the \
             menu's callback, not silently report no selection"
        );
        assert_eq!(outcome.refocus, Some(node(5)));
    }
}
