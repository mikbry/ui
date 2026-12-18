//! No Rust callbacks or retained Rust addresses. All strings and bounds are
//! copied synchronously. Bus is thread-affine and owns the private context.
#![allow(unsafe_code)]

use super::{NativeAction, Node};
use std::ffi::{c_char, c_int, c_void, CString};
use std::ptr::NonNull;

unsafe extern "C" {
    fn mikui_atspi_connect(title: *const c_char) -> *mut c_void;
    fn mikui_atspi_close(bus: *mut c_void);
    fn mikui_atspi_poll(bus: *mut c_void, accept: c_int, id: *mut u64) -> c_int;
    fn mikui_atspi_begin(bus: *mut c_void);
    fn mikui_atspi_add(
        bus: *mut c_void,
        id: u64,
        parent: u64,
        name: *const c_char,
        description: *const c_char,
        role: u32,
        bounds: *const i32,
        disabled: c_int,
        focusable: c_int,
        press: c_int,
        focused: c_int,
        live: c_int,
        active: c_int,
    );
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
        // preorder and each add copies both strings and all four coordinates.
        unsafe {
            mikui_atspi_begin(bus);
            for node in nodes {
                mikui_atspi_add(
                    bus,
                    node.id,
                    node.parent,
                    string(&node.name).as_ptr(),
                    string(&node.description).as_ptr(),
                    node.role as u32,
                    node.bounds.as_ptr(),
                    node.disabled.into(),
                    node.focusable.into(),
                    node.press.into(),
                    node.focused.into(),
                    node.live.into(),
                    node.active.into(),
                );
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
