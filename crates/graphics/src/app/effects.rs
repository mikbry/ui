//! What the window code asks of its window when a platform runs it. The code
//! records it here instead of calling the window, and the host hands it to the
//! [`Platform`] after the event, in the order recorded.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::Weak;

use mikui_core::error::MikuiError;
use mikui_core::geometry::Rect;
use mikui_core::platform::{
    CursorKind, Platform, PlatformError, PlatformHost, ShareRequest, WakeHandle, WindowId,
};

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

/// A clipboard call that has ended and waits for the window's tree.
struct Finished {
    window: WindowId,
    /// The tree and the focus the call was made for. Ids and values can repeat
    /// in another tree or field.
    tree: Option<Weak<()>>,
    focus: Focus,
    apply: Box<dyn FnOnce()>,
}

type Focus = (Option<NodeId>, Option<NodeId>);

#[derive(Default)]
struct Inbox {
    finished: RefCell<VecDeque<Finished>>,
    /// The call is being made, so its caller applies what ends now.
    calling: Cell<bool>,
}

impl Inbox {
    fn push(&self, finished: Finished, wake: &WakeHandle) {
        self.finished.borrow_mut().push_back(finished);
        if !self.calling.get() {
            // Fails only once the loop is gone, with nothing left to change.
            let _ = wake.wake();
        }
    }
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

    fn take_finished(&self, window: WindowId) -> Option<Finished> {
        let mut finished = self.inbox.finished.borrow_mut();
        let index = finished.iter().position(|call| call.window == window)?;
        finished.remove(index)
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
                None => match outbox.take_finished(window) {
                    Some(finished) => self.apply_finished(finished),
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
        let tree = self.tree_identity();
        let focus = self.focus();
        Box::new(move |result| {
            let apply = Box::new(move || done(result.map_err(failed)));
            inbox.push(
                Finished {
                    window,
                    tree,
                    focus,
                    apply,
                },
                &wake,
            );
        })
    }

    fn focus(&self) -> Focus {
        let field = self
            .core
            .as_ref()
            .and_then(|core| core.borrow().tree().focused_text_field());
        (self.interaction.focused_node, field)
    }

    fn apply_finished(&mut self, finished: Finished) {
        // A composition owns the field until it commits.
        let same_tree = finished
            .tree
            .zip(self.tree_identity())
            .is_some_and(|(then, now)| then.ptr_eq(&now));
        if !same_tree || finished.focus != self.focus() || self.preedit.is_some() {
            return;
        }
        let before = (self.edited(), self.tree_is_dirty());
        (finished.apply)();
        self.drain_pending_caret_blink_restart();
        // A handler run by the change may have asked for the theme toggle.
        self.finish_local_action(Default::default());
        // A handler may put the value back, which only the tree's mark shows.
        if self.edited() != before.0 || (!before.1 && self.tree_is_dirty()) {
            self.rebuild_scene_from_tree();
            self.redraw_window();
        }
    }

    fn tree_is_dirty(&self) -> bool {
        self.core
            .as_ref()
            .is_some_and(|core| core.borrow().tree().is_dirty())
    }

    /// What a clipboard call can change.
    fn edited(&self) -> (Option<FocusedEditableSnapshot>, Option<String>) {
        let Some(core) = &self.core else {
            return Default::default();
        };
        let code = self
            .interaction
            .focused_node
            .and_then(|id| otp_value(core, id));
        (focused_editable_snapshot(core), code)
    }
}
