//! Own the adapter on the HWND thread. AccessKit 0.34's SubclassingAdapter
//! merely marks the HWND destroyed on WM_NCDESTROY. Its Context (and thus
//! ClientToScreen on retained providers) can outlive that message.
#![allow(unsafe_code)]

use super::{mapping, uia::Actions, Inbox, Providers};
use accesskit::{ActivationHandler, TreeUpdate};
use accesskit_windows::{Adapter, HWND, LPARAM, LRESULT, WPARAM};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, Mutex, Weak};
use windows::core::w;
use windows::Win32::UI::{
    Accessibility::UiaReturnRawElementProvider,
    Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
    WindowsAndMessaging::*,
};
use winit::window::Window;

struct Activation(TreeUpdate);

impl ActivationHandler for Activation {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        Some(self.0.clone())
    }
}

struct State {
    hwnd: HWND,
    window: Weak<Window>,
    wake: u32,
    inbox: Arc<Mutex<Inbox>>,
    closing: Cell<bool>,
    platform: RefCell<Option<(Adapter, Activation)>>,
}

pub(super) struct Subclass(Rc<State>);

impl Subclass {
    pub(super) fn install(
        hwnd: HWND,
        window: Weak<Window>,
        inbox: Arc<Mutex<Inbox>>,
    ) -> Option<Self> {
        // SAFETY: static, nul-terminated message name. Use an asynchronous
        // wake so no window code runs under the mailbox or AccessKit mutex.
        let wake = unsafe { RegisterWindowMessageW(w!("mikui.windows_accessibility.redraw")) };
        if wake == 0 {
            return None;
        }
        let handle = hwnd.0 as isize;
        let actions = Actions {
            inbox: inbox.clone(),
            wake: move || {
                // SAFETY: posting is cross-thread. The inbox lock serializes
                // this post with retirement, before the HWND can be reused.
                unsafe { PostMessageW(Some(HWND(handle as _)), wake, WPARAM(0), LPARAM(0)).is_ok() }
            },
        };
        let adapter = Adapter::new(hwnd, false, actions);
        let state = Rc::new(State {
            hwnd,
            window,
            wake,
            inbox,
            closing: Cell::new(false),
            platform: RefCell::new(Some((adapter, Activation(mapping::empty())))),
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
        let events = {
            let mut platform = self.0.platform.borrow_mut();
            let Some((adapter, activation)) = platform.as_mut() else {
                return;
            };
            let (tree, providers) = match update {
                Some((tree, providers)) => (tree, Some(providers)),
                None => (mapping::empty(), None),
            };
            activation.0 = tree.clone();
            let events = adapter.update_if_active(|| tree);
            if let Some(providers) = providers {
                self.0.inbox.lock().unwrap().publish(providers);
            }
            events
        };
        if let Some(events) = events {
            events.raise();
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
        if !self.closing.replace(true) {
            self.inbox.lock().unwrap().close();
            // Deliver any final focus change while its provider is valid.
            // If delivery reenters WM_NCDESTROY, that call takes the adapter
            // and completes teardown before the HWND can be reused.
            self.focus(false);
        }
        let Some((mut adapter, _)) = self.platform.take() else {
            return;
        };

        // A provider may have upgraded its weak Context before adapter drop.
        // Take AccessKit's tree write lock and remove *every* exposed ID,
        // including the root, while the HWND is still valid. This drains
        // bounds readers and makes later resolutions on that Context fail.
        let retired = adapter.update_if_active(mapping::retired);
        drop(adapter);

        let ptr = Rc::as_ptr(self);
        // SAFETY: removal uses the original (procedure, id) on the installing
        // thread. On failure keep the registration reference valid.
        if unsafe { RemoveWindowSubclass(self.hwnd, Some(procedure), ptr as usize) }.as_bool() {
            // SAFETY: platform.take() makes removal and release one-shot.
            drop(unsafe { Rc::from_raw(ptr) });
        }
        // SAFETY: clear UIA's raised-event map for this HWND before reuse.
        unsafe { UiaReturnRawElementProvider(self.hwnd, WPARAM(0), LPARAM(0), None) };
        if let Some(events) = retired {
            events.raise();
        }
    }

    fn focus(&self, focused: bool) {
        let events = self
            .platform
            .borrow_mut()
            .as_mut()
            .and_then(|(adapter, _)| adapter.update_window_focus_state(focused));
        if let Some(events) = events {
            events.raise();
        }
    }

    fn handle(self: &Rc<Self>, message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        match message {
            WM_NCDESTROY => self.retire(),
            _ if self.closing.get() => return None,
            WM_GETOBJECT => {
                let result = {
                    let mut platform = self.platform.borrow_mut();
                    let (adapter, activation) = platform.as_mut()?;
                    adapter.handle_wm_getobject(wparam, lparam, activation)?
                };
                // Conversion and event delivery can reenter this procedure.
                return Some(result.into());
            }
            WM_SETFOCUS | WM_EXITMENULOOP | WM_EXITSIZEMOVE | WM_KILLFOCUS | WM_ENTERMENULOOP
            | WM_ENTERSIZEMOVE => {
                self.focus(matches!(
                    message,
                    WM_SETFOCUS | WM_EXITMENULOOP | WM_EXITSIZEMOVE
                ));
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
mod tests {
    use super::super::{NativeAction, NativeNodeId};
    use super::*;
    use accesskit::{Action, Node, NodeId, Role};
    use windows::Win32::UI::Accessibility::UiaRootObjectId;

    #[test]
    fn native_destruction_retires_active_adapter_before_owner_drop() {
        // SAFETY: hidden system-class window created, subclassed and
        // synchronously destroyed on this same test thread.
        let hwnd = unsafe {
            CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                w!("mikui teardown"),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                100,
                100,
                None,
                None,
                None,
                None,
            )
        }
        .unwrap();
        let inbox = Arc::new(Mutex::new(Inbox::default()));
        let subclass = Subclass::install(hwnd, Weak::new(), inbox.clone()).unwrap();
        let mut tree = mapping::empty();
        let mut button = Node::new(Role::Button);
        button.add_action(Action::Click);
        button.set_bounds(accesskit::Rect::new(0., 0., 40., 20.));
        tree.nodes[0].1.push_child(NodeId(1));
        tree.nodes.push((NodeId(1), button));
        let providers = Providers {
            admissions: Arc::new(
                [(1, (NativeNodeId::from_raw(1), vec![NativeAction::Press]))].into(),
            ),
            ..Default::default()
        };
        subclass.publish(Some((tree.clone(), &providers)));
        // Activate AccessKit and retain its WM_GETOBJECT result across
        // destruction without marshaling the provider to an external client.
        let provider = {
            let mut platform = subclass.0.platform.borrow_mut();
            let (adapter, activation) = platform.as_mut().unwrap();
            adapter
                .handle_wm_getobject(WPARAM(0), LPARAM(UiaRootObjectId as _), activation)
                .unwrap()
        };
        assert!(inbox.lock().unwrap().enqueue(1, NativeAction::Press));
        // SAFETY: see CreateWindowExW above. This delivers WM_NCDESTROY
        // through the installed procedure, without dropping Subclass.
        unsafe { DestroyWindow(hwnd) }.unwrap();
        assert!(!subclass.alive());
        assert!(subclass.0.platform.borrow().is_none());
        assert_eq!(Rc::strong_count(&subclass.0), 1);
        subclass.publish(Some((tree, &providers)));
        assert!(inbox.lock().unwrap().pending.is_none());
        assert!(!inbox.lock().unwrap().enqueue(1, NativeAction::Press));
        drop(provider);
        drop(subclass);
    }
}
