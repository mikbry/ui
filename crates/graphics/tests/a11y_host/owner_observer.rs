//! Controlled native seam, NOT an AXObserver or physical AT. Each real AX post
//! is followed, at the same borrow-free boundary, by synchronous delivery on a
//! private NSNotificationCenter. No claim about AppKit's AX delivery mechanism.
use super::*;
use std::any::Any;
use std::ffi::c_void;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};

#[link(name = "objc")]
extern "C" {
    fn objc_msgSend();
}

/// Fixed NSNotificationCenter registration, used only by the controlled seam.
unsafe fn observe(center: Id, observer: Id, selector: Sel) {
    let call: unsafe extern "C" fn(Id, Sel, Id, Sel, Id, Id) =
        std::mem::transmute(objc_msgSend as *const ());
    call(
        center,
        sel_registerName(c"addObserver:selector:name:object:".as_ptr()),
        observer,
        selector,
        std::ptr::null_mut(),
        std::ptr::null_mut(),
    );
}
unsafe fn post_local_notification(center: Id, name: Id, object: Id) {
    let call: unsafe extern "C" fn(Id, Sel, Id, Id) =
        std::mem::transmute(objc_msgSend as *const ());
    call(
        center,
        sel_registerName(c"postNotificationName:object:".as_ptr()),
        name,
        object,
    );
}
type Failure = Rc<RefCell<Option<Box<dyn Any + Send>>>>;
#[derive(Clone)]
struct Entry {
    context: *const c_void,
    invoke: unsafe fn(*const c_void, Id),
    failure: Failure,
}
thread_local! {
    static OBSERVERS: RefCell<HashMap<usize, Entry>> = RefCell::new(HashMap::new());
}
unsafe extern "C" fn notified(object: Id, _: Sel, notification: Id) {
    if pthread_main_np() == 0 {
        return;
    }
    let entry = OBSERVERS
        .try_with(|r| r.try_borrow().ok()?.get(&(object as usize)).cloned())
        .ok()
        .flatten();
    if let Some(entry) = entry {
        // Assertions in the controlled callback never unwind across ObjC.
        if let Err(failure) = catch_unwind(AssertUnwindSafe(|| {
            (entry.invoke)(entry.context, notification);
        })) {
            *entry.failure.borrow_mut() = Some(failure);
        }
    }
}
fn observer_class() -> Id {
    static CLASS: OnceLock<usize> = OnceLock::new();
    *CLASS.get_or_init(|| unsafe {
        let class = objc_allocateClassPair(
            class(c"NSObject"),
            c"Mikui605NotificationObserver".as_ptr(),
            0,
        );
        assert!(!class.is_null());
        assert_ne!(
            class_addMethod(
                class,
                sel_registerName(c"observeNotification:".as_ptr()),
                notified as *const _,
                c"v24@0:8@16".as_ptr(),
            ),
            boolean(false)
        );
        objc_registerClassPair(class);
        class as usize
    }) as Id
}

/// A stack-borrowed Fn, never a FnMut: synchronous nested native delivery is
/// allowed. Registration cannot outlive the callback. Main prevents Send/Sync.
pub(super) struct Observer<'m, 'f, F> {
    object: Owned<'m>,
    center: Owned<'m>,
    _callback: &'f F,
    failure: Failure,
}
impl<'m, 'f, F: Fn(Id, Id)> Observer<'m, 'f, F> {
    pub(super) fn new(main: &'m Main, callback: &'f F) -> Self {
        unsafe fn invoke<F: Fn(Id, Id)>(context: *const c_void, notification: Id) {
            let callback = &*context.cast::<F>();
            callback(send0(notification, c"object"), send0(notification, c"name"));
        }
        unsafe {
            let object = Owned::take(
                send0(send0::<Id>(observer_class(), c"alloc"), c"init"),
                main,
            );
            let center = Owned::take(
                send0(
                    send0::<Id>(class(c"NSNotificationCenter"), c"alloc"),
                    c"init",
                ),
                main,
            );
            let failure = Rc::new(RefCell::new(None));
            OBSERVERS.with(|r| {
                r.borrow_mut().insert(
                    object.0 as usize,
                    Entry {
                        context: (callback as *const F).cast(),
                        invoke: invoke::<F>,
                        failure: failure.clone(),
                    },
                );
            });
            observe(
                center.0,
                object.0,
                sel_registerName(c"observeNotification:".as_ptr()),
            );
            Self {
                object,
                center,
                _callback: callback,
                failure,
            }
        }
    }
    pub(super) fn emit(&self, object: Id, notification: Id) {
        unsafe {
            NSAccessibilityPostNotification(object, notification);
            post_local_notification(self.center.0, notification, object);
        }
        if let Some(failure) = self.failure.borrow_mut().take() {
            resume_unwind(failure);
        }
    }
    pub(super) fn retained(&self, main: &'m Main) -> Owned<'m> {
        self.object.retained(main)
    }
}
impl<F> Drop for Observer<'_, '_, F> {
    fn drop(&mut self) {
        // Remove the Rust context BEFORE native unregister/release. Late or
        // retained selector invocations cannot recover a dead stack reference.
        OBSERVERS.with(|r| {
            r.borrow_mut().remove(&(self.object.0 as usize));
        });
        unsafe { send1::<_, ()>(self.center.0, c"removeObserver:", self.object.0) }
    }
}
pub(super) fn empty() -> bool {
    OBSERVERS.with(|r| r.borrow().is_empty())
}
