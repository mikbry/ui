//! An immutable AppKit text receiver and context for each focused editor.
use super::{AppKitWindow, AutoreleasePool, Id, NSRect};
use crate::macos::input::AppKitInputSessionId;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::ops::Range;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

mod model;
mod responder;
use model::{validate, Editor};

/// Identity of one native text receiver, renewed on each text focus entry.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct AppKitTextGeneration(AppKitInputSessionId);

/// Version of the document within one text focus generation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AppKitTextVersion {
    pub generation: AppKitTextGeneration,
    pub revision: u64,
}

/// Visible editor contents. All ranges use UTF-8 byte offsets.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AppKitTextState {
    pub text: String,
    pub selection: Range<usize>,
    /// The preedit run, including an empty preedit until commit or cancellation.
    pub marked: Option<Range<usize>>,
}

/// The native callback that produced a text edit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AppKitTextEditKind {
    Marked,
    Committed,
    Cancelled,
}

/// An owned native edit, delivered in order within its focus generation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AppKitTextEdit {
    pub version: AppKitTextVersion,
    pub kind: AppKitTextEditKind,
    pub state: AppKitTextState,
}

/// Failure to install a text receiver or synchronize its document.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AppKitTextInputError {
    Inactive,
    AlreadyActive,
    ResponderUnavailable,
    InvalidSelection,
    InvalidCaret,
    TextTooLarge,
    StaleVersion,
    PendingEdits,
    Composing,
}

/// Caret rectangle in AppKit content points measured from the top left.
/// Hosts scale layout coordinates by their UI zoom before passing this rect.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AppKitTextCaret {
    pub position: [f64; 2],
    pub size: [f64; 2],
}

impl AppKitTextCaret {
    fn rect(self) -> Result<NSRect, AppKitTextInputError> {
        let [x, y] = self.position;
        let [width, height] = self.size;
        if ![x, y, width, height, x + width, y + height]
            .into_iter()
            .all(f64::is_finite)
            || width < 0.0
            || height <= 0.0
        {
            return Err(AppKitTextInputError::InvalidCaret);
        }
        Ok(NSRect {
            x,
            y,
            width,
            height,
        })
    }
}

/// A revocation handle for a host-side focus claim. Dropping it immediately
/// fences callbacks and queued edits. The lease owns native teardown.
#[derive(Debug)]
pub struct AppKitTextFocus(Arc<FocusState>);

#[derive(Debug)]
struct FocusState {
    // The WGPU router can hold the claim without acquiring the native
    // receiver's main-thread restriction. AppKit state stays in Receiver.
    active: AtomicBool,
    composing: AtomicBool,
}

impl AppKitTextFocus {
    /// Whether this focus claim currently owns marked text.
    pub fn is_composing(&self) -> bool {
        self.0.active.load(Ordering::Relaxed) && self.0.composing.load(Ordering::Relaxed)
    }
}

impl Drop for AppKitTextFocus {
    fn drop(&mut self) {
        self.0.active.store(false, Ordering::Relaxed);
    }
}

pub(super) struct Receiver {
    focus: Arc<FocusState>,
    discarding: Cell<bool>,
    context_retired: Cell<bool>,
    generation: AppKitTextGeneration,
    caret: Cell<NSRect>,
    state: RefCell<SessionState>,
    context: Cell<Id>,
    previous_responder: Cell<Id>,
}

struct SessionState {
    editor: Editor,
    revision: u64,
    pending: VecDeque<AppKitTextEdit>,
    key_owners: HashMap<u16, responder::KeyOwner>,
}

impl Receiver {
    fn edit(
        &self,
        kind: AppKitTextEditKind,
        apply: impl FnOnce(&mut Editor) -> Option<()>,
    ) -> bool {
        if !self.is_active() || self.discarding.get() {
            return false;
        }
        let mut state = self.state.borrow_mut();
        if state.pending.len() >= 256 || apply(&mut state.editor).is_none() {
            return false;
        }
        state.revision += 1;
        self.focus
            .composing
            .store(state.editor.state.marked.is_some(), Ordering::Relaxed);
        let edit = AppKitTextEdit {
            version: self.version(state.revision),
            kind,
            state: state.editor.state.clone(),
        };
        state.pending.push_back(edit);
        true
    }

    fn version(&self, revision: u64) -> AppKitTextVersion {
        AppKitTextVersion {
            generation: self.generation,
            revision,
        }
    }

    fn is_active(&self) -> bool {
        self.focus.active.load(Ordering::Relaxed)
    }

    pub(super) fn invalidate_coordinates(&self) {
        if self.is_active() {
            responder::invalidate_coordinates(self);
        }
    }

    pub(super) fn revoke(&self) {
        self.focus.active.store(false, Ordering::Relaxed);
        responder::discard(self, true);
    }
}

/// A main-thread lease for an NSTextInputClient on the owned window.
///
/// Hosts keep the committed document and paint the marked preview. Drain or
/// acknowledge edits after each native dispatch before changing focus. Blur
/// invalidates undelivered edits and the host discards any visible preview.
pub struct AppKitTextInputSession<'window> {
    _window: &'window AppKitWindow,
    native: responder::Lease,
}

impl AppKitWindow {
    /// Install a fresh text receiver. The selection uses UTF-8 byte offsets.
    /// A rejected installation leaves the window available for retry.
    pub fn begin_text_input(
        &self,
        text: &str,
        selection: Range<usize>,
        caret: AppKitTextCaret,
    ) -> Result<AppKitTextInputSession<'_>, AppKitTextInputError> {
        if self.is_closed() {
            return Err(AppKitTextInputError::Inactive);
        }
        if self.events.text_receiver.borrow().upgrade().is_some() {
            return Err(AppKitTextInputError::AlreadyActive);
        }
        validate(text, &selection)?;
        let receiver = Rc::new(Receiver {
            focus: Arc::new(FocusState {
                active: AtomicBool::new(true),
                composing: AtomicBool::new(false),
            }),
            discarding: Cell::new(false),
            context_retired: Cell::new(false),
            generation: AppKitTextGeneration(AppKitInputSessionId::next()),
            caret: Cell::new(caret.rect()?),
            state: RefCell::new(SessionState {
                editor: Editor::new(AppKitTextState {
                    text: text.into(),
                    selection,
                    marked: None,
                }),
                revision: 0,
                pending: VecDeque::new(),
                key_owners: HashMap::new(),
            }),
            context: Cell::new(std::ptr::null_mut()),
            previous_responder: Cell::new(std::ptr::null_mut()),
        });
        *self.events.text_receiver.borrow_mut() = Rc::downgrade(&receiver);
        let native = responder::Lease::install(self, receiver)?;
        Ok(AppKitTextInputSession {
            _window: self,
            native,
        })
    }
}

impl AppKitTextInputSession<'_> {
    /// Bind the native receiver to a host focus claim.
    pub fn focus_handle(&self) -> AppKitTextFocus {
        AppKitTextFocus(self.native.receiver.focus.clone())
    }

    pub fn is_active(&self) -> bool {
        self.native.receiver.is_active()
    }

    pub fn version(&self) -> AppKitTextVersion {
        let receiver = &self.native.receiver;
        receiver.version(receiver.state.borrow().revision)
    }

    /// Peek at the next edit. A host that cannot apply it can retry delivery
    /// with the same version. The host should service the queue every native
    /// dispatch; the receiver declines new edits when 256 are pending.
    pub fn pending_edit(&self) -> Option<AppKitTextEdit> {
        self.is_active()
            .then(|| self.native.receiver.state.borrow().pending.front().cloned())
            .flatten()
    }

    /// Acknowledge the exact queue head after successful delivery.
    pub fn acknowledge(&self, version: AppKitTextVersion) -> bool {
        if !self.is_active() {
            return false;
        }
        let mut state = self.native.receiver.state.borrow_mut();
        if state.pending.front().map(|edit| edit.version) != Some(version) {
            return false;
        }
        state.pending.pop_front();
        true
    }

    /// Synchronize a host-side edit against the current document version.
    /// Composition owns the document until it commits or cancels.
    pub fn update(
        &self,
        version: AppKitTextVersion,
        text: &str,
        selection: Range<usize>,
    ) -> Result<AppKitTextVersion, AppKitTextInputError> {
        if !self.is_active() {
            return Err(AppKitTextInputError::Inactive);
        }
        let receiver = &self.native.receiver;
        let updated = {
            let mut state = receiver.state.borrow_mut();
            if version != receiver.version(state.revision) {
                return Err(AppKitTextInputError::StaleVersion);
            }
            if !state.pending.is_empty() {
                return Err(AppKitTextInputError::PendingEdits);
            }
            if state.editor.state.marked.is_some() {
                return Err(AppKitTextInputError::Composing);
            }
            validate(text, &selection)?;
            if state.editor.state.text != text || state.editor.state.selection != selection {
                state.editor.state.text = text.into();
                state.editor.state.selection = selection;
                state.revision += 1;
            }
            receiver.version(state.revision)
        };
        if updated != version {
            self.invalidate_coordinates();
        }
        Ok(updated)
    }

    /// Move the candidate anchor without changing the generation or revision.
    pub fn set_caret(&self, caret: AppKitTextCaret) -> Result<(), AppKitTextInputError> {
        if !self.is_active() {
            return Err(AppKitTextInputError::Inactive);
        }
        let rect = caret.rect()?;
        let old = self.native.receiver.caret.replace(rect);
        if rect != old {
            self.invalidate_coordinates();
        }
        Ok(())
    }

    fn invalidate_coordinates(&self) {
        let _pool = AutoreleasePool::new();
        self.native.receiver.invalidate_coordinates();
    }
}
