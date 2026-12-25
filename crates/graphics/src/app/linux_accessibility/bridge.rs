//! No Rust callbacks or retained Rust addresses. All strings and bounds are
//! copied synchronously. Bus is thread-affine and owns the private context.
#![allow(unsafe_code)]

use crate::app::atspi_mapping::Node;
use mikui_a11y::native::NativeAction;
use std::ffi::{c_char, c_int, c_void, CString};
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

/// The bits of `RawNode::states`, in the order `bridge.c` names them.
const DISABLED: u32 = 1 << 0;
const FOCUSABLE: u32 = 1 << 1;
const PRESS: u32 = 1 << 2;
const FOCUSED: u32 = 1 << 3;
const LIVE: u32 = 1 << 4;
const ACTIVE: u32 = 1 << 5;

// The same size is asserted in `bridge.c`.
const _: () = assert!(
    std::mem::size_of::<RawNode>()
        == 4 * std::mem::size_of::<u64>() + 4 * std::mem::size_of::<*const u8>() + 12 * 4
);

unsafe extern "C" {
    fn mikui_atspi_connect(title: *const c_char) -> *mut c_void;
    fn mikui_atspi_close(bus: *mut c_void);
    fn mikui_atspi_poll(bus: *mut c_void, accept: c_int, id: *mut u64) -> c_int;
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

    pub(super) fn poll(&mut self, accept: bool) -> Option<(u64, NativeAction)> {
        let mut id = 0;
        // SAFETY: live handle, exclusive output slot valid for this call.
        match unsafe { mikui_atspi_poll(self.0.as_ptr(), accept.into(), &mut id) } {
            1 => Some((id, NativeAction::Focus)),
            2 => Some((id, NativeAction::Press)),
            _ => None,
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
                    described_len: u32::try_from(node.described_by.len()).unwrap_or(0),
                    role: node.role as u32,
                    flags: node.flags,
                    level: node.level,
                    rank: node.rank,
                    announce: node.announce,
                    choose: node.choose as u32,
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
