use super::{HitTestEntry, InputRouter, RouteOutcome, RouterKey};
use mikui_native::appkit::{
    AppKitInput, AppKitInputSession, AppKitInputSnapshot, AppKitPointerPosition, AppKitTextCaret,
    AppKitTextEdit, AppKitTextInputError, AppKitTextInputSession, AppKitTextVersion, AppKitWindow,
};
use mikui_runtime::NodeId;
use std::ops::Range;

/// A text edit addressed to the WGPU node that owns its native generation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AppKitRoutedTextEdit {
    pub node: NodeId,
    pub edit: AppKitTextEdit,
}

/// An input router bound to an owned AppKit window's input session.
///
/// The host owns the event pump and passes its current hit entries at delivery.
/// The verdict controls host-side input handling. The host still dispatches
/// each original native event exactly once through AppKit.
pub struct AppKitInputRouter<'window> {
    window: &'window AppKitWindow,
    session: AppKitInputSession<'window>,
    text: Option<AppKitTextInputSession<'window>>,
    router: InputRouter,
    cursor_backing_scale: Option<f64>,
}

impl Drop for AppKitInputRouter<'_> {
    fn drop(&mut self) {
        // Dropping the session can release a key target whose dealloc
        // reenters the outgoing text view.
        self.blur_text_input();
    }
}

impl<'window> AppKitInputRouter<'window> {
    /// Attach to a window with a fresh router. Suspend the attachment with
    /// [Self::focus_lost] if the window is initially inactive.
    pub fn new(window: &'window AppKitWindow) -> Self {
        Self {
            window,
            text: None,
            session: window.input_session(),
            router: InputRouter::new(),
            cursor_backing_scale: None,
        }
    }

    /// Access the ingress session for [AppKitInputSession::snapshot].
    pub fn session(&self) -> &AppKitInputSession<'window> {
        &self.session
    }

    /// Inspect UI routing state.
    pub fn router(&self) -> &InputRouter {
        &self.router
    }

    /// Update router-owned UI state such as text focus or the overlay stack.
    pub fn router_mut(&mut self) -> &mut InputRouter {
        &mut self.router
    }

    /// Focus a host-rendered editor and install its native text receiver.
    ///
    /// Call when focus enters a node. Use [Self::text_input] to update the
    /// active document or caret without replacing the receiver. Switching node
    /// retires the previous generation before asking AppKit to install the new
    /// receiver. If installation fails, call this again to retry.
    pub fn focus_text_input(
        &mut self,
        node: NodeId,
        text: &str,
        selection: Range<usize>,
        caret: AppKitTextCaret,
    ) -> Result<AppKitTextVersion, AppKitTextInputError> {
        if !self.session.is_active() {
            return Err(AppKitTextInputError::Inactive);
        }
        if self.router.focused_text_node() == Some(node) && self.text_input().is_some() {
            return Err(AppKitTextInputError::AlreadyActive);
        }
        self.blur_text_input();
        let receiver = self.window.begin_text_input(text, selection, caret)?;
        self.session.claim_keyboard();
        let version = receiver.version();
        self.router.focus_text(node);
        self.router.appkit_text_focus = Some(receiver.focus_handle());
        self.text = Some(receiver);
        Ok(version)
    }

    /// Retire the native receiver without transferring held keys to the host.
    pub fn blur_text_input(&mut self) {
        self.router.blur_text();
        self.text = None;
    }

    /// The current editor's native session, for versioned document and caret
    /// updates. A change to the shared router's text focus revokes this lease.
    pub fn text_input(&self) -> Option<&AppKitTextInputSession<'window>> {
        self.text.as_ref().filter(|text| text.is_active())
    }

    /// After dispatching the original native event, offer this edit to its
    /// node. Render marked edits as previews and persist committed edits.
    /// If applying an edit fails, leave it pending to retry before dispatching
    /// more native input. Retiring a session invalidates its remaining edits.
    pub fn pending_text_edit(&self) -> Option<AppKitRoutedTextEdit> {
        Some(AppKitRoutedTextEdit {
            node: self.router.focused_text_node()?,
            edit: self.text_input()?.pending_edit()?,
        })
    }

    /// Acknowledge a successfully applied edit using its original version.
    pub fn acknowledge_text_edit(&self, version: AppKitTextVersion) -> bool {
        self.text_input()
            .is_some_and(|text| text.acknowledge(version))
    }

    /// Suspend input and cancel current pointer, modifier, key and text ownership.
    ///
    /// Call on the host's focus-loss transition, before delivering any more
    /// input. Synchronize dismissals as described in [Self::route] before
    /// delivering another snapshot.
    pub fn focus_lost(&mut self) -> RouteOutcome {
        self.blur_text_input();
        if !self.session.focus_lost() {
            return RouteOutcome::ignored();
        }
        self.router.route_cursor_left();
        self.cursor_backing_scale = None;
        self.router.shift_held = false;
        self.router.key_ownership.clear();
        self.router.route_focus_lost()
    }

    /// Start accepting input under a new identity after focus loss.
    pub fn focus_gained(&mut self) {
        self.session.focus_gained();
    }

    /// Route a captured event. Returns `None` if its window/session is stale.
    ///
    /// Pass the positive, finite host UI scale used to lay out `hits`
    /// (1.0 at default zoom).
    /// Hit testing divides the backing-pixel cursor by the snapshot's
    /// backing scale times `ui_scale`. Invalid or overflowing UI scales
    /// use default zoom. Cursor state stays in backing pixels. For direct
    /// [InputRouter::hovered_node] queries, use the same effective scale
    /// from the snapshot that last updated the cursor.
    /// Key and modifier snapshots also observe zoom changes during a Drawer
    /// drag, using the last cursor snapshot's backing scale.
    ///
    /// After every accepted snapshot (`Some`), even when the verdict is
    /// [Ignored](mikui_core::input::Routed::Ignored), synchronize all overlay
    /// bindings with [`OverlayBinding::sync_after_route`](crate::components::OverlayBinding::sync_after_route)
    /// and claim any remaining overlay dismissals with
    /// [InputRouter::take_dismissed]. Drain [InputRouter::take_dialog_dismissed]
    /// as well. Apply closes, refocus and hit-list updates before handling
    /// the verdict or delivering the next snapshot. The next accepted
    /// input clears unclaimed dismissals.
    ///
    /// Scroll snapshots update the router's cursor and return an ignored
    /// verdict. Use the accepted snapshot's position and delta to apply the
    /// host's scrolling policy. Secondary buttons also remain host-owned.
    pub fn route(
        &mut self,
        snapshot: &AppKitInputSnapshot,
        hits: &[HitTestEntry],
        ui_scale: f64,
    ) -> Option<RouteOutcome> {
        if !self.session.accepts(snapshot) {
            return None;
        }
        self.detach_revoked_text_input();
        let modifiers = self
            .router
            .route_modifiers_changed(snapshot.modifiers().shift());
        let outcome = match snapshot.input() {
            AppKitInput::PointerMoved { position } => self.route_position(position, ui_scale).0,
            AppKitInput::PointerButton {
                position,
                button,
                pressed,
            } => {
                let (_, hit_scale) = self.route_position(position, ui_scale);
                if button == 0 {
                    self.router.route_pointer_input(pressed, hits, hit_scale)
                } else {
                    RouteOutcome::ignored()
                }
            }
            AppKitInput::Scroll { position, .. } => {
                self.route_position(position, ui_scale);
                RouteOutcome::ignored()
            }
            input => {
                if let Some(backing_scale) = self.cursor_backing_scale {
                    self.observe_hit_scale(backing_scale, ui_scale);
                }
                if let AppKitInput::Key {
                    code,
                    pressed,
                    repeat,
                } = input
                {
                    let key = router_key_from_appkit(code);
                    if pressed && !repeat {
                        self.session.claim_keyboard();
                    }
                    // After a reset only the window still knows whether a
                    // retired editor claimed this press. Never replay actions.
                    if (repeat || !pressed) && !self.router.key_ownership.contains_key(&key) {
                        RouteOutcome::from_consumed(snapshot.is_text_key_continuation())
                    } else {
                        let host_shortcut =
                            snapshot.modifiers().command() && self.text_input().is_some();
                        self.router.route_keyboard_with_host_shortcut(
                            key,
                            pressed,
                            repeat,
                            hits,
                            host_shortcut,
                        )
                    }
                } else {
                    modifiers
                }
            }
        };
        self.detach_revoked_text_input();
        Some(outcome)
    }

    fn detach_revoked_text_input(&mut self) {
        if self.text.as_ref().is_some_and(|text| !text.is_active()) {
            if self.router.appkit_text_focus.is_some() {
                self.router.blur_text();
            }
            self.text = None;
        }
    }

    fn route_position(
        &mut self,
        position: AppKitPointerPosition,
        ui_scale: f64,
    ) -> (RouteOutcome, f64) {
        self.cursor_backing_scale = Some(position.scale_factor);
        let hit_scale = self.observe_hit_scale(position.scale_factor, ui_scale);
        let [x, y] = position.backing();
        (self.router.route_cursor_moved(x, y), hit_scale)
    }

    fn observe_hit_scale(&mut self, backing_scale: f64, ui_scale: f64) -> f64 {
        let combined_scale = backing_scale * ui_scale;
        let hit_scale = if combined_scale.is_finite() && combined_scale > 0.0 {
            combined_scale
        } else {
            backing_scale
        };
        self.router.observe_drawer_scale(hit_scale);
        hit_scale
    }
}

/// Convert an AppKit hardware virtual key code to the router's key identity.
pub fn router_key_from_appkit(code: u16) -> RouterKey {
    match code {
        53 => RouterKey::Escape,
        48 => RouterKey::Tab,
        other => RouterKey::Other(format!("appkit:{other}")),
    }
}
