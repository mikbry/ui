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

use mikui_core::input::Routed;
use mikui_runtime::NodeId;

use crate::components::{button, label, titled_dialog};
use crate::input_router::{router_key_from_dom_code, InputRouter, RouteOutcome};
use crate::pointer::ClickHit;
use crate::theme::{ButtonSize, ButtonState, ButtonVariant, WgpuTheme};
use crate::types::{CornerRadii, Point, Rect, Scene, Size};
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

    /// Open the dialog, centered in `viewport` (same logical-px space as
    /// every other `WalkOptions::viewport` consumer).
    pub fn open(&mut self, message: impl Into<String>, viewport: Size) {
        self.message = message.into();
        self.result = None;

        let panel_w = 320.0_f32.min((viewport.width - 48.0).max(160.0));
        let panel_h = 160.0_f32.min((viewport.height - 48.0).max(120.0));
        self.panel_rect = Rect::new(
            Point::new(
                (viewport.width - panel_w) * 0.5,
                (viewport.height - panel_h) * 0.5,
            ),
            Size::new(panel_w, panel_h),
        );

        let bottom =
            self.panel_rect.origin.y + self.panel_rect.size.height - PANEL_INSET - BUTTON_HEIGHT;
        let right = self.panel_rect.origin.x + self.panel_rect.size.width - PANEL_INSET;
        self.cancel_rect = Rect::new(
            Point::new(right - BUTTON_WIDTH, bottom),
            Size::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        );
        self.ok_rect = Rect::new(
            Point::new(
                self.cancel_rect.origin.x - BUTTON_GAP - BUTTON_WIDTH,
                bottom,
            ),
            Size::new(BUTTON_WIDTH, BUTTON_HEIGHT),
        );

        self.router.push_modal(
            dialog_node(),
            self.panel_rect,
            vec![ok_node(), cancel_node()],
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
            },
            HitTestEntry {
                node: cancel_node(),
                rect: self.cancel_rect,
                action: None,
                disabled: false,
                corner_radii: CornerRadii::all(0.0),
                clip_rect: None,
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
    /// coordinates first.
    pub fn route_pointer_input(&mut self, pressed: bool, scale_factor: f64) -> RouteOutcome {
        let was_open = self.is_open();
        let entries = self.hit_entries();
        let outcome = self
            .router
            .route_pointer_input(pressed, &entries, scale_factor);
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

    /// Feed one DOM key press/release (#385). `code` is a DOM
    /// `KeyboardEvent.code` string, turned into a
    /// `crate::input_router::RouterKey` internally via
    /// [`router_key_from_dom_code`] — the caller passes the raw string
    /// straight through, same as it would to
    /// `web_sys::KeyboardEvent::code`.
    pub fn route_keyboard(&mut self, code: &str, pressed: bool, repeat: bool) -> RouteOutcome {
        let was_open = self.is_open();
        let key = router_key_from_dom_code(code);
        let entries = self.hit_entries();
        let outcome = self.router.route_keyboard(key, pressed, repeat, &entries);

        if was_open && !self.is_open() {
            // Escape: `InputRouter::decide_escape_press` already popped the
            // modal internally.
            self.result = Some(false);
            return outcome;
        }

        // `InputRouter` has no keyboard-activation concept of its own (see
        // this module's doc) — Enter/Space on whichever control the Tab
        // trap currently sits on is this controller's own addition.
        if was_open && pressed && !repeat && (code == "Enter" || code == "Space") {
            if let Some(trapped) = self.router.trapped_focus_node() {
                self.resolve_click(trapped);
                return RouteOutcome {
                    routed: Routed::Consumed,
                    click: Some(ClickHit {
                        node: trapped,
                        action: None,
                    }),
                };
            }
        }

        outcome
    }

    /// Draw the dialog, if open — a no-op otherwise. Call after the main
    /// tree's own scene content so the backdrop/panel composite on top
    /// (same stacking contract [`titled_dialog`]'s own doc documents).
    pub fn render(&self, scene: &mut Scene, theme: &WgpuTheme) {
        if !self.is_open() {
            return;
        }
        let content = titled_dialog(
            scene,
            self.panel_rect,
            "Confirm",
            theme.dialog(),
            theme.title_style(),
        );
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
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn viewport() -> Size {
        Size::new(800.0, 600.0)
    }

    fn opened() -> ConfirmDialogController {
        let mut dialog = ConfirmDialogController::new();
        dialog.open("Are you sure?", viewport());
        dialog
    }

    fn press_release(dialog: &mut ConfirmDialogController, x: f64, y: f64) -> RouteOutcome {
        dialog.route_cursor_moved(x, y);
        dialog.route_pointer_input(true, 1.0);
        dialog.route_cursor_moved(x, y);
        dialog.route_pointer_input(false, 1.0)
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
    fn enter_before_any_tab_press_activates_nothing() {
        let mut dialog = opened();
        let outcome = dialog.route_keyboard("Enter", true, false);
        assert!(!outcome.routed.is_consumed());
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
}
