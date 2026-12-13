use super::{HitTestEntry, InputRouter, RouteOutcome, RouterKey};
use mikui_native::appkit::{AppKitInput, AppKitInputSession, AppKitInputSnapshot, AppKitWindow};

/// An input router bound to an owned AppKit window's input session.
///
/// The host owns the event pump and passes its current hit entries at delivery.
/// A consumed outcome is a routing verdict for the host. Native dispatch and
/// applying UI actions remain the host's responsibility.
pub struct AppKitInputRouter<'window> {
    session: AppKitInputSession<'window>,
    router: InputRouter,
}

impl<'window> AppKitInputRouter<'window> {
    /// Attach to a window with a fresh router. Suspend the attachment with
    /// [Self::focus_lost] if the window is initially inactive.
    pub fn new(window: &'window AppKitWindow) -> Self {
        Self {
            session: window.input_session(),
            router: InputRouter::new(),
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

    /// Suspend input and cancel current pointer, modifier and key ownership.
    ///
    /// Call on the host's focus-loss transition, before delivering any more
    /// input. Claim any overlay dismissals before routing the next event.
    pub fn focus_lost(&mut self) -> RouteOutcome {
        if !self.session.focus_lost() {
            return RouteOutcome::ignored();
        }
        self.router.route_cursor_left();
        self.router.shift_held = false;
        self.router.key_ownership.clear();
        self.router.blur_text();
        self.router.route_focus_lost()
    }

    /// Start accepting input under a new identity after focus loss.
    pub fn focus_gained(&mut self) {
        self.session.focus_gained();
    }

    /// Route a captured event. Returns `None` if its window/session is stale.
    ///
    /// Scroll snapshots update the router's cursor and return an ignored
    /// verdict. Use the accepted snapshot's position and delta to apply the
    /// host's scrolling policy. Secondary buttons also remain host-owned.
    pub fn route(
        &mut self,
        snapshot: &AppKitInputSnapshot,
        hits: &[HitTestEntry],
    ) -> Option<RouteOutcome> {
        if !self.session.accepts(snapshot) {
            return None;
        }
        let modifiers = self
            .router
            .route_modifiers_changed(snapshot.modifiers().shift());
        Some(match snapshot.input() {
            AppKitInput::PointerMoved { position } => {
                let [x, y] = position.backing();
                self.router.route_cursor_moved(x, y)
            }
            AppKitInput::PointerButton {
                position,
                button,
                pressed,
            } => {
                let [x, y] = position.backing();
                self.router.route_cursor_moved(x, y);
                if button == 0 {
                    self.router
                        .route_pointer_input(pressed, hits, position.scale_factor)
                } else {
                    RouteOutcome::ignored()
                }
            }
            AppKitInput::Scroll { position, .. } => {
                let [x, y] = position.backing();
                self.router.route_cursor_moved(x, y);
                RouteOutcome::ignored()
            }
            AppKitInput::Key {
                code,
                pressed,
                repeat,
            } => {
                let key = router_key_from_appkit(code);
                // A key held across a focus transition may start delivering
                // repeats again before the host sees a new press.
                if repeat && !self.router.key_ownership.contains_key(&key) {
                    RouteOutcome::ignored()
                } else {
                    self.router.route_keyboard(key, pressed, repeat, hits)
                }
            }
            _ => modifiers,
        })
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
