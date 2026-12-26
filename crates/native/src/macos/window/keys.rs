//! Physical presses belong to the window, across changes of first responder.
use super::{
    class, class_addMethod, from_objc_bool, objc_allocateClassPair, objc_registerClassPair, sel,
    send0, send1, window_events, AppKitInputSessionId, AppKitTextGeneration, AppKitWindow, Events,
    Id, Sel,
};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr;
use std::rc::Rc;
use std::sync::Once;

#[derive(Clone)]
pub(super) enum KeyOwner {
    Host(Rc<Host>),
    Text(AppKitTextGeneration),
}

// A host can blur the editor from inside keyDown:. Keep the original target
// alive through dispatch and until release, but never send to a detached view.
pub(super) struct Host {
    target: Id,
    session: Option<AppKitInputSessionId>,
}

impl Host {
    pub(super) unsafe fn forward(&self, window: Id, selector: Sel, event: Id) {
        send1::<_, ()>(attached_responder(self.target, window), selector, event);
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        unsafe { send0::<()>(self.target, sel("release")) };
    }
}

pub(super) unsafe fn attached_responder(responder: Id, window: Id) -> Id {
    if from_objc_bool(send1(responder, sel("isKindOfClass:"), class("NSView")))
        && send0::<Id>(responder, sel("window")) != window
    {
        ptr::null_mut()
    } else {
        responder
    }
}

impl AppKitWindow {
    pub(in crate::macos) fn claim_keyboard(&self, session: AppKitInputSessionId) {
        self.events.key_session.set(Some(session));
    }

    pub(in crate::macos) fn reset_keyboard(&self, session: AppKitInputSessionId) {
        self.events.retire_keys(Some(session));
    }

    pub(in crate::macos) fn text_owns_key(&self, code: u16) -> bool {
        matches!(
            self.events.key_owners.borrow().get(&code),
            Some(KeyOwner::Text(_))
        )
    }
}

impl Events {
    pub(super) unsafe fn host_key(&self, target: Id) -> KeyOwner {
        KeyOwner::Host(Rc::new(Host {
            session: self.key_session.get(),
            target: send0(target, sel("retain")),
        }))
    }

    // A window resignation retires all host targets. An attachment reset
    // retires only its own. Keep the generation of every text press until
    // keyUp: or a fresh keyDown: so a restored host cannot inherit its tail.
    // Hold final releases outside the map borrow and across receiver revocation.
    pub(super) fn retire_keys(&self, session: Option<AppKitInputSessionId>) -> Vec<Rc<Host>> {
        if session.is_none() || self.key_session.get() == session {
            self.key_session.set(None);
        }
        let mut retired = Vec::new();
        self.key_owners.borrow_mut().retain(|_, owner| match owner {
            KeyOwner::Text(_) => !self.closed.get(),
            KeyOwner::Host(host) if session.is_none() || host.session == session => {
                retired.push(host.clone());
                false
            }
            KeyOwner::Host(_) => true,
        });
        retired
    }

    pub(super) unsafe fn key_owner(
        &self,
        event: Id,
        pressed: bool,
        fresh: impl FnOnce() -> KeyOwner,
    ) -> Option<KeyOwner> {
        let code: u16 = send0(event, sel("keyCode"));
        if !pressed {
            return self.key_owners.borrow_mut().remove(&code);
        }
        if from_objc_bool(send0(event, sel("isARepeat"))) {
            return self.key_owners.borrow().get(&code).cloned();
        }
        // Neither the target lookup nor releasing a displaced host may
        // reenter AppKit with the map borrowed.
        let owner = fresh();
        let _previous = self.key_owners.borrow_mut().insert(code, owner.clone());
        Some(owner)
    }
}

// When no editor is installed, AppKit dispatches directly to the host.
// Observe those presses too, and swallow the tail of a retired editor's
// press before it can reach the restored first responder.
unsafe fn handle_key(window: Id, event: Id) -> bool {
    let kind: usize = send0(event, sel("type"));
    if !matches!(kind, 10 | 11) {
        return false;
    }
    let Some(events) = window_events(window) else {
        return false;
    };
    if events.closed.get() {
        return true;
    }
    if events
        .text_receiver
        .borrow()
        .upgrade()
        .is_some_and(|receiver| receiver.is_active())
    {
        return false; // The text view handles keyDown: and keyUp:.
    }
    let first: Id = send0(window, sel("firstResponder"));
    let pressed = kind == 10;
    match events.key_owner(event, pressed, || events.host_key(first)) {
        Some(KeyOwner::Text(_)) => true,
        Some(KeyOwner::Host(host)) if host.target != first => {
            host.forward(
                window,
                if pressed {
                    sel("keyDown:")
                } else {
                    sel("keyUp:")
                },
                event,
            );
            true
        }
        _ => false,
    }
}

#[repr(C)]
struct ObjcSuper {
    receiver: Id,
    superclass: Id,
}

unsafe extern "C" fn send_event(window: Id, selector: Sel, event: Id) {
    extern "C" {
        fn objc_msgSendSuper();
    }
    super::application::dispatch(window, Some(&event));
    // The window can close and go during dispatch; this keeps its state.
    let events = window_events(window);
    let sending = |step: isize| {
        if let Some(events) = &events {
            let calls = events.sending.get().saturating_add_signed(step);
            events.sending.set(calls);
        }
    };
    sending(1);
    if !catch_unwind(AssertUnwindSafe(|| handle_key(window, event))).unwrap_or(false) {
        // Start lookup at NSWindow even when the host subclasses our window.
        let mut target = ObjcSuper {
            receiver: window,
            superclass: class("NSWindow"),
        };
        let send: unsafe extern "C" fn(*mut ObjcSuper, Sel, Id) =
            std::mem::transmute(objc_msgSendSuper as *const ());
        send(&mut target, selector, event);
    }
    sending(-1);
    super::application::dispatch(window, None);
}

pub(super) fn window_class() -> Id {
    static REGISTER: Once = Once::new();
    REGISTER.call_once(|| unsafe {
        let window = objc_allocateClassPair(class("NSWindow"), c"MikuiNativeWindow".as_ptr(), 0);
        assert!(!window.is_null());
        assert!(from_objc_bool(class_addMethod(
            window,
            sel("sendEvent:"),
            send_event as *const std::ffi::c_void,
            c"v@:@".as_ptr(),
        )));
        super::commands::add_methods(window);
        objc_registerClassPair(window);
    });
    class("MikuiNativeWindow")
}
