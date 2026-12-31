//! What the window code asks of its window when a platform runs it. The code
//! records it here instead of calling the window, and the host hands it to the
//! [`Platform`] after the event, in the order recorded.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;

use mikui_core::error::MikuiError;
use mikui_core::geometry::Rect;
use mikui_core::platform::{
    CursorKind, Platform, PlatformError, PlatformHost, ShareRequest, WakeHandle, WindowId,
};

use super::late_clipboard::Inbox;
use super::*;

type ReadDone = Box<dyn FnOnce(Result<String, MikuiError>)>;
type WriteDone = Box<dyn FnOnce(Result<(), MikuiError>)>;

pub(super) enum Effect {
    Cursor(CursorKind),
    Ime(bool),
    /// Whether the input method's editor is a password.
    ImePassword(bool),
    /// In logical pixels.
    CaretArea(Rect),
    Redraw,
    ClipboardRead(ReadDone),
    ClipboardWrite(String, WriteDone),
}

#[derive(Default)]
pub(super) struct Outbox {
    effects: RefCell<VecDeque<Effect>>,
    /// The caret area told last, repeated when the input method is switched.
    caret: Cell<Rect>,
    inbox: Rc<Inbox>,
}

impl Outbox {
    pub(super) fn push(&self, effect: Effect) {
        self.effects.borrow_mut().push_back(effect);
    }

    pub(super) fn pop(&self) -> Option<Effect> {
        self.effects.borrow_mut().pop_front()
    }
}

/// The clipboard shortcuts reach the platform through the same contract as a
/// host's clipboard.
impl PlatformHost for Outbox {
    fn copy_to_clipboard(&self, text: &str) -> Result<(), MikuiError> {
        self.push(Effect::ClipboardWrite(text.into(), Box::new(|_| {})));
        Ok(())
    }

    fn copy_to_clipboard_then(&self, text: &str, callback: WriteDone) {
        self.push(Effect::ClipboardWrite(text.into(), callback));
    }

    fn paste_from_clipboard(&self, callback: ReadDone) {
        self.push(Effect::ClipboardRead(callback));
    }

    fn share(&self, _: ShareRequest) -> Result<(), MikuiError> {
        Err(MikuiError::generic("the window code does not share"))
    }
}

fn failed(error: PlatformError) -> MikuiError {
    MikuiError::generic(error.to_string())
}

impl WgpuApp {
    /// Hand what was recorded to `platform`, and apply the clipboard calls
    /// that have ended. Call it while the window's tree is in place.
    pub(super) fn hand_over(&mut self, window: WindowId, platform: &mut dyn Platform) {
        let Some(outbox) = self.outbox.clone() else {
            return;
        };
        loop {
            match outbox.pop() {
                Some(Effect::Cursor(cursor)) => platform.set_cursor(window, cursor),
                Some(Effect::Ime(on)) => platform.set_ime_area(window, outbox.caret.get(), on),
                Some(Effect::ImePassword(password)) => platform.set_ime_password(window, password),
                Some(Effect::CaretArea(caret)) => {
                    outbox.caret.set(caret);
                    platform.set_ime_area(window, caret, true);
                }
                Some(Effect::Redraw) => platform.request_redraw(window),
                Some(Effect::ClipboardRead(done)) => {
                    let deliver = self.completion(window, platform.wake_handle(), done);
                    outbox.inbox.calling.set(true);
                    platform.clipboard_read(deliver);
                    outbox.inbox.calling.set(false);
                }
                Some(Effect::ClipboardWrite(text, done)) => {
                    let deliver = self.completion(window, platform.wake_handle(), done);
                    outbox.inbox.calling.set(true);
                    platform.clipboard_write(&text, deliver);
                    outbox.inbox.calling.set(false);
                }
                // Applying one records effects of its own.
                None => match outbox.inbox.take(window) {
                    Some(finished) => {
                        if self.apply_finished(finished) {
                            self.redraw_window();
                        }
                    }
                    None => return,
                },
            }
        }
    }

    /// The callback the platform gets: it only keeps the result, as the tree
    /// may not be here when it runs.
    fn completion<T: 'static>(
        &self,
        window: WindowId,
        wake: WakeHandle,
        done: Box<dyn FnOnce(Result<T, MikuiError>)>,
    ) -> Box<dyn FnOnce(Result<T, PlatformError>)> {
        let inbox = self
            .outbox
            .as_ref()
            .map(|outbox| Rc::clone(&outbox.inbox))
            .unwrap_or_default();
        let call = self.clipboard_call(window);
        Box::new(move |result| {
            let apply = Box::new(move || done(result.map_err(failed)));
            inbox.push(call, apply, &wake);
        })
    }
}
