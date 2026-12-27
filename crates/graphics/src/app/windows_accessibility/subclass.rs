//! Own the HWND registration on the window thread. UIA can call retained
//! providers concurrently, including while the subclass is being removed.
#![allow(unsafe_code)]

mod provider;

use super::{mapping, uia::Actions, Admissions, Inbox, Providers};
use accesskit::TreeUpdate;
use provider::Context;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::{Arc, Mutex, Weak};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::{
    Accessibility::{
        AutomationIdentifierType_Property, ControlType_Property_GUID, UiaLookupId,
        UiaReturnRawElementProvider, UiaRootObjectId,
    },
    Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
    WindowsAndMessaging::*,
};
#[cfg(winit_shell)]
use winit::window::Window;

struct State {
    hwnd: HWND,
    window: Weak<Window>,
    wake: u32,
    inbox: Arc<Mutex<Inbox>>,
    closing: Cell<bool>,
    active: Cell<bool>,
    context: Arc<Context>,
}

pub(super) struct Subclass(Rc<State>);

impl Subclass {
    pub(super) fn install(
        hwnd: HWND,
        window: Weak<Window>,
        inbox: Arc<Mutex<Inbox>>,
    ) -> Option<Self> {
        // SAFETY: static, nul-terminated message name. Use an asynchronous
        // wake so no window code runs under the inbox lock.
        let wake = unsafe { RegisterWindowMessageW(w!("mikui.windows_accessibility.redraw")) };
        if wake == 0 {
            return None;
        }
        // Initialize UIA before the first WM_GETOBJECT to avoid nested
        // provider discovery during startup (AccessKit #37).
        // SAFETY: the property GUID is a static Windows constant.
        unsafe {
            UiaLookupId(
                AutomationIdentifierType_Property,
                &ControlType_Property_GUID,
            )
        };
        let handle = hwnd.0 as isize;
        let post = move || {
            // SAFETY: posting is cross-thread. The inbox lock serializes this
            // post with retirement, before the HWND can be reused.
            unsafe { PostMessageW(Some(HWND(handle as _)), wake, WPARAM(0), LPARAM(0)).is_ok() }
        };
        let actions = Actions {
            inbox: inbox.clone(),
            wake: post,
        };
        let context = Context::new(hwnd, move |generation, request| {
            actions.do_action(generation, request)
        });
        let writes = inbox.clone();
        context.set_writer(move |generation, id, write| {
            writes.lock().unwrap().write(generation, id, write, post)
        });

        let state = Rc::new(State {
            hwnd,
            window,
            wake,
            inbox,
            closing: Cell::new(false),
            active: Cell::new(false),
            context,
        });
        // SAFETY: winit's Window::window_handle requires the event thread.
        // SetWindowSubclass is thread-affine and does no ref-counting. Give
        // the registration its own strong reference until successful removal.
        let ptr = Rc::into_raw(state.clone());
        if !unsafe { SetWindowSubclass(hwnd, Some(procedure), ptr as usize, ptr as usize) }
            .as_bool()
        {
            // SAFETY: no registration took ownership.
            drop(unsafe { Rc::from_raw(ptr) });
            return None;
        }
        Some(Self(state))
    }

    pub(super) fn alive(&self) -> bool {
        !self.0.closing.get()
    }

    pub(super) fn publish(&self, update: Option<(TreeUpdate, &Providers)>) {
        if !self.alive() {
            return;
        }
        let (tree, providers) = match update {
            Some((tree, providers)) => (tree, Some(providers)),
            None => (mapping::empty(), None),
        };
        // Fence the previous generation before replacing the tree. Never
        // nest its write lock with the inbox lock, including on teardown.
        self.0.inbox.lock().unwrap().invalidate();
        let events = self.0.context.update(tree, providers);
        if let Some(providers) = providers {
            self.0.inbox.lock().unwrap().publish(providers);
        }
        if self.0.active.get() {
            events.raise(|| self.alive());
        }
    }
}

impl Drop for Subclass {
    fn drop(&mut self) {
        self.0.retire();
    }
}

impl State {
    fn retire(self: &Rc<Self>) {
        if self.closing.replace(true) {
            return;
        }
        self.inbox.lock().unwrap().close();
        self.context.retire();

        let ptr = Rc::as_ptr(self);
        // SAFETY: removal uses the original (procedure, id) on the installing
        // thread. On failure keep the registration reference valid.
        if unsafe { RemoveWindowSubclass(self.hwnd, Some(procedure), ptr as usize) }.as_bool() {
            // SAFETY: closing.replace(true) makes removal and release one-shot.
            drop(unsafe { Rc::from_raw(ptr) });
        }
        // SAFETY: clear UIA's raised-event map for this HWND before reuse.
        unsafe { UiaReturnRawElementProvider(self.hwnd, WPARAM(0), LPARAM(0), None) };
    }

    fn handle(self: &Rc<Self>, message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        match message {
            WM_NCDESTROY => self.retire(),
            _ if self.closing.get() => return None,
            WM_GETOBJECT => {
                let object = lparam.0 as i32;
                if object < 0 && object != UiaRootObjectId && object != OBJID_CLIENT.0 {
                    return None;
                }
                let root = self.context.root()?;
                self.active.set(true);
                // SAFETY: same HWND and message parameters. Release the tree
                // lock before UIA can reenter this window.
                return Some(unsafe {
                    UiaReturnRawElementProvider(self.hwnd, wparam, lparam, &root)
                });
            }
            WM_SETFOCUS | WM_EXITMENULOOP | WM_EXITSIZEMOVE | WM_KILLFOCUS | WM_ENTERMENULOOP
            | WM_ENTERSIZEMOVE => {
                let events = self.context.focus(matches!(
                    message,
                    WM_SETFOCUS | WM_EXITMENULOOP | WM_EXITSIZEMOVE
                ));
                if self.active.get() {
                    events.raise(|| !self.closing.get());
                }
            }
            msg if msg == self.wake => {
                if let Some(window) = self.window.upgrade() {
                    window.request_redraw();
                }
                return Some(LRESULT(0));
            }
            _ => {}
        }
        None
    }
}

unsafe extern "system" fn procedure(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    data: usize,
) -> LRESULT {
    // SAFETY: the installed reference is live at entry. Hold another across
    // nested messages, which may detach the subclass or drop its Rust owner.
    let ptr = data as *const State;
    unsafe { Rc::increment_strong_count(ptr) };
    let state = unsafe { Rc::from_raw(ptr) };
    state.handle(message, wparam, lparam).unwrap_or_else(|| {
        // SAFETY: forward the original message along the subclass chain.
        unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
    })
}

#[cfg(test)]
mod tests;
