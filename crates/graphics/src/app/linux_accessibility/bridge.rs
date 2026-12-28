//! No Rust callbacks or retained Rust addresses. All strings and bounds are
//! copied synchronously. Bus is thread-affine and owns the private context.
#![allow(unsafe_code)]

use crate::app::atspi_mapping::{Asked, Node};
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::ptr::NonNull;

/// One object as `bridge.c` reads it, which copies all of it before the call
/// returns. An ID of 0, the frame's, is no relation.
#[repr(C)]
struct RawNode {
    id: u64,
    parent: u64,
    controls: u64,
    labelled_by: u64,
    name: *const c_char,
    description: *const c_char,
    /// Null where the object has no value.
    value: *const c_char,
    described_by: *const u64,
    /// Null where the object is no editor.
    editor: *const RawText,
    described_len: u32,
    role: u32,
    flags: u32,
    level: u32,
    rank: u32,
    announce: u32,
    choose: u32,
    states: u32,
    bounds: [i32; 4],
}

/// What `bridge.c` serves of an editor. Offsets are counted in chars.
#[repr(C)]
struct RawText {
    text: *const c_char,
    words: *const u32,
    paragraphs: *const u32,
    words_len: u32,
    paragraphs_len: u32,
    selection_start: u32,
    selection_end: u32,
    caret: u32,
    at: u32,
    deleted: u32,
    inserted: u32,
    selection_moved: u32,
    caret_moved: u32,
}

/// A client's call, as `bridge.c` queued it.
#[repr(C)]
struct RawRequest {
    id: u64,
    /// Lives until the request is answered.
    text: *const c_char,
    kind: u32,
    start: i32,
    end: i32,
    length: i32,
}

/// The values of `RawRequest::kind`, in the order `bridge.c` names them.
const FOCUS: u32 = 1;
const PRESS_ACTION: u32 = 2;
const SET_VALUE: u32 = 3;
const INSERT: u32 = 4;
const DELETE: u32 = 5;
const SELECT: u32 = 6;
const ADD_SELECTION: u32 = 7;
const REMOVE_SELECTION: u32 = 8;

/// The bits of `RawNode::states`, in the order `bridge.c` names them.
const DISABLED: u32 = 1 << 0;
const FOCUSABLE: u32 = 1 << 1;
const PRESS: u32 = 1 << 2;
const FOCUSED: u32 = 1 << 3;
const LIVE: u32 = 1 << 4;
const ACTIVE: u32 = 1 << 5;

/// The size of a struct whose fields take `sum` bytes: its end is padded to its
/// alignment, which a 32-bit target can need.
const fn padded<T>(sum: usize) -> usize {
    sum.next_multiple_of(std::mem::align_of::<T>())
}

const POINTER: usize = std::mem::size_of::<*const u8>();
// The same sizes are asserted in `bridge.c`.
const _: () =
    assert!(std::mem::size_of::<RawNode>() == padded::<RawNode>(4 * 8 + 5 * POINTER + 12 * 4));
const _: () = assert!(std::mem::size_of::<RawText>() == padded::<RawText>(3 * POINTER + 10 * 4));
const _: () =
    assert!(std::mem::size_of::<RawRequest>() == padded::<RawRequest>(8 + POINTER + 4 * 4));

unsafe extern "C" {
    fn mikui_atspi_connect(title: *const c_char) -> *mut c_void;
    fn mikui_atspi_close(bus: *mut c_void);
    fn mikui_atspi_poll(bus: *mut c_void, accept: c_int) -> c_int;
    fn mikui_atspi_request(bus: *mut c_void, index: c_int) -> *const RawRequest;
    fn mikui_atspi_answer(bus: *mut c_void, index: c_int, accepted: c_int);
    fn mikui_atspi_begin(bus: *mut c_void);
    fn mikui_atspi_add(bus: *mut c_void, node: *const RawNode);
    fn mikui_atspi_commit(bus: *mut c_void);
}

pub(super) struct Bus(NonNull<c_void>);

fn string(value: &str) -> CString {
    CString::new(value.replace('\0', "�")).unwrap()
}

impl Bus {
    pub(super) fn connect(title: &str) -> Option<Self> {
        // SAFETY: connect copies the temporary C string and transfers sole ownership.
        NonNull::new(unsafe { mikui_atspi_connect(string(title).as_ptr()) }).map(Self)
    }

    /// Dispatch, then give `take` what was asked, in the order it came in,
    /// and answer each with what it returns. Nothing waits for an answer when
    /// this returns. An action was answered when it came.
    pub(super) fn poll(&mut self, accept: bool, mut take: impl FnMut(u64, Asked<'_>) -> bool) {
        let bus = self.0.as_ptr();
        // SAFETY: live handle, on its thread.
        let count = unsafe { mikui_atspi_poll(bus, accept.into()) };
        for index in 0..count {
            // SAFETY: below the count, and only a poll changes the queue. The
            // text lives until this request is answered, after its last use.
            unsafe {
                let request = &*mikui_atspi_request(bus, index);
                let text = if request.text.is_null() {
                    Some("")
                } else {
                    CStr::from_ptr(request.text).to_str().ok()
                };
                let (start, end) = (request.start, request.end);
                let asked = text.and_then(|text| match request.kind {
                    FOCUS => Some(Asked::Focus),
                    PRESS_ACTION => Some(Asked::Press),
                    SET_VALUE => Some(Asked::SetValue(text)),
                    INSERT => Some(Asked::Insert {
                        position: start,
                        text,
                        length: request.length,
                    }),
                    DELETE => Some(Asked::Delete { start, end }),
                    SELECT => Some(Asked::Select { start, end }),
                    ADD_SELECTION => Some(Asked::AddSelection {
                        start,
                        end,
                        selected: request.length != 0,
                    }),
                    REMOVE_SELECTION => Some(Asked::RemoveSelection {
                        selected: request.length != 0,
                    }),
                    _ => None,
                });
                let accepted = asked.is_some_and(|asked| take(request.id, asked));
                mikui_atspi_answer(bus, index, accepted.into());
            }
        }
    }

    pub(super) fn publish(&mut self, nodes: &[Node]) {
        let bus = self.0.as_ptr();
        // SAFETY: no context dispatch during replacement. The snapshot is in
        // preorder and each add copies the strings, the IDs and the numbers
        // that the object points to, which live until it returns.
        unsafe {
            mikui_atspi_begin(bus);
            for node in nodes {
                let name = string(&node.name);
                let description = string(&node.description);
                let value = node.value.as_deref().map(string);
                let shown = node.text.as_ref().map(|text| string(&text.shown));
                let editor = node
                    .text
                    .as_ref()
                    .zip(shown.as_ref())
                    .map(|(text, shown)| RawText {
                        text: shown.as_ptr(),
                        words: text.words.as_ptr(),
                        paragraphs: text.paragraphs.as_ptr(),
                        words_len: u32::try_from(text.words.len()).unwrap_or(0),
                        paragraphs_len: u32::try_from(text.paragraphs.len()).unwrap_or(0),
                        selection_start: text.selection.0,
                        selection_end: text.selection.1,
                        caret: text.caret,
                        at: text.at,
                        deleted: text.deleted,
                        inserted: text.inserted,
                        selection_moved: text.selection_moved.into(),
                        caret_moved: text.caret_moved.into(),
                    });
                let bit = |on: bool, bit: u32| if on { bit } else { 0 };
                let raw = RawNode {
                    id: node.id,
                    parent: node.parent,
                    controls: node.controls.unwrap_or(0),
                    labelled_by: node.labelled_by.unwrap_or(0),
                    name: name.as_ptr(),
                    description: description.as_ptr(),
                    value: value
                        .as_ref()
                        .map_or(std::ptr::null(), |value| value.as_ptr()),
                    described_by: node.described_by.as_ptr(),
                    editor: editor.as_ref().map_or(std::ptr::null(), std::ptr::from_ref),
                    described_len: u32::try_from(node.described_by.len()).unwrap_or(0),
                    role: node.role as u32,
                    flags: node.flags,
                    level: node.level,
                    rank: node.rank,
                    announce: node.announce,
                    choose: node.choices(),
                    states: bit(node.disabled, DISABLED)
                        | bit(node.focusable, FOCUSABLE)
                        | bit(node.press, PRESS)
                        | bit(node.focused, FOCUSED)
                        | bit(node.live, LIVE)
                        | bit(node.active, ACTIVE),
                    bounds: node.bounds,
                };
                mikui_atspi_add(bus, &raw);
            }
            mikui_atspi_commit(bus);
        }
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        // SAFETY: sole owner, called once on the thread that registered the subtree.
        unsafe { mikui_atspi_close(self.0.as_ptr()) };
    }
}
