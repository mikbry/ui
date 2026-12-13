use super::{HitTestEntry, InputRouter, RouteOutcome, RouterKey};
use mikui_native::appkit::{
    AppKitInput, AppKitInputSession, AppKitInputSnapshot, AppKitPointerPosition, AppKitWindow,
};

/// An input router bound to an owned AppKit window's input session.
///
/// The host owns the event pump and passes its current hit entries at delivery.
/// The verdict controls host-side input handling. The host still dispatches
/// each original native event exactly once through AppKit.
pub struct AppKitInputRouter<'window> {
    session: AppKitInputSession<'window>,
    router: InputRouter,
    cursor_backing_scale: Option<f64>,
}

impl<'window> AppKitInputRouter<'window> {
    /// Attach to a window with a fresh router. Suspend the attachment with
    /// [Self::focus_lost] if the window is initially inactive.
    pub fn new(window: &'window AppKitWindow) -> Self {
        Self {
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

    /// Suspend input and cancel current pointer, modifier and key ownership.
    ///
    /// Call on the host's focus-loss transition, before delivering any more
    /// input. Synchronize dismissals as described in [Self::route] before
    /// delivering another snapshot.
    pub fn focus_lost(&mut self) -> RouteOutcome {
        if !self.session.focus_lost() {
            return RouteOutcome::ignored();
        }
        self.router.route_cursor_left();
        self.cursor_backing_scale = None;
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
        let modifiers = self
            .router
            .route_modifiers_changed(snapshot.modifiers().shift());
        Some(match snapshot.input() {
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
                    // A key held across a focus transition may start delivering
                    // repeats again before the host sees a new press.
                    if repeat && !self.router.key_ownership.contains_key(&key) {
                        RouteOutcome::ignored()
                    } else {
                        self.router.route_keyboard(key, pressed, repeat, hits)
                    }
                } else {
                    modifiers
                }
            }
        })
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
