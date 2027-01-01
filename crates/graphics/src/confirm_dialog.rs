//! `ConfirmDialogController` — a minimal, hand-rolled confirm/cancel dialog
//! built directly on [`crate::input_router::InputRouter`]'s public contract
//! (#385 PR review: expanding this PR's scope to a real `InputRouter`
//! caller, rather than deferring the wiring to a follow-up issue — see
//! `mikui_web::canvas` module doc, "`#385`", for the host-side half).
//!
//! `InputRouter` (#176/#188) had no production caller anywhere in the
//! workspace before this: its own module doc says as much ("this is
//! deliberately a *standalone* contract"), and
//! [`crate::components::dialog`]'s own doc says the same of its rendering
//! helpers ("the *caller* owns the open/closed state, the panel rect, and
//! the `InputRouter` wiring"). This type is that caller — real enough to
//! exercise the modal-stack/Escape/Tab-trap/backdrop-dismiss contract end
//! to end (open → Tab → Shift+Tab → click/Enter/Space fires → backdrop or
//! Escape closes), not a demo that never runs.
//!
//! mikui's shared component tree has no tree-level dialog concept
//! (`mikui_runtime::tree::NodeKind` has no `Dialog` variant) — like
//! `dialog`/`titled_dialog` themselves, a confirm dialog is a hand-rolled
//! overlay a host wires in explicitly, the same way `mikui-web`'s
//! `CanvasApp` already hand-rolls its own Tab-focus traversal directly on
//! this crate's primitives rather than through a tree node.
//!
//! ## Keyboard activation (a gap this controller papers over, not one
//! `InputRouter` closes)
//!
//! `InputRouter` only ever fires a `ClickHit` from a pointer release (see
//! its own module doc, "Clicking a HUD control…") — it has no keyboard-
//! activation concept at all. A dialog whose OK/Cancel the Tab trap can
//! reach but Enter/Space can't activate would be unusable by keyboard
//! alone, so [`ConfirmDialogController::route_keyboard`] layers a small
//! "Enter/Space activates [`InputRouter::trapped_focus_node`]" rule
//! directly on top, scoped to this controller rather than `InputRouter`
//! itself — the same kind of adapter-side addition the native `WgpuApp`
//! already needs for its own controls (a separate activation-key path
//! alongside its own `InputRouter`-adjacent dispatch).

use std::collections::HashSet;

use mikui_core::input::Routed;
use mikui_runtime::NodeId;

use crate::components::{button, label, titled_dialog, BlendSpace};
use crate::input_router::{router_key_from_dom_code, InputRouter, RouteOutcome};
use crate::pointer::ClickHit;
use crate::scene::Scene;
use crate::theme::{ButtonSize, ButtonState, ButtonVariant, WgpuTheme};
use crate::types::{Color, CornerRadii, Point, Rect, Size};
use crate::walker::HitTestEntry;

const BUTTON_WIDTH: f32 = 84.0;
const BUTTON_HEIGHT: f32 = 32.0;
const BUTTON_GAP: f32 = 12.0;
const PANEL_INSET: f32 = 16.0;

/// Reserved `NodeId`s for this controller's own OK/Cancel/panel identity.
/// `mikui_runtime::tree`'s arena hands out indices starting at 0 and
/// growing with every real allocation (see `NodeId`'s own doc), so the
/// top of the `u32` range can never collide with a real tree node — these
/// three controls exist only in this controller's own private
/// `InputRouter`, never in a real `AppTree`.
fn dialog_node() -> NodeId {
    NodeId::from_raw(u32::MAX, 0)
}
fn ok_node() -> NodeId {
    NodeId::from_raw(u32::MAX - 1, 0)
}
fn cancel_node() -> NodeId {
    NodeId::from_raw(u32::MAX - 2, 0)
}

/// Minimal confirm/cancel overlay: owns one [`InputRouter`], the message
/// text, and the OK/Cancel button rects it hit-tests and renders. `open`
/// pushes a modal; a click/Enter/Space on OK or Cancel, a backdrop click,
/// or Escape all close it again — see [`ConfirmDialogController::take_result`].
#[derive(Debug)]
pub struct ConfirmDialogController {
    router: InputRouter,
    message: String,
    panel_rect: Rect,
    ok_rect: Rect,
    cancel_rect: Rect,
    /// `Some(true)` for OK, `Some(false)` for Cancel/backdrop/Escape, taken
    /// (and cleared) by [`ConfirmDialogController::take_result`] — mirrors
    /// the one-shot "last request wins" shape
    /// `mikui_web::canvas::CanvasApp::pending_clipboard_op` already uses
    /// for a similar fire-once, caller-drains signal.
    result: Option<bool>,
    /// DOM `KeyboardEvent.code` strings whose most recent *press*
    /// landed while this dialog was open — either an ordinary key a
    /// modal swallows outright (review round 3, #385), or Enter/Space
    /// activating the trapped control (review round 2). `InputRouter`'s
    /// own `key_ownership` can't carry either case: it has no "a modal is
    /// open" blanket-swallow concept, nor an activation concept, at all
    /// (see this module's own doc) — `decide_key_press` caches `Ignored`
    /// for an ordinary key regardless of whether a modal is open, and for
    /// Enter/Space regardless of what this controller's own override
    /// later decides — a later OS repeat or the matching key-up would
    /// replay that wrong, stale `Ignored` verdict (and leak through to
    /// whatever the host now exposes under the just-closed dialog)
    /// without a parallel record of what *actually* happened. Cleared only
    /// by a fresh (non-repeat) press or the matching release — mirrors
    /// `key_ownership`'s own "fresh press always re-decides, a release
    /// always mirrors its press" rules, just kept here instead of inside
    /// `InputRouter` since it's specific to concepts `InputRouter`
    /// deliberately doesn't have.
    ///
    /// [`ConfirmDialogController::open`] deliberately does *not* clear
    /// this (review round 4, #385: an earlier version did, and that was
    /// itself the bug) — a key held across a close-then-reopen is still
    /// physically down and still owed its eventual release; forgetting it
    /// mid-hold left that release (and any OS repeat before it) looking
    /// like a fresh, unclaimed key; by the time it actually arrives, this
    /// wasn't it. Suppressing a stale repeat's *activation* potential
    /// never required forgetting it was swallowed in the first place —
    /// the repeat-interception branch above already returns `Consumed`
    /// without re-resolving a click.
    swallowed_keys: HashSet<String>,
}

impl Default for ConfirmDialogController {
    fn default() -> Self {
        let zero_rect = Rect::new(Point::new(0.0, 0.0), Size::new(0.0, 0.0));
        Self {
            router: InputRouter::new(),
            message: String::new(),
            panel_rect: zero_rect,
            ok_rect: zero_rect,
            cancel_rect: zero_rect,
            result: None,
            swallowed_keys: HashSet::new(),
        }
    }
}

impl ConfirmDialogController {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether a dialog is currently open — the router's own modal stack
    /// is the single source of truth (never a separate bool): `pop_modal`
    /// happens from three different places (a button, a backdrop click,
    /// Escape), and a bool tracked alongside it would desync from whichever
    /// of those actually ran.
    pub fn is_open(&self) -> bool {
        self.router.top_modal().is_some()
    }

    /// Test/debug introspection only (#385 review round 3) — whether this
    /// controller's own private [`InputRouter::gesture_owned`] is still
    /// latched `true` even though [`ConfirmDialogController::is_open`] is
    /// already `false`. That combination is exactly the stuck state a
    /// backdrop dismiss can leave behind if the matching release never
    /// arrives (see `mikui_web::canvas::CanvasApp::on_pointer_move`'s own
    /// recovery for why); legitimately `true` while still open (an
    /// in-progress press against OK/Cancel) isn't the same thing, so this
    /// deliberately only reports the already-closed case.
    pub fn debug_gesture_owned_after_close(&self) -> bool {
        !self.is_open() && self.router.gesture_owned()
    }

    /// Test/debug introspection only (#385 review round 6) — `ok_rect`'s
    /// own `"x,y,w,h"` in this controller's own logical-px coordinate
    /// space (same space [`ConfirmDialogController::open`]'s own
    /// `viewport` argument uses), `""` while closed. A host-facing debug
    /// surface reads this to drive a real pointer press/release at OK's
    /// actual on-screen position — a multi-pointer isolation regression
    /// needs a real control's rect, not just Tab+Enter/Space, which
    /// never exercises pointer identity at all. See
    /// `mikui_web::canvas::CanvasHandle::debug_confirm_dialog_ok_rect`.
    pub fn debug_ok_rect_csv(&self) -> String {
        if !self.is_open() {
            return String::new();
        }
        format!(
            "{},{},{},{}",
            self.ok_rect.origin.x,
            self.ok_rect.origin.y,
            self.ok_rect.size.width,
            self.ok_rect.size.height
        )
    }

    /// Open the dialog, centered in `viewport` — the same logical-px
    /// units as every other `WalkOptions::viewport` consumer, but (review
    /// round 11, #385) a `Rect`, not just a `Size`: `viewport.origin` is
    /// where the region to center within actually *starts*, not assumed
    /// to be `(0, 0)`. A host whose own coordinate space can be larger
    /// than what's currently visible (e.g. `mikui_web::canvas::CanvasApp`'s
    /// own canvas, which can grow taller than the browser window — see
    /// that module's own doc) must pass the *visible* sub-region here, or
    /// this dialog centers itself somewhere the user may have no way to
    /// scroll to without dismissing it first. Calling this while
    /// already open replaces the displayed dialog's single modal entry
    /// rather than stacking a second one on top of it (review round 4,
    /// #385) — `is_open`/`take_result` and Escape's own pop-one-entry
    /// contract all assume exactly one entry per logically-open dialog;
    /// two would mean one Escape/backdrop dismiss leaves `top_modal()`
    /// still `Some` (the still-stacked first entry) with no result ever
    /// set, so a second dismissal would be needed to actually close it —
    /// and `swallowed_keys` is deliberately *not* reset here either; see
    /// its own doc for why.
    pub fn open(&mut self, message: impl Into<String>, viewport: Rect) {
        self.message = message.into();
        self.result = None;
        self.recompute_geometry(viewport);

        // Drop any already-open entry for this same dialog first (review
        // round 4, #385) — a no-op `pop_modal` (returns `None`, touches
        // nothing) when nothing was open yet; see this method's own doc
        // for why reopening must replace rather than stack.
        self.router.pop_modal();
        self.router.push_modal(
            dialog_node(),
            self.panel_rect,
            vec![ok_node(), cancel_node()],
        );
    }

    /// Recompute this dialog's own geometry against a new `viewport` —
    /// e.g. the canvas it's hosted on resized while it was showing
    /// (review round 5, #385: geometry was computed only once, at
    /// `open` time, and nothing ever revisited it, so a shrinking canvas
    /// could leave `panel_rect`/`ok_rect`/`cancel_rect` sitting off the
    /// now-smaller viewport entirely), or (review round 11, #385) the
    /// *visible* region moved without the host's own coordinate space
    /// changing size at all — e.g. the page scrolled. `viewport` is a
    /// `Rect`, same as [`ConfirmDialogController::open`]'s own — see
    /// that method's own doc for why `.origin` matters here too. A
    /// no-op while closed — the next `open` call computes this from
    /// scratch anyway, and there's nothing on screen for a resize to
    /// misplace until then.
    pub fn resize(&mut self, viewport: Rect) {
        if !self.is_open() {
            return;
        }
        self.recompute_geometry(viewport);
        self.router.update_top_modal_panel_rect(self.panel_rect);
    }

    /// Shared by [`ConfirmDialogController::open`] and
    /// [`ConfirmDialogController::resize`] — writes `panel_rect`/
    /// `ok_rect`/`cancel_rect`, but never touches the router: `open`
    /// pushes/replaces the modal entry itself right after calling this;
    /// `resize` only ever updates an *already* pushed entry's rect in
    /// place, via [`InputRouter::update_top_modal_panel_rect`].
    fn recompute_geometry(&mut self, viewport: Rect) {
        let panel_w = 320.0_f32.min((viewport.size.width - 48.0).max(160.0));
        let panel_h = 160.0_f32.min((viewport.size.height - 48.0).max(120.0));
        self.panel_rect = Rect::new(
            Point::new(
                viewport.origin.x + (viewport.size.width - panel_w) * 0.5,
                viewport.origin.y + (viewport.size.height - panel_h) * 0.5,
            ),
            Size::new(panel_w, panel_h),
        );

        // Review round 11, #385: `panel_w`'s own floor above (160) is
        // narrower than what two `BUTTON_WIDTH`-wide buttons plus
        // `BUTTON_GAP` and both `PANEL_INSET`s actually need (212) —
        // repro'd with a 200-wide viewport landing `ok_rect` at `x: -16`,
        // clipped off the panel's own left edge. Rather than raising
        // `panel_w`'s floor (which only pushes the same clipping onto an
        // even narrower viewport instead of fixing it), the buttons'
        // own width shrinks to whatever the panel's interior can
        // actually hold, floored at `0.0` only to stay defensive against
        // a theoretical zero/negative viewport — `panel_w`'s own 160
        // floor already keeps this at a real 58px in every reachable
        // narrow case, never that low in practice.
        let interior_w = (panel_w - 2.0 * PANEL_INSET).max(0.0);
        let button_w = ((interior_w - BUTTON_GAP) * 0.5).clamp(0.0, BUTTON_WIDTH);

        let bottom =
            self.panel_rect.origin.y + self.panel_rect.size.height - PANEL_INSET - BUTTON_HEIGHT;
        let right = self.panel_rect.origin.x + self.panel_rect.size.width - PANEL_INSET;
        self.cancel_rect = Rect::new(
            Point::new(right - button_w, bottom),
            Size::new(button_w, BUTTON_HEIGHT),
        );
        self.ok_rect = Rect::new(
            Point::new(self.cancel_rect.origin.x - BUTTON_GAP - button_w, bottom),
            Size::new(button_w, BUTTON_HEIGHT),
        );
    }

    /// `Some(true)`/`Some(false)` once, the first call after OK/Cancel
    /// fires (by click, Enter/Space, backdrop click, or Escape) — `None`
    /// otherwise. Draining (not peeking) mirrors every other one-shot
    /// signal in this crate's host-facing contracts (e.g.
    /// `mikui_web::canvas::CanvasApp::pending_clipboard_op`).
    pub fn take_result(&mut self) -> Option<bool> {
        self.result.take()
    }

    /// Test/debug introspection only (#385) — reads
    /// [`ConfirmDialogController::take_result`]'s own value without
    /// draining it, as `"ok"`/`"cancel"`/`""`. A host-facing debug surface
    /// (e.g. `mikui_web::canvas::CanvasHandle::debug_confirm_dialog_result`)
    /// reads this directly, since this crate's own production contract
    /// has no real consumer of `take_result` yet to drain it instead (a
    /// confirm/cancel action's actual effect is for whatever caller opens
    /// the dialog to decide, same as every other hand-rolled overlay in
    /// this module's own doc comment).
    pub fn debug_result_label(&self) -> String {
        match self.result {
            Some(true) => "ok".to_string(),
            Some(false) => "cancel".to_string(),
            None => String::new(),
        }
    }

    /// Test/debug introspection only (#385) — `"ok"`/`"cancel"` for
    /// whichever control [`InputRouter::trapped_focus_node`] currently
    /// sits on, `""` otherwise (no dialog open, or one open with Tab not
    /// yet pressed). A host-facing debug surface (e.g.
    /// `mikui_web::canvas::CanvasHandle::debug_confirm_dialog_trapped_focus`)
    /// reads this directly rather than comparing a raw `NodeId` itself,
    /// since `ok_node`/`cancel_node` aren't exposed outside this module.
    pub fn debug_trapped_focus_label(&self) -> String {
        match self.router.trapped_focus_node() {
            Some(node) if node == ok_node() => "ok".to_string(),
            Some(node) if node == cancel_node() => "cancel".to_string(),
            _ => String::new(),
        }
    }

    fn hit_entries(&self) -> [HitTestEntry; 2] {
        [
            HitTestEntry {
                node: ok_node(),
                rect: self.ok_rect,
                action: None,
                disabled: false,
                corner_radii: CornerRadii::all(0.0),
                clip_rect: None,
                rounded_clip: None,
                value_rect: None,
                transform: None,
            },
            HitTestEntry {
                node: cancel_node(),
                rect: self.cancel_rect,
                action: None,
                disabled: false,
                corner_radii: CornerRadii::all(0.0),
                clip_rect: None,
                rounded_clip: None,
                value_rect: None,
                transform: None,
            },
        ]
    }

    /// A button's own click resolves the dialog; `InputRouter` itself never
    /// pops the modal for an owned-node click (dialog.rs's own doc: the
    /// *caller* decides what a click on its own controls means), unlike the
    /// backdrop-dismiss and Escape paths below, which pop it internally.
    fn resolve_click(&mut self, node: NodeId) {
        if node == ok_node() {
            self.result = Some(true);
        } else if node == cancel_node() {
            self.result = Some(false);
        }
        self.router.pop_modal();
    }

    /// Feed one DOM pointer press/release (#385) — same physical x/y
    /// contract [`InputRouter::route_pointer_input`] documents; call
    /// [`ConfirmDialogController::route_cursor_moved`] with the same
    /// coordinates first. Safe to call unconditionally, open or closed
    /// (review round 2, #385): a closed dialog passes no hit targets at
    /// all, rather than its own stale `ok_rect`/`cancel_rect` from the
    /// last time it *was* open — `InputRouter::route_pointer_input`'s own
    /// "no modal open" path hit-tests whatever `hit_entries` it's given
    /// unscoped (its own doc, `scope_to_topmost_modal`), so those leftover
    /// rects would otherwise keep arming/firing a click against wherever
    /// OK/Cancel last rendered, forever, even with nothing on screen there
    /// any more.
    pub fn route_pointer_input(&mut self, pressed: bool, scale_factor: f64) -> RouteOutcome {
        let was_open = self.is_open();
        let entries = self.hit_entries();
        let outcome = self.router.route_pointer_input(
            pressed,
            if was_open { &entries } else { &[] },
            scale_factor,
        );
        if let Some(click) = outcome.click {
            self.resolve_click(click.node);
        } else if was_open && !self.is_open() {
            // `InputRouter::route_pointer_input` already popped the modal
            // itself (a press that missed every owned control and landed
            // outside the panel rect — backdrop dismiss); treat it exactly
            // like Cancel rather than leaving `result` unset.
            self.result = Some(false);
        }
        outcome
    }

    pub fn route_cursor_moved(&mut self, x: f64, y: f64) -> RouteOutcome {
        self.router.route_cursor_moved(x, y)
    }

    /// Mirrors [`InputRouter::route_cursor_left`] — see that method's own
    /// doc.
    pub fn route_cursor_left(&mut self) -> RouteOutcome {
        self.router.route_cursor_left()
    }

    /// Mirrors [`InputRouter::route_focus_lost`] — see that method's own
    /// doc.
    pub fn route_focus_lost(&mut self) -> RouteOutcome {
        self.router.route_focus_lost()
    }

    /// Latch Shift's held state for Tab's direction (#385) — a DOM caller
    /// reads it off the same `KeyboardEvent::shift_key()` every key event
    /// already carries; see [`InputRouter::route_modifiers_changed`]'s own
    /// doc for why this is a separate call rather than a `route_keyboard`
    /// parameter.
    pub fn route_modifiers_changed(&mut self, shift: bool) -> RouteOutcome {
        self.router.route_modifiers_changed(shift)
    }

    /// Feed one DOM key press *or* release (#385) — `pressed` is `false`
    /// for a release. `code` is a DOM `KeyboardEvent.code` string, turned
    /// into a `crate::input_router::RouterKey` internally via
    /// [`router_key_from_dom_code`] — the caller passes the raw string
    /// straight through, same as it would to
    /// `web_sys::KeyboardEvent::code`. Safe to call unconditionally, open
    /// or closed, same as [`ConfirmDialogController::route_pointer_input`]
    /// — a closed dialog passes no hit targets, so Tab/the modal-owned
    /// path never see a stale OK/Cancel identity to trap against.
    pub fn route_keyboard(&mut self, code: &str, pressed: bool, repeat: bool) -> RouteOutcome {
        let was_open = self.is_open();
        // Review round 6, #385: the numeric keypad's own Enter key is a
        // *distinct* DOM code ("NumpadEnter", not "Enter") for exactly
        // the reason every other keypad key is — a host that cares can
        // tell it apart from the main one — but it activates whichever
        // control the Tab trap sits on identically. `code` (not a
        // normalized "Enter") is still what gets inserted into
        // `swallowed_keys` below, so its own repeat/release tracking
        // stays keyed on its real identity rather than colliding with a
        // simultaneously-held main-keyboard Enter's.
        let is_activation_key = code == "Enter" || code == "NumpadEnter" || code == "Space";

        // `InputRouter`'s own `key_ownership` has no concept of either
        // this controller's own Enter/Space activation, or a modal's own
        // blanket "swallow every key while I'm open" rule (see
        // `swallowed_keys`'s own doc) — for an *ordinary* key (anything
        // but Escape/Tab) it caches `Ignored` regardless of whether a
        // modal is open, since this controller's own private router never
        // sets its own `text_focus`. Intercept a repeat here, before
        // `InputRouter` ever sees it, so it replays *this* controller's
        // own verdict instead of that stale one.
        if pressed && repeat && self.swallowed_keys.contains(code) {
            return RouteOutcome {
                routed: Routed::Consumed,
                click: None,
            };
        }
        // A fresh (non-repeat) press always re-decides, never trusting
        // whatever an earlier, unrelated press left behind — mirrors
        // `InputRouter::key_ownership`'s own rule for the same reason.
        if pressed && !repeat {
            self.swallowed_keys.remove(code);
        }

        let key = router_key_from_dom_code(code);
        let entries = self.hit_entries();
        let outcome =
            self.router
                .route_keyboard(key, pressed, repeat, if was_open { &entries } else { &[] });

        if was_open && !self.is_open() {
            // Escape: `InputRouter::decide_escape_press` already popped the
            // modal internally.
            self.result = Some(false);
            return outcome;
        }

        // The release side of the same override: `InputRouter`'s own
        // release path mirrors whatever its *press* decided (`Ignored`
        // for an ordinary key or an activation key alike, per the above),
        // not what this controller actually did with it.
        // `swallowed_keys.remove` both answers "was this key's press one
        // this controller claimed?" and clears the record for the next
        // physical press of the same code, same lifecycle as a real
        // `key_ownership` entry.
        if !pressed && self.swallowed_keys.remove(code) {
            return RouteOutcome {
                routed: Routed::Consumed,
                click: None,
            };
        }

        // `InputRouter` has no keyboard-activation concept of its own (see
        // this module's doc) — Enter/Space on whichever control the Tab
        // trap currently sits on is this controller's own addition.
        if was_open && pressed && !repeat && is_activation_key {
            if let Some(trapped) = self.router.trapped_focus_node() {
                self.swallowed_keys.insert(code.to_string());
                self.resolve_click(trapped);
                return RouteOutcome {
                    routed: Routed::Consumed,
                    click: Some(ClickHit {
                        node: trapped,
                        action: None,
                        rect: if trapped == ok_node() {
                            self.ok_rect
                        } else {
                            self.cancel_rect
                        },
                        value_rect: None,
                        local_cursor: None,
                    }),
                };
            }
        }

        // A modal open at press time is every key's to swallow for as
        // long as it's held and until its release, not just
        // Escape/Tab/Enter/Space (review round 3, #385) — e.g. a letter
        // key typed into whatever `TextField` the dialog is covering
        // must not reach it just because `InputRouter`'s own
        // `decide_key_press` has nothing special to say about it.
        if was_open && pressed && !repeat {
            self.swallowed_keys.insert(code.to_string());
            return RouteOutcome {
                routed: Routed::Consumed,
                click: outcome.click,
            };
        }

        outcome
    }

    /// Draw the dialog, if open — a no-op otherwise. Call after the main
    /// tree's own scene content so the backdrop/panel composite on top
    /// (same stacking contract [`titled_dialog`]'s own doc documents).
    ///
    /// The panel border is the raw `--border` token, exact on a
    /// `BlendSpace::SrgbDirect` target. A host that knows its target uses
    /// [`Self::render_for_blend_space`] instead (#1240).
    pub fn render(&self, scene: &mut Scene, theme: &WgpuTheme) {
        self.render_with_target(scene, theme, None);
    }

    /// [`Self::render`], with the translucent panel border solved for
    /// `blend_space`. `root_backdrop` is the walk's own
    /// `WalkOptions::root_backdrop` (`None`: the opaque theme `surface`, as
    /// the walker seeds it) (#1240).
    pub fn render_for_blend_space(
        &self,
        scene: &mut Scene,
        theme: &WgpuTheme,
        blend_space: BlendSpace,
        root_backdrop: Option<Color>,
    ) {
        let backdrop = crate::walker::seed_ambient_background(theme, root_backdrop);
        self.render_with_target(scene, theme, Some((blend_space, backdrop)));
    }

    fn render_with_target(
        &self,
        scene: &mut Scene,
        theme: &WgpuTheme,
        target: Option<(BlendSpace, Color)>,
    ) {
        if !self.is_open() {
            return;
        }
        let from = scene.primitives.len();
        let content = titled_dialog(
            scene,
            self.panel_rect,
            "Confirm",
            theme.dialog(),
            theme.title_style(),
        );
        if let Some((space, backdrop)) = target {
            crate::theme::resolve_border_tokens(scene, from, theme, backdrop, space);
        }
        let message_height = (self.ok_rect.origin.y - content.origin.y - PANEL_INSET).max(0.0);
        label(
            scene,
            Rect::new(
                content.origin,
                Size::new(content.size.width, message_height),
            ),
            self.message.clone(),
            theme.body_style(),
        );

        let trapped = self.router.trapped_focus_node();
        // Neither button is ever disabled here, so `supports_disabled_layers`
        // is moot either way — `false`, same reasoning as every other
        // no-vibrancy-awareness call site (#558 vibrancy review round 12).
        button(
            scene,
            self.ok_rect,
            "OK",
            ButtonVariant::Default,
            ButtonSize::Default,
            ButtonState::Idle,
            false,
            trapped == Some(ok_node()),
            theme,
            false,
        );
        button(
            scene,
            self.cancel_rect,
            "Cancel",
            ButtonVariant::Outline,
            ButtonSize::Default,
            ButtonState::Idle,
            false,
            trapped == Some(cancel_node()),
            theme,
            false,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::rect_contains;

    fn viewport() -> Rect {
        viewport_rect(800.0, 600.0)
    }

    /// Review round 11, #385: every test viewport here starts at
    /// `(0, 0)` — none of these exercise a visible region that itself
    /// starts offset within a larger host coordinate space (that's
    /// `mikui_web::canvas`'s own concern, covered there instead).
    fn viewport_rect(width: f32, height: f32) -> Rect {
        Rect::new(Point::new(0.0, 0.0), Size::new(width, height))
    }

    fn opened() -> ConfirmDialogController {
        let mut dialog = ConfirmDialogController::new();
        dialog.open("Are you sure?", viewport());
        dialog
    }

    /// #1240: the web canvas, the one caller, walks in `SrgbDirect` or in
    /// `Linear` (`ReadableSrgb` mode). The panel border keeps the raw
    /// `--border` token through `render` and on `SrgbDirect`, and is solved on
    /// `Linear`.
    #[test]
    fn panel_border_follows_the_callers_blend_space() {
        use crate::scene::Primitive;
        let theme = WgpuTheme::dark();
        let token = theme.tokens.border;
        let borders = |scene: &Scene| -> Vec<Color> {
            scene
                .primitives
                .iter()
                .filter_map(|p| match p {
                    Primitive::Quad(q) => q.stroke.map(|s| s.color),
                    #[cfg(feature = "slug")]
                    Primitive::VectorPath(path) => {
                        path.stroke.is_some().then_some(path.stroke_color)
                    }
                    #[cfg(feature = "slug")]
                    Primitive::VectorPathWithBorder { border_color, .. } => Some(*border_color),
                    _ => None,
                })
                // The `--border` colour at or below its own alpha: not the
                // Outline button's 15% `--input` edge.
                .filter(|c| c.with_alpha(token.a) == token && c.a <= token.a)
                .collect()
        };
        let dialog = opened();
        let paint = |space: Option<BlendSpace>| {
            let mut scene = Scene::new(viewport().size);
            match space {
                None => dialog.render(&mut scene, &theme),
                Some(space) => dialog.render_for_blend_space(&mut scene, &theme, space, None),
            }
            borders(&scene)
        };

        let raw = paint(None);
        assert!(!raw.is_empty(), "the panel has a border");
        assert!(raw.iter().all(|c| *c == token), "render keeps the token");
        assert_eq!(paint(Some(BlendSpace::SrgbDirect)), raw);
        let linear = paint(Some(BlendSpace::Linear));
        assert_eq!(linear.len(), raw.len());
        assert!(linear.iter().any(|c| c.a < token.a), "Linear is solved");
    }

    fn press(dialog: &mut ConfirmDialogController, x: f64, y: f64) -> RouteOutcome {
        dialog.route_cursor_moved(x, y);
        dialog.route_pointer_input(true, 1.0)
    }

    fn release(dialog: &mut ConfirmDialogController, x: f64, y: f64) -> RouteOutcome {
        dialog.route_cursor_moved(x, y);
        dialog.route_pointer_input(false, 1.0)
    }

    fn press_release(dialog: &mut ConfirmDialogController, x: f64, y: f64) -> RouteOutcome {
        press(dialog, x, y);
        release(dialog, x, y)
    }

    #[test]
    fn open_pushes_a_modal_and_is_open_reports_it() {
        let dialog = opened();
        assert!(dialog.is_open());
    }

    #[test]
    fn clicking_ok_fires_a_true_result_and_closes_the_dialog() {
        let mut dialog = opened();
        let center = dialog.ok_rect.origin;
        let outcome = press_release(&mut dialog, center.x as f64 + 1.0, center.y as f64 + 1.0);
        assert!(outcome.routed.is_consumed());
        assert_eq!(outcome.click.map(|c| c.node), Some(ok_node()));
        assert_eq!(dialog.take_result(), Some(true));
        assert!(!dialog.is_open());
    }

    #[test]
    fn clicking_cancel_fires_a_false_result_and_closes_the_dialog() {
        let mut dialog = opened();
        let center = dialog.cancel_rect.origin;
        press_release(&mut dialog, center.x as f64 + 1.0, center.y as f64 + 1.0);
        assert_eq!(dialog.take_result(), Some(false));
        assert!(!dialog.is_open());
    }

    #[test]
    fn clicking_the_backdrop_closes_with_a_false_result() {
        let mut dialog = opened();
        // Outside the panel rect entirely.
        press_release(&mut dialog, 2.0, 2.0);
        assert_eq!(dialog.take_result(), Some(false));
        assert!(!dialog.is_open());
    }

    #[test]
    fn clicking_the_panel_interior_but_not_a_button_closes_nothing() {
        let mut dialog = opened();
        let interior = dialog.panel_rect.origin;
        press_release(
            &mut dialog,
            interior.x as f64 + 4.0,
            interior.y as f64 + 4.0,
        );
        assert_eq!(dialog.take_result(), None);
        assert!(dialog.is_open());
    }

    #[test]
    fn escape_closes_the_dialog_with_a_false_result() {
        let mut dialog = opened();
        let outcome = dialog.route_keyboard("Escape", true, false);
        assert!(outcome.routed.is_consumed());
        assert_eq!(dialog.take_result(), Some(false));
        assert!(!dialog.is_open());
    }

    #[test]
    fn tab_then_shift_tab_cycle_between_ok_and_cancel() {
        let mut dialog = opened();
        dialog.route_keyboard("Tab", true, false);
        assert_eq!(dialog.router.trapped_focus_node(), Some(ok_node()));
        dialog.route_keyboard("Tab", true, false);
        assert_eq!(dialog.router.trapped_focus_node(), Some(cancel_node()));

        dialog.route_modifiers_changed(true);
        dialog.route_keyboard("Tab", true, false);
        assert_eq!(dialog.router.trapped_focus_node(), Some(ok_node()));
    }

    #[test]
    fn enter_activates_the_trapped_control() {
        let mut dialog = opened();
        dialog.route_keyboard("Tab", true, false);
        assert_eq!(dialog.router.trapped_focus_node(), Some(ok_node()));

        let outcome = dialog.route_keyboard("Enter", true, false);
        assert!(outcome.routed.is_consumed());
        assert_eq!(outcome.click.map(|c| c.node), Some(ok_node()));
        assert_eq!(dialog.take_result(), Some(true));
        assert!(!dialog.is_open());
    }

    #[test]
    fn space_activates_the_trapped_control() {
        let mut dialog = opened();
        dialog.route_keyboard("Tab", true, false);
        dialog.route_keyboard("Tab", true, false);
        assert_eq!(dialog.router.trapped_focus_node(), Some(cancel_node()));

        dialog.route_keyboard("Space", true, false);
        assert_eq!(dialog.take_result(), Some(false));
        assert!(!dialog.is_open());
    }

    #[test]
    fn enter_before_any_tab_press_activates_nothing_but_is_still_swallowed() {
        let mut dialog = opened();
        // Nothing is trap-focused yet, so this doesn't activate OK/Cancel
        // — but a modal open at press time swallows *every* key, not just
        // the ones it has something special to say about (review round
        // 3), so it must still report `Consumed`.
        let outcome = dialog.route_keyboard("Enter", true, false);
        assert!(outcome.routed.is_consumed());
        assert_eq!(dialog.take_result(), None);
        assert!(dialog.is_open());
    }

    #[test]
    fn no_modal_open_leaves_keyboard_and_pointer_events_unconsumed() {
        let mut dialog = ConfirmDialogController::new();
        assert!(!dialog.is_open());
        let key_outcome = dialog.route_keyboard("Escape", true, false);
        assert!(!key_outcome.routed.is_consumed());
        let pointer_outcome = press_release(&mut dialog, 10.0, 10.0);
        assert!(!pointer_outcome.routed.is_consumed());
        assert_eq!(dialog.take_result(), None);
    }

    // Regression coverage for PR #621 review round 2.

    #[test]
    fn escape_repeat_after_close_is_still_reported_consumed() {
        let mut dialog = opened();
        let first = dialog.route_keyboard("Escape", true, false);
        assert!(first.routed.is_consumed());
        assert!(!dialog.is_open());
        assert_eq!(dialog.take_result(), Some(false));

        // The OS auto-repeats a still-held key after the dialog it closed
        // is already gone; `CanvasApp::on_key_down`'s own gate relies on
        // this staying `Consumed` so it doesn't leak through to whatever
        // the dialog had been covering.
        let repeat = dialog.route_keyboard("Escape", true, true);
        assert!(repeat.routed.is_consumed());
        // Already drained above; the repeat must not fire a second result.
        assert_eq!(dialog.take_result(), None);
    }

    #[test]
    fn space_activation_repeat_and_release_are_consumed_but_a_later_fresh_press_is_not() {
        let mut dialog = opened();
        dialog.route_keyboard("Tab", true, false);
        assert_eq!(dialog.router.trapped_focus_node(), Some(ok_node()));

        let press = dialog.route_keyboard("Space", true, false);
        assert!(press.routed.is_consumed());
        assert_eq!(dialog.take_result(), Some(true));
        assert!(!dialog.is_open());

        // Held key: the OS repeats it after the activation already closed
        // the dialog.
        let repeat = dialog.route_keyboard("Space", true, true);
        assert!(repeat.routed.is_consumed());

        // The eventual key-up of that same held press.
        let release = dialog.route_keyboard("Space", false, false);
        assert!(release.routed.is_consumed());

        // A genuinely new press afterwards (the user let go and pressed
        // Space again) must reach whatever the dialog had been covering —
        // it is not itself an activation (nothing is open, nothing is
        // trapped) and must not replay the old one.
        let fresh = dialog.route_keyboard("Space", true, false);
        assert!(!fresh.routed.is_consumed());
        let fresh_release = dialog.route_keyboard("Space", false, false);
        assert!(!fresh_release.routed.is_consumed());
    }

    #[test]
    fn enter_activation_repeat_and_release_are_consumed() {
        let mut dialog = opened();
        dialog.route_keyboard("Tab", true, false);

        let press = dialog.route_keyboard("Enter", true, false);
        assert!(press.routed.is_consumed());
        assert!(!dialog.is_open());

        let repeat = dialog.route_keyboard("Enter", true, true);
        assert!(repeat.routed.is_consumed());
        let release = dialog.route_keyboard("Enter", false, false);
        assert!(release.routed.is_consumed());
    }

    // Regression coverage for PR #621 review round 6.

    #[test]
    fn numpad_enter_activates_the_trapped_control_too() {
        let mut dialog = opened();
        dialog.route_keyboard("Tab", true, false);
        assert_eq!(dialog.router.trapped_focus_node(), Some(ok_node()));

        // The numeric keypad's own Enter is a distinct DOM code from the
        // main keyboard's — it must still activate whichever control the
        // Tab trap sits on, the same as "Enter" or "Space" does.
        let press = dialog.route_keyboard("NumpadEnter", true, false);
        assert!(press.routed.is_consumed());
        assert_eq!(dialog.take_result(), Some(true));
        assert!(!dialog.is_open());

        let repeat = dialog.route_keyboard("NumpadEnter", true, true);
        assert!(repeat.routed.is_consumed());
        let release = dialog.route_keyboard("NumpadEnter", false, false);
        assert!(release.routed.is_consumed());
    }

    #[test]
    fn numpad_enter_and_main_enter_track_their_own_identity_independently() {
        let mut dialog = opened();
        dialog.route_keyboard("Tab", true, false);
        assert_eq!(dialog.router.trapped_focus_node(), Some(ok_node()));

        // Activate via the main keyboard's Enter — "Enter" (not
        // "NumpadEnter") is what lands in `swallowed_keys`.
        let press = dialog.route_keyboard("Enter", true, false);
        assert!(press.routed.is_consumed());
        assert_eq!(dialog.take_result(), Some(true));
        assert!(!dialog.is_open());

        // A fresh, unrelated "NumpadEnter" press afterwards must not be
        // mistaken for a repeat of "Enter"'s own swallowed record —
        // `code` itself keys `swallowed_keys`, not a normalized "this is
        // an Enter-like key" bucket (review round 6's own "don't just
        // alias it to Enter" instruction).
        let numpad_fresh = dialog.route_keyboard("NumpadEnter", true, false);
        assert!(!numpad_fresh.routed.is_consumed());
    }

    #[test]
    fn escape_then_clicking_the_former_ok_rect_fires_nothing() {
        let mut dialog = opened();
        let ok_origin = dialog.ok_rect.origin;
        dialog.route_keyboard("Escape", true, false);
        assert_eq!(dialog.take_result(), Some(false));
        assert!(!dialog.is_open());

        // The dialog is closed, but its last OK rect is still sitting in
        // `self.ok_rect` (never reset) — a click landing exactly there
        // must not resurrect it.
        let outcome = press_release(
            &mut dialog,
            ok_origin.x as f64 + 1.0,
            ok_origin.y as f64 + 1.0,
        );
        assert!(!outcome.routed.is_consumed());
        assert!(outcome.click.is_none());
        assert_eq!(dialog.take_result(), None);
    }

    #[test]
    fn pressing_ok_then_escape_then_releasing_on_ok_fires_no_click() {
        let mut dialog = opened();
        let ok_center = dialog.ok_rect.origin;
        let x = ok_center.x as f64 + 1.0;
        let y = ok_center.y as f64 + 1.0;

        let press_outcome = press(&mut dialog, x, y);
        assert!(press_outcome.routed.is_consumed());
        assert!(dialog.is_open());

        let escape_outcome = dialog.route_keyboard("Escape", true, false);
        assert!(escape_outcome.routed.is_consumed());
        assert_eq!(dialog.take_result(), Some(false));
        assert!(!dialog.is_open());

        // The physical release of the press that was already armed
        // against OK before Escape closed the dialog out from under it —
        // still `InputRouter`'s to consume (it owned the gesture), but it
        // must not fire OK's click now that the dialog is gone, nor
        // overwrite Escape's own `Some(false)` result.
        let release_outcome = release(&mut dialog, x, y);
        assert!(release_outcome.routed.is_consumed());
        assert!(release_outcome.click.is_none());
        assert_eq!(dialog.take_result(), None);
    }

    #[test]
    fn an_ordinary_key_held_through_the_dialogs_own_close_stays_consumed_until_release() {
        let mut dialog = opened();

        // 'A' has no special meaning to `InputRouter` at all — review
        // round 3's own regression: a modal open at press time must
        // still swallow it, the same as Escape/Tab/Enter/Space, or a
        // `TextField` underneath would see it leak through once the
        // dialog that's covering it closes.
        let press = dialog.route_keyboard("KeyA", true, false);
        assert!(press.routed.is_consumed());

        let escape = dialog.route_keyboard("Escape", true, false);
        assert!(escape.routed.is_consumed());
        assert!(!dialog.is_open());
        assert_eq!(dialog.take_result(), Some(false));

        // The OS repeats the still-held 'A' after the dialog it was
        // typed into is already gone.
        let repeat = dialog.route_keyboard("KeyA", true, true);
        assert!(repeat.routed.is_consumed());
        assert_eq!(dialog.take_result(), None);

        // Its eventual key-up.
        let release = dialog.route_keyboard("KeyA", false, false);
        assert!(release.routed.is_consumed());

        // A genuinely new press afterwards (the user let go and pressed
        // 'A' again) must reach whatever the dialog had been covering —
        // nothing is open any more, so this is an ordinary, unclaimed
        // key.
        let fresh = dialog.route_keyboard("KeyA", true, false);
        assert!(!fresh.routed.is_consumed());
        let fresh_release = dialog.route_keyboard("KeyA", false, false);
        assert!(!fresh_release.routed.is_consumed());
    }

    #[test]
    fn a_key_held_across_a_close_then_reopen_stays_swallowed_until_its_own_release() {
        let mut dialog = opened();

        // 'A' is still physically down when the first dialog closes.
        let press = dialog.route_keyboard("KeyA", true, false);
        assert!(press.routed.is_consumed());
        let escape = dialog.route_keyboard("Escape", true, false);
        assert!(escape.routed.is_consumed());
        assert!(!dialog.is_open());
        assert_eq!(dialog.take_result(), Some(false));

        // A second dialog opens while 'A' is still held — review round 4,
        // #385's own regression: an earlier `open()` cleared `swallowed_
        // keys` here, forgetting 'A' was ever swallowed.
        dialog.open("Another one?", viewport());
        assert!(dialog.is_open());
        dialog.route_keyboard("Escape", true, false);
        assert!(!dialog.is_open());
        assert_eq!(dialog.take_result(), Some(false));

        // The OS repeats the still-held 'A' after *both* dialogs are
        // already gone — must still read back as the same swallowed key
        // from the very first press, not a fresh, unclaimed one.
        let repeat = dialog.route_keyboard("KeyA", true, true);
        assert!(repeat.routed.is_consumed());

        // Its eventual key-up, likewise.
        let release = dialog.route_keyboard("KeyA", false, false);
        assert!(release.routed.is_consumed());

        // A genuinely fresh press afterwards is an ordinary, unclaimed
        // key again.
        let fresh = dialog.route_keyboard("KeyA", true, false);
        assert!(!fresh.routed.is_consumed());
    }

    #[test]
    fn reopening_while_already_open_replaces_rather_than_stacks() {
        let mut dialog = opened();
        assert!(dialog.is_open());

        dialog.open("Reopened while still showing", viewport());
        assert!(dialog.is_open());

        // One Escape must close the dialog that's actually displayed, not
        // merely pop a duplicate stack entry out from under it (review
        // round 4, #385).
        let outcome = dialog.route_keyboard("Escape", true, false);
        assert!(outcome.routed.is_consumed());
        assert!(!dialog.is_open());
        assert_eq!(dialog.take_result(), Some(false));
    }

    #[test]
    fn reopening_while_already_open_still_updates_the_message() {
        let mut dialog = opened();
        dialog.open("Reopened with a different message", viewport());
        assert_eq!(dialog.message, "Reopened with a different message");
    }

    #[test]
    fn resize_while_open_keeps_the_ok_button_on_screen() {
        let mut dialog = opened();
        let shrunk = viewport_rect(320.0, 240.0);
        dialog.resize(shrunk);

        // Review round 5, #385's own repro: open wide, shrink narrow — the
        // OK button must stay within the new, smaller viewport, not sit
        // off-screen at coordinates computed against the viewport that
        // was current when the dialog first opened.
        assert!(dialog.ok_rect.origin.x >= 0.0);
        assert!(dialog.ok_rect.origin.x + dialog.ok_rect.size.width <= shrunk.size.width);
        assert!(dialog.panel_rect.origin.x + dialog.panel_rect.size.width <= shrunk.size.width);
    }

    #[test]
    fn resize_while_closed_is_a_no_op() {
        let mut dialog = ConfirmDialogController::new();
        let before = (dialog.panel_rect, dialog.ok_rect, dialog.cancel_rect);
        dialog.resize(viewport_rect(100.0, 100.0));
        assert!(!dialog.is_open());
        assert_eq!(
            (dialog.panel_rect, dialog.ok_rect, dialog.cancel_rect),
            before
        );
    }

    #[test]
    fn resize_while_open_updates_the_routers_own_panel_rect_too() {
        let mut dialog = opened();
        // Inside the original (800x600) viewport's centered panel, but
        // outside where a much smaller viewport's panel will land —
        // see this test's own math below.
        let probe_x = 500.0_f64;
        let probe_y = 300.0_f64;

        let shrunk = viewport_rect(300.0, 200.0);
        dialog.resize(shrunk);
        // panel_w = min(320, max(160, 300-48)) = 252; origin.x = (300-252)/2 = 24
        // panel_h = min(160, max(120, 200-48)) = 152; origin.y = (200-152)/2 = 24
        // so the new panel is x:[24,276], y:[24,176] — `probe` (500,300) is
        // outside it on both axes.
        assert!(!rect_contains(
            dialog.panel_rect,
            Point::new(probe_x as f32, probe_y as f32)
        ));

        // If `InputRouter`'s own copy of `panel_rect` (what backdrop-click
        // detection actually hit-tests against) hadn't been updated too,
        // `probe` would still read as "inside the dialog's interior" by
        // the router's stale, pre-resize rect, and this press would be a
        // no-op instead of a backdrop dismiss.
        let outcome = press_release(&mut dialog, probe_x, probe_y);
        assert!(outcome.routed.is_consumed());
        assert!(!dialog.is_open());
        assert_eq!(dialog.take_result(), Some(false));
    }

    #[test]
    fn narrow_viewport_shrinks_the_buttons_instead_of_clipping_them() {
        // Review round 11, #385's own repro: a 200x600 viewport used to
        // land `ok_rect` at `x: -16` — `panel_w` floors at 160, but two
        // fixed `BUTTON_WIDTH`s plus `BUTTON_GAP` and both `PANEL_INSET`s
        // need 212, so the buttons overflowed the panel's own left edge.
        let mut dialog = ConfirmDialogController::new();
        dialog.open("Are you sure?", viewport_rect(200.0, 600.0));

        assert!(
            dialog.ok_rect.origin.x >= dialog.panel_rect.origin.x + PANEL_INSET,
            "ok_rect.origin.x = {}, panel interior starts at {}",
            dialog.ok_rect.origin.x,
            dialog.panel_rect.origin.x + PANEL_INSET,
        );
        assert!(
            dialog.cancel_rect.origin.x + dialog.cancel_rect.size.width
                <= dialog.panel_rect.origin.x + dialog.panel_rect.size.width - PANEL_INSET,
        );
        // Both buttons still have *some* real width and stay distinct
        // rather than collapsing to zero or overlapping.
        assert!(dialog.ok_rect.size.width > 0.0);
        assert!(dialog.ok_rect.origin.x + dialog.ok_rect.size.width < dialog.cancel_rect.origin.x);
    }

    #[test]
    fn open_centers_within_the_viewports_own_origin_not_canvas_local_zero() {
        // Review round 11, #385: `viewport` is a `Rect`, not just a
        // `Size` — a host whose own coordinate space is larger than
        // what's currently visible (e.g. a tall canvas, scrolled) must
        // be able to say the visible region itself starts somewhere
        // other than `(0, 0)`.
        let mut dialog = ConfirmDialogController::new();
        let offset_viewport = Rect::new(Point::new(0.0, 500.0), Size::new(800.0, 600.0));
        dialog.open("Are you sure?", offset_viewport);

        // panel_w = 320, panel_h = 160 (both at their own max, since
        // 800/600 are well above the floor) — origin.y = 500 + (600-160)/2 = 720.
        assert_eq!(dialog.panel_rect.origin.y, 720.0);
        assert!(dialog.panel_rect.origin.y >= offset_viewport.origin.y);
        assert!(
            dialog.panel_rect.origin.y + dialog.panel_rect.size.height
                <= offset_viewport.origin.y + offset_viewport.size.height
        );
    }
}
