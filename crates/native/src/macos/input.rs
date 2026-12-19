use super::{
    assert_main_thread, from_objc_bool, objc_msgSend, sel, send0, send0_rect,
    string_from_ns_string, Id, ObjcBool, Sel,
};
use crate::appkit::AppKitWindow;
use std::cell::Cell;
use std::ffi::c_void;
use std::ptr::{self, NonNull};

/// The AppKit window number carried by an input snapshot.
///
/// AppKit can reuse window numbers. Use the session identity as well when
/// deciding whether a snapshot still belongs to an attachment.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct AppKitWindowId(isize);

/// A process-unique input session, renewed after focus loss.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct AppKitInputSessionId(u64);

impl AppKitInputSessionId {
    pub(super) fn next() -> Self {
        // Only the AppKit main thread can create or use an input attachment.
        thread_local! {
            static NEXT: Cell<u64> = const { Cell::new(1) };
        }
        NEXT.with(|next| {
            let id = next.get();
            next.set(
                id.checked_add(1)
                    .expect("AppKit input session IDs exhausted"),
            );
            Self(id)
        })
    }
}

/// Modifier flags as reported by AppKit at event capture time.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AppKitModifiers(usize);

impl AppKitModifiers {
    pub(super) fn from_bits(bits: usize) -> Self {
        Self(bits)
    }

    /// The original `NSEventModifierFlags`, including device-specific flags.
    pub fn bits(self) -> usize {
        self.0
    }

    /// Whether either Shift key was held.
    pub fn shift(self) -> bool {
        self.0 & (1 << 17) != 0
    }

    /// Whether either Control key was held.
    pub fn control(self) -> bool {
        self.0 & (1 << 18) != 0
    }

    /// Whether either Option key was held.
    pub fn option(self) -> bool {
        self.0 & (1 << 19) != 0
    }

    /// Whether either Command key was held.
    pub fn command(self) -> bool {
        self.0 & (1 << 20) != 0
    }
}

/// Content-view position and backing scale captured in the same main-thread turn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AppKitPointerPosition {
    /// Coordinates in AppKit points, relative to the top-left of the content
    /// view bounds. Coordinates may lie outside those bounds during a drag.
    pub logical: [f64; 2],
    /// Backing pixels per AppKit point.
    pub scale_factor: f64,
}

impl AppKitPointerPosition {
    /// Content-relative coordinates in backing pixels.
    pub fn backing(self) -> [f64; 2] {
        self.logical
            .map(|coordinate| coordinate * self.scale_factor)
    }
}

/// Both axes of a native wheel event, with AppKit's signs preserved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AppKitScrollDelta {
    /// Coarse wheel movement in line units.
    Lines([f64; 2]),
    /// Precise movement in logical AppKit points, independent of backing scale.
    Points([f64; 2]),
}

/// The supported AppKit input event payloads.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum AppKitInput {
    PointerMoved {
        position: AppKitPointerPosition,
    },
    PointerButton {
        position: AppKitPointerPosition,
        /// AppKit button number (0 for primary, 1 for secondary).
        button: isize,
        pressed: bool,
    },
    Scroll {
        position: AppKitPointerPosition,
        delta: AppKitScrollDelta,
    },
    /// The pointer left the content view without the window losing key.
    PointerLeft,
    Key {
        /// Hardware virtual key code independent of keyboard layout.
        code: u16,
        pressed: bool,
        repeat: bool,
    },
    ModifiersChanged,
}

/// Owned input data that can outlive the host's native event and autorelease pool.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AppKitInputSnapshot {
    window: AppKitWindowId,
    session: AppKitInputSessionId,
    modifiers: AppKitModifiers,
    input: AppKitInput,
    text_key_continuation: bool,
    text: [u8; 8],
    text_len: u8,
    shortcut_text: [u8; 8],
    shortcut_text_len: u8,
}

impl AppKitInputSnapshot {
    pub fn window_id(&self) -> AppKitWindowId {
        self.window
    }

    pub fn session_id(&self) -> AppKitInputSessionId {
        self.session
    }

    pub fn modifiers(&self) -> AppKitModifiers {
        self.modifiers
    }

    pub fn input(&self) -> AppKitInput {
        self.input
    }

    /// The printable characters a key press produced, for retained editors that
    /// do not run an `NSTextInputClient` session. Empty for commands, control
    /// and function keys, releases and other event kinds.
    pub fn text(&self) -> Option<&str> {
        std::str::from_utf8(&self.text[..usize::from(self.text_len)])
            .ok()
            .filter(|text| !text.is_empty())
    }

    /// The layout's character for a key pressed while Command or Control is
    /// held (`charactersIgnoringModifiers`), so shortcuts can follow the
    /// labelled key on non-QWERTY layouts. Empty without such a chord;
    /// [`Self::text`] stays empty for these chords.
    pub fn shortcut_text(&self) -> Option<&str> {
        std::str::from_utf8(&self.shortcut_text[..usize::from(self.shortcut_text_len)])
            .ok()
            .filter(|text| !text.is_empty())
    }

    /// A repeat or release of a physical press claimed by a native editor.
    /// This survives a router reset even when its original editor has retired.
    pub fn is_text_key_continuation(&self) -> bool {
        self.text_key_continuation
    }
}

/// A main-thread input attachment to an owned window.
///
/// The host captures events synchronously at ingress while their native
/// objects are alive, before queueing Rust snapshots or letting AppKit handle
/// the event. The host chooses which events to offer and owns native dispatch.
/// Call [Self::focus_lost] when the window resigns key or the input target is
/// disabled, and [Self::focus_gained] when it should accept input again.
/// Use [Self::accepts] when delivering queued snapshots. Retire any owned
/// text receiver before suspending or dropping the attachment, since either
/// can release host responders retained for keyboard dispatch.
pub struct AppKitInputSession<'window> {
    window: &'window AppKitWindow,
    active: Option<AppKitInputSessionId>,
}

impl Drop for AppKitInputSession<'_> {
    fn drop(&mut self) {
        self.focus_lost();
    }
}

impl AppKitWindow {
    /// Attach an active input session to this window. Hosts attaching before
    /// the window is ready for input can suspend it with `focus_lost`.
    pub fn input_session(&self) -> AppKitInputSession<'_> {
        AppKitInputSession {
            window: self,
            active: Some(AppKitInputSessionId::next()),
        }
    }
}

impl AppKitInputSession<'_> {
    /// Associate subsequent native key presses with this attachment. Call
    /// when installing an editor or routing a new press before native dispatch.
    /// This leaves the owners of already held keys unchanged.
    pub fn claim_keyboard(&self) {
        if let Some(session) = self.active {
            self.window.claim_keyboard(session);
        }
    }

    /// Suspend input, release this attachment's host key targets and
    /// invalidate its snapshots.
    /// Returns whether a session was active.
    pub fn focus_lost(&mut self) -> bool {
        let Some(session) = self.active.take() else {
            return false;
        };
        self.window.reset_keyboard(session);
        true
    }

    /// Resume input with a fresh identity. Repeated gain calls are idempotent.
    pub fn focus_gained(&mut self) {
        if !self.window.is_closed() {
            self.active.get_or_insert_with(AppKitInputSessionId::next);
        }
    }

    /// Whether the host has enabled input for this open window.
    pub fn is_active(&self) -> bool {
        self.active.is_some() && !self.window.is_closed()
    }

    /// Whether this snapshot still belongs to the active window and session.
    pub fn accepts(&self, snapshot: &AppKitInputSnapshot) -> bool {
        self.active == Some(snapshot.session) && self.window_id() == Some(snapshot.window)
    }

    /// Copy a supported event targeted at this window. A null event returns
    /// `None`, as do foreign events, unsupported types and inactive windows.
    ///
    /// # Safety
    ///
    /// Call on the AppKit main thread. A non-null pointer must refer to a live
    /// `NSEvent` for the duration of this call. Use the event at ingress, while
    /// the host still knows the window and focus session that received it.
    pub unsafe fn snapshot(&self, event: *mut c_void) -> Option<AppKitInputSnapshot> {
        assert_main_thread();
        let event = NonNull::new(event)?.as_ptr();
        let session = self.active?;
        let window = self.window_id()?;
        if unsafe { send0::<isize>(event, sel("windowNumber")) } != window.0 {
            return None;
        }
        let kind: usize = unsafe { send0(event, sel("type")) };
        let input = match kind {
            // NSEventType mouse moved and left/right/other mouse dragged.
            5 | 6 | 7 | 27 => AppKitInput::PointerMoved {
                position: unsafe { self.position(event) },
            },
            1..=4 | 25 | 26 => AppKitInput::PointerButton {
                position: unsafe { self.position(event) },
                button: match kind {
                    1 | 2 => 0,
                    3 | 4 => 1,
                    _ => unsafe { send0(event, sel("buttonNumber")) },
                },
                pressed: matches!(kind, 1 | 3 | 25),
            },
            22 => {
                let position = unsafe { self.position(event) };
                let delta = unsafe {
                    let axes = [
                        send0(event, sel("scrollingDeltaX")),
                        send0(event, sel("scrollingDeltaY")),
                    ];
                    if from_objc_bool(send0(event, sel("hasPreciseScrollingDeltas"))) {
                        AppKitScrollDelta::Points(axes)
                    } else {
                        AppKitScrollDelta::Lines(axes)
                    }
                };
                AppKitInput::Scroll { position, delta }
            }
            10 | 11 => AppKitInput::Key {
                code: unsafe { send0(event, sel("keyCode")) },
                pressed: kind == 10,
                repeat: kind == 10 && unsafe { from_objc_bool(send0(event, sel("isARepeat"))) },
            },
            // NSEventTypeMouseExited.
            9 => AppKitInput::PointerLeft,
            12 => AppKitInput::ModifiersChanged,
            _ => return None,
        };
        let modifiers = AppKitModifiers::from_bits(unsafe { send0(event, sel("modifierFlags")) });
        let text_key_continuation = matches!(
            input,
            AppKitInput::Key { code, pressed, repeat }
                if (!pressed || repeat) && self.window.text_owns_key(code)
        );
        let mut text = [0; 8];
        let mut text_len = 0;
        // Command and Control chords are shortcuts, never typed text.
        if matches!(input, AppKitInput::Key { pressed: true, .. })
            && modifiers.bits() & ((1 << 20) | (1 << 18)) == 0
        {
            let characters = string_from_ns_string(unsafe { send0(event, sel("characters")) });
            let printable = !characters.is_empty()
                && characters.len() <= text.len()
                && characters
                    .chars()
                    .all(|c| !c.is_control() && !('\u{f700}'..='\u{f8ff}').contains(&c));
            if printable {
                text[..characters.len()].copy_from_slice(characters.as_bytes());
                text_len = characters.len() as u8;
            }
        }
        // Such a chord instead carries the layout's unmodified character, so a
        // shortcut follows the labelled key on non-QWERTY layouts (#1206).
        let mut shortcut_text = [0; 8];
        let mut shortcut_text_len = 0;
        if matches!(input, AppKitInput::Key { pressed: true, .. })
            && modifiers.bits() & ((1 << 20) | (1 << 18)) != 0
        {
            let characters =
                string_from_ns_string(unsafe { send0(event, sel("charactersIgnoringModifiers")) });
            if !characters.is_empty()
                && characters.len() <= shortcut_text.len()
                && characters.chars().all(|c| !c.is_control())
            {
                shortcut_text[..characters.len()].copy_from_slice(characters.as_bytes());
                shortcut_text_len = characters.len() as u8;
            }
        }
        Some(AppKitInputSnapshot {
            window,
            session,
            modifiers,
            input,
            text_key_continuation,
            text,
            text_len,
            shortcut_text,
            shortcut_text_len,
        })
    }

    /// The current native window identity, if it has a window number and is open.
    pub fn window_id(&self) -> Option<AppKitWindowId> {
        if self.window.is_closed() {
            return None;
        }
        let number = unsafe { send0::<isize>(self.window.as_raw().as_ptr(), sel("windowNumber")) };
        (number > 0).then_some(AppKitWindowId(number))
    }

    unsafe fn position(&self, event: Id) -> AppKitPointerPosition {
        let view = self.window.content_view().as_raw().as_ptr();
        unsafe {
            let from_window: Point = send0(event, sel("locationInWindow"));
            let convert: unsafe extern "C" fn(Id, Sel, Point, Id) -> Point =
                std::mem::transmute(objc_msgSend as *const ());
            let point = convert(
                view,
                sel("convertPoint:fromView:"),
                from_window,
                ptr::null_mut(),
            );
            let bounds = send0_rect(view, sel("bounds"));
            let y = point.y - bounds.y;
            let flipped = from_objc_bool(send0::<ObjcBool>(view, sel("isFlipped")));
            AppKitPointerPosition {
                logical: [
                    point.x - bounds.x,
                    if flipped { y } else { bounds.height - y },
                ],
                scale_factor: send0(self.window.as_raw().as_ptr(), sel("backingScaleFactor")),
            }
        }
    }
}

#[repr(C)]
struct Point {
    x: f64,
    y: f64,
}

#[cfg(test)]
mod tests {
    use super::AppKitPointerPosition;

    #[test]
    fn backing_position_scales_both_logical_axes() {
        let position = AppKitPointerPosition {
            logical: [12.5, -31.25],
            scale_factor: 2.0,
        };
        assert_eq!(position.backing(), [25.0, -62.5]);
    }
}
