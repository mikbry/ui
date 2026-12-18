//! Bounded host service seam, deliberately independent of any OS keyboard.
//! The demo replies on later host ticks. A platform integration would replace
//! `DemoKeyboard`, retaining the request identity on every callback.
use super::*;
use mikui_core::headless::TextEditState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct RequestId {
    serial: u64,
    target: NodeId,
}

#[derive(Clone)]
struct Request {
    id: RequestId,
    initial: TextEditState,
}

pub(super) enum Reply {
    Preedit(String, Option<(usize, usize)>),
    Complete(String),
    Cancel,
}

struct Session {
    id: RequestId,
    draft: TextEditState,
}

/// Exactly one request and one staged reply: repeated activation cannot queue
/// more work. This is a deterministic demonstration, not platform acceptance.
#[derive(Default)]
struct DemoKeyboard {
    queued: Option<(Request, Instant, bool)>,
}

impl DemoKeyboard {
    fn request(&mut self, request: Request, now: Instant) {
        self.queued = Some((request, now + Duration::from_millis(500), false));
    }

    fn poll(&mut self, now: Instant) -> Option<(RequestId, Reply)> {
        let (request, due, composed) = self.queued.as_mut()?;
        if now < *due {
            return None;
        }
        let text = if request.initial.text() == "Rover" {
            "Scout"
        } else {
            "Rover"
        };
        if !*composed {
            *composed = true;
            *due = now + Duration::from_millis(500);
            Some((
                request.id,
                Reply::Preedit(text.into(), Some((0, text.len()))),
            ))
        } else {
            let id = request.id;
            let reply = Reply::Complete(text.into());
            self.queued = None;
            Some((id, reply))
        }
    }
}

pub(super) struct CallSign {
    /// Host-owned node lifetime, never a row index or a scene primitive index.
    pub target: Option<NodeId>,
    pub enabled: bool,
    pub value: TextEditState,
    serial: u64,
    pending: Option<Session>,
    service: DemoKeyboard,
}

impl CallSign {
    pub fn new() -> Self {
        Self {
            target: Some(NodeId::from_raw(901, 0)),
            enabled: true,
            value: TextEditState::new("Scout"),
            serial: 0,
            pending: None,
            service: DemoKeyboard::default(),
        }
    }

    pub fn pending_id(&self) -> Option<RequestId> {
        self.pending.as_ref().map(|session| session.id)
    }

    pub fn live_target(&self) -> Option<NodeId> {
        self.target.filter(|_| self.enabled)
    }

    // Only the owner accepting a request advances the serial. AX can check
    // availability without consuming a token or looking inside the service.
    pub fn next_request(&self) -> Option<RequestId> {
        if self.pending.is_some() {
            return None;
        }
        Some(RequestId {
            serial: self.serial.checked_add(1)?,
            target: self.live_target()?,
        })
    }

    pub fn display(&self) -> &TextEditState {
        self.pending
            .as_ref()
            .map_or(&self.value, |session| &session.draft)
    }

    pub fn request(&mut self, now: Instant) -> Routed {
        let Some(id) = self.next_request() else {
            return if self.pending.is_some() && self.live_target().is_some() {
                Routed::Consumed
            } else {
                Routed::Ignored
            };
        };
        self.serial = id.serial;
        let request = Request {
            id,
            initial: self.value.clone(),
        };
        let mut draft = request.initial.clone();
        draft.select_all();
        self.pending = Some(Session { id, draft });
        self.service.request(request, now);
        Routed::Consumed
    }

    pub fn cancel(&mut self) {
        self.pending = None;
        self.service.queued = None;
    }

    pub fn receive(&mut self, id: RequestId, reply: Reply, active: bool) -> Routed {
        if self.pending_id() != Some(id) {
            return Routed::Ignored;
        }
        if !active || self.live_target() != Some(id.target) {
            self.cancel();
            return Routed::Ignored;
        }
        match reply {
            Reply::Preedit(text, cursor) => {
                self.pending
                    .as_mut()
                    .unwrap()
                    .draft
                    .set_composing_with_cursor_range(&text, cursor);
            }
            Reply::Complete(text) => {
                let mut session = self.pending.take().unwrap();
                // Existing single-line IME contract: replaces preedit/selection,
                // keeps UTF-8 caret boundaries, strips CR/LF. No activation key
                // is ever passed to the editor as text.
                session.draft.commit_composing(&text);
                self.value = session.draft;
                self.service.queued = None;
            }
            Reply::Cancel => self.cancel(),
        }
        Routed::Consumed
    }
}

impl HostApp {
    pub(super) fn keyboard_scope_active(&self) -> bool {
        self.window_focused
            && self.hud.overlay == OverlayState::CallSign
            && !self.hud.composed.is_open()
    }

    pub(super) fn receive_keyboard(&mut self, id: RequestId, reply: Reply) -> Routed {
        let active = self.keyboard_scope_active();
        let routed = self.hud.call_sign.receive(id, reply, active);
        // If a target disappeared or became disabled, the enclosing pause
        // control is the visible fallback. Never transfer text to a replacement.
        if active && self.hud.call_sign.live_target().is_none() {
            self.leave_call_sign();
        }
        routed
    }

    fn leave_call_sign(&mut self) {
        self.hud.call_sign.cancel();
        self.hud.overlay = OverlayState::Open;
        self.hud.menu.select_index(CALL_SIGN_ROW);
    }

    pub(super) fn navigate_call_sign(&mut self, intent: NavigationIntent, now: Instant) {
        if self.hud.call_sign.live_target().is_none() {
            self.leave_call_sign();
            return;
        }
        match intent {
            NavigationIntent::Activate => {
                self.hud.call_sign.request(now);
            }
            NavigationIntent::Back => {
                if let Some(id) = self.hud.call_sign.pending_id() {
                    self.receive_keyboard(id, Reply::Cancel);
                } else {
                    self.leave_call_sign();
                }
            }
            NavigationIntent::Next | NavigationIntent::Previous => {}
        }
    }

    /// Return whether this redraw tick changed the visible keyboard state.
    pub(super) fn poll_keyboard(&mut self, now: Instant) -> bool {
        if self.keyboard_scope_active() && self.hud.call_sign.live_target().is_none() {
            self.leave_call_sign();
            return true;
        }
        if let Some(id) = self.hud.call_sign.pending_id() {
            if !self.keyboard_scope_active() || self.hud.call_sign.live_target() != Some(id.target)
            {
                self.receive_keyboard(id, Reply::Cancel);
                return true;
            }
        }
        if let Some((id, reply)) = self.hud.call_sign.service.poll(now) {
            self.receive_keyboard(id, reply);
            return true;
        }
        false
    }
}

pub(super) fn focus_rect(content: Rect) -> Rect {
    Rect::new(
        Point::new(content.origin.x + 12.0, content.origin.y + 84.0),
        Size::new(content.size.width - 24.0, 48.0),
    )
}

pub(super) fn hint_rect(content: Rect, theme: &WgpuTheme, line: usize) -> Rect {
    let field = focus_rect(content);
    let height = theme.text_style(TextVariant::Muted).line_height_px;
    Rect::new(
        Point::new(
            field.origin.x,
            field.height_end() + 16.0 + line as f32 * height,
        ),
        Size::new(field.size.width, height),
    )
}

pub(super) fn render(scene: &mut Scene, content: Rect, hud: &HudState, theme: &WgpuTheme) {
    let rect = focus_rect(content);
    let active = !hud.composed.is_open();
    if active && hud.call_sign.live_target().is_some() {
        scene.quad(Quad {
            rect,
            fill: field_guide::FOCUS_FILL,
            corner_radii: CornerRadii::all(8.0),
            stroke: None,
        });
    }
    // Editing lives in the host service; the embedded field displays its draft.
    // The existing text-field chrome and label use the normal Slug/bitmap lane.
    mikui_graphics::components::text_field(
        scene,
        rect.inset(mikui_graphics::Insets::all(6.0)),
        hud.call_sign.display().text(),
        theme.input(active),
    );
    let hints: &[&str] = if hud.call_sign.pending_id().is_some() {
        &["Demo keyboard pending…", "Esc/East: cancel."]
    } else {
        &[
            "Enter/South: request demo keyboard.",
            "Esc/East: back.",
            "Host demo replies Rover/Scout; no OS keyboard.",
        ]
    };
    for (line, hint) in hints.iter().enumerate() {
        label(
            scene,
            hint_rect(content, theme, line),
            *hint,
            theme.text_style(TextVariant::Muted),
        );
    }
}
