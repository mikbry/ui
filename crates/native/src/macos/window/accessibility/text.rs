//! Text editors of a publication: what assistive technology may write into
//! them, and the writes it asked for.
//!
//! A setter cannot answer, and the host owns the text, so a write is recorded
//! here and the host takes it in a turn of its own.
use super::{
    with_element, AccessibilityAttachment, AccessibilityValue, NSAccessibilityFocusedAttribute,
    NSAccessibilitySelectedTextAttribute, NSAccessibilitySelectedTextRangeAttribute,
    NSAccessibilityValueAttribute, State, ELEMENTS, QUEUE_LIMIT,
};
use crate::macos::window::text_input::model::{NsRange, NOT_FOUND};
use crate::macos::window::text_input::responder::string;
use crate::macos::{class, from_objc_bool, sel, send0, send1, Id, ObjcBool, Sel};
use std::ffi::{c_char, c_void, CStr};
use std::ops::Range;
use std::panic::{catch_unwind, AssertUnwindSafe};

extern "C" {
    fn objc_msgSendSuper();
    fn pthread_main_np() -> i32;
}

/// What the publisher says of one text editor: a node whose value is
/// [AccessibilityValue::TextField], [AccessibilityValue::TextArea],
/// [AccessibilityValue::SecureTextField] or [AccessibilityValue::ComboboxText].
///
/// A client may write into an enabled and focusable editor only. An editor
/// that is published without this takes no write.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct AccessibilityEditor {
    /// Whether the text may change. A read-only editor takes a selection only.
    pub writable: bool,
    /// The selected part, empty at the caret. In bytes of the published text,
    /// and in characters for a password. One that does not fit is left out.
    pub selection: Range<usize>,
    /// For a password, whose value is bullets only: see
    /// [Self::with_text_changes].
    pub text_changes: u64,
}

impl AccessibilityEditor {
    pub fn new(writable: bool, selection: Range<usize>) -> Self {
        Self {
            writable,
            selection,
            text_changes: 0,
        }
    }

    /// A number that the host moves when the text becomes another one, so
    /// that the change is announced also when the published value reads the
    /// same, as a password of the same length does. It must say nothing about
    /// the text: a count, never the text or a hash of it.
    pub fn with_text_changes(mut self, text_changes: u64) -> Self {
        self.text_changes = text_changes;
        self
    }
}

/// A write that a client asked of a text editor, taken with
/// [AccessibilityAttachment::take_text_requests].
///
/// Nothing is written until the host applies it and publishes again: until
/// then, the client still reads the old value and selection. `Debug` never
/// shows a text.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum AccessibilityTextRequest {
    /// Replace the whole text.
    SetValue(String),
    /// Type over the selection, or insert at the caret.
    ReplaceSelection(String),
    /// Select this range, in UTF-16 units as the client sent them, or in
    /// bullets for a password. It may lie outside the text.
    SetSelection { location: usize, length: usize },
}

impl std::fmt::Debug for AccessibilityTextRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SetValue(_) => f.debug_tuple("SetValue").finish_non_exhaustive(),
            Self::ReplaceSelection(_) => f.debug_tuple("ReplaceSelection").finish_non_exhaustive(),
            Self::SetSelection { location, length } => f
                .debug_struct("SetSelection")
                .field("location", location)
                .field("length", length)
                .finish(),
        }
    }
}

impl AccessibilityValue {
    pub(super) fn is_editor(&self) -> bool {
        matches!(
            self,
            Self::TextField(_)
                | Self::TextArea(_)
                | Self::SecureTextField { .. }
                | Self::ComboboxText(_)
        )
    }
}

impl AccessibilityAttachment<'_> {
    /// The writes asked for since the last call, oldest first, with the ID of
    /// each node. Each is given once. Nothing for a closed window.
    ///
    /// They outlive [Self::invalidate] and a change of geometry, so the node
    /// may have changed or gone: check it before applying a write. At most 64
    /// wait; later ones are refused until these are taken.
    pub fn take_text_requests(&self) -> Vec<(u64, AccessibilityTextRequest)> {
        let pending = std::mem::take(&mut self.publication.state.borrow_mut().requests);
        if self.window.is_closed() {
            Vec::new()
        } else {
            pending
        }
    }

    /// Whether a write is waiting to be taken.
    pub fn has_text_requests(&self) -> bool {
        !self.window.is_closed() && !self.publication.state.borrow().requests.is_empty()
    }
}

/// Whether a client may write the editor `id`: its text, or only its selection.
pub(super) fn may_write(state: &State, id: u64, text: bool) -> bool {
    state
        .nodes
        .iter()
        .any(|node| node.id == id && node.enabled && node.focusable)
        && state
            .editors
            .get(&id)
            .is_some_and(|editor| editor.writable || !text)
}

fn record(object: Id, request: AccessibilityTextRequest) {
    let text = !matches!(request, AccessibilityTextRequest::SetSelection { .. });
    with_element(object, |owner, state, id| {
        let Some(events) = owner.events.upgrade() else {
            return false;
        };
        if events.closed.get() || state.requests.len() >= QUEUE_LIMIT || !may_write(state, id, text)
        {
            return false;
        }
        state.requests.push((id, request));
        events.redraw.set(true);
        true
    });
}

/// Who calls a setter. A registered element is written by a client. The
/// publication writes an element before it registers it and clears it after it
/// removes it. `None` off the main thread, where nothing may be done: the
/// registry there would not know the element.
fn written_by_client(object: Id) -> Option<bool> {
    if unsafe { pthread_main_np() } == 0 {
        return None;
    }
    Some(
        ELEMENTS
            .try_with(|entries| {
                entries
                    .try_borrow()
                    .map_or(true, |entries| entries.contains_key(&object))
            })
            .unwrap_or(false),
    )
}

/// AppKit's own setter, for the publication's writes.
unsafe fn set_super<A>(object: Id, selector: Sel, argument: A) {
    #[repr(C)]
    struct Super {
        receiver: Id,
        class: Id,
    }
    let parent = Super {
        receiver: object,
        class: class("NSAccessibilityElement"),
    };
    let send: unsafe extern "C" fn(*const Super, Sel, A) =
        std::mem::transmute(objc_msgSendSuper as *const ());
    send(&parent, selector, argument);
}

unsafe fn set_text(
    object: Id,
    selector: Sel,
    value: Id,
    request: fn(String) -> AccessibilityTextRequest,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| match written_by_client(object) {
        // Read before the element's state is borrowed: it calls into AppKit.
        Some(true) => {
            if let Some(text) = string(value) {
                record(object, request(text));
            }
        }
        Some(false) => set_super(object, selector, value),
        None => {}
    }));
}

unsafe extern "C" fn set_value(object: Id, selector: Sel, value: Id) {
    set_text(object, selector, value, AccessibilityTextRequest::SetValue);
}

unsafe extern "C" fn set_selected_text(object: Id, selector: Sel, value: Id) {
    set_text(
        object,
        selector,
        value,
        AccessibilityTextRequest::ReplaceSelection,
    );
}

unsafe extern "C" fn set_selected_range(object: Id, selector: Sel, range: NsRange) {
    let _ = catch_unwind(AssertUnwindSafe(|| match written_by_client(object) {
        Some(true) => {
            let NsRange { location, length } = range;
            let fits = location < NOT_FOUND
                && location
                    .checked_add(length)
                    .is_some_and(|end| end <= NOT_FOUND);
            if fits {
                record(
                    object,
                    AccessibilityTextRequest::SetSelection { location, length },
                );
            }
        }
        Some(false) => set_super(object, selector, range),
        None => {}
    }));
}

/// `accessibilitySetValue:forAttribute:`, AppKit's older entry for a client's
/// write. `NSAccessibilityElement` has none, so it leads to the setters here,
/// and to the focus request.
unsafe extern "C" fn set_attribute(object: Id, _: Sel, value: Id, attribute: Id) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // Only a client calls this. On an element that is not published it
        // must not reach the setters, which would take it for the publication.
        if written_by_client(object) != Some(true) {
            return;
        }
        let is = |name: Id| from_objc_bool(send1(attribute, sel("isEqualToString:"), name));
        if is(NSAccessibilityValueAttribute) {
            send1::<_, ()>(object, sel("setAccessibilityValue:"), value);
        } else if is(NSAccessibilitySelectedTextAttribute) {
            send1::<_, ()>(object, sel("setAccessibilitySelectedText:"), value);
        } else if is(NSAccessibilitySelectedTextRangeAttribute) {
            if let Some(range) = range_of(value) {
                send1::<_, ()>(object, sel("setAccessibilitySelectedTextRange:"), range);
            }
        } else if is(NSAccessibilityFocusedAttribute) && responds(value, "boolValue") {
            let focused: ObjcBool = send0(value, sel("boolValue"));
            send1::<_, ()>(object, sel("setAccessibilityFocused:"), focused);
        }
    }));
}

unsafe fn responds(object: Id, selector: &str) -> bool {
    !object.is_null() && from_objc_bool(send1(object, sel("respondsToSelector:"), sel(selector)))
}

/// The range an `NSValue` holds. A number is a value too, of another type.
unsafe fn range_of(value: Id) -> Option<NsRange> {
    if value.is_null() || !from_objc_bool(send1(value, sel("isKindOfClass:"), class("NSValue"))) {
        return None;
    }
    let encoding: *const c_char = send0(value, sel("objCType"));
    CStr::from_ptr(encoding)
        .to_bytes()
        .starts_with(b"{_NSRange=")
        .then(|| send0(value, sel("rangeValue")))
}

/// The methods to add to the element class, with their encodings.
pub(super) fn methods() -> [(&'static str, *const c_void, &'static CStr); 4] {
    [
        (
            "accessibilitySetValue:forAttribute:",
            set_attribute as *const _,
            c"v@:@@",
        ),
        ("setAccessibilityValue:", set_value as *const _, c"v@:@"),
        (
            "setAccessibilitySelectedText:",
            set_selected_text as *const _,
            c"v@:@",
        ),
        (
            "setAccessibilitySelectedTextRange:",
            set_selected_range as *const _,
            c"v@:{_NSRange=QQ}",
        ),
    ]
}

/// Which write `selector` is, as [may_write] asks it.
pub(super) fn written_by(selector: Sel) -> Option<bool> {
    if selector == sel("setAccessibilitySelectedTextRange:") {
        Some(false)
    } else if selector == sel("setAccessibilityValue:")
        || selector == sel("setAccessibilitySelectedText:")
    {
        Some(true)
    } else {
        None
    }
}
