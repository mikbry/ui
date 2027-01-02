//! Input routing contract for embedding hosts (#176, parent tracker #173).
//!
//! An embedding host — a `wgpu`-based game or interactive engine drawing
//! mikui inside its own frame — owns the `winit` event loop. It forwards
//! every `WindowEvent` it receives into `InputRouter::route` and learns,
//! per event, whether mikui consumed it ([`mikui_core::input::Routed`]). The
//! host must not feed a consumed event to its own gameplay input (movement
//! keys, camera look, hotkeys, ...); an ignored event is the host's to do
//! with as it pleases.
//!
//! This is deliberately a *standalone* contract: it does not assume a host
//! example exists yet (#175, the host-owned GPU/frame embedding mode, is a
//! sibling in-flight issue). [`InputRouter`] exposes the seams dialog/text-field
//! components plug into — a modal stack for Escape/backdrop-click precedence
//! and the Tab focus trap, a text-focus slot for key-swallowing — as plain
//! methods a component implementation calls; [`crate::components::dialog`]
//! (#188) is the first caller of the modal-stack half of that contract. The
//! router works today against whatever `HitTestEntry`s the walker already
//! produces (buttons); it generalizes to any future interactive node without
//! a shape change.
//!
//! As of #271, the stack itself — push/pop/top, owned-set lookup, and the
//! Escape/backdrop-click dismissal verdicts — is
//! [`mikui_core::overlay::OverlayStack`], the same shared primitive a
//! non-modal overlay (a popover, a dropdown, a select, a combobox) stacks
//! on via [`InputRouter::push_overlay`]/[`InputRouter::pop_overlay`].
//! [`InputRouter::push_modal`]/[`InputRouter::pop_modal`] are now the
//! modal-flavored callers of that same pair ([`mikui_core::overlay::DismissOn::modal`]).
//! The Tab focus-trap cycling and the press-to-arm pointer gesture below
//! stay exactly where they were — they're `InputRouter`-specific mechanics
//! built on top of the stack, not part of the shared layering/dismissal
//! contract itself.
//!
//! ## Acceptance criteria → mechanism
//!
//! - **Clicking a HUD control never reaches the host's gameplay input** —
//!   `InputRouter::route` hit-tests `MouseInput` against the current
//!   frame's `HitTestEntry`s (exact, rounded-corner-aware —
//!   [`crate::types::rect_contains_rounded`]) and reports `Consumed` for any
//!   press or release that lands on one.
//! - **Dragging a slider never reaches the host's camera/look controls** —
//!   once a press arms a node, every `CursorMoved` and the eventual
//!   `MouseInput` release stay `Consumed` for the rest of the gesture, even
//!   after the cursor has left the control's rect (the standard
//!   press-to-arm drag contract, generalized from [`crate::pointer`]).
//! - **Escape gives active AppKit composition the first chance to cancel.**
//!   Otherwise, Escape closes the topmost open dialog and reports
//!   `Consumed` before falling through to pointer-cancel or text-blur.
//! - **A focused text field swallows WASD/arrow keys and other
//!   control-bound keys while composing** — while
//!   [`InputRouter::focus_text`] is active, ordinary keys are `Consumed`.
//!   The owned AppKit adapter leaves Command shortcuts to the host.
//! - **Backdrop click closes the topmost open dialog; a click on the
//!   dialog's own (otherwise inert) interior does not** (#188) —
//!   [`InputRouter::push_modal`] carries the dialog's panel rect and the
//!   explicit set of `NodeId`s it owns. A press that misses every *owned*
//!   `HitTestEntry` *and* lands outside the panel rect pops the topmost
//!   modal (backdrop dismiss); a press that misses every owned entry but
//!   still lands inside the rect is `Consumed` without popping anything,
//!   so blank dialog chrome swallows the click rather than leaking it to
//!   whatever the dialog is covering. Pointer targets are restricted to
//!   the topmost dialog's owned set *before* arming, so a lower (covered)
//!   dialog's control, or a host control the caller forgot to omit, can
//!   never fire even if its rect happens to overlap this dialog's panel.
//!   While any modal is open, every primary-button press is `Consumed` by
//!   one of these three outcomes.
//! - **Tab/Shift+Tab focus cannot leave the topmost open dialog** (#188) —
//!   while a modal is open, `route` derives that dialog's focusable set
//!   from the `HitTestEntry`s whose `NodeId` is in its *owned* set — never
//!   from geometry — and cycles [`InputRouter::trapped_focus_node`]
//!   forward (Tab) or backward (Shift+Tab) through exactly that set,
//!   wrapping at both ends. A **non-modal** overlay (#271 — a popover,
//!   dropdown, select, or combobox) does not trap this way: Tab past its
//!   last enabled control dismisses it instead, and whatever is newly
//!   topmost (a dialog it was stacked on, say) takes the very same Tab —
//!   see `InputRouter::decide_tab_press`'s own doc. With nothing open at
//!   all, Tab is untouched by this contract and falls through like any
//!   other key.
//! - **An open overlay's own nav keys never reach the host's gameplay
//!   input either** (#271) — `ArrowUp`/`ArrowDown`/`Enter`/`" "` driving a
//!   popover/dropdown/select/combobox's `MenuList` have no dedicated
//!   branch of their own, unlike Escape/Tab above, so `decide_key_press`
//!   reports every key `Consumed` while [`InputRouter::top_modal`] is
//!   `Some` — the keyboard equivalent of the pointer-side "every
//!   primary-button press is `Consumed` while any modal is open"
//!   invariant two bullets up.
//!
//! ## Backend-neutral core + per-host adapters (#385)
//!
//! `InputRouter::route` is the `winit`-shaped entry point embedding
//! hosts above used first; it is a thin adapter over the methods this
//! contract actually runs on — [`InputRouter::route_cursor_moved`],
//! [`InputRouter::route_cursor_left`], [`InputRouter::route_focus_lost`],
//! [`InputRouter::route_pointer_input`], [`InputRouter::route_modifiers_changed`],
//! [`InputRouter::route_keyboard`] — each typed in plain primitives
//! ([`f64`] coordinates, `bool`, [`RouterKey`]) rather than any
//! `winit::WindowEvent` shape, the same split [`crate::pointer::PointerState`]
//! already draws between `update_cursor` (winit) and `update_cursor_raw`
//! (neutral). That split is what lets this module compile — and this
//! struct's modal-stack/Tab-focus-trap/Escape contract apply unchanged —
//! on `wasm32`, where `winit` is not a dependency at all: a DOM host (e.g.
//! `mikui-web`'s webgpu `<canvas>` path, #277/#372) calls the neutral
//! methods directly, translating a `KeyboardEvent.code` into a
//! [`RouterKey`] with [`router_key_from_dom_code`] and a
//! `MouseEvent`/`PointerEvent.button` into the primary-button `bool`
//! [`route_pointer_input`](InputRouter::route_pointer_input) expects with
//! [`is_primary_pointer_button`] — mirroring `InputRouter::route`'s own
//! winit translation (`crate::pointer::left_button_state` +
//! `router_key_from_winit`) rather than re-deriving the modal/Tab-trap
//! logic itself the way the `<canvas>` path's own hand-rolled
//! `CanvasApp::apply_tab_press` does today for its no-modal case.

mod drawer;
mod generic_dialog;
#[cfg(native_shell)]
mod toast;
pub use generic_dialog::{WgpuDialogCloseRequest, WgpuDialogGeneration};

use std::collections::HashMap;

#[cfg(all(test, winit_shell, not(target_arch = "wasm32")))]
use crate::platform::MouseButton;
#[cfg(all(test, winit_shell, not(target_arch = "wasm32")))]
use crate::platform::PhysicalPosition;
#[cfg(winit_shell)]
use crate::platform::WindowEvent;
#[cfg(native_shell)]
use crate::platform::{DeviceEvent, DeviceId, ElementState};
#[cfg(native_shell)]
use crate::platform::{KeyCode, PhysicalKey};

use mikui_core::input::Routed;
use mikui_core::overlay::{DismissOn, OverlayEntry, OverlayStack};
use mikui_runtime::NodeId;

use self::drawer::DrawerDevice;
#[cfg(native_shell)]
use crate::pointer::left_button_state;
use crate::pointer::{hit_entry, ClickHit, PointerState};
use crate::types::Rect;
use crate::walker::HitTestEntry;

/// Adapter for an owned AppKit window and host event loop.
#[cfg(target_os = "macos")]
pub mod appkit;

/// Backend-neutral physical-key identity (#385): just enough for
/// [`InputRouter::route_keyboard`]'s own decisions — telling Escape and
/// Tab apart from everything else — plus a stable identity for
/// press/repeat/release correlation (`key_ownership`) for
/// every other key. `router_key_from_winit` builds this from a winit
/// `PhysicalKey`; [`router_key_from_dom_code`] builds it from a DOM
/// `KeyboardEvent.code` string. Deliberately not
/// [`mikui_core::input::Key`] — that type decodes a key's *text* content
/// (`Char`, `Enter`, `Backspace`, …) for text-editing callers; this
/// router never looks at a key's content, only whether it's Escape, Tab,
/// or "some other key", so reusing `Key` would carry variants this
/// contract has no use for.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum RouterKey {
    Escape,
    Tab,
    Other(String),
}

/// Window adapter half of [`RouterKey`] (#385): the same identity
/// `InputRouter::route` has always derived internally, now named so a
/// test (or another caller with window events) can build one directly.
/// A host on winit gets the key with
/// `mikui_native::winit_events::physical_key`.
/// `Other`'s payload is `physical_key`'s own `Debug` rendering — unique
/// per distinct physical key, which is all `key_ownership` needs; it is
/// not meant to be stable across versions.
#[cfg(native_shell)]
pub fn router_key_from_winit(physical_key: PhysicalKey) -> RouterKey {
    match physical_key {
        PhysicalKey::Code(KeyCode::Escape) => RouterKey::Escape,
        PhysicalKey::Code(KeyCode::Tab) => RouterKey::Tab,
        other => RouterKey::Other(format!("{other:?}")),
    }
}

/// DOM adapter half of [`RouterKey`] (#385). `code` is a DOM
/// `KeyboardEvent`'s `.code` — the UI Events spec's layout-independent
/// *physical* key identifier (`"Escape"`, `"Tab"`, `"KeyA"`, `"ArrowLeft"`,
/// …), not `.key` (the layout-resolved logical value
/// `crate::canvas`-style text-editing callers decode into
/// [`mikui_core::input::Key`] instead — see [`RouterKey`]'s own doc for
/// why the two must not be conflated). `.code` is the DOM equivalent of
/// winit's `PhysicalKey`: stable across a held key's repeats and its
/// eventual release, which is exactly the identity
/// [`InputRouter::route_keyboard`]'s press/repeat/release correlation
/// needs. A host calls this once per `keydown`/`keyup` and feeds the
/// result straight to [`InputRouter::route_keyboard`].
pub fn router_key_from_dom_code(code: &str) -> RouterKey {
    match code {
        "Escape" => RouterKey::Escape,
        "Tab" => RouterKey::Tab,
        other => RouterKey::Other(other.to_string()),
    }
}

/// DOM adapter equivalent of `crate::pointer::left_button_state` (#385):
/// whether a `MouseEvent`/`PointerEvent.button` value names the primary
/// (left) button, the only one [`InputRouter::route_pointer_input`]'s
/// contract covers today. `0` is the UI Events spec's primary-button
/// value on both event types. A host filters with this *before* calling
/// `route_pointer_input` — unlike the winit path, there is no single
/// adapter call that both filters and dispatches, since a DOM listener
/// typically already has the button value in hand without an
/// intermediate `Option` to match on.
pub fn is_primary_pointer_button(button: i16) -> bool {
    button == 0
}

/// `mikui-graphics`'s own [`Rect`] into [`mikui_core::overlay::OverlayStack`]'s
/// backend-neutral one — the same convert-at-the-call-site pattern
/// `mikui-layout::geometry` documents, since `mikui-core` must not depend on
/// a renderer crate.
pub(crate) fn to_core_rect(rect: Rect) -> mikui_core::geometry::Rect {
    mikui_core::geometry::Rect::new(
        mikui_core::geometry::Point::new(rect.origin.x, rect.origin.y),
        mikui_core::geometry::Size::new(rect.size.width, rect.size.height),
    )
}

pub(crate) fn from_core_rect(rect: mikui_core::geometry::Rect) -> Rect {
    Rect::new(
        crate::types::Point::new(rect.origin.x, rect.origin.y),
        crate::types::Size::new(rect.size.width, rect.size.height),
    )
}

fn to_core_point(point: crate::types::Point) -> mikui_core::geometry::Point {
    mikui_core::geometry::Point::new(point.x, point.y)
}

/// A router dismissal synchronized by an overlay binding. The outer Option
/// at call sites distinguishes no dismissal from a dismissal with no valid
/// focus-return target (`refocus: None`). Shared by native and WebGPU hosts.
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

/// Outcome of routing one window event through `InputRouter::route`.
#[derive(Debug, Clone, Copy, Default)]
pub struct RouteOutcome {
    /// Whether the host must suppress its own handling of this event.
    pub routed: Routed,
    /// Set when this event completed a press-release gesture that fired an
    /// action. Callers typically rebuild the scene and request a redraw
    /// when this is `Some`, mirroring `crate::app::WgpuApp`'s standalone
    /// `MouseInput` handling.
    pub click: Option<ClickHit>,
}

impl RouteOutcome {
    fn ignored() -> Self {
        Self {
            routed: Routed::Ignored,
            click: None,
        }
    }

    fn from_consumed(consumed: bool) -> Self {
        Self {
            routed: Routed::from_consumed(consumed),
            click: None,
        }
    }
}

/// Input routing state for one embedded mikui surface. Owns the pointer
/// press-to-arm state machine, the open-dialog stack, and the text-focus
/// slot — everything `InputRouter::route` needs to answer "did mikui want
/// this event?" without the host having to know mikui's internals.
#[derive(Debug, Default)]
pub struct InputRouter {
    pointer: PointerState,
    /// Open dialogs/sheets *and* any lighter-weight overlay (a popover, a
    /// dropdown, a select, a combobox) stacked on top of them, topmost
    /// last — [`mikui_core::overlay::OverlayStack`] (#271). Modal
    /// components (#188) call [`InputRouter::push_modal`]; a non-modal
    /// overlay calls [`InputRouter::push_overlay`] directly. Closing either
    /// (by any means — a button, a backdrop click, Escape, focus loss)
    /// calls [`InputRouter::pop_modal`]/[`InputRouter::pop_overlay`] (the
    /// same pop underneath both). Escape always targets
    /// [`InputRouter::top_modal`] first — "modal" here names the oldest
    /// caller, not a restriction: it's whichever entry is topmost,
    /// modal or not.
    modal_stack: OverlayStack,
    owned_modals: HashMap<NodeId, generic_dialog::OpenModal>,
    dialog_dismissed: Option<(NodeId, mikui_core::headless::DialogClosed)>,
    drawer_dismissed: Option<(NodeId, crate::drawer::WgpuDrawerDismissal)>,
    drawer_press: Option<drawer::DrawerPress>,
    /// Node currently claiming all keyboard input, e.g. a composing text
    /// field (#185). `Some` makes every non-Escape key event `Consumed`.
    text_focus: Option<NodeId>,
    #[cfg(target_os = "macos")]
    appkit_text_focus: Option<mikui_native::appkit::AppKitTextFocus>,
    /// Node the Tab focus-trap cycle currently sits on within the topmost
    /// open modal (#188). `None` means "nothing focused yet in this
    /// dialog" — the next Tab lands on the first focusable entry inside
    /// its panel rect, Shift+Tab on the last. Reset to `None` whenever the
    /// modal stack changes (push or pop) so a freshly (re)topmost dialog
    /// always starts its own cycle from scratch rather than resuming
    /// wherever a now-closed or now-covered dialog left off.
    trap_focus: Option<NodeId>,
    /// Whether Tab has already carried focus out past the topmost
    /// non-modal entry's own boundary (crossed past the first/last
    /// control, or found nothing focusable at all) since that entry last
    /// (re)gained focus. Distinct from `trap_focus == None`, which means
    /// "never entered yet" — without this, the very next Tab press reads
    /// that same `None` and re-enters from scratch (there being nothing
    /// else to tell "about to enter for the first time" apart from "just
    /// left, and the host's own native traversal should keep going"),
    /// ping-ponging in and out of an entry that never asked to trap
    /// anything. Only ever set for a non-modal entry — `decide_tab_press`
    /// only reaches the branches that set it when `!modal` — and reset
    /// everywhere `trap_focus` itself resets, so a fresh (re)topmost
    /// entry always starts assuming neither.
    ///
    /// Cached, not re-derived, so every read of it alone is a staleness
    /// risk once it's true: it was only ever a sound "nothing left to
    /// trap this key for" verdict because no modal existed anywhere in
    /// the stack *at the moment it was set* — and ordinarily nothing
    /// could change that without also resetting this flag (a push or
    /// pop always did, until round 5's `OverlayStack::push` dedup plus
    /// round 6's now-conditional reset in `push_overlay_entry` made a
    /// push to a *covered* node skip that reset). A push reusing a
    /// covered node's identity can turn it modal without this flag ever
    /// learning about it — see [`InputRouter::tab_boundary_already_crossed`],
    /// the one place this should be read through instead of directly
    /// (review, this round).
    boundary_crossed: bool,
    /// Latched from the most recent `WindowEvent::ModifiersChanged`.
    /// Decides Tab's direction: forward when `false`, backward
    /// (Shift+Tab) when `true`.
    shift_held: bool,
    /// Per-physical-key routing verdict, decided once on the initial
    /// (non-repeat) press and replayed verbatim for every OS key-repeat and
    /// for the matching release. Keyboard ownership (text focus, the modal
    /// stack) can change *during* a held key — e.g. a text field gains
    /// focus between a key's press and release — but the host already
    /// acted on the press's verdict, so the release must mirror it exactly
    /// rather than re-querying the now-different state (review P1#1,
    /// P1#2). Cleared on release; a key never seen pressed defaults to
    /// `Ignored` on an unmatched release.
    /// Keyed by [`RouterKey`] (#385), not a winit `PhysicalKey` directly,
    /// so this field — and the struct it's on — compile the same way on
    /// every target.
    key_ownership: HashMap<RouterKey, Routed>,
    /// Whether mikui currently owns the in-flight pointer gesture — true
    /// from the moment a press arms a control until the *physical* button
    /// goes up (`MouseInput::Released`) or window focus is lost. Tracked
    /// separately from [`PointerState::armed`], which Escape/`CursorLeft`
    /// clear to stop the click from firing: clearing `armed` must not also
    /// hand the rest of a still-physically-held gesture to the host
    /// (review P2#1). `CursorMoved`/`CursorLeft`/the eventual release all
    /// consult this flag instead of `armed()`.
    gesture_owned: bool,
    #[cfg(native_shell)]
    toast_press: Option<crate::toast::ToastPress>,
    /// The nodes popped by *internal* dismissals this event and not yet
    /// claimed, each paired with its own *final* focus destination —
    /// not necessarily the trigger it was popped with, see this type's
    /// own private `canonicalize_cascade_dismissal_triggers` method — for
    /// Escape, an outside press, or a non-modal entry's Tab boundary
    /// (#271's "focus returns to the trigger"). These paths only
    /// report a [`RouteOutcome`] to their caller, unlike
    /// [`InputRouter::pop_overlay_with_trigger`], which a caller already
    /// gets this from directly on an explicit pop — so `route` stashes it
    /// here instead, for [`InputRouter::take_dismissed`]/
    /// [`InputRouter::take_dismissed_for`] to retrieve right after.
    ///
    /// A queue, not one slot: a single Tab press can cascade through more
    /// than one empty non-modal entry (`decide_tab_press`'s doc), and each
    /// hop may belong to a *different*
    /// [`crate::components::OverlayBinding`] — one slot let whichever
    /// binding called `take_dismissed`/`sync_after_route` first drain an
    /// entry that was never its own, leaving the rightful binding's own
    /// call empty even though its entry really was dismissed. Pushed in
    /// pop order (oldest hop first); [`InputRouter::take_dismissed_for`]
    /// removes only the entry matching its node, leaving the rest queued
    /// for other bindings' own sync calls.
    ///
    /// Bounded the same way the old single slot was, just at event
    /// granularity instead of per-dismissal: every `InputRouter::route`
    /// call (and the `route_key`/`route_key_with_hits` test entry points,
    /// which bypass it) clears whatever the *previous* event's callers
    /// never claimed, so a skipped sync can't resurface a stale dismissal
    /// several events later. Re-pushing an entry under the same node
    /// (`push_overlay`/`push_overlay_with_trigger`, e.g. the same menu
    /// reopening) also drops any queued dismissal for that node — the new
    /// life was never actually dismissed.
    last_dismissed: Vec<(NodeId, Option<NodeId>)>,
}

impl InputRouter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Open a modal surface. Escape now targets this node before anything
    /// else observes the key. `panel_rect` is the dialog's own chrome rect
    /// (what [`crate::components::dialog`] painted it at) — `route` uses it
    /// to tell a backdrop click from a click on the dialog's interior.
    /// `owned` is the exact set of `NodeId`s this dialog's own interactive
    /// controls use — `route` restricts pointer arming and the Tab focus
    /// trap to this set (identity, not geometry), so a control that merely
    /// happens to render at a rect overlapping the panel — a lower,
    /// now-covered dialog's button, or a host control the caller forgot to
    /// omit — can never fire or be focused while this dialog is topmost
    /// (#188).
    pub fn push_modal(&mut self, node: NodeId, panel_rect: Rect, owned: Vec<NodeId>) {
        self.push_modal_with_trigger(node, panel_rect, owned, None);
    }

    /// Modal Dialog/Sheet entry with an optional focus-return identity. Uses
    /// the same replacement, ownership, dismissal and cleanup as `push_modal`.
    /// The caller validates that the returned trigger is still mounted/enabled
    /// before restoring host focus. `None` represents an absent trigger.
    pub fn push_modal_with_trigger(
        &mut self,
        node: NodeId,
        panel_rect: Rect,
        owned: Vec<NodeId>,
        trigger: Option<NodeId>,
    ) {
        self.push_overlay_entry(node, panel_rect, owned, DismissOn::modal(), true, trigger);
    }

    /// Open a non-modal overlay (a popover, a dropdown, a select, a
    /// combobox) — the generalized form of [`InputRouter::push_modal`]
    /// (#271): same stacking, same Escape/backdrop-click precedence, but
    /// `dismiss` controls which triggers actually apply (e.g. a popover
    /// also dismisses on focus loss, which a modal's own Tab focus trap
    /// never allows to happen — [`DismissOn::modal`] opts out of it). Tab
    /// does not trap inside a non-modal overlay the way it does inside a
    /// modal — see `InputRouter::decide_tab_press`'s doc.
    pub fn push_overlay(
        &mut self,
        node: NodeId,
        rect: Rect,
        owned: Vec<NodeId>,
        dismiss: DismissOn,
    ) {
        self.push_overlay_entry(node, rect, owned, dismiss, false, None);
    }

    /// Same as [`InputRouter::push_overlay`], but records `trigger` — the
    /// node focus should return to once this overlay closes (e.g. the
    /// button that opened it). [`InputRouter::pop_overlay_with_trigger`]
    /// is how a caller retrieves it on close — the cross-backend
    /// conformance fixture's "focus return to the trigger" requirement
    /// (#271).
    pub fn push_overlay_with_trigger(
        &mut self,
        node: NodeId,
        rect: Rect,
        owned: Vec<NodeId>,
        dismiss: DismissOn,
        trigger: NodeId,
    ) {
        self.push_overlay_entry(node, rect, owned, dismiss, false, Some(trigger));
    }

    fn push_overlay_entry(
        &mut self,
        node: NodeId,
        rect: Rect,
        owned: Vec<NodeId>,
        dismiss: DismissOn,
        modal: bool,
        trigger: Option<NodeId>,
    ) {
        if self.owned_modals.contains_key(&node) {
            return;
        }
        // A still-queued dismissal for this exact node, from some earlier
        // life of it, must not resurface once it's pushed again — the new
        // life was never actually dismissed (see `last_dismissed`'s doc).
        self.last_dismissed.retain(|(n, _)| *n != node);
        // Review, this round: captured *before* the push below, so it
        // reflects whether this exact node was already the one in
        // control of focus, not whatever it becomes once the push
        // below lands (always on top for a brand-new entry, by
        // construction, which would otherwise be indistinguishable
        // from a genuine refresh here).
        let was_already_topmost = self.modal_stack.top_node() == Some(node);
        let previously_top_owned_modal = self.top_owned_modal();
        let dropped = self.modal_stack.push(OverlayEntry {
            node,
            rect: to_core_rect(rect),
            owned,
            dismiss,
            modal,
            trigger,
        });
        if previously_top_owned_modal.is_some()
            && self.top_owned_modal() != previously_top_owned_modal
        {
            // Cancel the arm while retaining ownership of the matching release.
            self.pointer.cancel();
            self.cancel_drawer_drag();
        }
        #[cfg(native_shell)]
        self.cancel_toast_press();
        self.reconcile_overlay_push(node, was_already_topmost, &dropped);
    }

    fn reconcile_overlay_push(
        &mut self,
        node: NodeId,
        was_already_topmost: bool,
        dropped: &[NodeId],
    ) {
        // Review, this round: a push that replaces an existing entry
        // can shrink its own `owned` set — a dialog's own text field
        // removed on a refresh, say, while a popover opened from that
        // field is still open above it. `OverlayStack::push` already
        // clears any *other* entry's dangling `trigger` into a node
        // this dropped; the armed pointer and `text_focus` are this
        // router's own state with no core-side equivalent, so they're
        // checked here, unconditionally — same as
        // `remove_overlay_with_trigger`'s identical checks (review, two
        // rounds back) — since either can belong to a *covered* entry's
        // own control regardless of whether the entry doing the
        // dropping is topmost right now.
        if self
            .pointer
            .armed()
            .is_some_and(|armed| dropped.contains(&armed))
        {
            self.pointer.cancel();
        }
        if self
            .text_focus
            .is_some_and(|focus| dropped.contains(&focus))
        {
            self.blur_text();
        }
        // Review, this round: `OverlayStack::push` now replaces an
        // existing entry for the same node in place (round 5's dedup
        // fix) rather than always appending, so a push can land on a
        // node stacked *underneath* whatever is genuinely topmost right
        // now — refreshing a covered dialog's own rect/owned set, say,
        // while a popover opened from a control inside it is still open
        // above it. `trap_focus`/`boundary_crossed` track Tab-cycle
        // state for the topmost entry, not the one just pushed; reset
        // them unconditionally and a push to a covered entry wipes out
        // the active, topmost dialog's own mid-cycle focus for no
        // reason the pushed entry had anything to do with. Only reset
        // when this push actually lands on top — a brand new entry
        // (always topmost by construction) or a reopen of what was
        // already topmost — where the entry whose Tab cycle `trap_focus`
        // describes is the very one that just changed shape.
        //
        // Review, this round: even when it does land on top, resetting
        // unconditionally throws away a still-valid Tab position for no
        // reason — refreshing a dialog to add a third control used to
        // reset Tab back to its first control, even though the control
        // actually focused (the second one, say) is still right there
        // in the refreshed `owned` set. Reset only when the current
        // position doesn't survive the refresh (it was never set, or it
        // named a control the new `owned` set no longer has).
        //
        // Review, this round: that's still only correct for a *brand
        // new* arrival on top — a reopen after a pop, or a first-ever
        // push — which must always start its own Tab cycle fresh
        // regardless of what `trap_focus`/`boundary_crossed` happened
        // to hold from whatever this covers or replaces. Refreshing an
        // entry that was *already* topmost, with `trap_focus` already
        // `None` because Tab had already cycled all the way past it
        // (`boundary_crossed` already `true`, focus genuinely outside
        // it), used to still force `boundary_crossed` back to `false`
        // as part of the very same reset — recapturing the next
        // ordinary key and re-entering on the next Tab, even though
        // nothing about the entry's own Tab position actually changed.
        // Only force the full reset for that already-topmost case when
        // `trap_focus` itself held a real position that the refresh
        // just invalidated; leave an already-`None` `trap_focus` (and
        // whatever `boundary_crossed` legitimately is) alone otherwise.
        //
        // Review, this round: "still valid" has to mean the same thing
        // here as it does for Tab traversal itself — `top_owned()`
        // alone is too narrow once a persistent, non-modal entry sits
        // above a modal dialog: Tab delegates into the dialog
        // (`notify_focus_moved`'s `landed_inside` leg, same
        // `nearest_modal_owned`), so `trap_focus` can legitimately name
        // one of the *dialog's* own controls while this entry is
        // topmost. Refreshing this entry — its own rect or controls
        // changing, nothing to do with the dialog beneath it — used to
        // check only this entry's own `owned` set, see the dialog
        // control as "gone", and reset Tab even though the dialog
        // (and the position inside it) never changed at all.
        if was_already_topmost {
            if self.trap_focus.is_some()
                && !self.trap_focus.is_some_and(|focus| {
                    self.modal_stack.top_owned().contains(&focus)
                        || self.modal_stack.nearest_modal_owned().contains(&focus)
                })
            {
                self.trap_focus = None;
                self.boundary_crossed = false;
            }
        } else if self.modal_stack.top_node() == Some(node) {
            self.trap_focus = None;
            self.boundary_crossed = false;
        } else if self
            .trap_focus
            .is_some_and(|focus| dropped.contains(&focus))
        {
            // Adversarial self-review, this round: `trap_focus` can
            // delegate into a *covered* modal's own owned set
            // (`notify_focus_moved`'s `nearest_modal_owned` leg, and
            // `remove_overlay_with_trigger`'s matching fix above) just
            // as easily as it can belong to whatever's genuinely
            // topmost. A re-push that shrinks a covered entry's own
            // `owned` set — dropping the exact control `trap_focus`
            // delegates into — is just as able to leave it dangling as
            // removing that entry outright.
            self.trap_focus = None;
            self.boundary_crossed = false;
        }
    }

    /// Update the topmost open modal's own `panel_rect` in place — e.g. a
    /// host recentering its dialog after the canvas it's hosted on
    /// resizes (review round 5, #385). A no-op when no modal is open.
    /// Unlike popping and re-pushing (what a reopen does), this never
    /// resets `trap_focus` or cancels an in-progress press: only the
    /// dialog's on-screen chrome moved, nothing about which control is
    /// Tab-focused or armed changed.
    pub fn update_top_modal_panel_rect(&mut self, panel_rect: Rect) {
        // Retained Drawers refresh through their viewport-based lifecycle.
        if self.top_drawer().is_none() {
            self.modal_stack.set_top_rect(to_core_rect(panel_rect));
        }
    }

    /// Close a modal surface explicitly (a button inside it, a backdrop
    /// click — anything other than the Escape path, which pops internally).
    /// Pops whichever modal is topmost; callers close modals in
    /// last-opened-first-closed order. An alias of
    /// [`InputRouter::pop_overlay`] kept for callers that only ever push
    /// modals.
    ///
    /// If a press is currently armed against one of *this* dialog's own
    /// controls, that arm is cancelled here (review round 4, #188): Escape
    /// can dismiss a dialog mid-press (press the button, then hit Escape
    /// before releasing), and without this the matching release could
    /// still fire the now-dismissed button's click — `scope_to_topmost_modal`
    /// alone isn't enough to catch this, because by release time the
    /// *entry itself* is simply gone from `self.modal_stack`, not merely
    /// excluded from the current topmost dialog's owned set. Cancelling
    /// clears `armed` only, the same as every other cancel path in this
    /// router (Escape, `CursorLeft`, focus loss) — `gesture_owned` is left
    /// untouched, so the eventual release still reports `Consumed`.
    pub fn pop_modal(&mut self) -> Option<NodeId> {
        self.pop_overlay()
    }

    /// Close whichever overlay (modal or not) is topmost. See
    /// [`InputRouter::pop_modal`]'s doc for the armed-press cancellation
    /// this also performs.
    pub fn pop_overlay(&mut self) -> Option<NodeId> {
        self.pop_overlay_with_trigger().map(|(node, _trigger)| node)
    }

    /// Same as [`InputRouter::pop_overlay`], but also returns the node
    /// focus should return to (the popped entry's
    /// [`mikui_core::overlay::OverlayEntry::trigger`]) — e.g. the button
    /// that opened it. `None` in the second slot when the caller never
    /// tracked one ([`InputRouter::push_modal`]/[`InputRouter::push_overlay`]
    /// don't; [`InputRouter::push_overlay_with_trigger`] does).
    pub fn pop_overlay_with_trigger(&mut self) -> Option<(NodeId, Option<NodeId>)> {
        if self.top_owned_modal().is_some() {
            return None;
        }
        let popped = self.modal_stack.pop()?;
        self.reconcile_overlay_removal(true, &popped.owned, popped.trigger);
        Some((popped.node, popped.trigger))
    }

    /// Removes the overlay entry identified by `node`, wherever it sits
    /// in the stack — not only when it's topmost, unlike
    /// [`InputRouter::pop_overlay_with_trigger`]. Returns its own
    /// recorded trigger (`None` if it never tracked one, e.g. a modal).
    /// `None` overall when no entry with this identity is on the stack.
    ///
    /// Review, this round: a caller closing its own headless overlay
    /// state programmatically (`confirm()`/`close()`, not a router-
    /// decided dismissal) needs to remove *that* entry specifically,
    /// even when something else — a different overlay opened on top of
    /// it — is the one that's actually topmost right now. Only touches
    /// `trap_focus`/`boundary_crossed` the same way
    /// `pop_overlay_with_trigger` does when the removed entry was
    /// actually topmost: removing a *covered* entry must not disturb
    /// whatever Tab-cycle state belongs to the genuinely topmost one —
    /// the caller's own menu closing underneath a still-open one must
    /// not reset that one's Tab position.
    ///
    /// The armed pointer and `text_focus` are checked unconditionally,
    /// though (review, this round): either can still belong to a now-
    /// *covered* entry's own control — whichever was topmost when the
    /// press/focus happened, before something else was pushed on top of
    /// it — not only to whatever's topmost right now. Gating those the
    /// same way `trap_focus` is above left a text field removed along
    /// with its own (covered) entry still claiming every key, since
    /// neither its own removal (not topmost, so skipped) nor whatever
    /// was covering it closing later (checks only *its own* `owned` set)
    /// ever noticed the claim belonged to a container that was already
    /// gone.
    ///
    /// `trap_focus` gets a second check too (review, this round): a
    /// `DismissOn::none()` overlay sitting on top of a modal delegates
    /// Tab into that modal regardless (`notify_focus_moved`'s
    /// `nearest_modal_owned` leg) — `trap_focus` can reference the
    /// covered modal's own control even though the modal isn't topmost.
    /// Removing that modal while the opted-out overlay stays on top
    /// (`was_top` false) used to leave `trap_focus` pointing at a
    /// control that no longer exists anywhere in the stack.
    pub fn remove_overlay_with_trigger(&mut self, node: NodeId) -> Option<Option<NodeId>> {
        if self.owned_modals.contains_key(&node) {
            return None;
        }
        let was_top = self.modal_stack.top_node() == Some(node);
        let removed = self.modal_stack.remove(node)?;
        let refocus = removed.trigger.filter(|_| was_top);
        self.reconcile_overlay_removal(was_top, &removed.owned, refocus);
        Some(refocus)
    }

    fn reconcile_overlay_removal(
        &mut self,
        was_top: bool,
        owned: &[NodeId],
        refocus: Option<NodeId>,
    ) {
        if was_top {
            self.trap_focus =
                refocus.filter(|trigger| self.modal_stack.top_owned().contains(trigger));
            self.boundary_crossed = false;
        } else if self.trap_focus.is_some_and(|focus| owned.contains(&focus)) {
            self.trap_focus = None;
            self.boundary_crossed = false;
        }
        if self
            .pointer
            .armed()
            .is_some_and(|armed| owned.contains(&armed))
        {
            self.pointer.cancel();
        }
        if self.text_focus.is_some_and(|focus| owned.contains(&focus)) {
            self.blur_text();
        }
    }

    fn clear_dismissed(&mut self) {
        self.last_dismissed.clear();
        self.dialog_dismissed = None;
        self.drawer_dismissed = None;
    }

    /// Pops the topmost overlay the same way [`InputRouter::pop_overlay`]
    /// does, but also queues the result onto `last_dismissed` for
    /// [`InputRouter::take_dismissed`]/[`InputRouter::take_dismissed_for`]
    /// — every *internal* dismissal path (`decide_escape_press`,
    /// `decide_tab_press`, the outside-press leg of `route_mouse_input`)
    /// goes through this instead of calling `pop_overlay` directly, since
    /// their own return value is a `RouteOutcome`/`bool`/`Option<bool>`
    /// with nowhere to carry the trigger through to the host.
    fn dismiss_top(&mut self) -> Option<NodeId> {
        let popped = self.pop_overlay_with_trigger();
        if let Some(entry) = popped {
            self.last_dismissed.push(entry);
        }
        popped.map(|(node, _trigger)| node)
    }

    /// Call once a cascade of `dismiss_top()` calls (`decide_tab_press`'s
    /// own loop, or `route_focus_lost`'s) has run its course within a
    /// single event — every exit path, not only the one where the whole
    /// stack ends up empty (see below for why). Each entry this cascade
    /// just queued onto `last_dismissed` still carries *its own* trigger
    /// — but an inner entry's trigger can itself be a control that only
    /// existed inside an *outer* entry dismissed in the very same cascade
    /// (a submenu opened from a menu item, when the whole menu chain
    /// closes on one Tab press). That inner trigger is gone along with
    /// its own container, so whichever
    /// [`crate::components::OverlayBinding`]'s `sync_after_route` call
    /// happens to claim it would tell its own host to refocus a vanished
    /// control — and *which* binding's call "wins" as the host's final
    /// focus state would depend on binding sync order, not on anything
    /// the router itself decided.
    ///
    /// Review, this round: a Tab press can also dismiss an entry *and*,
    /// in that very same `decide_tab_press` call, go on to land the
    /// trap on a real focusable control further along (a dialog's own
    /// control B, once the popover opened from its control A is
    /// dismissed and that same press keeps cycling the now-topmost
    /// dialog forward) — `trapped_focus_node()` already reports B by
    /// the time this runs. That later landing is the cascade's actual,
    /// completed destination for this event, not any one entry's own
    /// naive trigger (A) captured at the moment it was popped — so
    /// `trapped_focus_node()` wins whenever it's `Some(_)`, same as
    /// every dismissed entry's own trigger otherwise converging on the
    /// *last*-dismissed (outermost) one: its trigger lives either on
    /// the page or inside whatever survived underneath, never inside
    /// anything this same cascade also closed, so it's the one answer
    /// every closed entry can safely agree on absent a later landing.
    /// Every entry dismissed this event is overwritten to that single
    /// destination, so `take_dismissed`/`take_dismissed_for`/
    /// `sync_after_route` all agree regardless of which one a caller
    /// happens to call, or in what order. A no-op only when there's a
    /// single dismissal *and* nothing landed afterward (the "last"
    /// entry is its own only entry, and `trapped_focus_node()` is
    /// `None`) — not a safe assumption to make from "only one entry was
    /// dismissed" alone, since that later landing can happen on a
    /// single-entry dismissal too.
    ///
    /// Unconditional, including when the cascade stopped partway with
    /// something now focusable underneath: a dialog with nothing *yet*
    /// hit-testably focusable can still end that call with the trap
    /// reset to `None` (the `focusable.is_empty()` branch above),
    /// leaving the stack non-empty but every dismissed entry's own
    /// trigger just as order-dependent as the empties-the-stack case —
    /// "the stack is non-empty" is *not* a safe stand-in for "nothing
    /// here needs resolving".
    fn canonicalize_cascade_dismissal_triggers(&mut self) {
        if let Some(&(_, last_trigger)) = self.last_dismissed.last() {
            let final_trigger = self.trap_focus.or(last_trigger);
            for (_, trigger) in &mut self.last_dismissed {
                *trigger = final_trigger;
            }
        }
    }

    /// Takes (clearing) the node and its *final* focus destination from
    /// the oldest not-yet-claimed internal dismissal — see
    /// `last_dismissed`'s doc. `None` when nothing was dismissed since
    /// the last call. A host claims queued dismissals after routing each
    /// accepted event and before routing the next one. This includes
    /// ignored events such as a Tab that closes a popover and leaves
    /// native traversal active. The recorded destination can guide focus
    /// restoration. "Final" because it's already been
    /// rewritten, by this type's own private
    /// `canonicalize_cascade_dismissal_triggers` method,
    /// away from whatever this one entry's own trigger happened to be
    /// before it was dismissed — to wherever a Tab cascade actually,
    /// completed landed (if it landed anywhere: `None` there too, same
    /// as the entry never having tracked a trigger in the first place
    /// — [`InputRouter::push_overlay_with_trigger`] is the only way to
    /// set one — now means "dismissed, but nothing valid to refocus",
    /// not "ask `trapped_focus_node()` instead", so every caller of
    /// this reads the same considered answer. A single Tab press can
    /// queue more than one dismissal (a cascade through empty non-modal
    /// entries); this drains them oldest-first, one call at a time — a
    /// caller juggling several overlay nodes by identity wants
    /// [`InputRouter::take_dismissed_for`] instead, so draining one
    /// binding's entry doesn't also consume another's.
    pub fn take_dismissed(&mut self) -> Option<(NodeId, Option<NodeId>)> {
        if self.last_dismissed.is_empty() {
            None
        } else {
            Some(self.last_dismissed.remove(0))
        }
    }

    /// Same as [`InputRouter::take_dismissed`], but claims only the queued
    /// dismissal belonging to `node`, leaving any other node's own queued
    /// dismissal untouched — the fix for two stacked
    /// [`crate::components::OverlayBinding`]s each syncing against the
    /// same router after one event dismissed both: each binding claims
    /// only its own entry, in whichever order they happen to sync in.
    /// `None` when `node` has nothing queued (nothing was dismissed, it
    /// already claimed it, or it was never this node's turn).
    pub fn take_dismissed_for(&mut self, node: NodeId) -> Option<Option<NodeId>> {
        let index = self.last_dismissed.iter().position(|(n, _)| *n == node)?;
        Some(self.last_dismissed.remove(index).1)
    }

    pub fn top_modal(&self) -> Option<NodeId> {
        self.modal_stack.top_node()
    }

    /// Panel rect of the topmost open modal/overlay, if any.
    fn top_modal_panel_rect(&self) -> Option<Rect> {
        self.modal_stack.top_rect().map(from_core_rect)
    }

    /// `NodeId`s the topmost open modal/overlay explicitly owns (empty
    /// slice if none is open, or if it declared no controls).
    fn top_modal_owned(&self) -> &[NodeId] {
        self.modal_stack.top_owned()
    }

    /// Whether focus moving to `node` (`None` = focus left every known
    /// control) should dismiss the topmost overlay — the focus-loss leg of
    /// the shared dismissal contract (#271). A modal never dismisses this
    /// way ([`DismissOn::modal`]); a popover-style overlay does. Pops and
    /// returns the dismissed entry's node when it applies, same convention
    /// as [`InputRouter::pop_modal`] — except this cascades (review, this
    /// round): a *newly-exposed* entry whose own focus-loss policy is
    /// *also* satisfied by this same `node` is popped too, and so on,
    /// rather than leaving it open just because only the originally
    /// topmost one was ever checked. Returns the outermost (last) entry
    /// this call dismissed, not the first — the one whose own survival or
    /// removal is this call's actual, final outcome.
    ///
    /// When it doesn't dismiss, and the topmost entry is non-modal and
    /// opted out of this trigger altogether ([`DismissOn::none`]), this
    /// also syncs `trap_focus`/`boundary_crossed` to match: `node`
    /// landing on one of that entry's own controls, or the nearest
    /// modal's beneath it, re-enables its Tab cycle from exactly there;
    /// landing outside both, with no modal anywhere, is read the same
    /// way `decide_tab_press` falling all the way through on its own
    /// already is. Neither `decide_tab_press`'s own `boundary_crossed`
    /// gate nor `decide_key_press`'s blanket "an open overlay claims
    /// every other key" check (both driven only by Tab presses) would
    /// otherwise ever learn that a *non*-Tab focus change — a pointer
    /// click, most commonly — moved focus into or out of this entry;
    /// without this, once Tab had carried focus all the way out once,
    /// clicking directly back onto one of this entry's own controls
    /// could never be recognized as having done so (review P2, this
    /// round: "checking whether focus can re-enter the overlay
    /// afterward").
    pub fn notify_focus_moved(&mut self, node: Option<NodeId>) -> Option<NodeId> {
        if self.modal_stack.focus_loss_dismisses(node) {
            // Review (#271, this round): a single `dismiss_top()` only
            // ever closed the (previously) topmost entry. A *nested*
            // popover stack — a submenu opened from a menu item, both
            // `DismissOn::popover()`, no modal anywhere — can have the
            // newly-exposed parent's own focus-loss policy *also* want
            // to dismiss against this very same `node`, the same way
            // `decide_tab_press`'s own loop already cascades through
            // several non-modal entries on one Tab press. Without this,
            // dismissing only the child left the parent open and set
            // `boundary_crossed` on it anyway (right below) — and
            // `decide_tab_press`'s very next call returns early on that
            // flag (`tab_boundary_already_crossed`'s own gate) before
            // ever re-checking the parent's own policy, so it could
            // never be dismissed by Tab either. Keep dismissing while
            // the (possibly new) top still wants to, given the exact
            // same destination, instead of settling for "nothing claims
            // `node`" after only the first.
            let mut dismissed = None;
            while self.modal_stack.focus_loss_dismisses(node) {
                dismissed = self.dismiss_top();
            }
            // Review, this round: `dismiss_top` -> `pop_overlay_with_trigger`
            // always restores the dismissed entry's own *trigger* onto
            // `trap_focus` — the generically correct answer for Escape or
            // an outside press, where nothing else says where focus
            // actually is. A focus-loss dismissal already knows exactly
            // where focus went — `node`, the very reason this dismissed
            // in the first place — and when that lands on one of the
            // now-topmost (surviving) entry's own controls, that is the
            // real destination, not wherever the dismissed entry's own
            // trigger happened to be. Without this, reporting focus on
            // dialog button B dismisses a popover opened from button A,
            // restores A as the Tab position, and the very next Tab
            // revisits B — focus the host already told this router about.
            //
            // Adversarial self-review, a later round: `top_owned()`
            // alone is the same too-narrow scope `push_overlay_entry`'s
            // own refresh check had — the surviving top entry can be a
            // persistent, non-modal one with Tab delegated into a
            // modal beneath it (`nearest_modal_owned()`), so `node`
            // landing on *that* modal's own control is just as real a
            // destination as one the surviving top entry owns outright.
            //
            // Review, a later round: this only ever had a branch for
            // landing *inside* the surviving entry's scope — unlike
            // the identical `landed_inside` check below, it never had
            // an `else` for genuinely landing outside it. A persistent
            // (`DismissOn::none()`) overlay surviving a popover's
            // dismissal, with focus actually moving to a plain page
            // control neither it nor any modal owns, left
            // `boundary_crossed` exactly as it was — still `false` if
            // nothing had crossed it yet — so `decide_key_press`'s "an
            // open overlay claims every other key" gate kept consuming
            // keystrokes meant for that page control. Mirror the same
            // "nothing left to trap it" fallback: no modal anywhere
            // means the overlay has nothing left to claim this
            // destination *for*, the same as Tab falling all the way
            // through on its own.
            if node.is_some_and(|n| {
                self.modal_stack.top_owned().contains(&n)
                    || self.modal_stack.nearest_modal_owned().contains(&n)
            }) {
                self.trap_focus = node;
                self.boundary_crossed = false;
            } else if !self.modal_stack.has_modal() {
                self.trap_focus = None;
                self.boundary_crossed = true;
            }
            // Review, this round: `trap_focus` above only updates when a
            // *surviving* entry owns `node` — right for `trap_focus`
            // itself, which exists purely to track Tab's position
            // inside whatever's still open, but wrong for the queued
            // `last_dismissed` entry a bound `OverlayBinding::
            // sync_after_route` reads. `node` is the host's own report
            // of where focus genuinely is right now, independent of
            // whether anything still open happens to own it — a plain
            // page-level control, or the stack now empty outright, are
            // both exactly as trustworthy as a control a surviving
            // dialog owns. Queue it directly whenever it's `Some`,
            // instead of letting `canonicalize_cascade_dismissal_
            // triggers`'s own `trap_focus`-or-nothing fallback resurrect
            // the dismissed entry's stale trigger just because nothing
            // left open happens to claim `node`. Only fall back to that
            // existing mechanism for `None` (`route_focus_lost`'s own
            // loop, with no independent destination to prefer).
            //
            // Review, this round: trusting `node` outright breaks the
            // moment a *modal* survives this dismissal — closing a
            // popover opened from a dialog button while reporting focus
            // on some plain page control outside the dialog must not
            // send a bound host's refocus there: the dialog still traps
            // focus, and that page control is outside its scope
            // entirely. Trust `node` as-is only when nothing modal is
            // left to constrain it, or when it's inside whatever is
            // (the same scope `notify_focus_moved`'s own non-dismissal
            // branch below already checks); otherwise fall back to the
            // existing trigger-chain mechanism, same as the `None` case,
            // so the destination it queues stays inside the surviving
            // modal's own focus scope.
            let in_scope = node.is_some_and(|n| {
                !self.modal_stack.has_modal()
                    || self.modal_stack.top_owned().contains(&n)
                    || self.modal_stack.nearest_modal_owned().contains(&n)
            });
            if let Some(n) = node.filter(|_| in_scope) {
                for (_, trigger) in &mut self.last_dismissed {
                    *trigger = Some(n);
                }
            } else {
                self.canonicalize_cascade_dismissal_triggers();
            }
            return dismissed;
        }
        let top = self.modal_stack.top()?;
        if top.modal {
            // A modal never dismisses on focus loss ([`DismissOn::modal`],
            // checked above), but a non-Tab focus change landing on one
            // of its own controls — a pointer click moving focus from A
            // to B inside the same dialog, say — must still update
            // `trap_focus` to match (review, this round): otherwise the
            // next Tab press resumes from wherever Tab itself last left
            // it (A), re-visiting a control focus has already moved past
            // rather than advancing from where it visibly is now (B).
            // Unlike the non-modal branch below, there's no "fell out
            // entirely" case to handle here — a modal's own `owned` set
            // is already the only one that can matter while it's
            // topmost, and leaving it doesn't change that.
            if node.is_some_and(|n| top.owned.contains(&n)) {
                self.trap_focus = node;
                self.boundary_crossed = false;
            }
            return None;
        }
        let landed_inside = node.is_some_and(|n| {
            top.owned.contains(&n) || self.modal_stack.nearest_modal_owned().contains(&n)
        });
        if landed_inside {
            self.trap_focus = node;
            self.boundary_crossed = false;
        } else if !self.modal_stack.has_modal() {
            self.trap_focus = None;
            self.boundary_crossed = true;
        }
        None
    }

    /// The subset of `hit_entries` pointer arming/release may ever match
    /// right now: `None` when no modal is open (callers hit-test
    /// `hit_entries` unscoped), `Some(_)` — filtered to the *topmost*
    /// modal's `owned` set — when one is.
    ///
    /// Callers must call this fresh at both press *and* release (review
    /// round 3, #188): a modal transition between the two — a new dialog
    /// opening on top of the one a press armed against — changes which
    /// set is current, and a press's armed node must stop being
    /// reachable the instant it's no longer owned by whatever is topmost
    /// *now*. Re-deriving from current state here is deliberately the
    /// opposite of the key-ownership lock-in contract elsewhere in this
    /// router (`key_ownership`, `gesture_owned`): those lock in a verdict
    /// at press time because the *host* already acted on it before the
    /// matching release arrives. A pointer click fires nothing until
    /// release, so there is no stale host action to stay consistent
    /// with — only a stale target to refuse.
    fn scope_to_topmost_modal(&self, hit_entries: &[HitTestEntry]) -> Option<Vec<HitTestEntry>> {
        self.top_modal_panel_rect()?;
        let owned = self.top_modal_owned();
        Some(
            hit_entries
                .iter()
                .filter(|entry| owned.contains(&entry.node))
                .cloned()
                .collect(),
        )
    }

    /// Node the Tab focus trap currently sits on inside the topmost open
    /// modal. Exposed so a host can paint a focus ring around it; `None`
    /// both when no modal is open and when one is open but Tab hasn't been
    /// pressed yet.
    pub fn trapped_focus_node(&self) -> Option<NodeId> {
        self.trap_focus
    }

    /// Claim all keyboard input for `node` (e.g. a text field gaining
    /// focus and entering composition).
    pub fn focus_text(&mut self, node: NodeId) {
        self.set_text_focus(Some(node));
    }

    /// Release the keyboard-input claim. Call on blur (Tab away, click
    /// elsewhere, programmatic blur).
    pub fn blur_text(&mut self) {
        self.set_text_focus(None);
    }

    fn set_text_focus(&mut self, node: Option<NodeId>) {
        if self.text_focus != node {
            #[cfg(target_os = "macos")]
            {
                self.appkit_text_focus = None;
            }
            self.text_focus = node;
        }
    }

    pub fn is_text_focused(&self) -> bool {
        self.text_focus.is_some()
    }

    pub fn focused_text_node(&self) -> Option<NodeId> {
        self.text_focus
    }

    /// Currently pointer-armed node, if a press-to-arm gesture is in
    /// progress. Exposed for diagnostics/tests.
    pub fn armed(&self) -> Option<NodeId> {
        self.pointer.armed()
    }

    /// Whether the current pointer gesture (if any) is this router's to
    /// consume — see `gesture_owned`'s own field doc. Exposed for
    /// diagnostics/tests (#385 review round 3): a host recovering from a
    /// release it never saw (e.g. one that landed outside its own canvas
    /// with no pointer capture set) needs to tell a *genuinely* latched
    /// gesture apart from a stuck one before deciding to settle it.
    pub fn gesture_owned(&self) -> bool {
        self.gesture_owned
    }

    /// Node currently under the latched cursor, independent of the
    /// press-to-arm gesture ([`InputRouter::armed`]) and of keyboard focus
    /// ([`InputRouter::focused_text_node`]). A tooltip anchor (#192) reads
    /// this — and its own focus state — to decide whether it should be
    /// visible; see [`crate::tooltip::TooltipState`]. Returns `None` once
    /// a `CursorLeft` event has been routed through `InputRouter::route`
    /// (`PointerState::on_cursor_left`'s `cursor_present` flag), even
    /// though gesture-ownership math elsewhere keeps using the stale
    /// latched position (review P2#1) — the two concerns are deliberately
    /// decoupled.
    ///
    /// A read-only query: it never mutates the router, so embedding hosts
    /// can call it from anywhere in their frame (not only from `route`)
    /// without affecting the press-to-arm or text-focus contracts.
    pub fn hovered_node(&self, hit_entries: &[HitTestEntry], scale_factor: f64) -> Option<NodeId> {
        self.pointer.hovered(hit_entries, scale_factor)
    }

    #[cfg(winit_shell)]
    /// Route one window event against the current frame's
    /// `hit_entries`. `scale_factor` converts a `MouseInput`'s latched
    /// physical cursor position to the logical coordinates `hit_entries`
    /// are expressed in (same contract as [`crate::pointer::PointerState`]).
    ///
    /// If the host applies a UI-scale setting on top of its own window's
    /// OS scale factor (#179 — see `WgpuApp::ui_scale` for the winit-owned
    /// equivalent), pass the **combined** `os_scale_factor * ui_scale`
    /// here, not the bare OS value: `hit_entries`' rects are laid out
    /// against a viewport already divided by that same combined factor, so
    /// passing anything else drifts hit-testing out of sync with what's on
    /// screen the moment `ui_scale != 1.0`.
    ///
    /// The event is the neutral one of `mikui_core::platform::window_event`;
    /// a host on winit converts its own with
    /// `mikui_native::winit_events::window_event`.
    ///
    /// This adapter shares pointer, focus and keyboard handling with
    /// the backend-neutral `route_*` methods (#385). A Drawer grip started
    /// here also tracks the initiating device.
    /// Forward device events through [Self::route_device_event] to handle
    /// removal of a device holding a Drawer grip.
    #[cfg(native_shell)]
    pub fn route(
        &mut self,
        event: &WindowEvent,
        hit_entries: &[HitTestEntry],
        scale_factor: f64,
    ) -> RouteOutcome {
        // Whatever the *previous* event's dismissals a caller never
        // claimed are gone now — see `last_dismissed`'s doc on why this
        // event-granularity bound replaces the old single-slot one.
        self.clear_dismissed();
        self.observe_drawer_scale(scale_factor);
        match event {
            WindowEvent::CursorMoved {
                device_id,
                position,
            } => {
                self.route_cursor_moved_for(position.x, position.y, DrawerDevice::Winit(*device_id))
            }
            WindowEvent::CursorLeft { device_id } => {
                if self.drawer_held_by_other_device(DrawerDevice::Winit(*device_id)) {
                    RouteOutcome::from_consumed(self.gesture_owned)
                } else {
                    self.route_cursor_left()
                }
            }
            WindowEvent::Focused(false) => self.route_focus_lost(),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                if self.top_drawer().is_some() {
                    self.cancel_drawer_drag();
                    self.pointer.on_cursor_left();
                }
                RouteOutcome::ignored()
            }
            WindowEvent::MouseInput {
                device_id,
                state,
                button,
            } => {
                match left_button_state(*button, *state) {
                    // Non-primary buttons are not part of this contract
                    // yet; let the host see them.
                    None => RouteOutcome::ignored(),
                    Some(state) => self.route_pointer_input_for(
                        state == ElementState::Pressed,
                        hit_entries,
                        scale_factor,
                        DrawerDevice::Winit(*device_id),
                    ),
                }
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                self.route_modifiers_changed(modifiers.state().shift_key())
            }
            WindowEvent::KeyboardInput { event, .. } => {
                self.route_key_with_hits(event.physical_key, event.state, event.repeat, hit_entries)
            }
            _ => RouteOutcome::ignored(),
        }
    }

    /// Forward device events to end a Drawer grip if its device is removed.
    /// Both are the neutral ones of `mikui_core::platform::window_event`; a
    /// host on winit converts its own with `device_id` and `device_event` of
    /// `mikui_native::winit_events`.
    /// Returns whether a held grip was cleared, so the host can repaint.
    #[cfg(native_shell)]
    pub fn route_device_event(&mut self, device_id: DeviceId, event: &DeviceEvent) -> bool {
        if matches!(event, DeviceEvent::Removed)
            && self
                .drawer_press
                .as_ref()
                .is_some_and(|press| press.device == DrawerDevice::Winit(device_id))
        {
            self.drawer_press = None;
            self.gesture_owned = false;
            self.pointer.on_cursor_left();
            return true;
        }
        false
    }

    fn drawer_held_by_other_device(&self, device: DrawerDevice) -> bool {
        self.drawer_press
            .as_ref()
            .is_some_and(|press| !press.device.matches(device))
    }

    /// Backend-neutral half of `WindowEvent::CursorMoved` (#385): `x`/`y`
    /// are the same latched *physical*-pixel cursor position
    /// [`crate::pointer::PointerState::update_cursor_raw`] already takes —
    /// a DOM host passes whatever it derives a `PointerEvent`/`MouseEvent`
    /// position into there.
    pub fn route_cursor_moved(&mut self, x: f64, y: f64) -> RouteOutcome {
        self.route_cursor_moved_for(x, y, DrawerDevice::Neutral)
    }

    fn route_cursor_moved_for(&mut self, x: f64, y: f64, device: DrawerDevice) -> RouteOutcome {
        // Same event-granularity staleness bound as `route_pointer_input`'s
        // own clear (review, this round): a host that skips claiming an
        // Escape/outside-press/Tab dismissal from an earlier event must
        // not have its *next* unrelated cursor move hand that stale
        // `last_dismissed` entry back on the next `sync_after_route` —
        // `route`'s own clear only covers callers going through it; a
        // `wasm32` DOM host, or any direct caller of this backend-neutral
        // method, bypasses that.
        self.clear_dismissed();
        self.pointer.update_cursor_raw(x, y);
        if !self.drawer_held_by_other_device(device) {
            self.sample_drawer_drag();
        }
        // The gesture-ownership flag (not `pointer.armed()`) decides this:
        // Escape/`CursorLeft` clear `armed` to stop the click from firing
        // but deliberately leave `gesture_owned` set, since the physical
        // button may still be held (review P2#1).
        RouteOutcome::from_consumed(self.gesture_owned)
    }

    #[cfg(native_shell)]
    fn cancel_toast_press(&mut self) -> bool {
        self.toast_press.take().is_some()
    }

    pub fn route_cursor_left(&mut self) -> RouteOutcome {
        self.cancel_drawer_drag();
        #[cfg(native_shell)]
        self.cancel_toast_press();
        // Same event-granularity staleness bound as `route_cursor_moved`'s
        // own clear, just above (review, this round).
        self.clear_dismissed();
        let consumed = self.gesture_owned;
        // Clears `armed` so a later release can't fire the click, and
        // marks the cursor absent so a hover query (#192) stops
        // reporting a stale hover — but `gesture_owned` is left
        // untouched — the mouse button may still be physically down, and
        // the eventual release is still mikui's to consume (review P2#1).
        self.pointer.on_cursor_left();
        RouteOutcome::from_consumed(consumed)
    }

    /// The window/document lost focus while a press may still be armed
    /// (e.g. the user alt-tabs away without releasing the mouse button).
    /// There is no guarantee the eventual physical release will even
    /// reach this host, so the pending activation is cancelled outright
    /// rather than left armed for a possibly-stale release to resurrect
    /// (review P2#2).
    ///
    /// Also the production wiring for #271's focus-loss dismissal leg —
    /// losing the whole window/document's focus is exactly "focus left
    /// every known control" ([`InputRouter::notify_focus_moved`]`(None)`),
    /// which `DismissOn::popover`'s own `focus_loss` opts into and
    /// `DismissOn::modal` never does. Loops the same way
    /// `decide_tab_press` cascades through several non-modal entries
    /// that have nothing to hand focus to: one window losing focus can
    /// legitimately dismiss more than one stacked popover-style entry,
    /// stopping the instant a modal (or an entry that opted out) is
    /// topmost. Each dismissal queues onto `last_dismissed` the same way
    /// as every other internal dismissal path, so a bound
    /// [`crate::components::OverlayBinding`]'s own
    /// `sync_after_route` — already called after every `route`/
    /// `route_key_with_hits` — picks it up with no further wiring.
    pub fn route_focus_lost(&mut self) -> RouteOutcome {
        self.drawer_press = None;
        #[cfg(native_shell)]
        self.cancel_toast_press();
        // Same event-granularity staleness bound as `route_pointer_input`'s
        // own clear — a `wasm32` DOM host calls this directly, bypassing
        // `route`'s own clear.
        self.clear_dismissed();
        self.pointer.cancel();
        self.gesture_owned = false;
        while self.notify_focus_moved(None).is_some() {}
        self.canonicalize_cascade_dismissal_triggers();
        RouteOutcome::ignored()
    }

    /// Latch Shift's held state for Tab's direction (#188). `shift` is
    /// the modifier's held state right now — a winit caller reads it off
    /// `Modifiers::state().shift_key()` (`InputRouter::route`'s own
    /// `ModifiersChanged` arm), a DOM caller off a `KeyboardEvent`'s own
    /// `shift_key()`. Window/document focus loss can strand this latched
    /// `true` if the host never delivers the matching key-up, but that
    /// only ever flips Tab's cycle direction — unlike `armed`/
    /// `gesture_owned`, there's no stray action to fire, so this is
    /// deliberately not reset in [`InputRouter::route_focus_lost`].
    pub fn route_modifiers_changed(&mut self, shift: bool) -> RouteOutcome {
        // Same event-granularity staleness bound as `route_cursor_moved`'s
        // own clear, above (review, this round).
        self.clear_dismissed();
        self.shift_held = shift;
        RouteOutcome::ignored()
    }

    /// Backend-neutral half of `WindowEvent::MouseInput` (#385), already
    /// filtered to the primary button: `pressed` is `true` for a press,
    /// `false` for a release. A winit caller filters with
    /// `crate::pointer::left_button_state` first (see
    /// `InputRouter::route`'s own `MouseInput` arm); a DOM host filters
    /// with [`is_primary_pointer_button`] before calling this.
    pub fn route_pointer_input(
        &mut self,
        pressed: bool,
        hit_entries: &[HitTestEntry],
        scale_factor: f64,
    ) -> RouteOutcome {
        self.route_pointer_input_for(pressed, hit_entries, scale_factor, DrawerDevice::Neutral)
    }

    fn route_pointer_input_for(
        &mut self,
        pressed: bool,
        hit_entries: &[HitTestEntry],
        scale_factor: f64,
        device: DrawerDevice,
    ) -> RouteOutcome {
        // Same event-granularity staleness bound as `route_keyboard`'s own
        // clear — this is the real neutral entry point an outside-press
        // dismissal (`dismiss_top`, below) goes through, and a `wasm32` DOM
        // host calls it directly, bypassing `route`'s own clear.
        #[cfg(native_shell)]
        self.cancel_toast_press();
        if self.preflight_pointer_button(pressed, hit_entries, scale_factor, device) {
            return RouteOutcome::from_consumed(true);
        }
        self.route_pointer_button(pressed, hit_entries, scale_factor, device)
    }

    fn preflight_pointer_button(
        &mut self,
        pressed: bool,
        hit_entries: &[HitTestEntry],
        scale_factor: f64,
        device: DrawerDevice,
    ) -> bool {
        self.clear_dismissed();
        self.observe_drawer_scale(scale_factor);
        self.route_drawer_button(pressed, hit_entries, device)
    }

    fn route_pointer_button(
        &mut self,
        pressed: bool,
        hit_entries: &[HitTestEntry],
        scale_factor: f64,
        device: DrawerDevice,
    ) -> RouteOutcome {
        if pressed && self.top_owned_modal().is_some() && !self.pointer.is_cursor_present() {
            self.pointer.cancel();
            self.gesture_owned = true;
            return RouteOutcome::from_consumed(true);
        }
        let Some(cursor) = self.pointer.cursor_logical(scale_factor) else {
            return RouteOutcome::from_consumed(
                !pressed && std::mem::take(&mut self.gesture_owned),
            );
        };
        if pressed {
            if self.top_modal_panel_rect().is_some() {
                // A modal/overlay is open: pointer targets are
                // restricted to the topmost entry's own controls
                // (identity, not geometry — see
                // `mikui_core::overlay::OverlayEntry`), so a press can
                // never arm a lower (now-covered) dialog's button or a
                // host control the caller forgot to omit, even if its
                // rect happens to overlap this entry's rect (#188).
                let scoped = self.scope_to_topmost_modal(hit_entries).unwrap_or_default();
                let armed = self.pointer.on_press(&scoped, cursor);

                // Nothing behind an open modal/overlay may react to a
                // click, so every outcome from here is `Consumed`. A
                // press that missed every owned entry (even a disabled
                // one — `hit_entry`, unlike `armed`, doesn't filter
                // those out) is either a backdrop click — outside the
                // entry's own rect, so it dismisses the topmost
                // overlay (#271's shared outside-press dismissal) — or
                // a click on the entry's otherwise-inert interior
                // (inside the rect), which is swallowed without
                // closing anything.
                let hit = hit_entry(&scoped, cursor).map(|entry| entry.node);
                let point = to_core_point(cursor);
                let hit = armed.or(hit);
                if hit.is_none() && self.start_drawer_drag(cursor, scale_factor, device) {
                    self.gesture_owned = true;
                    return RouteOutcome::from_consumed(true);
                }
                if self.top_owned_modal().is_some() {
                    self.dismiss_owned_modal(
                        mikui_core::headless::DialogCloseRequest::OutsidePress { point, hit },
                        hit_entries,
                    );
                    self.gesture_owned = true;
                    return RouteOutcome::from_consumed(true);
                }
                if self.modal_stack.outside_press_dismisses(point, hit) {
                    self.dismiss_top();
                    // Adversarial self-review (#271, this round): same
                    // cascade gap `notify_focus_moved`'s own dismiss
                    // branch just had above — a nested, non-modal
                    // popover stack where the newly-exposed parent also
                    // opted into outside-press dismissal never got a
                    // chance to dismiss too, even though this same click
                    // position is just as much outside *its* own rect.
                    // `armed` can't apply beyond the very first check —
                    // the press only ever armed whatever the *original*
                    // topmost entry scoped it to, and nothing new was
                    // pressed on anything further down — so each
                    // further check re-derives `hit` purely from the
                    // click's own position against whatever's topmost
                    // now.
                    while self.top_owned_modal().is_none() {
                        let scoped = self.scope_to_topmost_modal(hit_entries).unwrap_or_default();
                        let hit = hit_entry(&scoped, cursor).map(|entry| entry.node);
                        if !self
                            .modal_stack
                            .outside_press_dismisses(to_core_point(cursor), hit)
                        {
                            break;
                        }
                        self.dismiss_top();
                    }
                    // A cascade through more than one entry can leave an
                    // *inner* one's own queued trigger pointing at a
                    // control that only existed inside an *outer* one
                    // dismissed in this very same click — the same
                    // reason `decide_tab_press`'s own cascade needs this
                    // (`canonicalize_cascade_dismissal_triggers`'s own
                    // doc). Harmless to call after a single dismissal
                    // too: with nothing else queued, it rewrites that
                    // one entry's trigger to exactly what it already
                    // was.
                    self.canonicalize_cascade_dismissal_triggers();
                }
                self.gesture_owned = true;
                return RouteOutcome::from_consumed(true);
            }

            self.pointer.on_press(hit_entries, cursor);
            // Always re-derive from this press — a fresh press defines
            // whether the new gesture is mikui's, regardless of
            // whatever `gesture_owned` was left at by an earlier,
            // already-concluded gesture.
            self.gesture_owned = hit_entry(hit_entries, cursor).is_some();
            RouteOutcome::from_consumed(self.gesture_owned)
        } else {
            // The physical button is coming up: this terminates
            // gesture ownership regardless of outcome. Read it before
            // clearing — a gesture mikui claimed at press time (even if
            // later cancelled by Escape/CursorLeft) still owns this
            // release (review P2#1).
            let gesture_owned = self.gesture_owned;
            self.gesture_owned = false;

            // Re-scope to *whatever modal is topmost right now* (review
            // round 3, #188), not whatever was topmost at press time:
            // an overlapping-but-unowned entry later in `hit_entries`
            // must never out-rank the armed node's own hit-test, and a
            // modal that opened *on top* between press and release
            // must invalidate a press armed against a now-covered
            // dialog's control — that control's `NodeId` won't be in
            // the new topmost modal's `owned` set, so it can no longer
            // be found here, and the stale press is silently cancelled
            // (no click) rather than fired. `gesture_owned` above is
            // unaffected either way: a gesture mikui claimed stays
            // `Consumed` on release even when it's cancelled.
            let click = match self.scope_to_topmost_modal(hit_entries) {
                Some(scoped) => self.pointer.on_release(&scoped, cursor),
                None => self.pointer.on_release(hit_entries, cursor),
            };
            RouteOutcome {
                routed: Routed::from_consumed(gesture_owned || click.is_some()),
                click,
            }
        }
    }

    /// [`InputRouter::route_key_with_hits`] with an empty focusable set.
    /// Winit tests use this because `KeyEvent` has no public constructor.
    #[cfg(all(test, winit_shell, not(target_arch = "wasm32")))]
    fn route_key(
        &mut self,
        physical_key: PhysicalKey,
        state: ElementState,
        repeat: bool,
    ) -> RouteOutcome {
        self.route_key_with_hits(physical_key, state, repeat, &[])
    }

    /// Winit adapter half of [`InputRouter::route_keyboard`] (#385): the
    /// production path (`InputRouter::route`) and the native test suite
    /// both still speak `PhysicalKey`/`ElementState` directly, so this
    /// stays winit-shaped rather than forcing every existing call site to
    /// go through `router_key_from_winit` itself.
    #[cfg(native_shell)]
    fn route_key_with_hits(
        &mut self,
        physical_key: PhysicalKey,
        state: ElementState,
        repeat: bool,
        hit_entries: &[HitTestEntry],
    ) -> RouteOutcome {
        self.route_keyboard(
            router_key_from_winit(physical_key),
            state == ElementState::Pressed,
            repeat,
            hit_entries,
        )
    }

    /// Backend-neutral half of `WindowEvent::KeyboardInput` (#385). `key`
    /// is the physical-key identity `router_key_from_winit`/
    /// [`router_key_from_dom_code`] build; `pressed` is `true` for a press,
    /// `false` for a release; `repeat` carries the OS key-repeat flag
    /// (`winit`'s own `KeyEvent::repeat`, or a DOM `KeyboardEvent::repeat()`)
    /// — pass `false` if the host has no repeat signal of its own, which
    /// simply means every repeat is treated as a fresh press.
    pub fn route_keyboard(
        &mut self,
        key: RouterKey,
        pressed: bool,
        repeat: bool,
        hit_entries: &[HitTestEntry],
    ) -> RouteOutcome {
        self.route_keyboard_with_host_shortcut(key, pressed, repeat, hit_entries, false)
    }

    fn route_keyboard_with_host_shortcut(
        &mut self,
        key: RouterKey,
        pressed: bool,
        repeat: bool,
        hit_entries: &[HitTestEntry],
        host_shortcut: bool,
    ) -> RouteOutcome {
        // Whatever the *previous* event's dismissals a caller never
        // claimed are gone now — see `last_dismissed`'s doc on why this
        // event-granularity bound replaces the old single-slot one. This
        // is the real neutral entry point for every keyboard event
        // (winit's `route_key_with_hits` and a DOM host both funnel
        // through here), unlike `route`'s own clear, which a `wasm32` DOM
        // host never reaches.
        self.clear_dismissed();
        if pressed {
            if repeat {
                // An OS key-repeat for a key already tracked replays
                // its original verdict verbatim: it must not pop a
                // second modal off the stack, advance the Tab focus
                // trap an extra step, nor re-query text focus against
                // state that may have changed since the initial press
                // (review P1#2). A repeat with no tracked entry (the
                // initial press was missed, or this is the first event
                // we've seen for the key) falls through to the
                // fresh-press path below.
                if let Some(&decision) = self.key_ownership.get(&key) {
                    return RouteOutcome::from_consumed(decision.is_consumed());
                }
            }
            let decision = if host_shortcut {
                Routed::Ignored
            } else if repeat && self.top_owned_modal().is_some() {
                Routed::Consumed
            } else {
                self.decide_key_press(&key, hit_entries)
            };
            self.key_ownership.insert(key, decision);
            RouteOutcome::from_consumed(decision.is_consumed())
        } else {
            // The release always mirrors whatever the matching press
            // decided, never the router's *current* state — keyboard
            // ownership (text focus, the modal stack) can change
            // between a key's press and release, and the host already
            // acted on the press's verdict (review P1#1). A release
            // with no tracked press (should not happen in practice) is
            // conservatively `Ignored`, leaving it to the host.
            let decision = self.key_ownership.remove(&key);
            RouteOutcome::from_consumed(decision.is_some_and(Routed::is_consumed))
        }
    }

    /// Decide a *fresh* (non-repeat, or first-seen) key press's verdict.
    /// Called exactly once per physical press; the result is cached in
    /// `key_ownership` for repeats and the matching release to replay.
    fn decide_key_press(&mut self, key: &RouterKey, hit_entries: &[HitTestEntry]) -> Routed {
        if *key == RouterKey::Escape {
            return Routed::from_consumed(self.decide_escape_press(hit_entries));
        }

        if *key == RouterKey::Tab {
            let result = self.decide_tab_press(hit_entries);
            // Every exit path through `decide_tab_press` — stack emptied,
            // or stopped partway with nothing (yet) focusable at the
            // entry it stopped on — can have dismissed more than one
            // entry in this single call; see
            // `canonicalize_cascade_dismissal_triggers`'s own doc for why
            // every exit needs this, not just the one that empties the
            // stack outright.
            self.canonicalize_cascade_dismissal_triggers();
            if let Some(consumed) = result {
                return Routed::from_consumed(consumed);
            }
        }

        if self.modal_stack.top().is_some() && !self.tab_boundary_already_crossed() {
            // An open modal/overlay claims every other key too — the
            // keyboard equivalent of "while any modal is open, every
            // primary-button press is Consumed" above (#188's pointer-side
            // invariant). A dialog's own controls already relied on this
            // implicitly, since nothing else could reach them without Tab;
            // a non-modal overlay's own nav keys (#271 —
            // ArrowUp/ArrowDown/Enter/`" "` driving its `MenuList`) need it
            // stated explicitly here, since unlike Tab/Escape they have no
            // dedicated branch above and would otherwise fall through to
            // the text-focus-only check below, reaching the host's own
            // gameplay input while an overlay is open.
            //
            // `tab_boundary_already_crossed` (review P2#1, re-pointed at
            // that helper this round): only once Tab has already carried
            // focus all the way out of every entry on the stack *and*
            // found no modal anywhere to hand it to instead
            // (`decide_tab_press`'s own doc) — at that point this entry
            // (and the whole stack) has nothing left to claim ordinary
            // keys *for*, even though it's still technically open;
            // claiming them anyway would mean a persistent, non-modal,
            // opted-out overlay permanently swallows the host's own
            // gameplay input the moment it's opened, never mind where
            // focus actually is. Going through the helper instead of the
            // raw field means a modal that appeared beneath this entry
            // since — a push reusing a covered node's identity, review
            // this round — still gets its keys claimed here too, not
            // just inside `decide_tab_press` itself.
            return Routed::Consumed;
        }

        // A composing text field claims every other key — WASD, arrow
        // keys, and any other control-bound key must never reach the
        // host's gameplay input while the user is typing.
        Routed::from_consumed(self.text_focus.is_some())
    }

    /// Tab focus-trap cycling (#188, generalized #271): while an entry is
    /// open, Tab/Shift+Tab move [`InputRouter::trapped_focus_node`]
    /// forward/backward through its own enabled entries (by node
    /// identity). Returns `None` when nothing is open, so the caller falls
    /// through to the ordinary (non-trapped) key-routing path.
    ///
    /// A **modal** entry ([`mikui_core::overlay::OverlayEntry::modal`]) traps
    /// fully: the cycle wraps at both ends so focus can never land outside
    /// it (#188's original dialog behavior, unchanged). A **non-modal**
    /// entry does not trap — Tab past its last enabled control (or
    /// Shift+Tab past its first, or Tab at all when it has no focusable
    /// controls yet) dismisses it, exactly the focus leaving its `owned`
    /// set that
    /// [`mikui_core::overlay::OverlayStack::focus_loss_dismisses`] exists
    /// for — a popover/dropdown/select/combobox (#271) all rely on this to
    /// actually be reachable via Tab, not just via Escape or an outside
    /// press.
    ///
    /// Dismissing a non-modal entry does **not** by itself hand this Tab
    /// to the host: whatever is newly topmost — a dialog this entry was
    /// stacked on, say — gets the very same keypress, so Tab can never
    /// leak past an open modal underneath a dismissed popover (the #188
    /// invariant, generalized). Only once the stack is completely empty
    /// does this return `None` for the caller to fall through on.
    ///
    /// A non-modal entry that opted out of focus-loss dismissal
    /// altogether ([`mikui_core::overlay::DismissOn::none`]) is the one
    /// exception to "dismisses": it stays open, but — since `modal` is
    /// what actually traps Tab, not `focus_loss_dismisses` — doesn't
    /// consume the key either, returning `Some(false)` so it reaches the
    /// host's own native traversal while the entry itself remains on the
    /// stack, unlike every other case above. Unless a modal is stacked
    /// somewhere beneath it ([`mikui_core::overlay::OverlayStack::has_modal`]):
    /// the #188 invariant above still applies to *that* modal even
    /// though it isn't the one deciding this, so this entry's own cycle
    /// folds that modal's owned set into itself ([`mikui_core::overlay::
    /// OverlayStack::nearest_modal_owned`]) and wraps, same as a modal's
    /// own cycle would, rather than stopping at a "consumed, nothing
    /// focused" dead end once this entry's own controls run out.
    /// Whether `boundary_crossed`'s cached "nothing left to trap a key
    /// for" verdict is still trustworthy right now (review, this round
    /// — see `boundary_crossed`'s own doc on why a cached `true` can go
    /// stale): only once no modal exists anywhere in the stack, since a
    /// push reusing a covered node's identity can turn it modal without
    /// resetting the flag. Every read of `boundary_crossed` that decides
    /// whether an open overlay still claims a key (`decide_tab_press`'s
    /// own fall-through, `decide_key_press`'s and `decide_escape_press`'s
    /// "claims every other key" gates) goes through this instead of the
    /// raw field, so all three agree the instant a modal reappears
    /// beneath them.
    fn tab_boundary_already_crossed(&self) -> bool {
        self.boundary_crossed && !self.modal_stack.has_modal()
    }

    fn decide_tab_press(&mut self, hit_entries: &[HitTestEntry]) -> Option<bool> {
        loop {
            let modal = self.modal_stack.top()?.modal;
            if !modal && self.tab_boundary_already_crossed() {
                // Already fell all the way through on an earlier press
                // — no modal existed anywhere in the stack at that
                // moment, and ordinarily nothing would have pushed or
                // popped since (both reset this), so recomputing now
                // would only re-confirm the same "nothing left to trap
                // this Tab" verdict. Returning it directly instead also
                // avoids reading `trap_focus == None` as "never entered"
                // and jumping straight back into this entry's own
                // controls (review P2#1, two rounds back: a persistent,
                // non-modal, opted-out entry re-capturing focus the
                // moment Tab leaves it). See
                // `tab_boundary_already_crossed`'s own doc for why this
                // now rechecks live stack state instead of trusting the
                // cached flag alone (review, this round).
                return Some(false);
            }
            // A non-modal entry that opted *out* of focus-loss dismissal
            // (`DismissOn::none()` — currently no production caller, but
            // part of the contract `decide_tab_press`'s own doc above
            // claims to implement) must not be *dismissed* by Tab either:
            // `focus_loss_dismisses(None)` is exactly "focus left the
            // owned set", which crossing this entry's Tab boundary is.
            // It must also not *trap* Tab the way a modal does on its
            // own — `OverlayEntry::modal` already separates "traps
            // focus" from "closes on focus loss" as two independent
            // axes, and this field only ever speaks to the second one.
            let focus_loss_dismisses = self.modal_stack.focus_loss_dismisses(None);
            // Such an entry still must not let Tab leak past a modal
            // stacked beneath it (`OverlayStack::has_modal`'s own doc)
            // — but "must not leak past" needs a *reachable*
            // destination (review P2#2), not a dead end. Folding that
            // modal's own owned set into *this* cycle, computed fresh
            // every press rather than jumped to only once this entry's
            // own controls are exhausted, is what keeps `trap_focus`
            // resolvable across repeated presses: recomputing `owned`
            // as only ever one or the other, call to call, would lose
            // its position the moment it moved into whichever set
            // isn't "current" this time.
            let delegate = !modal && !focus_loss_dismisses && self.modal_stack.has_modal();
            let wraps = modal || delegate;
            let owned: Vec<NodeId> = if delegate {
                self.top_modal_owned()
                    .iter()
                    .chain(self.modal_stack.nearest_modal_owned())
                    .copied()
                    .collect()
            } else {
                self.top_modal_owned().to_vec()
            };
            let dialog_focus = self.dialog_focus(hit_entries);
            let focusable: Vec<NodeId> = if dialog_focus.is_some() {
                owned
                    .into_iter()
                    .filter(|node| generic_dialog::eligible(hit_entries, *node))
                    .collect()
            } else {
                hit_entries
                    .iter()
                    .filter(|entry| !entry.disabled && owned.contains(&entry.node))
                    .map(|entry| entry.node)
                    .collect()
            };

            if focusable.is_empty() {
                if wraps {
                    // Nothing focusable yet — from this entry's own
                    // set, or (delegated) the modal beneath it either
                    // — but Tab is still this cycle's to consume: it
                    // must not leak past an open modal, since there's
                    // nothing below it to hand the key to without
                    // popping it first (and a modal never pops on its
                    // own).
                    self.trap_focus = None;
                    return Some(true);
                }
                if !focus_loss_dismisses {
                    // Opted out, and no modal anywhere in the stack
                    // (`delegate` would have been true otherwise):
                    // truly nothing left to trap this Tab.
                    self.trap_focus = None;
                    self.boundary_crossed = true;
                    return Some(false);
                }
                // Non-modal with nothing to cycle through, and it does
                // want to dismiss on focus loss: dismiss and let
                // whatever is newly topmost (if anything) take this same
                // Tab.
                self.dismiss_top();
                continue;
            }

            let len = focusable.len();
            let current = dialog_focus
                .or(self.trap_focus)
                .and_then(|node| focusable.iter().position(|&candidate| candidate == node));
            let next = match current {
                None => Some(if self.shift_held { len - 1 } else { 0 }),
                Some(index) if self.shift_held => {
                    if index == 0 {
                        if wraps {
                            Some(len - 1)
                        } else {
                            None
                        }
                    } else {
                        Some(index - 1)
                    }
                }
                Some(index) => {
                    if index + 1 == len {
                        if wraps {
                            Some(0)
                        } else {
                            None
                        }
                    } else {
                        Some(index + 1)
                    }
                }
            };

            match next {
                Some(index) => {
                    self.trap_focus = Some(focusable[index]);
                    return Some(true);
                }
                None => {
                    // Only reachable when this entry neither traps nor
                    // delegates (a modal, or a delegated cycle, always
                    // wraps above instead of producing `None` here).
                    if !focus_loss_dismisses {
                        self.trap_focus = None;
                        self.boundary_crossed = true;
                        return Some(false);
                    }
                    // Opted into focus-loss dismissal, and this Tab
                    // crossed its boundary: dismiss and let whatever is
                    // newly topmost take it, same as the empty-focusable
                    // case above.
                    self.dismiss_top();
                }
            }
        }
    }

    /// AppKit composition handles Escape before a dialog or overlay.
    /// Otherwise, the topmost open modal or overlay
    /// consumes Escape before anything else — including a simultaneously
    /// in-flight pointer drag or text focus — observes it
    /// ([`mikui_core::overlay::OverlayStack::escape_target`], #271). An
    /// entry that opted out of Escape dismissal (`DismissOn::none()`)
    /// still consumes the key without dismissing anything — same
    /// "an open overlay claims every key" rule `decide_key_press` already
    /// applies to nav keys with no dedicated branch of their own — so Escape
    /// can never leak to the host behind a still-open overlay. Only with
    /// the stack completely empty does Escape cancel mikui's own
    /// in-progress state (an armed drag, a focused text field) so a stray
    /// release can't resurrect it, then fall through to the host once
    /// that's done — e.g. the host's own pause menu.
    fn decide_escape_press(&mut self, hit_entries: &[HitTestEntry]) -> bool {
        #[cfg(target_os = "macos")]
        if self
            .appkit_text_focus
            .as_ref()
            .is_some_and(|focus| focus.is_composing())
        {
            // The original event still goes through native dispatch.
            return true;
        }
        if self.top_owned_modal().is_some() {
            self.dismiss_owned_modal(
                mikui_core::headless::DialogCloseRequest::Escape,
                hit_entries,
            );
            true
        } else if self.modal_stack.escape_target().is_some() {
            self.dismiss_top();
            true
        } else if self.modal_stack.top().is_some() && !self.tab_boundary_already_crossed() {
            // On top, but this entry didn't opt into Escape dismissal —
            // consumed anyway, not ignored, matching `escape_target`'s
            // `None` meaning either "opted out" or "nothing's open"; only
            // the latter actually falls through below.
            //
            // `tab_boundary_already_crossed` (review P2, two rounds
            // back, item #3; re-pointed at that helper this round): same
            // reasoning as `decide_key_press`'s identical gate — once Tab
            // has already carried focus all the way out of every entry
            // on the stack with no modal anywhere to hand it to instead,
            // this entry has nothing left to claim Escape *for* either,
            // even though it's technically still open. Going through the
            // helper instead of the raw field means a modal that
            // appeared beneath this entry since — a push reusing a
            // covered node's identity, review this round — still gets
            // Escape claimed here too.
            true
        } else {
            #[cfg(native_shell)]
            if self.cancel_toast_press() {
                return true;
            }
            let had_armed = self.pointer.armed().is_some();
            // Clears `armed` (stops the click from firing) but not
            // `gesture_owned` — a still-held mouse button's remaining
            // motion/release stays mikui's (review P2#1).
            self.pointer.cancel();
            let had_text_focus = self.is_text_focused();
            self.blur_text();
            had_armed || had_text_focus
        }
    }
}

// Winit-shaped (`WindowEvent`, `PhysicalKey`, …) throughout — the native
// `cargo test --workspace` suite that actually runs these; see this
// module's own header doc for the parallel neutral-API coverage that
// isn't winit-shaped, and `router_key_tests`/`dom_adapter_tests` below for
// the handful of tests that exercise the DOM-facing half directly.
#[cfg(all(test, winit_shell, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::platform::DeviceId;
    use crate::types::{CornerRadii, Point, Rect, Size};
    use mikui_runtime::NodeId;

    #[test]
    fn modal_with_optional_trigger_preserves_dialog_policy_and_invalidates_removed_trigger() {
        let panel = Rect::new(Point::new(0.0, 0.0), Size::new(200.0, 200.0));
        let parent = NodeId::from_raw(1, 0);
        let child = NodeId::from_raw(2, 0);
        let control = NodeId::from_raw(3, 0);
        let mut router = InputRouter::new();
        router.push_modal_with_trigger(parent, panel, vec![control], None);
        router.push_modal_with_trigger(child, panel, vec![], Some(control));
        assert_eq!(router.remove_overlay_with_trigger(parent), Some(None));
        // Refreshing a covered dialog cannot resurrect a removed trigger.
        router.push_modal_with_trigger(child, panel, vec![], Some(control));
        assert!(router
            .route_keyboard(RouterKey::Escape, true, false, &[])
            .routed
            .is_consumed());
        assert_eq!(router.take_dismissed_for(child), Some(None));
        assert!(router.top_modal().is_none());
        assert!(router
            .route_keyboard(RouterKey::Escape, false, false, &[])
            .routed
            .is_consumed());
    }

    fn hud_button(idx: u32) -> HitTestEntry {
        HitTestEntry {
            disabled: false,
            rect: Rect::new(Point::new(0.0, 0.0), Size::new(100.0, 40.0)),
            node: NodeId::from_raw(idx, 0),
            action: None,
            corner_radii: CornerRadii::all(0.0),
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
            transform: None,
        }
    }

    /// A button-shaped `HitTestEntry` at an arbitrary rect, for dialog
    /// focusable-set tests that need more than one distinguishable control.
    fn button_at(idx: u32, rect: Rect) -> HitTestEntry {
        HitTestEntry {
            disabled: false,
            rect,
            node: NodeId::from_raw(idx, 0),
            action: None,
            corner_radii: CornerRadii::all(0.0),
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
            transform: None,
        }
    }

    /// Arbitrary dialog panel rect used by every modal/#188 test that
    /// doesn't care about the exact geometry, only that it's a bounded
    /// region distinct from "the rest of the screen".
    fn dialog_panel_rect() -> Rect {
        Rect::new(Point::new(200.0, 200.0), Size::new(300.0, 200.0))
    }

    #[cfg(winit_shell)]
    fn modifiers_changed(shift: bool) -> WindowEvent {
        let mut state = mikui_core::platform::window_event::ModifiersState::empty();
        if shift {
            state |= mikui_core::platform::window_event::ModifiersState::SHIFT;
        }
        WindowEvent::ModifiersChanged(state.into())
    }

    #[cfg(winit_shell)]
    fn cursor_moved(x: f64, y: f64) -> WindowEvent {
        WindowEvent::CursorMoved {
            device_id: DeviceId::dummy(),
            position: PhysicalPosition::new(x, y),
        }
    }

    #[cfg(winit_shell)]
    fn mouse_input(state: ElementState) -> WindowEvent {
        WindowEvent::MouseInput {
            device_id: DeviceId::dummy(),
            state,
            button: MouseButton::Left,
        }
    }

    #[test]
    fn disabled_overlap_consumes_gesture_without_hover_activation_or_focus() {
        let bottom = hud_button(1);
        let mut top = hud_button(2);
        top.disabled = true;
        let entries = [bottom, top.clone()];
        let mut router = InputRouter::new();
        router.route(&cursor_moved(50.0, 20.0), &entries, 1.0);
        assert_eq!(router.hovered_node(&entries, 1.0), None);
        let press = router.route(&mouse_input(ElementState::Pressed), &entries, 1.0);
        assert_eq!(press.routed, Routed::Consumed);
        assert_eq!(router.armed(), None);
        let release = router.route(&mouse_input(ElementState::Released), &entries, 1.0);
        assert_eq!(release.routed, Routed::Consumed);
        assert!(release.click.is_none());

        router.push_modal(NodeId::from_raw(3, 0), top.rect, vec![top.node]);
        router.decide_tab_press(&entries);
        assert_eq!(router.trapped_focus_node(), None);
    }

    // ---- hover query (#192 tooltip trigger) ----

    #[test]
    fn hovered_node_tracks_cursor_moves() {
        let mut router = InputRouter::new();
        let entries = vec![hud_button(1)];
        router.route(&cursor_moved(50.0, 20.0), &entries, 1.0);
        assert_eq!(
            router.hovered_node(&entries, 1.0),
            Some(NodeId::from_raw(1, 0))
        );

        router.route(&cursor_moved(900.0, 900.0), &entries, 1.0);
        assert!(router.hovered_node(&entries, 1.0).is_none());
    }

    #[test]
    fn hovered_node_is_independent_of_press_arming() {
        // Hovering a control must not require (or trigger) a press — a
        // tooltip has to show on plain hover, with no click involved.
        let mut router = InputRouter::new();
        let entries = vec![hud_button(1)];
        router.route(&cursor_moved(50.0, 20.0), &entries, 1.0);
        assert_eq!(
            router.hovered_node(&entries, 1.0),
            Some(NodeId::from_raw(1, 0))
        );
        assert!(router.armed().is_none(), "hover alone must not arm a press");
    }

    #[test]
    fn hovered_node_clears_on_cursor_left() {
        // Without routing `CursorLeft` into `PointerState::on_cursor_left`
        // (rather than plain `cancel`), a tooltip anchored on this button
        // would keep showing after the mouse has actually left the
        // window, because the stale latched cursor position still hit-
        // tests onto it.
        let mut router = InputRouter::new();
        let entries = vec![hud_button(1)];
        router.route(&cursor_moved(50.0, 20.0), &entries, 1.0);
        assert_eq!(
            router.hovered_node(&entries, 1.0),
            Some(NodeId::from_raw(1, 0))
        );

        router.route(
            &WindowEvent::CursorLeft {
                device_id: DeviceId::dummy(),
            },
            &entries,
            1.0,
        );
        assert!(
            router.hovered_node(&entries, 1.0).is_none(),
            "hover must clear once the cursor leaves the window"
        );
    }

    // ---- "Clicking a HUD control never reaches the host's gameplay input" ----

    #[test]
    fn click_on_hud_button_is_consumed() {
        let mut router = InputRouter::new();
        let entries = vec![hud_button(1)];
        router.route(&cursor_moved(50.0, 20.0), &entries, 1.0);

        let press = router.route(&mouse_input(ElementState::Pressed), &entries, 1.0);
        assert!(
            press.routed.is_consumed(),
            "press on a HUD control must be consumed"
        );

        let release = router.route(&mouse_input(ElementState::Released), &entries, 1.0);
        assert!(release.routed.is_consumed());
        assert!(
            release.click.is_some(),
            "release on the armed node fires the click"
        );
    }

    #[test]
    fn click_on_empty_space_is_ignored() {
        let mut router = InputRouter::new();
        let entries = vec![hud_button(1)];
        router.route(&cursor_moved(500.0, 500.0), &entries, 1.0);

        let press = router.route(&mouse_input(ElementState::Pressed), &entries, 1.0);
        assert!(
            press.routed.is_ignored(),
            "a press over empty space must fall through to the host"
        );
    }

    // ---- "Dragging a slider never reaches the host's camera/look controls" ----

    #[test]
    fn drag_stays_consumed_after_the_cursor_leaves_the_control() {
        let mut router = InputRouter::new();
        let entries = vec![hud_button(1)];
        router.route(&cursor_moved(50.0, 20.0), &entries, 1.0);
        let press = router.route(&mouse_input(ElementState::Pressed), &entries, 1.0);
        assert!(press.routed.is_consumed());

        // Cursor drags far outside the control's rect — must stay consumed
        // so the host's camera/look control never sees the mid-drag motion.
        let moved = router.route(&cursor_moved(900.0, 900.0), &entries, 1.0);
        assert!(
            moved.routed.is_consumed(),
            "pointer motion mid-drag must stay consumed even off-control"
        );

        // Release off-control: no click fires, but the release itself is
        // still mikui's to consume — the host never saw the drag start.
        let release = router.route(&mouse_input(ElementState::Released), &entries, 1.0);
        assert!(release.routed.is_consumed());
        assert!(
            release.click.is_none(),
            "release off-node must not fire an action"
        );
        assert!(
            router.armed().is_none(),
            "release clears the armed slot either way"
        );
    }

    #[test]
    fn idle_cursor_motion_with_nothing_armed_is_ignored() {
        let mut router = InputRouter::new();
        let moved = router.route(&cursor_moved(10.0, 10.0), &[], 1.0);
        assert!(
            moved.routed.is_ignored(),
            "idle motion is the host's camera-look input"
        );
    }

    // ---- "Escape closes the topmost open dialog before anything else observes the key" ----

    #[test]
    fn escape_closes_the_topmost_modal_and_is_consumed() {
        let mut router = InputRouter::new();
        router.push_modal(NodeId::from_raw(1, 0), dialog_panel_rect(), Vec::new());
        router.push_modal(NodeId::from_raw(2, 0), dialog_panel_rect(), Vec::new());

        let pressed = router.route_key(
            PhysicalKey::Code(KeyCode::Escape),
            ElementState::Pressed,
            false,
        );
        assert!(pressed.routed.is_consumed());
        assert_eq!(
            router.top_modal(),
            Some(NodeId::from_raw(1, 0)),
            "Escape pops exactly the topmost modal"
        );

        let released = router.route_key(
            PhysicalKey::Code(KeyCode::Escape),
            ElementState::Released,
            false,
        );
        assert!(
            released.routed.is_consumed(),
            "the matching release mirrors the press's verdict"
        );
    }

    #[test]
    fn escape_with_no_modal_falls_through_to_the_host() {
        let mut router = InputRouter::new();
        let outcome = router.route_key(
            PhysicalKey::Code(KeyCode::Escape),
            ElementState::Pressed,
            false,
        );
        assert!(
            outcome.routed.is_ignored(),
            "with nothing open, the host's own Escape handling (e.g. a pause menu) must see it"
        );
    }

    #[test]
    fn escape_does_not_leak_to_the_host_when_the_top_overlay_opted_out_of_it() {
        // Regression guard: `escape_target()` returns `None` both when
        // the stack is empty *and* when the topmost entry opted out of
        // Escape dismissal (`DismissOn::none()`) — `decide_escape_press`
        // used to treat both the same way, falling through to the host's
        // own shortcuts behind a still-open overlay.
        let mut router = InputRouter::new();
        router.push_overlay(
            NodeId::from_raw(1, 0),
            popover_rect(),
            vec![],
            DismissOn::none(),
        );
        let outcome = router.route_key(
            PhysicalKey::Code(KeyCode::Escape),
            ElementState::Pressed,
            false,
        );
        assert!(
            outcome.routed.is_consumed(),
            "an overlay is open, even though it opted out of dismissing on Escape"
        );
        assert_eq!(
            router.top_modal(),
            Some(NodeId::from_raw(1, 0)),
            "opted out of Escape dismissal: stays on the stack"
        );
        assert_eq!(router.take_dismissed(), None);
    }

    #[test]
    fn escape_cancels_an_armed_drag_before_falling_through() {
        let mut router = InputRouter::new();
        let entries = vec![hud_button(1)];
        router.route(&cursor_moved(50.0, 20.0), &entries, 1.0);
        router.route(&mouse_input(ElementState::Pressed), &entries, 1.0);
        assert!(router.armed().is_some());

        let outcome = router.route_key(
            PhysicalKey::Code(KeyCode::Escape),
            ElementState::Pressed,
            false,
        );
        assert!(
            outcome.routed.is_consumed(),
            "Escape cancelling mikui's own in-progress drag is still mikui's to consume"
        );
        assert!(router.armed().is_none());
    }

    // ---- review P1#2: Escape key-repeat must not pop a second modal ----

    #[test]
    fn escape_repeat_does_not_pop_additional_modals_or_disagree_on_release() {
        let mut router = InputRouter::new();
        router.push_modal(NodeId::from_raw(1, 0), dialog_panel_rect(), Vec::new());
        router.push_modal(NodeId::from_raw(2, 0), dialog_panel_rect(), Vec::new());

        let first = router.route_key(
            PhysicalKey::Code(KeyCode::Escape),
            ElementState::Pressed,
            false,
        );
        assert!(first.routed.is_consumed());
        assert_eq!(router.top_modal(), Some(NodeId::from_raw(1, 0)));

        // The OS fires repeated Pressed events while the key stays held.
        for _ in 0..3 {
            let repeat = router.route_key(
                PhysicalKey::Code(KeyCode::Escape),
                ElementState::Pressed,
                true,
            );
            assert!(repeat.routed.is_consumed());
        }
        assert_eq!(
            router.top_modal(),
            Some(NodeId::from_raw(1, 0)),
            "repeats must not pop a second modal"
        );

        let released = router.route_key(
            PhysicalKey::Code(KeyCode::Escape),
            ElementState::Released,
            false,
        );
        assert!(
            released.routed.is_consumed(),
            "release must mirror the original press's verdict, not whatever the stack looks like now"
        );
    }

    // ---- review P2#1: cancelling a drag must not disown the rest of the gesture ----

    #[test]
    fn escape_cancelling_a_drag_keeps_the_rest_of_the_gesture_consumed() {
        let mut router = InputRouter::new();
        let entries = vec![hud_button(1)];
        router.route(&cursor_moved(50.0, 20.0), &entries, 1.0);
        router.route(&mouse_input(ElementState::Pressed), &entries, 1.0);

        let escape = router.route_key(
            PhysicalKey::Code(KeyCode::Escape),
            ElementState::Pressed,
            false,
        );
        assert!(escape.routed.is_consumed());
        assert!(
            router.armed().is_none(),
            "the arm is cleared so the click can't fire"
        );

        // The mouse button is still physically held; motion and the
        // eventual release must stay mikui's, not leak to the host's
        // camera/look control.
        let moved = router.route(&cursor_moved(900.0, 900.0), &entries, 1.0);
        assert!(
            moved.routed.is_consumed(),
            "drag ownership must survive an Escape cancel"
        );

        let released = router.route(&mouse_input(ElementState::Released), &entries, 1.0);
        assert!(released.routed.is_consumed());
        assert!(
            released.click.is_none(),
            "the cancelled gesture must not fire a click"
        );
    }

    #[test]
    fn cursor_left_cancelling_a_drag_keeps_the_release_consumed() {
        let mut router = InputRouter::new();
        let entries = vec![hud_button(1)];
        router.route(&cursor_moved(50.0, 20.0), &entries, 1.0);
        router.route(&mouse_input(ElementState::Pressed), &entries, 1.0);

        let left = router.route(
            &WindowEvent::CursorLeft {
                device_id: DeviceId::dummy(),
            },
            &entries,
            1.0,
        );
        assert!(left.routed.is_consumed());
        assert!(router.armed().is_none());

        let released = router.route(&mouse_input(ElementState::Released), &entries, 1.0);
        assert!(
            released.routed.is_consumed(),
            "the physical release still belongs to mikui after CursorLeft cancelled the arm"
        );
        assert!(released.click.is_none());
    }

    // ---- review P2#2: losing window focus must cancel pending activation ----

    #[test]
    fn window_focus_loss_cancels_pending_activation() {
        let mut router = InputRouter::new();
        let entries = vec![hud_button(1)];
        router.route(&cursor_moved(50.0, 20.0), &entries, 1.0);
        router.route(&mouse_input(ElementState::Pressed), &entries, 1.0);
        assert!(router.armed().is_some());

        router.route(&WindowEvent::Focused(false), &entries, 1.0);
        assert!(
            router.armed().is_none(),
            "losing focus must cancel the pending activation"
        );

        // The user alt-tabs back and releases somewhere in the window —
        // the stale click must not fire, and the release is the host's.
        let released = router.route(&mouse_input(ElementState::Released), &entries, 1.0);
        assert!(
            released.click.is_none(),
            "stale click must not fire after a focus-loss cancel"
        );
        assert!(
            released.routed.is_ignored(),
            "the gesture was disowned on focus loss"
        );
    }

    // ---- "A focused text field swallows WASD/arrow keys ... while composing" ----

    #[test]
    fn focused_text_field_swallows_gameplay_keys() {
        let mut router = InputRouter::new();
        router.focus_text(NodeId::from_raw(7, 0));

        for code in [
            KeyCode::KeyW,
            KeyCode::KeyA,
            KeyCode::KeyS,
            KeyCode::KeyD,
            KeyCode::ArrowUp,
        ] {
            let outcome = router.route_key(PhysicalKey::Code(code), ElementState::Pressed, false);
            assert!(
                outcome.routed.is_consumed(),
                "{code:?} must be swallowed while a text field is composing"
            );
        }
    }

    #[test]
    fn blurred_text_field_stops_swallowing_keys() {
        let mut router = InputRouter::new();
        router.focus_text(NodeId::from_raw(7, 0));
        router.blur_text();

        let outcome = router.route_key(
            PhysicalKey::Code(KeyCode::KeyW),
            ElementState::Pressed,
            false,
        );
        assert!(
            outcome.routed.is_ignored(),
            "once blurred, gameplay keys are the host's again"
        );
    }

    #[test]
    fn escape_blurs_a_focused_text_field_with_no_modal_open() {
        let mut router = InputRouter::new();
        router.focus_text(NodeId::from_raw(7, 0));

        let outcome = router.route_key(
            PhysicalKey::Code(KeyCode::Escape),
            ElementState::Pressed,
            false,
        );
        assert!(outcome.routed.is_consumed());
        assert!(!router.is_text_focused(), "Escape blurs the field");
    }

    // ---- review P1#1: key ownership is locked in at press, not release ----

    #[test]
    fn key_press_before_focus_stays_ignored_through_release_even_after_focus() {
        let mut router = InputRouter::new();
        let press = router.route_key(
            PhysicalKey::Code(KeyCode::KeyW),
            ElementState::Pressed,
            false,
        );
        assert!(
            press.routed.is_ignored(),
            "no text focus yet: W is the host's"
        );

        // A text field gains focus while W is still physically held.
        router.focus_text(NodeId::from_raw(1, 0));

        let release = router.route_key(
            PhysicalKey::Code(KeyCode::KeyW),
            ElementState::Released,
            false,
        );
        assert!(
            release.routed.is_ignored(),
            "the release must mirror the press, not the now-focused state — \
             otherwise the host applies the press but never a matching release"
        );
    }

    #[test]
    fn key_consumed_while_composing_stays_consumed_through_release_even_after_blur() {
        let mut router = InputRouter::new();
        router.focus_text(NodeId::from_raw(1, 0));
        let press = router.route_key(
            PhysicalKey::Code(KeyCode::KeyW),
            ElementState::Pressed,
            false,
        );
        assert!(press.routed.is_consumed());

        // The field blurs while W is still physically held.
        router.blur_text();

        let release = router.route_key(
            PhysicalKey::Code(KeyCode::KeyW),
            ElementState::Released,
            false,
        );
        assert!(
            release.routed.is_consumed(),
            "the release must mirror the press even after blur"
        );
    }

    #[test]
    fn repeat_of_a_swallowed_key_replays_the_original_verdict() {
        let mut router = InputRouter::new();
        router.focus_text(NodeId::from_raw(1, 0));
        router.route_key(
            PhysicalKey::Code(KeyCode::KeyW),
            ElementState::Pressed,
            false,
        );

        router.blur_text();
        // OS key-repeat fires with the field already blurred; it must
        // still replay the press's original `Consumed` verdict.
        let repeat = router.route_key(
            PhysicalKey::Code(KeyCode::KeyW),
            ElementState::Pressed,
            true,
        );
        assert!(
            repeat.routed.is_consumed(),
            "a repeat must replay the original press's verdict, not re-query current focus"
        );
    }

    // ---- #188: "Backdrop click ... close[s] the topmost dialog only" ----

    #[test]
    fn backdrop_click_closes_the_topmost_modal_and_is_consumed() {
        let mut router = InputRouter::new();
        router.push_modal(NodeId::from_raw(1, 0), dialog_panel_rect(), Vec::new());
        // Outside `dialog_panel_rect()` (200,200)-(500,400) and off every
        // hit entry.
        router.route(&cursor_moved(10.0, 10.0), &[], 1.0);

        let press = router.route(&mouse_input(ElementState::Pressed), &[], 1.0);
        assert!(
            press.routed.is_consumed(),
            "a backdrop click is mikui's, not the host's — nothing behind an open modal reacts"
        );
        assert!(
            router.top_modal().is_none(),
            "the backdrop click dismissed the (only) open modal"
        );

        let release = router.route(&mouse_input(ElementState::Released), &[], 1.0);
        assert!(
            release.routed.is_consumed(),
            "the matching release mirrors the press's gesture ownership"
        );
    }

    #[test]
    fn update_top_modal_panel_rect_moves_where_a_backdrop_click_lands() {
        let mut router = InputRouter::new();
        router.push_modal(NodeId::from_raw(1, 0), dialog_panel_rect(), Vec::new());

        // Inside the original panel (200,200)-(500,400) — the dialog's
        // own interior, not the backdrop, so a click here must not
        // dismiss it (every outcome from an open modal is `Consumed`
        // regardless, per `route_pointer_input`'s own doc — `top_modal`
        // is what actually tells interior from backdrop apart here).
        router.route(&cursor_moved(300.0, 300.0), &[], 1.0);
        router.route(&mouse_input(ElementState::Pressed), &[], 1.0);
        assert!(
            router.top_modal().is_some(),
            "an interior click doesn't dismiss the modal"
        );
        router.route(&mouse_input(ElementState::Released), &[], 1.0);

        // Move the dialog's own panel elsewhere (review round 5, #385)
        // — e.g. a host recentering it after its canvas resized — so
        // the exact same point now falls outside it.
        router.update_top_modal_panel_rect(Rect::new(Point::new(0.0, 0.0), Size::new(50.0, 50.0)));
        router.route(&mouse_input(ElementState::Pressed), &[], 1.0);
        assert!(
            router.top_modal().is_none(),
            "the identical click is now outside the updated panel rect, so it's a backdrop dismiss"
        );
    }

    #[test]
    fn update_top_modal_panel_rect_is_a_no_op_with_no_modal_open() {
        let mut router = InputRouter::new();
        router.update_top_modal_panel_rect(dialog_panel_rect());
        assert!(router.top_modal().is_none());
    }

    #[test]
    fn click_inside_dialog_interior_is_consumed_without_closing_it() {
        let mut router = InputRouter::new();
        router.push_modal(NodeId::from_raw(1, 0), dialog_panel_rect(), Vec::new());
        // Inside the panel rect but on no interactive entry (e.g. a label).
        router.route(&cursor_moved(250.0, 250.0), &[], 1.0);

        let press = router.route(&mouse_input(ElementState::Pressed), &[], 1.0);
        assert!(
            press.routed.is_consumed(),
            "a click on the dialog's own blank interior must not leak to the host"
        );
        assert_eq!(
            router.top_modal(),
            Some(NodeId::from_raw(1, 0)),
            "a click on the dialog's interior does not dismiss it"
        );
    }

    #[test]
    fn click_on_a_control_inside_an_open_dialog_still_fires_its_action() {
        let mut router = InputRouter::new();
        router.push_modal(
            NodeId::from_raw(1, 0),
            dialog_panel_rect(),
            vec![NodeId::from_raw(9, 0)],
        );
        let entries = vec![button_at(
            9,
            Rect::new(Point::new(220.0, 220.0), Size::new(80.0, 30.0)),
        )];
        router.route(&cursor_moved(240.0, 230.0), &entries, 1.0);

        let press = router.route(&mouse_input(ElementState::Pressed), &entries, 1.0);
        assert!(press.routed.is_consumed());

        let release = router.route(&mouse_input(ElementState::Released), &entries, 1.0);
        assert!(release.routed.is_consumed());
        assert!(
            release.click.is_some(),
            "a control inside an open dialog still fires its click"
        );
        assert_eq!(
            router.top_modal(),
            Some(NodeId::from_raw(1, 0)),
            "clicking a control inside the dialog does not dismiss it — only a backdrop \
             click or Escape does"
        );
    }

    // ---- review: pointer targets must be restricted to the topmost
    // modal's *owned* set, not just hit-tested geometry ----

    #[test]
    fn click_on_an_unowned_entry_inside_the_panel_rect_does_not_fire_or_close() {
        // Regression: an earlier revision decided "belongs to this dialog"
        // by checking whether a HitTestEntry's rect fell inside the panel
        // rect — geometry, not identity. A control that is NOT in the
        // dialog's declared `owned` set but happens to render at a rect
        // that overlaps the panel (a decorative element, a host control
        // the caller forgot to omit) must never fire, even though it sits
        // squarely inside the panel rect.
        let mut router = InputRouter::new();
        router.push_modal(
            NodeId::from_raw(1, 0),
            dialog_panel_rect(),
            vec![NodeId::from_raw(9, 0)],
        );
        // Node 77 is NOT in the owned list, but its rect is well inside
        // `dialog_panel_rect()` ((200,200)-(500,400)).
        let entries = vec![button_at(
            77,
            Rect::new(Point::new(300.0, 300.0), Size::new(40.0, 20.0)),
        )];
        router.route(&cursor_moved(310.0, 305.0), &entries, 1.0);

        let press = router.route(&mouse_input(ElementState::Pressed), &entries, 1.0);
        assert!(press.routed.is_consumed());
        let release = router.route(&mouse_input(ElementState::Released), &entries, 1.0);
        assert!(
            release.click.is_none(),
            "an unowned entry must never fire its action while a modal is open, \
             even when its rect overlaps the dialog's panel"
        );
        assert_eq!(
            router.top_modal(),
            Some(NodeId::from_raw(1, 0)),
            "landing inside the panel rect is an interior click, not a backdrop click"
        );
    }

    #[test]
    fn backdrop_click_on_an_unowned_background_button_still_dismisses_and_never_fires() {
        // Review P1 exactly: a background button sits *outside* the open
        // dialog's panel rect and is reachable by hit-testing. The original
        // bug let the press arm this unowned entry (since `on_press` was
        // called against the full, unscoped `hit_entries`), which left
        // `armed.is_some()` true — skipping the backdrop-dismiss branch
        // entirely — and fired the background button's click on release.
        // Scoping arming to the topmost modal's `owned` set before calling
        // `on_press` fixes both: the press can no longer arm an unowned
        // node, so it's correctly classified as a backdrop click.
        let mut router = InputRouter::new();
        router.push_modal(
            NodeId::from_raw(1, 0),
            dialog_panel_rect(), // (200,200)-(500,400)
            vec![NodeId::from_raw(9, 0)],
        );
        let entries = vec![button_at(
            77,
            Rect::new(Point::new(10.0, 10.0), Size::new(40.0, 20.0)),
        )];
        router.route(&cursor_moved(20.0, 15.0), &entries, 1.0);

        let press = router.route(&mouse_input(ElementState::Pressed), &entries, 1.0);
        assert!(press.routed.is_consumed());
        assert!(
            router.top_modal().is_none(),
            "an unowned background button outside the panel must not block \
             backdrop dismissal"
        );

        let release = router.route(&mouse_input(ElementState::Released), &entries, 1.0);
        assert!(
            release.click.is_none(),
            "the background button must never fire its action"
        );
    }

    // ---- review round 3: ownership must be re-applied at release, not
    // just press ----

    #[test]
    fn an_overlapping_unowned_entry_does_not_block_the_owned_buttons_click() {
        // Regression: release hit-tested the *full*, unscoped `hit_entries`.
        // `hit_test` picks the topmost match on overlap (reverse iteration —
        // later in the vec wins). An unowned entry placed after the owned
        // button in the list, overlapping its rect, would out-rank it at
        // release: the raw hit-test returns the unowned node, that doesn't
        // equal the armed (owned) node, and the owned button's click never
        // fires. Scoping release to the topmost modal's `owned` set removes
        // the unowned entry from the hit-test entirely, so paint order
        // among *unowned* entries can no longer affect an *owned* button.
        let mut router = InputRouter::new();
        router.push_modal(
            NodeId::from_raw(1, 0),
            dialog_panel_rect(), // (200,200)-(500,400)
            vec![NodeId::from_raw(9, 0)],
        );
        let rect = Rect::new(Point::new(220.0, 220.0), Size::new(80.0, 30.0));
        // Node 77 (unowned) is listed *after* node 9 (owned) and overlaps
        // its rect exactly — it would win a raw, unscoped hit-test.
        let entries = vec![button_at(9, rect), button_at(77, rect)];
        router.route(&cursor_moved(240.0, 230.0), &entries, 1.0);

        let press = router.route(&mouse_input(ElementState::Pressed), &entries, 1.0);
        assert!(press.routed.is_consumed());

        let release = router.route(&mouse_input(ElementState::Released), &entries, 1.0);
        let click = release
            .click
            .expect("the owned button's click must fire despite the overlapping unowned entry");
        assert_eq!(click.node, NodeId::from_raw(9, 0));
    }

    #[test]
    fn opening_a_new_modal_between_press_and_release_cancels_the_covered_buttons_click() {
        // Regression: pressing a lower dialog's button arms it; if a *new*
        // modal then opens on top before the matching release, the armed
        // node belongs to a dialog that is no longer topmost. Release used
        // to hit-test the full, unscoped `hit_entries` — finding the
        // covered button again at the same cursor position and firing its
        // click even though another dialog now covers it. Re-scoping at
        // release to *whatever modal is topmost now* excludes that stale
        // target, cancelling the activation — while the release stays
        // `Consumed` either way, since mikui claimed the gesture at press.
        let mut router = InputRouter::new();
        let bottom_rect = Rect::new(Point::new(0.0, 0.0), Size::new(600.0, 600.0));
        router.push_modal(
            NodeId::from_raw(1, 0),
            bottom_rect,
            vec![NodeId::from_raw(5, 0)],
        );
        let entries = vec![button_at(
            5,
            Rect::new(Point::new(20.0, 20.0), Size::new(40.0, 20.0)),
        )];
        router.route(&cursor_moved(30.0, 25.0), &entries, 1.0);

        let press = router.route(&mouse_input(ElementState::Pressed), &entries, 1.0);
        assert!(press.routed.is_consumed());

        // Another dialog opens on top before the release arrives.
        router.push_modal(
            NodeId::from_raw(2, 0),
            dialog_panel_rect(),
            vec![NodeId::from_raw(10, 0)],
        );

        let release = router.route(&mouse_input(ElementState::Released), &entries, 1.0);
        assert!(
            release.click.is_none(),
            "the covered dialog's button must not fire once another modal has opened on top"
        );
        assert!(
            release.routed.is_consumed(),
            "the release still belongs to mikui — the gesture was claimed at press"
        );
    }

    // ---- review round 4: dismissing a dialog mid-press must cancel its
    // own armed control, not just lose it to a covering dialog ----

    #[test]
    fn escape_dismissing_a_dialog_mid_press_cancels_its_armed_buttons_click() {
        // Regression: press a dialog's own button (arms it, owned by the
        // only open dialog), then dismiss that *same* dialog with Escape
        // before releasing. `scope_to_topmost_modal` alone doesn't catch
        // this: once the dialog is closed, there is no modal left at all,
        // so release would fall back to hit-testing `hit_entries`
        // *unscoped* — and if the host hasn't yet dropped the dismissed
        // dialog's hit-test entries for this one event (a release landing
        // in the same frame the dialog closed), the button fires its
        // click through a dialog that no longer exists. `pop_modal`
        // cancels the pointer's arm itself when it belongs to the dialog
        // being closed, so this can't happen regardless of what
        // `hit_entries` still contains.
        let mut router = InputRouter::new();
        router.push_modal(
            NodeId::from_raw(1, 0),
            dialog_panel_rect(), // (200,200)-(500,400)
            vec![NodeId::from_raw(9, 0)],
        );
        let entries = vec![button_at(
            9,
            Rect::new(Point::new(220.0, 220.0), Size::new(80.0, 30.0)),
        )];
        router.route(&cursor_moved(240.0, 230.0), &entries, 1.0);

        let press = router.route(&mouse_input(ElementState::Pressed), &entries, 1.0);
        assert!(press.routed.is_consumed());
        assert_eq!(router.armed(), Some(NodeId::from_raw(9, 0)));

        let escape = router.route_key(
            PhysicalKey::Code(KeyCode::Escape),
            ElementState::Pressed,
            false,
        );
        assert!(escape.routed.is_consumed());
        assert!(router.top_modal().is_none(), "Escape dismissed the dialog");
        assert!(
            router.armed().is_none(),
            "dismissing the dialog cancels the press armed against its own button"
        );

        // The host still hands the dismissed dialog's hit entries to this
        // one release — the regression this test guards against is that
        // that alone must not be enough to fire the button.
        let release = router.route(&mouse_input(ElementState::Released), &entries, 1.0);
        assert!(
            release.click.is_none(),
            "a button dismissed mid-press must never fire on release"
        );
        assert!(
            release.routed.is_consumed(),
            "the release still belongs to mikui — the gesture was claimed at press"
        );
    }

    #[test]
    fn covered_dialogs_control_does_not_fire_while_another_dialog_is_on_top() {
        // Regression: node 5 belongs to the *bottom* dialog and sits at a
        // rect the *top* dialog's panel does not cover. Clicking it while
        // the top dialog is open must not fire the bottom dialog's action
        // — node 5 is not in the topmost (open) dialog's owned set — and
        // must be classified as a backdrop click against the top dialog
        // (outside its panel rect), dismissing it instead.
        let mut router = InputRouter::new();
        let bottom_rect = Rect::new(Point::new(0.0, 0.0), Size::new(600.0, 600.0));
        let top_rect = dialog_panel_rect(); // (200,200)-(500,400)
        let bottom_button = button_at(5, Rect::new(Point::new(10.0, 10.0), Size::new(40.0, 20.0)));
        router.push_modal(
            NodeId::from_raw(1, 0),
            bottom_rect,
            vec![NodeId::from_raw(5, 0)],
        );
        router.push_modal(NodeId::from_raw(2, 0), top_rect, Vec::new());

        let entries = vec![bottom_button];
        router.route(&cursor_moved(20.0, 15.0), &entries, 1.0);
        let press = router.route(&mouse_input(ElementState::Pressed), &entries, 1.0);
        assert!(press.routed.is_consumed());
        let release = router.route(&mouse_input(ElementState::Released), &entries, 1.0);
        assert!(
            release.click.is_none(),
            "the bottom dialog's own control must not fire while it's covered"
        );
        assert_eq!(
            router.top_modal(),
            Some(NodeId::from_raw(1, 0)),
            "the click, outside the top dialog's panel, is a backdrop click on the \
             topmost dialog — it closes the top dialog, leaving the bottom one open \
             (and still not having fired its control)"
        );
    }

    #[test]
    fn backdrop_click_closes_only_the_topmost_of_two_stacked_dialogs() {
        let mut router = InputRouter::new();
        let bottom_rect = Rect::new(Point::new(0.0, 0.0), Size::new(600.0, 600.0));
        let top_rect = dialog_panel_rect();
        router.push_modal(NodeId::from_raw(1, 0), bottom_rect, Vec::new());
        router.push_modal(NodeId::from_raw(2, 0), top_rect, Vec::new());

        // Inside the bottom dialog's (larger) rect, but outside the top
        // dialog's rect — a backdrop click relative to the topmost dialog.
        router.route(&cursor_moved(10.0, 10.0), &[], 1.0);
        let press = router.route(&mouse_input(ElementState::Pressed), &[], 1.0);
        assert!(press.routed.is_consumed());
        assert_eq!(
            router.top_modal(),
            Some(NodeId::from_raw(1, 0)),
            "closes exactly the topmost dialog, leaving the one beneath it open"
        );

        // A second backdrop click, now outside the remaining (bottom)
        // dialog's own rect, closes it too.
        router.route(&cursor_moved(700.0, 700.0), &[], 1.0);
        router.route(&mouse_input(ElementState::Pressed), &[], 1.0);
        assert!(router.top_modal().is_none());
    }

    // ---- #188: "Tab/gamepad focus cannot leave the open dialog while it's open" ----

    #[test]
    fn tab_cycles_forward_through_the_dialogs_own_controls_and_wraps() {
        let mut router = InputRouter::new();
        router.push_modal(
            NodeId::from_raw(1, 0),
            dialog_panel_rect(),
            vec![NodeId::from_raw(10, 0), NodeId::from_raw(11, 0)],
        );
        let entries = vec![
            button_at(
                10,
                Rect::new(Point::new(210.0, 210.0), Size::new(40.0, 20.0)),
            ),
            button_at(
                11,
                Rect::new(Point::new(260.0, 210.0), Size::new(40.0, 20.0)),
            ),
            // Not in the dialog's `owned` set, even though its rect sits
            // well inside `dialog_panel_rect()` — must never be focused by
            // Tab. Ownership, not geometry, decides membership (review).
            button_at(
                99,
                Rect::new(Point::new(400.0, 210.0), Size::new(40.0, 20.0)),
            ),
        ];

        let first = router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert!(first.routed.is_consumed());
        assert_eq!(router.trapped_focus_node(), Some(NodeId::from_raw(10, 0)));

        router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert_eq!(router.trapped_focus_node(), Some(NodeId::from_raw(11, 0)));

        // Wraps back to the first control, never landing on the
        // unowned node 99.
        router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert_eq!(router.trapped_focus_node(), Some(NodeId::from_raw(10, 0)));
    }

    #[test]
    fn tab_includes_an_owned_control_whose_rect_sits_outside_the_panel_rect() {
        // Complement of the above: ownership, not geometry, decides
        // membership in the other direction too. Node 10 is in the
        // dialog's `owned` set but its hit rect — a tooltip-offset button,
        // or a control a layout pass temporarily placed outside the
        // panel's current bounds — sits outside `dialog_panel_rect()`.
        // It must still be reachable by Tab.
        let mut router = InputRouter::new();
        router.push_modal(
            NodeId::from_raw(1, 0),
            dialog_panel_rect(), // (200,200)-(500,400)
            vec![NodeId::from_raw(10, 0)],
        );
        let entries = vec![button_at(
            10,
            Rect::new(Point::new(0.0, 0.0), Size::new(40.0, 20.0)),
        )];

        let outcome = router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert!(outcome.routed.is_consumed());
        assert_eq!(router.trapped_focus_node(), Some(NodeId::from_raw(10, 0)));
    }

    #[test]
    fn tab_never_focuses_a_covered_lower_dialogs_button_with_overlapping_dialogs() {
        // Review P2 exactly: node 5 belongs to the *bottom* (now covered)
        // dialog, and its hit rect's center happens to fall inside the
        // *top* dialog's panel rect. The original bug derived "in this
        // dialog's focus trap" from that geometric overlap, so node 5
        // would enter the topmost dialog's Tab cycle even though it isn't
        // one of its own controls. Scoping to the topmost dialog's
        // explicit `owned` set fixes this: Tab must only ever reach node
        // 10, never node 5.
        let mut router = InputRouter::new();
        let bottom_rect = Rect::new(Point::new(0.0, 0.0), Size::new(600.0, 600.0));
        let top_rect = dialog_panel_rect(); // (200,200)-(500,400)
        router.push_modal(
            NodeId::from_raw(1, 0),
            bottom_rect,
            vec![NodeId::from_raw(5, 0)],
        );
        router.push_modal(
            NodeId::from_raw(2, 0),
            top_rect,
            vec![NodeId::from_raw(10, 0)],
        );

        let entries = vec![
            // Bottom dialog's own button — its center (300,310) lies
            // inside the top dialog's panel rect.
            button_at(
                5,
                Rect::new(Point::new(280.0, 300.0), Size::new(40.0, 20.0)),
            ),
            button_at(
                10,
                Rect::new(Point::new(210.0, 210.0), Size::new(40.0, 20.0)),
            ),
        ];

        for _ in 0..3 {
            router.route_key_with_hits(
                PhysicalKey::Code(KeyCode::Tab),
                ElementState::Pressed,
                false,
                &entries,
            );
            assert_eq!(
                router.trapped_focus_node(),
                Some(NodeId::from_raw(10, 0)),
                "the covered dialog's button must never enter the topmost dialog's cycle"
            );
        }
    }

    #[test]
    fn shift_tab_cycles_backward_and_wraps_to_the_last_control() {
        let mut router = InputRouter::new();
        router.push_modal(
            NodeId::from_raw(1, 0),
            dialog_panel_rect(),
            vec![NodeId::from_raw(10, 0), NodeId::from_raw(11, 0)],
        );
        let entries = vec![
            button_at(
                10,
                Rect::new(Point::new(210.0, 210.0), Size::new(40.0, 20.0)),
            ),
            button_at(
                11,
                Rect::new(Point::new(260.0, 210.0), Size::new(40.0, 20.0)),
            ),
        ];
        router.route(&modifiers_changed(true), &[], 1.0);

        router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert_eq!(
            router.trapped_focus_node(),
            Some(NodeId::from_raw(11, 0)),
            "Shift+Tab from nothing focused lands on the last control"
        );

        router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert_eq!(router.trapped_focus_node(), Some(NodeId::from_raw(10, 0)));
    }

    #[test]
    fn tab_repeat_does_not_advance_the_focus_trap_twice() {
        let mut router = InputRouter::new();
        router.push_modal(
            NodeId::from_raw(1, 0),
            dialog_panel_rect(),
            vec![NodeId::from_raw(10, 0), NodeId::from_raw(11, 0)],
        );
        let entries = vec![
            button_at(
                10,
                Rect::new(Point::new(210.0, 210.0), Size::new(40.0, 20.0)),
            ),
            button_at(
                11,
                Rect::new(Point::new(260.0, 210.0), Size::new(40.0, 20.0)),
            ),
        ];

        router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert_eq!(router.trapped_focus_node(), Some(NodeId::from_raw(10, 0)));

        for _ in 0..3 {
            let repeat = router.route_key_with_hits(
                PhysicalKey::Code(KeyCode::Tab),
                ElementState::Pressed,
                true,
                &entries,
            );
            assert!(repeat.routed.is_consumed());
        }
        assert_eq!(
            router.trapped_focus_node(),
            Some(NodeId::from_raw(10, 0)),
            "OS key-repeats must not advance the trap further"
        );
    }

    #[test]
    fn tab_with_no_focusable_controls_still_traps_the_key() {
        let mut router = InputRouter::new();
        router.push_modal(NodeId::from_raw(1, 0), dialog_panel_rect(), Vec::new());

        let outcome = router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &[],
        );
        assert!(
            outcome.routed.is_consumed(),
            "Tab must not leak past an open dialog even with nothing to focus yet"
        );
        assert!(router.trapped_focus_node().is_none());
    }

    #[test]
    fn tab_falls_through_to_the_host_with_no_modal_open() {
        let mut router = InputRouter::new();
        let entries = vec![button_at(
            10,
            Rect::new(Point::new(210.0, 210.0), Size::new(40.0, 20.0)),
        )];

        let outcome = router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert!(
            outcome.routed.is_ignored(),
            "with nothing open, Tab is the host's own focus-traversal key"
        );
    }

    #[test]
    fn escape_still_closes_a_dialog_opened_after_tab_cycled_its_focus() {
        // Regression guard: Tab-cycling the trap must not leave state that
        // confuses the (independently-tested) Escape/backdrop paths.
        let mut router = InputRouter::new();
        router.push_modal(
            NodeId::from_raw(1, 0),
            dialog_panel_rect(),
            vec![NodeId::from_raw(10, 0)],
        );
        let entries = vec![button_at(
            10,
            Rect::new(Point::new(210.0, 210.0), Size::new(40.0, 20.0)),
        )];
        router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert!(router.trapped_focus_node().is_some());

        let escape = router.route_key(
            PhysicalKey::Code(KeyCode::Escape),
            ElementState::Pressed,
            false,
        );
        assert!(escape.routed.is_consumed());
        assert!(router.top_modal().is_none());
        assert!(
            router.trapped_focus_node().is_none(),
            "closing the dialog clears its focus-trap state"
        );
    }

    // ---- #271: generalized overlay stacking (popover on top of a dialog) ----

    /// A popover-sized rect that sits *inside* `dialog_panel_rect()`, so a
    /// click outside it but still inside the dialog is distinguishable from
    /// a click outside the dialog entirely.
    fn popover_rect() -> Rect {
        Rect::new(Point::new(220.0, 220.0), Size::new(60.0, 40.0))
    }

    #[test]
    fn escape_targets_a_popover_stacked_on_top_of_a_dialog_before_the_dialog() {
        // Acceptance criterion #4: only one dismissal scope is ever active
        // at a time when overlays stack.
        let mut router = InputRouter::new();
        router.push_modal(NodeId::from_raw(1, 0), dialog_panel_rect(), vec![]);
        router.push_overlay(
            NodeId::from_raw(2, 0),
            popover_rect(),
            vec![],
            DismissOn::popover(),
        );
        assert_eq!(router.top_modal(), Some(NodeId::from_raw(2, 0)));

        let first = router.route_key(
            PhysicalKey::Code(KeyCode::Escape),
            ElementState::Pressed,
            false,
        );
        assert!(first.routed.is_consumed());
        assert_eq!(
            router.top_modal(),
            Some(NodeId::from_raw(1, 0)),
            "Escape must dismiss only the popover, leaving the dialog open"
        );

        let second = router.route_key(
            PhysicalKey::Code(KeyCode::Escape),
            ElementState::Pressed,
            false,
        );
        assert!(second.routed.is_consumed());
        assert!(
            router.top_modal().is_none(),
            "a second Escape falls through to the now-topmost dialog"
        );
    }

    #[test]
    fn outside_press_dismisses_only_the_topmost_overlay_when_stacked() {
        let mut router = InputRouter::new();
        router.push_modal(NodeId::from_raw(1, 0), dialog_panel_rect(), vec![]);
        router.push_overlay(
            NodeId::from_raw(2, 0),
            popover_rect(),
            vec![],
            DismissOn::popover(),
        );

        // Inside the dialog's panel, but outside the popover's own rect.
        router.route(&cursor_moved(205.0, 205.0), &[], 1.0);
        router.route(&mouse_input(ElementState::Pressed), &[], 1.0);
        assert_eq!(
            router.top_modal(),
            Some(NodeId::from_raw(1, 0)),
            "the click dismisses only the popover"
        );

        // Now outside the (now-topmost) dialog's panel entirely.
        router.route(&cursor_moved(5.0, 5.0), &[], 1.0);
        router.route(&mouse_input(ElementState::Pressed), &[], 1.0);
        assert!(
            router.top_modal().is_none(),
            "the second click dismisses the dialog in turn"
        );
    }

    #[test]
    fn outside_press_cascades_through_nested_popovers_whose_click_landed_outside_both() {
        // Adversarial self-review (#271, this round): same cascade fix
        // as `notify_focus_moved`'s own dismiss branch above, applied
        // to a single outside press — a parent menu and its own
        // submenu, both `DismissOn::popover()`, the submenu positioned
        // away from the parent (a typical fly-out). A single click
        // landing outside both rects used to only dismiss the submenu;
        // the parent's own outside-press policy never got re-checked
        // against the very same click position.
        let parent = NodeId::from_raw(1, 0);
        let child = NodeId::from_raw(2, 0);
        let mut router = InputRouter::new();
        router.push_overlay(
            parent,
            Rect::new(Point::new(0.0, 0.0), Size::new(80.0, 40.0)),
            vec![],
            DismissOn::popover(),
        );
        router.push_overlay(
            child,
            Rect::new(Point::new(200.0, 200.0), Size::new(80.0, 40.0)),
            vec![],
            DismissOn::popover(),
        );

        router.route(&cursor_moved(500.0, 500.0), &[], 1.0);
        router.route(&mouse_input(ElementState::Pressed), &[], 1.0);

        assert!(
            router.top_modal().is_none(),
            "the click landed outside both — neither's own outside-press \
             policy is satisfied by the other still being open"
        );
    }

    #[test]
    fn outside_press_on_a_parents_own_control_dismisses_only_the_child_and_arms_nothing() {
        // The cascade above must stop the instant the click actually
        // lands on something the newly-exposed parent owns — that's
        // not "outside its scope" at all, so the parent survives.
        // Nothing new gets armed on it either: the original press only
        // ever armed whatever the *child* (the original topmost) was
        // scoped to.
        let parent = NodeId::from_raw(1, 0);
        let child = NodeId::from_raw(2, 0);
        let parent_button = NodeId::from_raw(10, 0);
        let mut router = InputRouter::new();
        router.push_overlay(
            parent,
            Rect::new(Point::new(0.0, 0.0), Size::new(80.0, 40.0)),
            vec![parent_button],
            DismissOn::popover(),
        );
        router.push_overlay(
            child,
            Rect::new(Point::new(200.0, 200.0), Size::new(80.0, 40.0)),
            vec![],
            DismissOn::popover(),
        );

        let hits = [button_at(
            10,
            Rect::new(Point::new(0.0, 0.0), Size::new(80.0, 40.0)),
        )];
        router.route(&cursor_moved(10.0, 10.0), &hits, 1.0);
        router.route(&mouse_input(ElementState::Pressed), &hits, 1.0);

        assert_eq!(
            router.top_modal(),
            Some(parent),
            "the click landed on the parent's own control — it survives"
        );
        assert!(
            router.armed().is_none(),
            "nothing on the parent was actually pressed through the \
             child's own scoped hit-test"
        );
    }

    #[test]
    fn notify_focus_moved_dismisses_a_popover_but_never_a_modal() {
        let mut router = InputRouter::new();
        router.push_modal(NodeId::from_raw(1, 0), dialog_panel_rect(), vec![]);
        assert_eq!(
            router.notify_focus_moved(None),
            None,
            "a modal's own Tab focus trap prevents focus from ever leaving it"
        );
        assert_eq!(router.top_modal(), Some(NodeId::from_raw(1, 0)));

        router.push_overlay(
            NodeId::from_raw(2, 0),
            popover_rect(),
            vec![],
            DismissOn::popover(),
        );
        assert_eq!(
            router.notify_focus_moved(Some(NodeId::from_raw(99, 0))),
            Some(NodeId::from_raw(2, 0)),
            "focus moving to an unrelated node dismisses the popover"
        );
        assert_eq!(router.top_modal(), Some(NodeId::from_raw(1, 0)));
    }

    #[test]
    fn notify_focus_moved_updates_a_modals_own_tab_position_instead_of_ignoring_it() {
        // Review, this round: a dialog with controls A, B, C. Tab to A,
        // then a pointer click (or anything else that isn't Tab) moves
        // real focus onto B — `notify_focus_moved(Some(b))` is how a
        // host reports that. Before this round, the modal branch
        // returned immediately without touching `trap_focus`, so the
        // next Tab resumed from A (where Tab itself last left it) and
        // landed on B again, instead of advancing from B (where focus
        // visibly is now) onto C.
        let a = NodeId::from_raw(10, 0);
        let b = NodeId::from_raw(11, 0);
        let c = NodeId::from_raw(12, 0);
        let entries = [
            button_at(10, Rect::new(Point::new(10.0, 10.0), Size::new(20.0, 20.0))),
            button_at(11, Rect::new(Point::new(40.0, 10.0), Size::new(20.0, 20.0))),
            button_at(12, Rect::new(Point::new(70.0, 10.0), Size::new(20.0, 20.0))),
        ];
        let mut router = InputRouter::new();
        router.push_modal(NodeId::from_raw(1, 0), dialog_panel_rect(), vec![a, b, c]);

        router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert_eq!(router.trapped_focus_node(), Some(a), "first Tab enters A");

        assert_eq!(
            router.notify_focus_moved(Some(b)),
            None,
            "a modal never dismisses on focus moving between its own controls"
        );

        router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert_eq!(
            router.trapped_focus_node(),
            Some(c),
            "must advance from B, where focus actually moved to, onto C — \
             not resume from the stale A and land back on B"
        );
    }

    #[test]
    fn notify_focus_moved_dismissing_a_popover_lands_on_the_real_focus_destination_not_the_triggers_old_position(
    ) {
        // Review, this round: a dialog with controls A and B, and a
        // popover opened from A. Reporting that focus moved to B
        // (`notify_focus_moved(Some(b))`) dismisses the popover (B is
        // outside its own owned set, so this is a real focus-loss) —
        // but `dismiss_top` -> `pop_overlay_with_trigger` always
        // restores the dismissed entry's own *trigger* (A) onto
        // `trap_focus`, even though focus is actually on B right now,
        // the very reason this dismissed in the first place. The next
        // Tab would then revisit B (advancing from the stale A) instead
        // of moving past it.
        let a = NodeId::from_raw(10, 0);
        let b = NodeId::from_raw(11, 0);
        let popover = NodeId::from_raw(2, 0);
        let mut router = InputRouter::new();
        router.push_modal(NodeId::from_raw(1, 0), dialog_panel_rect(), vec![a, b]);
        router.push_overlay_with_trigger(popover, popover_rect(), vec![], DismissOn::popover(), a);

        assert_eq!(
            router.notify_focus_moved(Some(b)),
            Some(popover),
            "focus moving to B, outside the popover's own owned set, \
             dismisses it"
        );
        assert_eq!(
            router.trapped_focus_node(),
            Some(b),
            "must land on B, where focus actually went, not A — the \
             dismissed popover's own trigger"
        );
        // Review, this round: `trapped_focus_node` agreeing with B is
        // only half the contract — a bound `OverlayBinding::
        // sync_after_route` reads `take_dismissed_for`, not
        // `trapped_focus_node`, to decide where to refocus the host.
        // That queue entry was pushed by `dismiss_top` carrying the
        // popover's own naive trigger (A) before `trap_focus` above was
        // ever corrected, so without `canonicalize_cascade_dismissal_
        // triggers` reconciling it too, the binding would still tell
        // the host to refocus A.
        assert_eq!(
            router.take_dismissed_for(popover),
            Some(Some(b)),
            "a bound OverlayBinding::sync_after_route must also \
             refocus B, not resurrect the popover's own stale trigger A"
        );
    }

    #[test]
    fn notify_focus_moved_dismissing_a_top_level_popover_lands_on_the_real_destination_even_with_the_stack_left_empty(
    ) {
        // Review, this round: a top-level popover opened from a plain
        // page-level button A — nothing else is open, so once it
        // dismisses, the stack is empty. Reporting that focus moved to
        // another plain page-level control B (`notify_focus_moved(Some(b))`)
        // used to only prefer B over A when some *surviving* overlay's
        // own `owned` set contained it — true for a dialog's own other
        // control (the sibling test above), but never true here, since
        // nothing survives to own anything at all. The stale fallback
        // then queued A as the refocus destination even though B is
        // exactly where the host already said focus is.
        let a = NodeId::from_raw(10, 0);
        let b = NodeId::from_raw(11, 0);
        let popover = NodeId::from_raw(2, 0);
        let mut router = InputRouter::new();
        router.push_overlay_with_trigger(popover, popover_rect(), vec![], DismissOn::popover(), a);

        assert_eq!(router.notify_focus_moved(Some(b)), Some(popover));
        assert!(
            router.top_modal().is_none(),
            "nothing survives the dismissal"
        );
        assert_eq!(
            router.take_dismissed_for(popover),
            Some(Some(b)),
            "must refocus B, where focus actually went, not A — the \
             dismissed popover's own trigger — just because nothing \
             still open happens to own B"
        );
    }

    #[test]
    fn notify_focus_moved_dismissing_a_popover_keeps_the_refocus_destination_inside_a_surviving_modals_scope(
    ) {
        // Review, this round: the sibling case the test above doesn't
        // cover — a popover opened from a dialog *button*, with the
        // dialog itself still open underneath. Reporting that focus
        // moved to a plain page-level control entirely outside the
        // dialog used to be trusted outright as the popover's refocus
        // destination, even though the dialog still traps focus and
        // that page control is outside its scope. A host following
        // that destination would place real DOM focus behind the
        // dialog while the router still thinks the dialog owns it.
        let button_a = NodeId::from_raw(10, 0);
        let dialog = NodeId::from_raw(1, 0);
        let popover = NodeId::from_raw(2, 0);
        let page_control = NodeId::from_raw(99, 0);
        let mut router = InputRouter::new();
        router.push_modal(dialog, dialog_panel_rect(), vec![button_a]);
        router.push_overlay_with_trigger(
            popover,
            popover_rect(),
            vec![],
            DismissOn::popover(),
            button_a,
        );

        assert_eq!(router.notify_focus_moved(Some(page_control)), Some(popover));
        assert_eq!(
            router.top_modal(),
            Some(dialog),
            "the dialog survives the popover's dismissal"
        );
        assert_eq!(
            router.take_dismissed_for(popover),
            Some(Some(button_a)),
            "the dialog still traps focus — the destination must stay \
             inside its own scope (the button that opened the popover), \
             not the outside page control the host reported"
        );
    }

    #[test]
    fn notify_focus_moved_dismissing_a_popover_updates_trap_focus_through_a_persistent_overlays_delegation(
    ) {
        // Adversarial self-review, a later round: `trap_focus`'s own
        // update right after a dismissal checked only the surviving
        // top entry's `owned` set — the same too-narrow scope
        // `push_overlay_entry`'s refresh check had. A persistent
        // (`DismissOn::none()`) overlay sits on top of a modal dialog;
        // a popover opens from it and dismisses on its own focus loss.
        // The reported destination lands on the *dialog's* own
        // control, delegated to through the persistent overlay — just
        // as real a Tab position as one the surviving top entry owns
        // outright.
        let btn = NodeId::from_raw(10, 0);
        let dialog = NodeId::from_raw(1, 0);
        let overlay = NodeId::from_raw(2, 0);
        let popover = NodeId::from_raw(3, 0);
        let mut router = InputRouter::new();
        router.push_modal(dialog, dialog_panel_rect(), vec![btn]);
        router.push_overlay(overlay, popover_rect(), vec![], DismissOn::none());
        router.push_overlay_with_trigger(
            popover,
            popover_rect(),
            vec![],
            DismissOn::popover(),
            NodeId::from_raw(99, 0),
        );

        assert_eq!(router.notify_focus_moved(Some(btn)), Some(popover));
        assert_eq!(
            router.trapped_focus_node(),
            Some(btn),
            "the surviving persistent overlay delegates Tab into the \
             dialog beneath it — the destination lands there"
        );
    }

    #[test]
    fn notify_focus_moved_dismissing_a_popover_to_a_plain_page_control_releases_ordinary_keys() {
        // Review (#271, this round): a persistent (`DismissOn::none()`)
        // overlay sits alone (no modal anywhere); a popover opens from
        // one of its own controls and dismisses when focus moves to a
        // *plain page input* outside everything mikui owns.
        // `last_dismissed`'s own destination already reports that page
        // input correctly (`in_scope`'s `!has_modal()` leg) — but
        // nothing told the surviving persistent overlay's own
        // `trap_focus`/`boundary_crossed` that there's nothing left for
        // *it* to trap either, so `decide_key_press`'s "an open overlay
        // claims every other key" gate kept consuming keystrokes meant
        // for that page input.
        let overlay_control = NodeId::from_raw(20, 0);
        let overlay = NodeId::from_raw(1, 0);
        let popover = NodeId::from_raw(2, 0);
        let mut router = InputRouter::new();
        router.push_overlay(
            overlay,
            popover_rect(),
            vec![overlay_control],
            DismissOn::none(),
        );
        router.push_overlay_with_trigger(
            popover,
            popover_rect(),
            vec![],
            DismissOn::popover(),
            overlay_control,
        );

        assert_eq!(
            router.notify_focus_moved(Some(NodeId::from_raw(99, 0))),
            Some(popover)
        );
        assert_eq!(
            router.decide_key_press(&RouterKey::Other("KeyA".to_string()), &[]),
            Routed::Ignored,
            "focus genuinely left the surviving overlay for a plain page \
             control — it has nothing left to trap a key for, and must \
             release it to the host rather than consuming it"
        );
    }

    #[test]
    fn notify_focus_moved_cascades_through_nested_popovers_that_all_lost_focus_to_the_same_destination(
    ) {
        // Review (#271, this round): a submenu (`DismissOn::popover()`)
        // opened from its own parent menu's item, that parent *also*
        // `DismissOn::popover()`, no modal anywhere. Reporting focus on
        // a plain page button outside both used to only dismiss the
        // child — the exposed parent's own focus-loss policy never got
        // re-checked against that same destination, so it stayed open
        // (and, worse, had `boundary_crossed` set on it, which made
        // every subsequent Tab return early before ever re-checking
        // the parent's policy either — see `tab_boundary_already_
        // crossed`'s own gate in `decide_tab_press`).
        let parent_item = NodeId::from_raw(20, 0);
        let parent = NodeId::from_raw(1, 0);
        let child = NodeId::from_raw(2, 0);
        let page_button = NodeId::from_raw(99, 0);
        let mut router = InputRouter::new();
        router.push_overlay(
            parent,
            popover_rect(),
            vec![parent_item],
            DismissOn::popover(),
        );
        router.push_overlay_with_trigger(
            child,
            popover_rect(),
            vec![],
            DismissOn::popover(),
            parent_item,
        );

        let dismissed = router.notify_focus_moved(Some(page_button));

        assert!(
            router.top_modal().is_none(),
            "focus landed outside both — neither's own focus-loss policy \
             is satisfied by the other still being open, so both must go"
        );
        assert_eq!(
            dismissed,
            Some(parent),
            "the outermost (last) entry this cascade dismissed is the \
             call's own final outcome, not the child dismissed first"
        );
        assert_eq!(
            router.take_dismissed_for(child),
            Some(Some(page_button)),
            "the child's own destination is the real one the host reported"
        );
        assert_eq!(
            router.take_dismissed_for(parent),
            Some(Some(page_button)),
            "the parent must be queued too — it was exposed by the same \
             cascade and lost focus to the very same destination"
        );
    }

    // ---- focus-loss dismissal must actually be wired to a real focus
    // event, not just reachable via `notify_focus_moved` with no
    // production caller. ----

    #[test]
    fn window_focus_loss_dismisses_a_popover_via_the_shared_policy() {
        let mut router = InputRouter::new();
        router.push_overlay(
            NodeId::from_raw(1, 0),
            popover_rect(),
            vec![],
            DismissOn::popover(),
        );
        router.route(&WindowEvent::Focused(false), &[], 1.0);
        assert!(
            router.top_modal().is_none(),
            "losing window focus must dismiss a popover-style overlay \
             through the shared focus-loss policy, not just cancel \
             pointer state"
        );
    }

    #[test]
    fn window_focus_loss_never_dismisses_a_modal() {
        let mut router = InputRouter::new();
        router.push_modal(NodeId::from_raw(1, 0), dialog_panel_rect(), vec![]);
        router.route(&WindowEvent::Focused(false), &[], 1.0);
        assert_eq!(
            router.top_modal(),
            Some(NodeId::from_raw(1, 0)),
            "a modal's own Tab focus trap means it never dismisses on \
             focus loss — DismissOn::modal opts out of this leg"
        );
    }

    #[test]
    fn window_focus_loss_cascades_through_every_stacked_popover() {
        let mut router = InputRouter::new();
        router.push_overlay(
            NodeId::from_raw(1, 0),
            popover_rect(),
            vec![],
            DismissOn::popover(),
        );
        router.push_overlay(
            NodeId::from_raw(2, 0),
            popover_rect(),
            vec![],
            DismissOn::popover(),
        );
        router.route(&WindowEvent::Focused(false), &[], 1.0);
        assert!(
            router.top_modal().is_none(),
            "one window losing focus dismisses every stacked popover-\
             style entry, the same cascade decide_tab_press already does \
             for a Tab press — not just the topmost one"
        );
    }

    #[test]
    fn window_focus_loss_queues_the_dismissal_for_a_bound_overlays_sync() {
        let mut router = InputRouter::new();
        router.push_overlay_with_trigger(
            NodeId::from_raw(1, 0),
            popover_rect(),
            vec![],
            DismissOn::popover(),
            NodeId::from_raw(2, 0),
        );
        router.route(&WindowEvent::Focused(false), &[], 1.0);
        assert_eq!(
            router.take_dismissed(),
            Some((NodeId::from_raw(1, 0), Some(NodeId::from_raw(2, 0)))),
            "a focus-loss dismissal must queue onto last_dismissed the \
             same as every other internal dismissal path, so a bound \
             OverlayBinding's own sync_after_route — already called \
             after every route()/route_key_with_hits() call — picks it \
             up with no further wiring"
        );
    }

    // ---- popping a nested non-modal entry must restore the parent's own
    // Tab-trap position to the trigger it was opened from, not strand it
    // at None. ----

    #[test]
    fn escape_dismissing_a_nested_popover_restores_the_dialogs_trap_focus_to_its_trigger() {
        let mut router = InputRouter::new();
        let trigger = NodeId::from_raw(10, 0);
        router.push_modal(NodeId::from_raw(1, 0), dialog_panel_rect(), vec![trigger]);
        let entries = vec![button_at(
            10,
            Rect::new(Point::new(210.0, 210.0), Size::new(40.0, 20.0)),
        )];
        router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert_eq!(router.trapped_focus_node(), Some(trigger));

        // Opening a popover from the now-focused trigger clears the trap
        // — it's scoped to whatever is topmost, and the popover just
        // became that (`push_overlay_entry`'s own doc).
        router.push_overlay_with_trigger(
            NodeId::from_raw(2, 0),
            popover_rect(),
            vec![],
            DismissOn::popover(),
            trigger,
        );
        assert_eq!(router.trapped_focus_node(), None);

        let escape = router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Escape),
            ElementState::Pressed,
            false,
            &[],
        );
        assert!(escape.routed.is_consumed());
        assert_eq!(router.top_modal(), Some(NodeId::from_raw(1, 0)));
        assert_eq!(
            router.trapped_focus_node(),
            Some(trigger),
            "closing the nested popover must restore the dialog's own \
             Tab-trap position to the trigger it was opened from, not \
             leave it stranded at None — keyboard activation (e.g. \
             Enter/Space on whatever trapped_focus_node reports) must \
             still target the trigger"
        );
    }

    #[test]
    fn popping_an_overlay_whose_trigger_is_not_owned_by_the_newly_topmost_entry_does_not_restore_it(
    ) {
        let mut router = InputRouter::new();
        let unrelated_trigger = NodeId::from_raw(99, 0);
        // A dialog underneath that does *not* own `unrelated_trigger` —
        // e.g. the popover was opened from a HUD control outside any
        // dialog, and a modal happened to open on top of it afterward.
        router.push_modal(
            NodeId::from_raw(1, 0),
            dialog_panel_rect(),
            vec![NodeId::from_raw(10, 0)],
        );
        router.push_overlay_with_trigger(
            NodeId::from_raw(2, 0),
            popover_rect(),
            vec![],
            DismissOn::popover(),
            unrelated_trigger,
        );
        router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Escape),
            ElementState::Pressed,
            false,
            &[],
        );
        assert_eq!(router.top_modal(), Some(NodeId::from_raw(1, 0)));
        assert_eq!(
            router.trapped_focus_node(),
            None,
            "the trigger isn't part of the newly-topmost dialog's own \
             owned set, so restoring it would wrongly let Tab-trap \
             cycling land on a node this dialog doesn't own"
        );
    }

    #[test]
    fn tab_shift_tab_and_focus_loss_across_popover_nested_modal_scenarios() {
        // Table-driven coverage: four scenarios checked together for
        // both Tab directions — a popover inside a dialog, two nested
        // popovers with nothing focusable, a modal dialog alone, and a
        // popover dismissed by the whole window losing focus (run under
        // both Shift states, not Tab directions — there's no key press
        // to have a direction — to prove `route_modifiers_changed`'s own
        // doc comment's claim that focus loss never reads `shift_held`).
        // Popovers are opened through the real `components::
        // OverlayBinding`, not a raw `push_overlay_with_trigger` call,
        // and each case checks `sync_after_route`'s own return value
        // (what a host is told to refocus) and whether the key was
        // consumed, not just the router's internal `trapped_focus_node`/
        // `top_modal` state: those two can already be right while
        // `sync_after_route` still reports something stale (see
        // `sync_after_route_returns_the_tab_cascades_own_further_landing_not_the_stale_trigger`'s
        // dedicated test, same bug this table also happens to cover for
        // the popover-inside-dialog rows).
        //
        // `a`/`t`/`b`: three Tab-focusable dialog controls, with `t`
        // (not `a`, the first) as the popover's own trigger, so a
        // forward and a backward Tab from the restored trigger land on
        // two different, identifiable controls rather than
        // coincidentally agreeing.
        let dialog = NodeId::from_raw(1, 0);
        let a = NodeId::from_raw(10, 0);
        let t = NodeId::from_raw(11, 0);
        let b = NodeId::from_raw(12, 0);
        let popover_node = NodeId::from_raw(2, 0);
        let popover2_node = NodeId::from_raw(3, 0);

        enum Scenario {
            PopoverInsideDialog,
            NestedPopovers,
            ModalDialogAlone,
            FocusLoss,
        }

        struct Case {
            name: &'static str,
            scenario: Scenario,
            shift: bool,
            expect_top: Option<NodeId>,
            expect_trap: Option<NodeId>,
            // One entry per `OverlayBinding` this scenario opens, in the
            // order opened — `sync_after_route`'s own return value for
            // each, `None` when that binding's entry was never
            // dismissed this event.
            expect_refocus: Vec<Option<NodeId>>,
            expect_consumed: Option<bool>,
        }

        let cases = [
            Case {
                name: "popover inside dialog, Tab",
                scenario: Scenario::PopoverInsideDialog,
                shift: false,
                expect_top: Some(dialog),
                expect_trap: Some(b),
                expect_refocus: vec![Some(b)],
                expect_consumed: Some(true),
            },
            Case {
                name: "popover inside dialog, Shift+Tab",
                scenario: Scenario::PopoverInsideDialog,
                shift: true,
                expect_top: Some(dialog),
                expect_trap: Some(a),
                expect_refocus: vec![Some(a)],
                expect_consumed: Some(true),
            },
            Case {
                name: "nested popovers, Tab",
                scenario: Scenario::NestedPopovers,
                shift: false,
                expect_top: None,
                expect_trap: None,
                // Both converge on `lower`'s own trigger (a) — the one
                // dismissed last in the cascade — not each its own; see
                // `canonicalize_cascade_dismissal_triggers`'s own doc.
                expect_refocus: vec![Some(a), Some(a)],
                expect_consumed: Some(false),
            },
            Case {
                name: "nested popovers, Shift+Tab",
                scenario: Scenario::NestedPopovers,
                shift: true,
                expect_top: None,
                expect_trap: None,
                expect_refocus: vec![Some(a), Some(a)],
                expect_consumed: Some(false),
            },
            Case {
                name: "modal dialog alone, Tab",
                scenario: Scenario::ModalDialogAlone,
                shift: false,
                expect_top: Some(dialog),
                expect_trap: Some(a),
                expect_refocus: vec![],
                expect_consumed: Some(true),
            },
            Case {
                name: "modal dialog alone, Shift+Tab",
                scenario: Scenario::ModalDialogAlone,
                shift: true,
                expect_top: Some(dialog),
                expect_trap: Some(b),
                expect_refocus: vec![],
                expect_consumed: Some(true),
            },
            Case {
                name: "focus loss, Shift not held",
                scenario: Scenario::FocusLoss,
                shift: false,
                expect_top: None,
                expect_trap: None,
                expect_refocus: vec![Some(a)],
                expect_consumed: None,
            },
            Case {
                name: "focus loss, Shift held",
                scenario: Scenario::FocusLoss,
                shift: true,
                expect_top: None,
                expect_trap: None,
                expect_refocus: vec![Some(a)],
                expect_consumed: None,
            },
        ];

        for case in cases {
            let mut router = InputRouter::new();
            let bindings: Vec<crate::components::OverlayBinding>;
            let entries: Vec<HitTestEntry>;

            match case.scenario {
                Scenario::PopoverInsideDialog => {
                    router.push_modal(dialog, dialog_panel_rect(), vec![a, t, b]);
                    let popover = crate::components::OverlayBinding::new(popover_node, t);
                    popover.open(&mut router, popover_rect(), vec![]);
                    bindings = vec![popover];
                    entries = vec![
                        button_at(10, Rect::new(Point::new(10.0, 10.0), Size::new(20.0, 20.0))),
                        button_at(11, Rect::new(Point::new(40.0, 10.0), Size::new(20.0, 20.0))),
                        button_at(12, Rect::new(Point::new(70.0, 10.0), Size::new(20.0, 20.0))),
                    ];
                }
                Scenario::NestedPopovers => {
                    let lower = crate::components::OverlayBinding::new(popover_node, a);
                    lower.open(&mut router, popover_rect(), vec![]);
                    let upper = crate::components::OverlayBinding::new(popover2_node, t);
                    upper.open(&mut router, popover_rect(), vec![]);
                    bindings = vec![lower, upper];
                    entries = vec![];
                }
                Scenario::ModalDialogAlone => {
                    router.push_modal(dialog, dialog_panel_rect(), vec![a, t, b]);
                    bindings = vec![];
                    entries = vec![
                        button_at(10, Rect::new(Point::new(10.0, 10.0), Size::new(20.0, 20.0))),
                        button_at(11, Rect::new(Point::new(40.0, 10.0), Size::new(20.0, 20.0))),
                        button_at(12, Rect::new(Point::new(70.0, 10.0), Size::new(20.0, 20.0))),
                    ];
                }
                Scenario::FocusLoss => {
                    let popover = crate::components::OverlayBinding::new(popover_node, a);
                    popover.open(&mut router, popover_rect(), vec![]);
                    bindings = vec![popover];
                    entries = vec![];
                }
            }

            router.route_modifiers_changed(case.shift);
            let outcome = if matches!(case.scenario, Scenario::FocusLoss) {
                router.route_focus_lost();
                None
            } else {
                Some(
                    router
                        .route_keyboard(RouterKey::Tab, true, false, &entries)
                        .routed
                        .is_consumed(),
                )
            };

            assert_eq!(outcome, case.expect_consumed, "{}: key consumed", case.name);
            assert_eq!(
                router.top_modal(),
                case.expect_top,
                "{}: top_modal",
                case.name
            );
            assert_eq!(
                router.trapped_focus_node(),
                case.expect_trap,
                "{}: trapped_focus_node",
                case.name
            );
            assert_eq!(
                bindings.len(),
                case.expect_refocus.len(),
                "{}: expect_refocus must cover every binding this scenario opened",
                case.name
            );
            for (binding, expected) in bindings.iter().zip(case.expect_refocus) {
                assert_eq!(
                    binding.sync_after_route(&mut router),
                    expected.map(|refocus| crate::components::RouteDismissal {
                        refocus: Some(refocus)
                    }),
                    "{}: sync_after_route",
                    case.name
                );
            }
        }
    }

    #[test]
    fn tab_dismisses_a_non_modal_overlay_with_nothing_focusable() {
        let mut router = InputRouter::new();
        router.push_overlay(
            NodeId::from_raw(1, 0),
            popover_rect(),
            vec![],
            DismissOn::popover(),
        );
        let tab = router.route_key(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
        );
        assert!(
            !tab.routed.is_consumed(),
            "nothing claims this Tab once the (now-dismissed) popover is gone"
        );
        assert!(router.top_modal().is_none());
    }

    #[test]
    fn tab_cycles_inside_a_non_modal_overlay_then_dismisses_past_the_last_control() {
        let entries = [
            button_at(
                10,
                Rect::new(Point::new(220.0, 220.0), Size::new(40.0, 20.0)),
            ),
            button_at(
                11,
                Rect::new(Point::new(220.0, 245.0), Size::new(40.0, 20.0)),
            ),
        ];
        let mut router = InputRouter::new();
        router.push_overlay(
            NodeId::from_raw(1, 0),
            popover_rect(),
            vec![NodeId::from_raw(10, 0), NodeId::from_raw(11, 0)],
            DismissOn::popover(),
        );

        let first = router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert!(first.routed.is_consumed());
        assert_eq!(router.trapped_focus_node(), Some(NodeId::from_raw(10, 0)));
        assert!(
            router.top_modal().is_some(),
            "still open after cycling onto its first control"
        );

        let second = router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert!(second.routed.is_consumed());
        assert_eq!(router.trapped_focus_node(), Some(NodeId::from_raw(11, 0)));
        assert!(
            router.top_modal().is_some(),
            "still open on its last control"
        );

        let third = router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert!(
            !third.routed.is_consumed(),
            "Tab past the last control dismisses and falls through, unlike a modal's wrap"
        );
        assert!(router.top_modal().is_none());
    }

    #[test]
    fn tab_dismissing_a_non_modal_overlay_also_clears_a_dangling_text_focus_claim() {
        // A text control inside a popover (e.g. a combobox's own filter
        // input) holding `text_focus` — composing into it claims every
        // key, same as any other text field (`decide_key_press`'s own
        // final fallback). When Tab crosses this popover's own boundary
        // and dismisses it, the control the host's `focus_text` call
        // named is gone right along with it; nothing else clears the
        // claim, since the host only calls `blur_text` on its own
        // blur/click-elsewhere paths, never because the router
        // autonomously dismissed the entry the control lived in.
        let entries = [button_at(
            10,
            Rect::new(Point::new(220.0, 220.0), Size::new(40.0, 20.0)),
        )];
        let mut router = InputRouter::new();
        router.push_overlay(
            NodeId::from_raw(1, 0),
            popover_rect(),
            vec![NodeId::from_raw(10, 0)],
            DismissOn::popover(),
        );
        router.focus_text(NodeId::from_raw(10, 0));

        let first = router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert!(first.routed.is_consumed());
        assert_eq!(router.trapped_focus_node(), Some(NodeId::from_raw(10, 0)));

        let second = router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert!(
            router.top_modal().is_none(),
            "the popover must have dismissed"
        );
        assert!(
            !router.is_text_focused(),
            "the dismissed control's own text-focus claim must not linger"
        );
        assert!(
            !second.routed.is_consumed(),
            "a stale text-focus claim on a now-gone control must not swallow \
             the Tab that should fall through to native traversal"
        );
    }

    #[test]
    fn remove_overlay_with_trigger_releases_a_covered_entrys_own_text_focus_claim() {
        // Review, this round: a text field inside a *parent* overlay
        // holds `text_focus` (a combobox's own filter input, say), then
        // a *child* overlay opens on top of it, covering it. Removing
        // the parent directly by identity (`OverlayBinding::
        // sync_after_close`, closing it programmatically while the
        // child stays open) used to only release `text_focus`/the armed
        // pointer when the removed entry was topmost — gating that the
        // same way `trap_focus` is correctly gated left the parent's
        // own text field still claiming every key even once the child
        // covering it later closed too: the parent's own removal
        // skipped the check (not topmost), and the child's own removal
        // only ever checks *its own* `owned` set, never the parent's.
        let text_field = NodeId::from_raw(10, 0);
        let parent = NodeId::from_raw(1, 0);
        let child = NodeId::from_raw(2, 0);
        let mut router = InputRouter::new();
        router.push_overlay_with_trigger(
            parent,
            popover_rect(),
            vec![text_field],
            DismissOn::popover(),
            NodeId::from_raw(99, 0),
        );
        router.focus_text(text_field);
        router.push_overlay_with_trigger(
            child,
            popover_rect(),
            vec![],
            DismissOn::popover(),
            NodeId::from_raw(98, 0),
        );
        assert_eq!(router.top_modal(), Some(child), "child covers parent");

        router.remove_overlay_with_trigger(parent);

        assert!(
            !router.is_text_focused(),
            "the parent's own text-focus claim must be released even \
             though it wasn't the topmost entry when it was removed"
        );
        assert_eq!(
            router.top_modal(),
            Some(child),
            "the still-open child above it must be untouched"
        );
    }

    #[test]
    fn remove_overlay_with_trigger_reports_no_refocus_destination_while_a_dialog_above_it_stays_active(
    ) {
        // Review, this round: a menu opened from a plain page button,
        // then a dialog opened above it. The menu closes
        // programmatically (`sync_after_close`, not a router-decided
        // dismissal) while the dialog stays open above it. Returning
        // the menu's own trigger — the page button — as a refocus
        // destination used to send a host's real focus outside the
        // still-active dialog; removing a *covered* entry must leave
        // focus exactly where it already is, with whatever's genuinely
        // active, not jump to a trigger that isn't in control of focus
        // anymore.
        let page_button = NodeId::from_raw(99, 0);
        let menu = NodeId::from_raw(1, 0);
        let dialog = NodeId::from_raw(2, 0);
        let mut router = InputRouter::new();
        router.push_overlay_with_trigger(
            menu,
            popover_rect(),
            vec![],
            DismissOn::popover(),
            page_button,
        );
        router.push_modal(dialog, dialog_panel_rect(), vec![]);
        assert_eq!(router.top_modal(), Some(dialog), "dialog covers the menu");

        assert_eq!(
            router.remove_overlay_with_trigger(menu),
            Some(None),
            "the dialog above it is still active — no refocus \
             destination, not the menu's own page-level trigger"
        );
        assert_eq!(
            router.top_modal(),
            Some(dialog),
            "the dialog itself is untouched by the menu's removal"
        );
    }

    #[test]
    fn re_pushing_a_covered_dialogs_shrunk_owned_set_releases_state_referencing_the_dropped_control(
    ) {
        // Review, this round: a text field inside a dialog holds
        // `text_focus`; a popover opens from that same field (its own
        // trigger). The dialog then refreshes — re-pushed (same node,
        // `OverlayStack::push`'s own dedup replaces it in place) with a
        // new `owned` set that no longer includes the field, while the
        // popover stays open above it. Closing the popover used to
        // return the now-dropped field as its own refocus destination
        // (the popover's own `trigger`, never invalidated by the
        // dialog's in-place replace); closing the dialog afterward then
        // left `focused_text_node()` still pointing at it, consuming
        // every subsequent ordinary key.
        let text_field = NodeId::from_raw(10, 0);
        let other = NodeId::from_raw(11, 0);
        let dialog = NodeId::from_raw(1, 0);
        let popover = NodeId::from_raw(2, 0);
        let mut router = InputRouter::new();
        router.push_modal(dialog, dialog_panel_rect(), vec![text_field, other]);
        router.focus_text(text_field);
        router.push_overlay_with_trigger(
            popover,
            popover_rect(),
            vec![],
            DismissOn::popover(),
            text_field,
        );

        // The dialog refreshes with the field dropped from its own layout.
        router.push_modal(dialog, dialog_panel_rect(), vec![other]);

        let outcome = router.route_keyboard(RouterKey::Escape, true, false, &[]);
        assert!(outcome.routed.is_consumed());
        assert_eq!(
            router.take_dismissed_for(popover),
            Some(None),
            "the field is gone from the dialog's own layout — nowhere \
             valid to land focus, not the popover's own stale trigger"
        );

        let outcome = router.route_keyboard(RouterKey::Escape, true, false, &[]);
        assert!(outcome.routed.is_consumed());
        assert!(
            !router.is_text_focused(),
            "the dropped field's own text-focus claim must not survive \
             the dialog's refresh"
        );
    }

    #[test]
    fn removing_a_covered_modal_releases_a_trap_focus_delegated_into_it() {
        // Review, this round: a `DismissOn::none()` overlay opened on
        // top of a modal dialog — Tab delegates into the covered modal
        // regardless (`notify_focus_moved`'s `nearest_modal_owned` leg,
        // exercised here through a reported focus move rather than an
        // actual Tab press). Removing the dialog directly by identity,
        // while the opted-out overlay stays topmost (`was_top` false,
        // so `trap_focus`'s own recompute above never runs), used to
        // leave `trapped_focus_node()` reporting a button that no
        // longer exists anywhere in the stack.
        let btn = NodeId::from_raw(10, 0);
        let dialog = NodeId::from_raw(1, 0);
        let overlay = NodeId::from_raw(2, 0);
        let mut router = InputRouter::new();
        router.push_modal(dialog, dialog_panel_rect(), vec![btn]);
        router.push_overlay(overlay, popover_rect(), vec![], DismissOn::none());

        assert_eq!(
            router.notify_focus_moved(Some(btn)),
            None,
            "the opted-out overlay doesn't dismiss on focus loss"
        );
        assert_eq!(
            router.trapped_focus_node(),
            Some(btn),
            "Tab delegates into the covered modal regardless"
        );

        router.remove_overlay_with_trigger(dialog);

        assert_eq!(
            router.trapped_focus_node(),
            None,
            "the button is gone along with the dialog that owned it — \
             must not keep reporting a vanished control"
        );
        assert_eq!(
            router.top_modal(),
            Some(overlay),
            "the opted-out overlay itself is untouched"
        );
    }

    #[test]
    fn re_pushing_a_covered_modals_shrunk_owned_set_releases_a_trap_focus_delegated_into_it() {
        // Adversarial self-review, this round: the same dangling-
        // `trap_focus` class as `removing_a_covered_modal_releases_a_
        // trap_focus_delegated_into_it` above, but triggered by a push
        // that shrinks a covered modal's own `owned` set rather than
        // removing it outright — a dialog refreshing its layout while
        // a `DismissOn::none()` overlay opened on top of it stays open.
        let btn = NodeId::from_raw(10, 0);
        let other = NodeId::from_raw(11, 0);
        let dialog = NodeId::from_raw(1, 0);
        let overlay = NodeId::from_raw(2, 0);
        let mut router = InputRouter::new();
        router.push_modal(dialog, dialog_panel_rect(), vec![btn]);
        router.push_overlay(overlay, popover_rect(), vec![], DismissOn::none());

        assert_eq!(router.notify_focus_moved(Some(btn)), None);
        assert_eq!(
            router.trapped_focus_node(),
            Some(btn),
            "Tab delegates into the covered modal regardless"
        );

        // The dialog refreshes with the button dropped from its own
        // layout, while the opted-out overlay stays topmost.
        router.push_modal(dialog, dialog_panel_rect(), vec![other]);

        assert_eq!(
            router.trapped_focus_node(),
            None,
            "the button is gone from the dialog's own refreshed layout \
             — must not keep reporting a vanished control"
        );
        assert_eq!(
            router.top_modal(),
            Some(overlay),
            "the opted-out overlay itself is untouched"
        );
    }

    #[test]
    fn push_overlay_entry_refreshing_the_topmost_dialog_preserves_a_still_valid_tab_position() {
        // Review, this round: resetting `trap_focus` unconditionally
        // whenever a push lands on top threw away a still-valid Tab
        // position for no reason — refreshing a dialog to add a third
        // control reset Tab all the way back to its first control,
        // even though the control actually focused (the second one)
        // is still right there in the refreshed `owned` set.
        let c1 = NodeId::from_raw(10, 0);
        let c2 = NodeId::from_raw(11, 0);
        let c3 = NodeId::from_raw(12, 0);
        let dialog = NodeId::from_raw(1, 0);
        let mut router = InputRouter::new();
        router.push_modal(dialog, dialog_panel_rect(), vec![c1, c2]);
        let entries = [
            button_at(10, Rect::new(Point::new(10.0, 10.0), Size::new(20.0, 20.0))),
            button_at(11, Rect::new(Point::new(40.0, 10.0), Size::new(20.0, 20.0))),
            button_at(12, Rect::new(Point::new(70.0, 10.0), Size::new(20.0, 20.0))),
        ];

        router.route_keyboard(RouterKey::Tab, true, false, &entries);
        assert_eq!(router.trapped_focus_node(), Some(c1));
        router.route_keyboard(RouterKey::Tab, true, false, &entries);
        assert_eq!(router.trapped_focus_node(), Some(c2));

        // The dialog refreshes to add a third control; the first two —
        // including the one actually focused — stay in its owned set.
        router.push_modal(dialog, dialog_panel_rect(), vec![c1, c2, c3]);

        assert_eq!(
            router.trapped_focus_node(),
            Some(c2),
            "the focused control is still in the refreshed owned set — \
             Tab position must survive the refresh, not reset to the \
             first control"
        );
    }

    #[test]
    fn push_overlay_entry_refreshing_a_persistent_overlay_preserves_a_crossed_tab_boundary() {
        // Review, this round: a non-modal overlay that doesn't dismiss
        // on focus loss (`DismissOn::none()`) stays open while Tab
        // cycles past its one control and out — `boundary_crossed`
        // becomes `true` (focus genuinely outside it, no modal
        // anywhere to hand Tab to instead). Refreshing that same,
        // still-open, still-topmost overlay — its own controls
        // changing, say — used to force `boundary_crossed` back to
        // `false` as a side effect of landing on top again,
        // recapturing the very next ordinary key (and re-entering on
        // the next Tab) even though nothing about where focus actually
        // is had changed.
        let overlay = NodeId::from_raw(1, 0);
        let control = NodeId::from_raw(10, 0);
        let mut router = InputRouter::new();
        router.push_overlay(overlay, popover_rect(), vec![control], DismissOn::none());

        let entries = [button_at(
            10,
            Rect::new(Point::new(220.0, 220.0), Size::new(40.0, 20.0)),
        )];
        router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert_eq!(router.trapped_focus_node(), Some(control), "enters it");

        let leaving = router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert!(
            !leaving.routed.is_consumed(),
            "leaves the overlay's one control — boundary_crossed is now set"
        );

        // The overlay refreshes while still open and still topmost.
        router.push_overlay(overlay, popover_rect(), vec![control], DismissOn::none());

        let ordinary_key = router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::ArrowDown),
            ElementState::Pressed,
            false,
            &[],
        );
        assert!(
            !ordinary_key.routed.is_consumed(),
            "the crossed boundary must survive the refresh — the host's \
             own gameplay input must not be recaptured"
        );
    }

    #[test]
    fn push_overlay_entry_refreshing_a_persistent_overlay_above_a_dialog_preserves_a_delegated_tab_position(
    ) {
        // Review, this round: a persistent (`DismissOn::none()`)
        // overlay sits on top of a modal dialog — Tab delegates into
        // the dialog's own controls regardless
        // (`notify_focus_moved`'s `nearest_modal_owned` leg).
        // Refreshing the persistent overlay while it stays topmost
        // used to check only its *own* `owned` set for "is `trap_focus`
        // still valid", narrower than the scope Tab traversal itself
        // uses, and reset Tab even though the dialog control it's
        // delegated to never changed.
        let btn = NodeId::from_raw(10, 0);
        let dialog = NodeId::from_raw(1, 0);
        let overlay = NodeId::from_raw(2, 0);
        let mut router = InputRouter::new();
        router.push_modal(dialog, dialog_panel_rect(), vec![btn]);
        router.push_overlay(overlay, popover_rect(), vec![], DismissOn::none());

        assert_eq!(router.notify_focus_moved(Some(btn)), None);
        assert_eq!(
            router.trapped_focus_node(),
            Some(btn),
            "Tab delegates into the covered dialog"
        );

        // The overlay refreshes while still open and still topmost.
        router.push_overlay(overlay, popover_rect(), vec![], DismissOn::none());

        assert_eq!(
            router.trapped_focus_node(),
            Some(btn),
            "the dialog's own control never changed — the delegated Tab \
             position must survive the overlay's own refresh"
        );
    }

    #[test]
    fn shift_tab_dismisses_a_non_modal_overlay_past_its_first_control() {
        let entries = [button_at(
            10,
            Rect::new(Point::new(220.0, 220.0), Size::new(40.0, 20.0)),
        )];
        let mut router = InputRouter::new();
        router.push_overlay(
            NodeId::from_raw(1, 0),
            popover_rect(),
            vec![NodeId::from_raw(10, 0)],
            DismissOn::popover(),
        );
        router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert_eq!(router.trapped_focus_node(), Some(NodeId::from_raw(10, 0)));

        router.route(&modifiers_changed(true), &entries, 1.0);
        let shift_tab = router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert!(!shift_tab.routed.is_consumed());
        assert!(router.top_modal().is_none());
    }

    #[test]
    fn tab_does_not_dismiss_a_non_modal_overlay_that_opted_out_of_focus_loss() {
        // `DismissOn::none()` has no production caller today, but
        // `decide_tab_press`'s own doc claims to implement the general
        // "Tab crossing the owned set is a focus-loss" contract, not a
        // `DismissOn::popover`-only special case — this is the regression
        // guard for that claim.
        //
        // Not consumed: `modal` is what traps Tab, not
        // `focus_loss_dismisses` — those are [`DismissOn`]'s two
        // independent axes, and an entry that only opted out of the
        // second one must not start acting like a modal on the first.
        let mut router = InputRouter::new();
        router.push_overlay(
            NodeId::from_raw(1, 0),
            popover_rect(),
            vec![],
            DismissOn::none(),
        );
        let tab = router.route_key(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
        );
        assert!(
            !tab.routed.is_consumed(),
            "opted out of dismissal, but not modal either — Tab must reach \
             native traversal, not be trapped"
        );
        assert_eq!(
            router.top_modal(),
            Some(NodeId::from_raw(1, 0)),
            "opted out of focus-loss dismissal: stays on the stack"
        );
        assert_eq!(router.take_dismissed(), None);
    }

    #[test]
    fn tab_does_not_dismiss_past_the_last_control_when_focus_loss_is_opted_out() {
        let entries = [button_at(
            10,
            Rect::new(Point::new(220.0, 220.0), Size::new(40.0, 20.0)),
        )];
        let mut router = InputRouter::new();
        router.push_overlay(
            NodeId::from_raw(1, 0),
            popover_rect(),
            vec![NodeId::from_raw(10, 0)],
            DismissOn::none(),
        );
        router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert_eq!(router.trapped_focus_node(), Some(NodeId::from_raw(10, 0)));

        let past_last = router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert!(
            !past_last.routed.is_consumed(),
            "opted out of dismissal, but not modal either — Tab past the \
             last control must reach native traversal, not be trapped"
        );
        assert_eq!(router.top_modal(), Some(NodeId::from_raw(1, 0)));
        assert_eq!(router.take_dismissed(), None);
    }

    #[test]
    fn tab_does_not_recapture_focus_on_a_persistent_opted_out_overlay_once_it_has_left() {
        // Review P2#1: with `trap_focus` alone resetting to `None` on
        // exit, the *next* Tab couldn't tell "crossed the boundary and
        // left" apart from "never entered yet" — both read as `None` —
        // so it re-entered from scratch instead of letting focus keep
        // moving outward. Three presses, one owned control: enter,
        // leave, and a third that must not re-enter.
        let entries = [button_at(
            10,
            Rect::new(Point::new(220.0, 220.0), Size::new(40.0, 20.0)),
        )];
        let mut router = InputRouter::new();
        router.push_overlay(
            NodeId::from_raw(1, 0),
            popover_rect(),
            vec![NodeId::from_raw(10, 0)],
            DismissOn::none(),
        );

        router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert_eq!(
            router.trapped_focus_node(),
            Some(NodeId::from_raw(10, 0)),
            "first Tab enters the only control"
        );

        let leaving = router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert!(
            !leaving.routed.is_consumed(),
            "second Tab crosses the boundary and leaves"
        );
        assert_eq!(router.trapped_focus_node(), None);

        let after_leaving = router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert!(
            !after_leaving.routed.is_consumed(),
            "third Tab must keep letting focus move outward, not jump back \
             into the control it just left"
        );
        assert_eq!(
            router.trapped_focus_node(),
            None,
            "must not have silently re-entered the overlay"
        );
        assert_eq!(
            router.top_modal(),
            Some(NodeId::from_raw(1, 0)),
            "still open — it only ever opted out of dismissal, not of \
             staying on the stack"
        );
    }

    #[test]
    fn tab_does_not_escape_a_covered_entry_that_turns_modal_while_boundary_crossed_is_still_set() {
        // Review, this round: two non-modal entries — a lower one and,
        // on top of it, one with `DismissOn::none()`. Tab leaves the
        // top entry's own (single) control, setting `boundary_crossed`
        // (no modal existed anywhere in the stack at that moment).
        // `push_modal` is then called on the *lower* entry's own
        // existing node — round 5's `OverlayStack::push` dedup replaces
        // it in place rather than moving it to the top, and round 6's
        // now-conditional reset in `push_overlay_entry` only clears
        // `boundary_crossed` when a push lands on top of the stack, so
        // a push to this covered node leaves it untouched even though
        // the entry just became a real modal. Before this round, the
        // next Tab trusted that stale `boundary_crossed` and returned
        // straight to the host without ever rechecking whether a modal
        // now existed — Tab escaping past a modal, the #188 invariant
        // this whole contract exists to prevent.
        let lower = NodeId::from_raw(2, 0);
        let top = NodeId::from_raw(1, 0);
        let top_control = NodeId::from_raw(10, 0);
        let lower_controls = [
            NodeId::from_raw(20, 0),
            NodeId::from_raw(21, 0),
            NodeId::from_raw(22, 0),
        ];

        let mut router = InputRouter::new();
        router.push_overlay(lower, popover_rect(), vec![], DismissOn::popover());
        router.push_overlay(top, popover_rect(), vec![top_control], DismissOn::none());

        let top_entries = [button_at(
            10,
            Rect::new(Point::new(220.0, 220.0), Size::new(40.0, 20.0)),
        )];
        router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &top_entries,
        );
        assert_eq!(router.trapped_focus_node(), Some(top_control), "enters it");

        let leaving = router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &top_entries,
        );
        assert!(
            !leaving.routed.is_consumed(),
            "leaves the top entry's one control — boundary_crossed is now set"
        );

        // The lower entry turns modal in place, underneath the still-open
        // top entry — not a reopen of whatever is topmost right now.
        router.push_modal(lower, popover_rect(), lower_controls.to_vec());

        let lower_entries = [
            button_at(20, Rect::new(Point::new(10.0, 10.0), Size::new(20.0, 20.0))),
            button_at(21, Rect::new(Point::new(40.0, 10.0), Size::new(20.0, 20.0))),
            button_at(22, Rect::new(Point::new(70.0, 10.0), Size::new(20.0, 20.0))),
        ];
        let after_turning_modal = router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &lower_entries,
        );
        assert!(
            after_turning_modal.routed.is_consumed(),
            "a modal now exists beneath the top entry — this Tab must not \
             leak through to the host on a stale boundary_crossed verdict"
        );
        assert_eq!(
            router.trapped_focus_node(),
            Some(lower_controls[0]),
            "must land inside the newly modal entry's own controls, \
             folded into the top entry's cycle the same way an \
             already-modal stack would have been from the start"
        );
    }

    #[test]
    fn an_ordinary_key_does_not_escape_a_covered_entry_that_turns_modal_while_boundary_crossed_is_still_set(
    ) {
        // Sibling of the Tab version above (review, this round,
        // adversarial self-review): `decide_key_press`'s own "an open
        // overlay claims every other key" gate reads the exact same
        // `boundary_crossed` flag, through the same
        // `tab_boundary_already_crossed` helper now — a modal appearing
        // beneath a covered push must stop this gate from letting an
        // ordinary nav key (ArrowDown here) leak to the host's own
        // gameplay input too, not just Tab.
        let lower = NodeId::from_raw(2, 0);
        let top = NodeId::from_raw(1, 0);
        let top_control = NodeId::from_raw(10, 0);
        let lower_controls = [NodeId::from_raw(20, 0)];

        let mut router = InputRouter::new();
        router.push_overlay(lower, popover_rect(), vec![], DismissOn::popover());
        router.push_overlay(top, popover_rect(), vec![top_control], DismissOn::none());

        let top_entries = [button_at(
            10,
            Rect::new(Point::new(220.0, 220.0), Size::new(40.0, 20.0)),
        )];
        router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &top_entries,
        );
        router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &top_entries,
        );

        router.push_modal(lower, popover_rect(), lower_controls.to_vec());

        let arrow_down = router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::ArrowDown),
            ElementState::Pressed,
            false,
            &[],
        );
        assert!(
            arrow_down.routed.is_consumed(),
            "a modal now exists beneath the top entry — an ordinary nav \
             key must not leak through to the host on a stale \
             boundary_crossed verdict either"
        );
    }

    #[test]
    fn escape_does_not_fall_through_past_a_covered_entry_that_turns_modal_while_boundary_crossed_is_still_set(
    ) {
        // Sibling of the Tab version above (review, this round,
        // adversarial self-review): `decide_escape_press`'s own "an
        // open overlay claims Escape too" gate has the identical stale-
        // `boundary_crossed` hazard — before this round, it would have
        // treated the stack as if nothing were open, canceling mikui's
        // own pointer/text-focus state and handing Escape to the host
        // (e.g. its own pause menu) even though a modal had just
        // appeared beneath the covered entry.
        let lower = NodeId::from_raw(2, 0);
        let top = NodeId::from_raw(1, 0);
        let top_control = NodeId::from_raw(10, 0);
        let lower_controls = [NodeId::from_raw(20, 0)];

        let mut router = InputRouter::new();
        router.push_overlay(lower, popover_rect(), vec![], DismissOn::popover());
        router.push_overlay(top, popover_rect(), vec![top_control], DismissOn::none());

        let top_entries = [button_at(
            10,
            Rect::new(Point::new(220.0, 220.0), Size::new(40.0, 20.0)),
        )];
        router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &top_entries,
        );
        router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &top_entries,
        );

        router.push_modal(lower, popover_rect(), lower_controls.to_vec());

        let escape = router.route_key(
            PhysicalKey::Code(KeyCode::Escape),
            ElementState::Pressed,
            false,
        );
        assert!(
            escape.routed.is_consumed(),
            "a modal now exists beneath the top entry — Escape must not \
             fall through to the host on a stale boundary_crossed \
             verdict either, even though this covered entry itself \
             never dismisses on Escape"
        );
        assert_eq!(
            router.top_modal(),
            Some(top),
            "consumed without dismissing anything — the opted-out top \
             entry and the newly modal entry beneath it both stay open"
        );
    }

    #[test]
    fn shift_tab_does_not_dismiss_past_the_first_control_when_focus_loss_is_opted_out() {
        let entries = [button_at(
            10,
            Rect::new(Point::new(220.0, 220.0), Size::new(40.0, 20.0)),
        )];
        let mut router = InputRouter::new();
        router.push_overlay(
            NodeId::from_raw(1, 0),
            popover_rect(),
            vec![NodeId::from_raw(10, 0)],
            DismissOn::none(),
        );
        router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert_eq!(router.trapped_focus_node(), Some(NodeId::from_raw(10, 0)));

        router.route(&modifiers_changed(true), &entries, 1.0);
        let shift_tab = router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert!(
            !shift_tab.routed.is_consumed(),
            "opted out of dismissal, but not modal either — Shift+Tab past \
             the first control must reach native traversal, not be trapped"
        );
        assert_eq!(router.top_modal(), Some(NodeId::from_raw(1, 0)));
        assert_eq!(router.take_dismissed(), None);
    }

    #[test]
    fn tab_is_consumed_rather_than_leaking_past_a_modal_stacked_beneath_a_dismiss_on_none_overlay()
    {
        // `p`'s own `DismissOn::none()` doesn't want to dismiss, and
        // isn't modal, so by itself it would let Tab fall through — but
        // a modal `m` is stacked *beneath* it, and the #188 invariant
        // (Tab never leaks past an open modal) applies to `m` even
        // though `p` is the one deciding this, not `m` itself.
        let entries = [button_at(
            20,
            Rect::new(Point::new(220.0, 220.0), Size::new(40.0, 20.0)),
        )];
        let mut router = InputRouter::new();
        router.push_modal(
            NodeId::from_raw(1, 0),
            dialog_panel_rect(),
            vec![NodeId::from_raw(20, 0)],
        );
        router.push_overlay(
            NodeId::from_raw(2, 0),
            popover_rect(),
            vec![],
            DismissOn::none(),
        );

        let tab = router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert!(
            tab.routed.is_consumed(),
            "a modal is stacked beneath this entry — Tab must not leak past it"
        );
        assert_eq!(
            router.trapped_focus_node(),
            Some(NodeId::from_raw(20, 0)),
            "consumed must mean something is actually focused, not a dead \
             end — the modal's own control is the only reachable one here"
        );
        assert_eq!(
            router.top_modal(),
            Some(NodeId::from_raw(2, 0)),
            "the DismissOn::none() entry itself still doesn't dismiss"
        );
        assert_eq!(router.pop_overlay(), Some(NodeId::from_raw(2, 0)));
        assert_eq!(
            router.top_modal(),
            Some(NodeId::from_raw(1, 0)),
            "the modal underneath must still be there"
        );
    }

    #[test]
    fn tab_cycles_from_an_opted_out_entrys_own_control_into_the_modal_beneath_it_and_wraps() {
        // Review P2#2, second round: the first fix consumed Tab once a
        // modal sat beneath an opted-out entry, but left nothing
        // focused once that entry's *own* control was exhausted — a
        // dead end, not a destination. `p` owns one control of its
        // own (`x`); `m`, stacked beneath it, owns two (`a`, `b`). One
        // combined, wrapping cycle: x, a, b, x, ...
        let x = NodeId::from_raw(30, 0);
        let a = NodeId::from_raw(40, 0);
        let b = NodeId::from_raw(41, 0);
        let entries = [
            button_at(30, Rect::new(Point::new(0.0, 0.0), Size::new(20.0, 20.0))),
            button_at(40, Rect::new(Point::new(40.0, 40.0), Size::new(20.0, 20.0))),
            button_at(41, Rect::new(Point::new(80.0, 80.0), Size::new(20.0, 20.0))),
        ];
        let mut router = InputRouter::new();
        router.push_modal(NodeId::from_raw(1, 0), dialog_panel_rect(), vec![a, b]);
        router.push_overlay(
            NodeId::from_raw(2, 0),
            popover_rect(),
            vec![x],
            DismissOn::none(),
        );

        for (press, expect) in [(1, x), (2, a), (3, b), (4, x)] {
            let outcome = router.route_key_with_hits(
                PhysicalKey::Code(KeyCode::Tab),
                ElementState::Pressed,
                false,
                &entries,
            );
            assert!(outcome.routed.is_consumed(), "press {press}: still trapped");
            assert_eq!(
                router.trapped_focus_node(),
                Some(expect),
                "press {press}: expected to land on a different control"
            );
        }
        assert_eq!(router.top_modal(), Some(NodeId::from_raw(2, 0)));
        assert_eq!(router.take_dismissed(), None, "nothing was ever dismissed");
    }

    #[test]
    fn shift_tab_cycles_backward_from_an_opted_out_entrys_control_into_the_modal_beneath() {
        let x = NodeId::from_raw(30, 0);
        let a = NodeId::from_raw(40, 0);
        let b = NodeId::from_raw(41, 0);
        let entries = [
            button_at(30, Rect::new(Point::new(0.0, 0.0), Size::new(20.0, 20.0))),
            button_at(40, Rect::new(Point::new(40.0, 40.0), Size::new(20.0, 20.0))),
            button_at(41, Rect::new(Point::new(80.0, 80.0), Size::new(20.0, 20.0))),
        ];
        let mut router = InputRouter::new();
        router.push_modal(NodeId::from_raw(1, 0), dialog_panel_rect(), vec![a, b]);
        router.push_overlay(
            NodeId::from_raw(2, 0),
            popover_rect(),
            vec![x],
            DismissOn::none(),
        );

        router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert_eq!(router.trapped_focus_node(), Some(x), "Tab enters at x");

        router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Released,
            false,
            &entries,
        );
        router.route(&modifiers_changed(true), &entries, 1.0);
        let shift_tab = router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert!(shift_tab.routed.is_consumed());
        assert_eq!(
            router.trapped_focus_node(),
            Some(b),
            "Shift+Tab from the opted-out entry's own control must wrap \
             backward into the modal's *last* control, not forward"
        );
    }

    #[test]
    fn ordinary_keys_reach_the_host_once_an_opted_out_overlay_has_fully_released_focus() {
        // Review P2#1, second round: `decide_tab_press`'s own fix (last
        // round) stopped Tab from re-entering a persistent, opted-out
        // overlay once it had left — but `decide_key_press`'s blanket
        // "an open overlay claims every other key" check didn't know
        // about that state at all, so an ordinary key (unrelated to
        // Tab) stayed consumed forever regardless, even with no modal
        // anywhere to justify it.
        let entries = [button_at(
            10,
            Rect::new(Point::new(220.0, 220.0), Size::new(40.0, 20.0)),
        )];
        let mut router = InputRouter::new();
        router.push_overlay(
            NodeId::from_raw(1, 0),
            popover_rect(),
            vec![NodeId::from_raw(10, 0)],
            DismissOn::none(),
        );

        let before = router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::KeyA),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert!(
            before.routed.is_consumed(),
            "before Tab ever leaves it, the overlay still claims every key"
        );
        router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::KeyA),
            ElementState::Released,
            false,
            &entries,
        );

        router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Released,
            false,
            &entries,
        );
        let leaving = router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert!(!leaving.routed.is_consumed(), "Tab crosses the boundary");

        let after = router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::KeyA),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert!(
            !after.routed.is_consumed(),
            "focus has genuinely left to host-land, with no modal to \
             justify still swallowing an unrelated key — the overlay \
             stays open (opted out), but has nothing left to claim this \
             key for"
        );
        assert_eq!(
            router.top_modal(),
            Some(NodeId::from_raw(1, 0)),
            "still open — only ever opted out of dismissal, not of staying \
             on the stack"
        );
    }

    #[test]
    fn ordinary_keys_stay_consumed_once_crossed_into_a_modal_stacked_beneath() {
        // Guard for the opposite direction: once Tab has delegated into
        // a *real* modal beneath an opted-out entry, every other key
        // must keep being claimed — the modal is genuinely open and
        // focused, not merely technically present the way the no-modal
        // case above is.
        let m_control = NodeId::from_raw(20, 0);
        let entries = [button_at(
            20,
            Rect::new(Point::new(220.0, 220.0), Size::new(40.0, 20.0)),
        )];
        let mut router = InputRouter::new();
        router.push_modal(NodeId::from_raw(1, 0), dialog_panel_rect(), vec![m_control]);
        router.push_overlay(
            NodeId::from_raw(2, 0),
            popover_rect(),
            vec![],
            DismissOn::none(),
        );

        router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert_eq!(router.trapped_focus_node(), Some(m_control));

        let key = router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::KeyA),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert!(
            key.routed.is_consumed(),
            "the modal beneath is genuinely focused — an ordinary key must \
             still be claimed, not leaked to the host"
        );
    }

    #[test]
    fn a_click_back_onto_an_opted_out_entrys_own_control_re_enables_its_tab_cycle() {
        // Review P2, second round: "checking whether focus can re-enter
        // the overlay afterward" — Tab leaving is driven entirely by
        // `decide_tab_press`'s own state, which has no way to learn
        // about a *non*-Tab focus change (a pointer click, most
        // commonly) landing back on this entry's own control.
        // `notify_focus_moved` is the host's existing channel for
        // exactly this.
        let x = NodeId::from_raw(10, 0);
        let entries = [button_at(
            10,
            Rect::new(Point::new(220.0, 220.0), Size::new(40.0, 20.0)),
        )];
        let mut router = InputRouter::new();
        router.push_overlay(
            NodeId::from_raw(1, 0),
            popover_rect(),
            vec![x],
            DismissOn::none(),
        );

        router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Released,
            false,
            &entries,
        );
        let left = router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert!(!left.routed.is_consumed(), "Tab has crossed the boundary");
        let unrelated = router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::KeyA),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert!(!unrelated.routed.is_consumed());

        assert_eq!(router.notify_focus_moved(Some(x)), None, "stays open");
        assert_eq!(
            router.trapped_focus_node(),
            Some(x),
            "a click directly onto the entry's own control re-enables its \
             Tab cycle from exactly there"
        );

        let after_click = router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::KeyA),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert!(
            after_click.routed.is_consumed(),
            "focus is back inside the overlay's own control — an ordinary \
             key must be claimed again, not leaked past it"
        );

        let next_tab = router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert!(
            !next_tab.routed.is_consumed(),
            "with only one control, Tab advancing from it crosses straight \
             back out again"
        );
    }

    #[test]
    fn escape_reaches_the_host_once_an_opted_out_overlay_has_fully_released_focus() {
        // Review P2, this round, item #3 (decided, not blocking):
        // `decide_escape_press`'s own "opted out, still consumed"
        // branch had the identical gap `decide_key_press`'s blanket
        // check did — gated on the same `boundary_crossed` flag for the
        // same reason.
        let entries = [button_at(
            10,
            Rect::new(Point::new(220.0, 220.0), Size::new(40.0, 20.0)),
        )];
        let mut router = InputRouter::new();
        router.push_overlay(
            NodeId::from_raw(1, 0),
            popover_rect(),
            vec![NodeId::from_raw(10, 0)],
            DismissOn::none(),
        );

        router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Released,
            false,
            &entries,
        );
        router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );

        let escape = router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Escape),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert!(
            !escape.routed.is_consumed(),
            "focus has genuinely left, with no modal to justify still \
             claiming Escape either"
        );
        assert_eq!(
            router.top_modal(),
            Some(NodeId::from_raw(1, 0)),
            "still open — opting out of dismissal never included Escape \
             dismissing it, and this path never touches that"
        );
    }

    #[test]
    fn a_modal_still_wraps_tab_forever_unlike_a_non_modal_overlay() {
        // Regression guard for the fix above: a *modal* entry's Tab trap
        // must still wrap at both ends rather than ever dismissing.
        let entries = [button_at(
            10,
            Rect::new(Point::new(210.0, 210.0), Size::new(40.0, 20.0)),
        )];
        let mut router = InputRouter::new();
        router.push_modal(
            NodeId::from_raw(1, 0),
            dialog_panel_rect(),
            vec![NodeId::from_raw(10, 0)],
        );
        for _ in 0..5 {
            let tab = router.route_key_with_hits(
                PhysicalKey::Code(KeyCode::Tab),
                ElementState::Pressed,
                false,
                &entries,
            );
            assert!(tab.routed.is_consumed());
            assert_eq!(router.trapped_focus_node(), Some(NodeId::from_raw(10, 0)));
        }
        assert!(router.top_modal().is_some());
    }

    #[test]
    fn pop_overlay_with_trigger_returns_the_tracked_trigger_node() {
        let mut router = InputRouter::new();
        let trigger = NodeId::from_raw(5, 0);
        router.push_overlay_with_trigger(
            NodeId::from_raw(1, 0),
            popover_rect(),
            vec![],
            DismissOn::popover(),
            trigger,
        );
        assert_eq!(
            router.pop_overlay_with_trigger(),
            Some((NodeId::from_raw(1, 0), Some(trigger)))
        );
    }

    #[test]
    fn pop_modal_never_tracks_a_trigger() {
        let mut router = InputRouter::new();
        router.push_modal(NodeId::from_raw(1, 0), dialog_panel_rect(), vec![]);
        assert_eq!(
            router.pop_overlay_with_trigger(),
            Some((NodeId::from_raw(1, 0), None))
        );
    }

    #[test]
    fn tab_crossing_a_non_modal_boundary_falls_through_to_the_dialog_underneath_it() {
        // Regression guard: a Tab that dismisses a non-modal overlay must
        // not leak past a modal still underneath it (the #188 invariant,
        // generalized to a stacked, #271 non-modal entry).
        let entries = [button_at(
            10,
            Rect::new(Point::new(10.0, 10.0), Size::new(40.0, 20.0)),
        )];
        let mut router = InputRouter::new();
        router.push_modal(
            NodeId::from_raw(1, 0),
            dialog_panel_rect(),
            vec![NodeId::from_raw(10, 0)],
        );
        router.push_overlay(
            NodeId::from_raw(2, 0),
            popover_rect(),
            vec![], // nothing focusable in the popover
            DismissOn::popover(),
        );

        let tab = router.route_key_with_hits(
            PhysicalKey::Code(KeyCode::Tab),
            ElementState::Pressed,
            false,
            &entries,
        );
        assert!(
            tab.routed.is_consumed(),
            "the dialog underneath must consume this same Tab, not the host"
        );
        assert_eq!(
            router.top_modal(),
            Some(NodeId::from_raw(1, 0)),
            "the popover is gone, the dialog is topmost again"
        );
        assert_eq!(
            router.trapped_focus_node(),
            Some(NodeId::from_raw(10, 0)),
            "the dialog's own Tab trap landed on its first control in the same keypress"
        );
    }

    #[test]
    fn escape_dismissal_hands_back_the_trigger_through_take_dismissed() {
        let mut router = InputRouter::new();
        let trigger = NodeId::from_raw(5, 0);
        router.push_overlay_with_trigger(
            NodeId::from_raw(1, 0),
            popover_rect(),
            vec![],
            DismissOn::popover(),
            trigger,
        );
        assert_eq!(router.take_dismissed(), None, "nothing dismissed yet");

        let escape = router.route_key(
            PhysicalKey::Code(KeyCode::Escape),
            ElementState::Pressed,
            false,
        );
        assert!(escape.routed.is_consumed());
        assert_eq!(
            router.take_dismissed(),
            Some((NodeId::from_raw(1, 0), Some(trigger))),
            "Escape is an internal dismissal path — its trigger must still surface"
        );
        assert_eq!(
            router.take_dismissed(),
            None,
            "take_dismissed clears what it returns"
        );
    }

    #[test]
    fn a_tab_cascades_own_further_landing_surfaces_through_take_dismissed_directly_not_just_sync_after_route(
    ) {
        // Review, this round: a dialog with Tab-focusable controls A
        // and B, and a popover opened from A. Tab dismisses the
        // popover (nothing of its own to cycle through) *and*, in the
        // very same `decide_tab_press` call, continues cycling the
        // now-topmost dialog forward onto B —
        // `router.trapped_focus_node()` already reports B right after
        // the press. Before this round, only
        // `components::OverlayBinding::sync_after_route` knew to
        // prefer that over the dismissal's own queued trigger (A); a
        // caller using `take_dismissed`/`take_dismissed_for` directly
        // — the lower-level API `sync_after_route` itself is built on
        // — saw the stale A instead. Both must now agree, with no
        // `OverlayBinding` involved at all.
        let mut router = InputRouter::new();
        let a = NodeId::from_raw(10, 0);
        let b = NodeId::from_raw(12, 0);
        let popover = NodeId::from_raw(2, 0);
        router.push_modal(NodeId::from_raw(1, 0), popover_rect(), vec![a, b]);
        router.push_overlay_with_trigger(popover, popover_rect(), vec![], DismissOn::popover(), a);

        let entries = [
            button_at(10, Rect::new(Point::new(10.0, 10.0), Size::new(20.0, 20.0))),
            button_at(12, Rect::new(Point::new(70.0, 10.0), Size::new(20.0, 20.0))),
        ];
        router.route_keyboard(RouterKey::Tab, true, false, &entries);

        assert_eq!(
            router.trapped_focus_node(),
            Some(b),
            "the same Tab press must land the dialog's own trap on B, \
             one step past the restored trigger A"
        );
        assert_eq!(
            router.take_dismissed_for(popover),
            Some(Some(b)),
            "take_dismissed_for must report the Tab cascade's own \
             completed landing (B), not the stale trigger (A) the \
             popover was opened from"
        );
    }

    #[test]
    fn refreshing_a_covered_overlay_does_not_reset_the_dialog_stacked_above_it() {
        // Review, this round: `OverlayStack::push` (round 5) replaces an
        // existing node's own entry in place rather than moving it to
        // the top, so a push refreshing a *covered* overlay — the same
        // node pushed again with a new rect/owned set, while something
        // else is stacked on top of it — must not disturb whatever
        // dialog is actually topmost right now. Before this round,
        // `push_overlay_entry` reset `trap_focus`/`boundary_crossed`
        // unconditionally on every push, including this one: a parent
        // dialog refreshing its own panel rect (a host recentering it,
        // say) while a child dialog opened on top of it still had Tab
        // focus on its own second control reset that focus back to
        // nothing, restarting the child's own Tab cycle from scratch.
        let mut router = InputRouter::new();
        let parent = NodeId::from_raw(1, 0);
        let child = NodeId::from_raw(2, 0);
        let c1 = NodeId::from_raw(10, 0);
        let c2 = NodeId::from_raw(11, 0);
        let c3 = NodeId::from_raw(12, 0);

        router.push_modal(parent, dialog_panel_rect(), vec![]);
        router.push_modal(child, dialog_panel_rect(), vec![c1, c2, c3]);

        let entries = [
            button_at(10, Rect::new(Point::new(10.0, 10.0), Size::new(20.0, 20.0))),
            button_at(11, Rect::new(Point::new(40.0, 10.0), Size::new(20.0, 20.0))),
            button_at(12, Rect::new(Point::new(70.0, 10.0), Size::new(20.0, 20.0))),
        ];
        router.route_keyboard(RouterKey::Tab, true, false, &entries);
        router.route_keyboard(RouterKey::Tab, true, false, &entries);
        assert_eq!(
            router.trapped_focus_node(),
            Some(c2),
            "two Tabs into a fresh 3-control dialog must land on its \
             second control"
        );

        // Refresh the covered parent in place — same node, same shape,
        // nothing about the still-open child dialog changed.
        router.push_modal(parent, dialog_panel_rect(), vec![]);

        assert_eq!(
            router.trapped_focus_node(),
            Some(c2),
            "refreshing the covered parent must not reset the \
             still-topmost child dialog's own Tab-cycle position"
        );

        router.route_keyboard(RouterKey::Tab, true, false, &entries);
        assert_eq!(
            router.trapped_focus_node(),
            Some(c3),
            "the next Tab must continue the child's own cycle onward to \
             its third control, not restart at the first as if the \
             parent's refresh had reset it"
        );
    }

    #[test]
    fn an_unclaimed_dismissal_does_not_survive_into_a_later_cursor_moved_event() {
        // Review, this round: `route`'s own `last_dismissed.clear()`
        // only runs for callers going through `route` itself —
        // `route_cursor_moved` is also a public, backend-neutral entry
        // point a `wasm32` DOM host (or any direct caller) can reach
        // without ever going through `route`, and it used to leave the
        // queue untouched. A host that skips claiming an Escape
        // dismissal (never calls `take_dismissed`/`sync_after_route`
        // before the next event) must not have an unrelated later
        // pointer move hand that stale entry back.
        let mut router = InputRouter::new();
        let trigger = NodeId::from_raw(5, 0);
        router.push_overlay_with_trigger(
            NodeId::from_raw(1, 0),
            popover_rect(),
            vec![],
            DismissOn::popover(),
            trigger,
        );
        router.route_key(
            PhysicalKey::Code(KeyCode::Escape),
            ElementState::Pressed,
            false,
        );

        router.route_cursor_moved(1.0, 1.0);

        assert_eq!(
            router.take_dismissed(),
            None,
            "an unrelated cursor move must clear a dismissal nothing \
             claimed yet, not let it leak into this later event"
        );
    }

    #[test]
    fn an_unclaimed_dismissal_does_not_survive_into_a_later_cursor_left_event() {
        // Same hazard as `route_cursor_moved`'s own version just above,
        // for `route_cursor_left`.
        let mut router = InputRouter::new();
        let trigger = NodeId::from_raw(5, 0);
        router.push_overlay_with_trigger(
            NodeId::from_raw(1, 0),
            popover_rect(),
            vec![],
            DismissOn::popover(),
            trigger,
        );
        router.route_key(
            PhysicalKey::Code(KeyCode::Escape),
            ElementState::Pressed,
            false,
        );

        router.route_cursor_left();

        assert_eq!(
            router.take_dismissed(),
            None,
            "the cursor leaving the window must clear a dismissal \
             nothing claimed yet, not let it leak into this later event"
        );
    }

    #[test]
    fn an_unclaimed_dismissal_does_not_survive_into_a_later_modifiers_changed_event() {
        // Same hazard as `route_cursor_moved`'s own version above, for
        // `route_modifiers_changed`.
        let mut router = InputRouter::new();
        let trigger = NodeId::from_raw(5, 0);
        router.push_overlay_with_trigger(
            NodeId::from_raw(1, 0),
            popover_rect(),
            vec![],
            DismissOn::popover(),
            trigger,
        );
        router.route_key(
            PhysicalKey::Code(KeyCode::Escape),
            ElementState::Pressed,
            false,
        );

        router.route_modifiers_changed(true);

        assert_eq!(
            router.take_dismissed(),
            None,
            "an unrelated modifiers-changed event must clear a \
             dismissal nothing claimed yet, not let it leak into this \
             later event"
        );
    }

    #[test]
    fn outside_press_dismissal_hands_back_the_trigger_through_take_dismissed() {
        let mut router = InputRouter::new();
        let trigger = NodeId::from_raw(5, 0);
        router.push_overlay_with_trigger(
            NodeId::from_raw(1, 0),
            popover_rect(),
            vec![],
            DismissOn::popover(),
            trigger,
        );
        router.route(&cursor_moved(0.0, 0.0), &[], 1.0); // outside popover_rect()
        router.route(&mouse_input(ElementState::Pressed), &[], 1.0);
        assert_eq!(
            router.take_dismissed(),
            Some((NodeId::from_raw(1, 0), Some(trigger)))
        );
    }

    #[test]
    fn an_unclaimed_dismissal_does_not_survive_past_the_event_that_produced_it() {
        // `last_dismissed`'s own bound: a caller that skips a drain must
        // not be able to act on a stale dismissal several events later —
        // the same guarantee the old single-slot design gave "for free"
        // by unconditionally overwriting; a queue needs this spelled out.
        let mut router = InputRouter::new();
        let trigger = NodeId::from_raw(5, 0);
        router.push_overlay_with_trigger(
            NodeId::from_raw(1, 0),
            popover_rect(),
            vec![],
            DismissOn::popover(),
            trigger,
        );
        router.route_key(
            PhysicalKey::Code(KeyCode::Escape),
            ElementState::Pressed,
            false,
        ); // dismissed, never claimed

        router.route(&cursor_moved(1.0, 1.0), &[], 1.0); // an unrelated later event

        assert_eq!(
            router.take_dismissed_for(NodeId::from_raw(1, 0)),
            None,
            "the unclaimed dismissal must not resurface in a later event"
        );
    }

    #[test]
    fn reopening_a_node_drops_its_own_unclaimed_dismissal() {
        // Same `NodeId` dismissed, then reused for a fresh open (the real
        // pattern: a `Dropdown`/`Select`/`Combobox` binding's node is a
        // fixed identity reused every time it opens) — the new life was
        // never actually dismissed, so it must not inherit the old one's
        // stale queued entry.
        let mut router = InputRouter::new();
        let node = NodeId::from_raw(1, 0);
        let trigger = NodeId::from_raw(5, 0);
        router.push_overlay_with_trigger(
            node,
            popover_rect(),
            vec![],
            DismissOn::popover(),
            trigger,
        );
        router.route_key(
            PhysicalKey::Code(KeyCode::Escape),
            ElementState::Pressed,
            false,
        ); // dismissed, never claimed

        router.push_overlay_with_trigger(
            node,
            popover_rect(),
            vec![],
            DismissOn::popover(),
            trigger,
        );

        assert_eq!(
            router.take_dismissed_for(node),
            None,
            "the reopened entry was never itself dismissed"
        );
        assert_eq!(router.top_modal(), Some(node));
    }

    #[test]
    fn nav_keys_are_consumed_while_a_non_modal_overlay_is_open() {
        // A popover's own ArrowUp/ArrowDown/Enter have no dedicated branch
        // in `decide_key_press`, unlike Escape/Tab — without the blanket
        // "an open overlay owns every key" check, these would fall through
        // to the text-focus-only check and reach the host's own gameplay
        // input while the popover is open.
        let mut router = InputRouter::new();
        router.push_overlay(
            NodeId::from_raw(1, 0),
            popover_rect(),
            vec![],
            DismissOn::popover(),
        );
        for key in [KeyCode::ArrowDown, KeyCode::ArrowUp, KeyCode::Enter] {
            let outcome = router.route_key(PhysicalKey::Code(key), ElementState::Pressed, false);
            assert!(outcome.routed.is_consumed(), "{key:?} must be consumed");
        }
    }

    #[test]
    fn nav_keys_fall_through_to_the_host_with_nothing_open() {
        let mut router = InputRouter::new();
        let outcome = router.route_key(
            PhysicalKey::Code(KeyCode::ArrowDown),
            ElementState::Pressed,
            false,
        );
        assert!(
            outcome.routed.is_ignored(),
            "with nothing open and no text focus, the host's own gameplay input must see it"
        );
    }

    // ---- #271: the real InputRouter + OverlayBinding + Dropdown wiring
    // satisfies the same shared conformance script `mikui-core`'s own
    // reference harness does (built on the headless Dropdown alone, no
    // router at all). This is what proves the actual sync glue — not just
    // the headless state in isolation — gets every step right: opening
    // pushes the router entry, nav/confirm forward into the headless
    // state while the router's own blanket key-ownership check reports
    // Consumed, a confirm that closes the headless state pops the now-
    // stale router entry (`OverlayBinding::sync_after_close`), and Escape
    // closes via the router's own dismissal and is synced back onto the
    // headless state (`OverlayBinding::sync_after_route`) rather than the
    // other way around.

    struct DropdownHarness<M> {
        router: InputRouter,
        binding: crate::components::OverlayBinding,
        menu: M,
        rect: Rect,
        expected_trigger: NodeId,
        fired: std::rc::Rc<std::cell::RefCell<Vec<usize>>>,
        focus: mikui_core::menu_conformance::MenuFocus,
        consumed: bool,
    }

    impl<M: mikui_core::overlay::OverlayMenu> mikui_core::menu_conformance::MenuHarness
        for DropdownHarness<M>
    {
        fn press(&mut self, key: mikui_core::input::Key) {
            use mikui_core::input::Key;
            use mikui_core::menu_conformance::MenuFocus;

            if !self.menu.is_open() {
                // Opening is a trigger-button concern outside this
                // contract (a separate `NodeKind` this PR doesn't touch —
                // `Dropdown`/`Select`/`Combobox` aren't tree-integrated,
                // #601) — simulate only its one real effect on this
                // contract: pushing the overlay, the same call a real
                // trigger's own click/Enter handler would make.
                if key.is_activation() {
                    self.binding.open(&mut self.router, self.rect, vec![]);
                    self.menu.open();
                    self.focus = MenuFocus::Item(self.menu.selected_index().unwrap_or(0));
                    self.consumed = true;
                } else {
                    self.consumed = false;
                }
                return;
            }

            let physical = match key {
                Key::Enter => PhysicalKey::Code(KeyCode::Enter),
                Key::Down => PhysicalKey::Code(KeyCode::ArrowDown),
                Key::Escape => PhysicalKey::Code(KeyCode::Escape),
                Key::Tab => PhysicalKey::Code(KeyCode::Tab),
                other => panic!("unexpected key in the menu conformance script: {other:?}"),
            };
            // Direction 1 (router decides on its own, e.g. Escape): route
            // through the real `InputRouter`, exercising the same
            // blanket "an open overlay owns every key" check production
            // code relies on, then sync any dismissal it made back onto
            // the headless state.
            let outcome = self
                .router
                .route_key(physical, ElementState::Pressed, false);
            self.consumed = outcome.routed.is_consumed();
            if let Some(dismissal) = self.binding.sync_after_route(&mut self.router) {
                // This harness never pushes a dialog underneath, so
                // `sync_after_route` always finds its own trigger as the
                // destination — there's nothing further for a Tab
                // cascade to land on, and no parent entry a cascade
                // could also remove out from under it. A
                // dialog-underneath case, and the "dismissed, but
                // nothing valid survived to refocus" case (review, this
                // round), belong to `components::overlay_binding`'s own
                // dedicated tests, not here.
                assert_eq!(
                    dismissal.refocus,
                    Some(self.expected_trigger),
                    "sync_after_route returned the wrong node to refocus"
                );
                self.menu.close();
                self.focus = MenuFocus::Trigger;
                return;
            }

            // Direction 2 (the headless state decides on its own, e.g.
            // confirm): the production `OverlayBinding::confirm_key`
            // forwards the key and syncs a resulting close back onto the
            // router, in one call — mirrors `mikui_core::overlay::
            // OverlayBinding::confirm_key`'s own shape. `fired` comes
            // from the menu's own real `on_select` callback (wired up by
            // whoever constructs this harness), not inferred from
            // whether this branch ran.
            if let Some(trigger) = self
                .binding
                .confirm_key(&mut self.router, &mut self.menu, key)
            {
                assert_eq!(
                    trigger, self.expected_trigger,
                    "confirm_key returned the wrong trigger"
                );
                self.focus = MenuFocus::Trigger;
                return;
            }
            self.focus = MenuFocus::Item(self.menu.selected_index().unwrap_or(0));
        }

        fn observe(&self) -> mikui_core::menu_conformance::MenuObservation {
            mikui_core::menu_conformance::MenuObservation {
                open: self.menu.is_open(),
                highlighted: if self.menu.is_open() {
                    self.menu.selected_index()
                } else {
                    None
                },
                fired: self.fired.borrow().clone(),
                focus: self.focus,
                consumed: self.consumed,
            }
        }
    }

    fn dropdown_harness<M>(
        menu: M,
        fired: std::rc::Rc<std::cell::RefCell<Vec<usize>>>,
    ) -> DropdownHarness<M> {
        DropdownHarness {
            router: InputRouter::new(),
            binding: crate::components::OverlayBinding::new(
                NodeId::from_raw(100, 0),
                NodeId::from_raw(99, 0),
            ),
            menu,
            rect: popover_rect(),
            expected_trigger: NodeId::from_raw(99, 0),
            fired,
            focus: mikui_core::menu_conformance::MenuFocus::Trigger,
            consumed: false,
        }
    }

    #[test]
    fn dropdown_wired_through_input_router_satisfies_the_shared_menu_conformance_script() {
        let fired = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let fired_for_menu = std::rc::Rc::clone(&fired);
        let dropdown = mikui_core::headless::Dropdown::builder()
            .item("First")
            .item_disabled("Second")
            .item("Third")
            .on_select(move |index| fired_for_menu.borrow_mut().push(index))
            .build();
        mikui_core::menu_conformance::run_menu_conformance(&mut dropdown_harness(dropdown, fired));
    }

    #[test]
    fn select_wired_through_input_router_satisfies_the_shared_menu_conformance_script() {
        let fired = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let fired_for_menu = std::rc::Rc::clone(&fired);
        let select = mikui_core::headless::Select::builder()
            .item("First")
            .item_disabled("Second")
            .item("Third")
            .on_select(move |index| fired_for_menu.borrow_mut().push(index))
            .build();
        mikui_core::menu_conformance::run_menu_conformance(&mut dropdown_harness(select, fired));
    }

    #[test]
    fn combobox_wired_through_input_router_satisfies_the_shared_menu_conformance_script() {
        let fired = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let fired_for_menu = std::rc::Rc::clone(&fired);
        let combobox = mikui_core::headless::Combobox::builder()
            .item("First")
            .item_disabled("Second")
            .item("Third")
            .on_select(move |index| fired_for_menu.borrow_mut().push(index))
            .build();
        mikui_core::menu_conformance::run_menu_conformance(&mut dropdown_harness(combobox, fired));
    }
}

/// Coverage for the backend-neutral half of this contract (#385): the
/// mapping functions, and a handful of the `mod tests` suite's own
/// scenarios re-driven through `route_pointer_input`/`route_keyboard`
/// directly rather than through `route(&WindowEvent, ..)`, to show the
/// winit split above didn't change what the neutral core itself does.
/// Deliberately not inside `mod tests` above (gated `not(wasm32)`): these
/// tests touch no winit type, so — unlike that suite — they are also
/// exactly what a real `cargo test --target wasm32-unknown-unknown` run
/// for this crate *would* compile, if one existed (today's CI wasm32 leg
/// is `--lib` only; see `ci.yml`'s own comment).
#[cfg(test)]
mod neutral_tests {
    use super::*;
    use crate::types::{CornerRadii, Point, Size};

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
            transform: None,
        }
    }

    fn hud_button(idx: u32) -> HitTestEntry {
        button(idx, Rect::new(Point::new(0.0, 0.0), Size::new(100.0, 40.0)))
    }

    #[test]
    fn router_key_from_dom_code_recognizes_escape_and_tab() {
        assert_eq!(router_key_from_dom_code("Escape"), RouterKey::Escape);
        assert_eq!(router_key_from_dom_code("Tab"), RouterKey::Tab);
    }

    #[test]
    fn router_key_from_dom_code_gives_every_other_key_a_distinct_identity() {
        assert_eq!(
            router_key_from_dom_code("KeyA"),
            RouterKey::Other("KeyA".to_string())
        );
        assert_ne!(
            router_key_from_dom_code("KeyA"),
            router_key_from_dom_code("KeyB")
        );
        // Two events for the *same* physical key must compare equal —
        // `InputRouter::route_keyboard`'s press/repeat/release
        // correlation depends on it.
        assert_eq!(
            router_key_from_dom_code("KeyA"),
            router_key_from_dom_code("KeyA")
        );
    }

    #[test]
    fn is_primary_pointer_button_accepts_only_zero() {
        assert!(is_primary_pointer_button(0));
        assert!(!is_primary_pointer_button(1)); // middle, per the DOM spec
        assert!(!is_primary_pointer_button(2)); // secondary/right
    }

    #[cfg(native_shell)]
    #[test]
    fn router_key_from_winit_agrees_with_router_key_from_dom_code_on_escape_and_tab() {
        // The two adapters must land on the same identity for the keys
        // this contract actually branches on, even though their inputs
        // (a winit `PhysicalKey` vs. a DOM `.code` string) are unrelated
        // types.
        assert_eq!(
            router_key_from_winit(PhysicalKey::Code(KeyCode::Escape)),
            router_key_from_dom_code("Escape")
        );
        assert_eq!(
            router_key_from_winit(PhysicalKey::Code(KeyCode::Tab)),
            router_key_from_dom_code("Tab")
        );
    }

    #[test]
    fn route_pointer_input_arms_on_press_and_fires_on_matching_release() {
        let entry = hud_button(1);
        let entries = [entry.clone()];
        let mut router = InputRouter::new();
        router.route_cursor_moved(50.0, 20.0);
        let press = router.route_pointer_input(true, &entries, 1.0);
        assert!(press.routed.is_consumed());
        assert_eq!(router.armed(), Some(entry.node));

        let release = router.route_pointer_input(false, &entries, 1.0);
        assert!(release.routed.is_consumed());
        assert_eq!(release.click.map(|hit| hit.node), Some(entry.node));
    }

    #[test]
    fn route_pointer_input_release_away_from_the_armed_node_fires_nothing() {
        let entries = [hud_button(1)];
        let mut router = InputRouter::new();
        router.route_cursor_moved(50.0, 20.0);
        router.route_pointer_input(true, &entries, 1.0);

        router.route_cursor_moved(900.0, 900.0);
        let release = router.route_pointer_input(false, &entries, 1.0);
        assert!(release.click.is_none());
    }

    #[test]
    fn route_keyboard_escape_pops_the_topmost_modal() {
        let mut router = InputRouter::new();
        router.push_modal(NodeId::from_raw(1, 0), dialog_panel_rect(), vec![]);
        let outcome = router.route_keyboard(RouterKey::Escape, true, false, &[]);
        assert!(outcome.routed.is_consumed());
        assert!(router.top_modal().is_none());
    }

    #[test]
    fn route_keyboard_tab_cycles_the_focus_trap_forward() {
        let mut router = InputRouter::new();
        let owned = vec![NodeId::from_raw(10, 0), NodeId::from_raw(11, 0)];
        router.push_modal(NodeId::from_raw(1, 0), dialog_panel_rect(), owned);
        let entries = [
            button(10, Rect::new(Point::new(10.0, 10.0), Size::new(20.0, 20.0))),
            button(11, Rect::new(Point::new(40.0, 10.0), Size::new(20.0, 20.0))),
        ];

        router.route_keyboard(RouterKey::Tab, true, false, &entries);
        assert_eq!(router.trapped_focus_node(), Some(NodeId::from_raw(10, 0)));
        router.route_keyboard(RouterKey::Tab, true, false, &entries);
        assert_eq!(router.trapped_focus_node(), Some(NodeId::from_raw(11, 0)));
    }

    #[test]
    fn route_keyboard_replays_the_press_verdict_on_repeat_and_release() {
        let mut router = InputRouter::new();
        router.focus_text(NodeId::from_raw(1, 0));
        let key = RouterKey::Other("KeyW".to_string());

        let press = router.route_keyboard(key.clone(), true, false, &[]);
        assert!(press.routed.is_consumed());
        let repeat = router.route_keyboard(key.clone(), true, true, &[]);
        assert!(repeat.routed.is_consumed());
        let release = router.route_keyboard(key, false, false, &[]);
        assert!(release.routed.is_consumed());
    }

    fn dialog_panel_rect() -> Rect {
        Rect::new(Point::new(200.0, 200.0), Size::new(300.0, 200.0))
    }
}
