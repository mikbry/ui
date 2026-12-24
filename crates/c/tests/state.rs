//! The states of the C interface: a pointer and the function that frees it.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicU32, Ordering};

use mikui_c::*;

/// A host object that counts how often it was released.
#[derive(Default)]
struct Object(Cell<u32>);

impl Object {
    fn data(&self) -> *mut c_void {
        ptr::from_ref(self).cast_mut().cast()
    }

    fn releases(&self) -> u32 {
        self.0.get()
    }
}

extern "C" fn count(data: *mut c_void) {
    // SAFETY: every `data` given with `count` is an `Object` that is alive.
    let object = unsafe { &*data.cast::<Object>() };
    object.0.set(object.0.get() + 1);
}

fn succeeded(result: MikuiResult) -> bool {
    let success = matches!(result.code, MikuiErrorCode::MikuiSuccess);
    if !result.message.is_null() {
        // SAFETY: the message of a result is freed with this, once.
        unsafe { mikui_free_error_message(result.message.cast_mut()) };
    }
    success
}

#[test]
fn a_state_is_created_changed_and_freed_once() {
    let (first, second, unkept) = (Object::default(), Object::default(), Object::default());
    let app = mikui_app_new();
    // SAFETY: `app` is live until it is freed below.
    unsafe {
        let id = mikui_app_state_new(app, first.data(), Some(count));
        assert_ne!(id.generation, 0);
        assert_eq!(mikui_app_state_get(app, id), first.data());
        assert_eq!((first.releases(), second.releases()), (0, 0));

        assert!(succeeded(mikui_app_state_set(
            app,
            id,
            second.data(),
            Some(count)
        )));
        assert_eq!(mikui_app_state_get(app, id), second.data());
        assert_eq!((first.releases(), second.releases()), (1, 0));

        let stale = MikuiStateId {
            generation: id.generation + 1,
            ..id
        };
        assert!(mikui_app_state_get(app, stale).is_null());
        assert!(!succeeded(mikui_app_state_set(
            app,
            stale,
            unkept.data(),
            Some(count)
        )));
        mikui_app_state_new(app, unkept.data(), None);
        mikui_app_free(app);
    }
    assert_eq!(
        (first.releases(), second.releases(), unkept.releases()),
        (1, 1, 0)
    );
}

#[test]
fn an_id_of_another_application_is_refused() {
    let (of_first, of_second, unkept) = (Object::default(), Object::default(), Object::default());
    let (first, second) = (mikui_app_new(), mikui_app_new());
    // SAFETY: both apps are live until they are freed below.
    unsafe {
        let a = mikui_app_state_new(first, of_first.data(), Some(count));
        let b = mikui_app_state_new(second, of_second.data(), Some(count));
        assert_eq!((a.index, a.generation), (b.index, b.generation));

        assert!(mikui_app_state_get(second, a).is_null());
        assert!(!succeeded(mikui_app_state_set(
            second,
            a,
            unkept.data(),
            Some(count)
        )));
        assert_eq!(mikui_app_state_get(second, b), of_second.data());
        assert_eq!(unkept.releases(), 0);

        mikui_app_free(first);
        assert_eq!((of_first.releases(), of_second.releases()), (1, 0));
        mikui_app_free(second);
    }
    assert_eq!((of_first.releases(), of_second.releases()), (1, 1));
}

#[test]
fn null_apps_are_refused_and_the_caller_keeps_the_data() {
    let object = Object::default();
    // SAFETY: NULL is allowed for `app`.
    unsafe {
        let id = mikui_app_state_new(ptr::null_mut(), object.data(), Some(count));
        assert_eq!(id.generation, 0);
        assert!(mikui_app_state_get(ptr::null(), id).is_null());
        let set = mikui_app_state_set(ptr::null_mut(), id, object.data(), Some(count));
        assert!(!succeeded(set));
    }
    assert_eq!(object.releases(), 0);
}

/// What a `release` that calls back into its application saw.
struct Reentry {
    app: *mut MikuiApp,
    id: Cell<MikuiStateId>,
    seen: RefCell<Vec<(*mut c_void, u32)>>,
}

extern "C" fn reenter(data: *mut c_void) {
    // SAFETY: every `data` given with `reenter` is a `Reentry` that is alive,
    // and its `app` is live or being freed.
    unsafe {
        let reentry = &*data.cast::<Reentry>();
        let app = reentry.app;
        let found = mikui_app_state_get(app, reentry.id.get());
        mikui_app_view_child(app, mikui_app_root(app), ptr::null());
        let made = mikui_app_state_new(app, ptr::null_mut(), None);
        reentry.seen.borrow_mut().push((found, made.generation));
    }
}

#[test]
fn a_release_may_call_back_into_its_application() {
    let next = Object::default();
    let app = mikui_app_new();
    let reentry = Reentry {
        app,
        id: Cell::new(MikuiStateId {
            application: 0,
            index: 0,
            generation: 0,
        }),
        seen: RefCell::default(),
    };
    let data: *mut c_void = ptr::from_ref(&reentry).cast_mut().cast();
    // SAFETY: `app` is live until it is freed, and `reentry` outlives it.
    unsafe {
        let id = mikui_app_state_new(app, data, Some(reenter));
        reentry.id.set(id);
        assert!(succeeded(mikui_app_state_set(
            app,
            id,
            next.data(),
            Some(count)
        )));
        {
            let seen = reentry.seen.borrow();
            assert_eq!(seen[0].0, next.data(), "the new value was in place");
            assert_ne!(seen[0].1, 0);
        }

        let last = mikui_app_state_new(app, data, Some(reenter));
        reentry.id.set(last);
        mikui_app_free(app);
    }
    // While the application is freed, its states are closed.
    assert_eq!(reentry.seen.borrow()[1], (ptr::null_mut(), 0));
    assert_eq!(reentry.seen.borrow().len(), 2);
    assert_eq!(next.releases(), 1);
}

/// A `release` that reads a state of a second application.
struct Peek {
    other: *mut MikuiApp,
    id: MikuiStateId,
    seen: RefCell<Vec<*mut c_void>>,
}

extern "C" fn peek(data: *mut c_void) {
    // SAFETY: every `data` given with `peek` is a `Peek` that is alive, and so
    // is its other application.
    unsafe {
        let peek = &*data.cast::<Peek>();
        let found = mikui_app_state_get(peek.other, peek.id);
        peek.seen.borrow_mut().push(found);
    }
}

#[test]
fn another_applications_states_are_refused_only_while_an_app_is_freed() {
    let object = Object::default();
    let (app, other) = (mikui_app_new(), mikui_app_new());
    // SAFETY: both apps are live until they are freed, and the objects outlive
    // them.
    unsafe {
        let peeking = Peek {
            other,
            id: mikui_app_state_new(other, object.data(), None),
            seen: RefCell::default(),
        };
        let data: *mut c_void = ptr::from_ref(&peeking).cast_mut().cast();
        let id = mikui_app_state_new(app, data, Some(peek));
        assert!(succeeded(mikui_app_state_set(app, id, data, Some(peek))));
        mikui_app_free(app);
        mikui_app_free(other);

        assert_eq!(*peeking.seen.borrow(), [object.data(), ptr::null_mut()]);
    }
}

/// Moves an app and its state to another thread.
struct Handoff(*mut MikuiApp, MikuiStateId);

// SAFETY: the thread that made the app does not use it after the move.
unsafe impl Send for Handoff {}

#[test]
fn an_app_may_be_used_and_freed_on_another_thread() {
    static RELEASES: AtomicU32 = AtomicU32::new(0);
    extern "C" fn release(_: *mut c_void) {
        RELEASES.fetch_add(1, Ordering::SeqCst);
    }

    let handoff = std::thread::spawn(|| {
        let app = mikui_app_new();
        // SAFETY: `app` is live.
        let id = unsafe { mikui_app_state_new(app, ptr::null_mut(), Some(release)) };
        Handoff(app, id)
    })
    .join()
    .expect("made");

    let Handoff(app, id) = handoff;
    // SAFETY: `app` is live until it is freed here, by its only user.
    unsafe {
        assert!(succeeded(mikui_app_state_set(
            app,
            id,
            ptr::null_mut(),
            Some(release)
        )));
        assert_eq!(RELEASES.load(Ordering::SeqCst), 1);
        mikui_app_free(app);
    }
    assert_eq!(RELEASES.load(Ordering::SeqCst), 2);
}
