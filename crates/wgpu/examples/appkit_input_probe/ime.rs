use super::events::{self, objc_getClass, objc_msgSend, sel_registerName, send0, send1};
use super::events::{Bool, Id, Pool, ScopedSubclass, Sel};
use mikui_native::appkit::{
    AppKitTextCaret, AppKitTextEditKind, AppKitTextInputError, AppKitWindow,
};
use mikui_runtime::NodeId;
use mikui_wgpu::input_router::appkit::AppKitInputRouter;
use std::ffi::c_void;
use std::ptr;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Range(usize, usize);

const NONE: Range = Range(isize::MAX as usize, 0);
const CARET: AppKitTextCaret = AppKitTextCaret {
    position: [31.0, 47.0],
    size: [2.0, 19.0],
};

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Rect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

unsafe fn string(text: &str) -> Id {
    let text = std::ffi::CString::new(text).unwrap();
    send1(
        objc_getClass(c"NSString".as_ptr()),
        c"stringWithUTF8String:",
        text.as_ptr(),
    )
}

unsafe fn mark(view: Id, value: &str, selected: Range, replacement: Range) {
    let send: unsafe extern "C" fn(Id, Sel, Id, Range, Range) =
        std::mem::transmute(objc_msgSend as *const ());
    send(
        view,
        sel_registerName(c"setMarkedText:selectedRange:replacementRange:".as_ptr()),
        string(value),
        selected,
        replacement,
    );
}

unsafe fn insert(view: Id, value: Id, replacement: Range) {
    let send: unsafe extern "C" fn(Id, Sel, Id, Range) =
        std::mem::transmute(objc_msgSend as *const ());
    send(
        view,
        sel_registerName(c"insertText:replacementRange:".as_ptr()),
        value,
        replacement,
    );
}

unsafe fn candidate(view: Id, requested: Range, actual: &mut Range) -> Rect {
    let selector = sel_registerName(c"firstRectForCharacterRange:actualRange:".as_ptr());
    #[cfg(target_arch = "aarch64")]
    {
        let send: unsafe extern "C" fn(Id, Sel, Range, *mut Range) -> Rect =
            std::mem::transmute(objc_msgSend as *const ());
        send(view, selector, requested, actual)
    }
    #[cfg(target_arch = "x86_64")]
    {
        extern "C" {
            fn objc_msgSend_stret();
        }
        let call: unsafe extern "C" fn(*mut Rect, Id, Sel, Range, *mut Range) =
            std::mem::transmute(objc_msgSend_stret as *const ());
        let mut result = Rect::default();
        call(&mut result, view, selector, requested, actual);
        result
    }
}

unsafe fn key_down(view: Id, flags: usize, code: u16, text: &str) {
    #[repr(C)]
    struct Point(f64, f64);
    let send: unsafe extern "C" fn(
        Id,
        Sel,
        usize,
        Point,
        usize,
        f64,
        isize,
        Id,
        Id,
        Id,
        Bool,
        u16,
    ) -> Id = std::mem::transmute(objc_msgSend as *const ());
    let value = string(text);
    let event = send(
        objc_getClass(c"NSEvent".as_ptr()),
        sel_registerName(c"keyEventWithType:location:modifierFlags:timestamp:windowNumber:context:characters:charactersIgnoringModifiers:isARepeat:keyCode:".as_ptr()),
        10, Point(0.0, 0.0), flags, 0.0, 0, ptr::null_mut(),
        value, value, false as Bool, code,
    );
    assert!(!event.is_null());
    send1::<_, ()>(view, c"keyDown:", event);
}

extern "C" fn reject_responder(_: Id, _: Sel, _: Id) -> Bool {
    false as Bool
}

pub(super) fn run() {
    // All Objective-C objects and sends below stay on the process main thread.
    unsafe { check_native_text() };
    println!(
        "appkit_input_probe: native IME focus, Unicode, candidate geometry and retry checks passed"
    );
}

unsafe fn check_native_text() {
    let _pool = Pool::new();
    let window = AppKitWindow::new("Owned text fixture", [120.0; 2], [513.0, 317.0]);
    let other = AppKitWindow::new("Foreign text fixture", [60.0; 2], [317.0, 200.0]);
    let _numbers = events::assign_numbers_if_unavailable(&window, &other);
    let raw = window.as_raw().as_ptr();
    let mut bridge = AppKitInputRouter::new(&window);
    let a = NodeId::from_raw(1, 0);
    let b = NodeId::from_raw(2, 0);

    // A native first-responder failure must clean up the child view and
    // context so a retry can acquire a fresh generation.
    {
        let encoding = if cfg!(target_arch = "aarch64") {
            c"B@:@"
        } else {
            c"c@:@"
        };
        let _reject = ScopedSubclass::new(
            raw,
            c"MikuiRejectTextResponder",
            &[(
                c"makeFirstResponder:",
                reject_responder as *const c_void,
                encoding,
            )],
        );
        assert_eq!(
            bridge.focus_text_input(a, "a😀中", 1..5, CARET),
            Err(AppKitTextInputError::ResponderUnavailable)
        );
        assert!(bridge.text_input().is_none());
    }

    let initial = bridge.focus_text_input(a, "a😀中", 1..5, CARET).unwrap();
    let a_view: Id = send0(raw, c"firstResponder");
    send0::<Id>(a_view, c"retain");
    assert_eq!(send0::<Range>(a_view, c"selectedRange"), Range(1, 2));
    assert!(!send0::<Id>(a_view, c"inputContext").is_null());
    key_down(a_view, 1 << 20, 6, "z");
    assert!(bridge.pending_text_edit().is_none());

    mark(a_view, "拼😀", Range(2, 0), NONE); // split surrogate
    assert!(bridge.pending_text_edit().is_none());
    assert_eq!(bridge.text_input().unwrap().version(), initial);
    mark(a_view, "拼😀", Range(1, 2), NONE);
    let preview = bridge.pending_text_edit().unwrap();
    assert_eq!(preview.node, a);
    assert_eq!(preview.edit.kind, AppKitTextEditKind::Marked);
    assert_eq!(preview.edit.state.text, "a拼😀中");
    assert_eq!(preview.edit.state.selection, 4..8);
    assert_eq!(preview.edit.state.marked, Some(1..8));
    assert_eq!(send0::<Range>(a_view, c"markedRange"), Range(1, 3));
    assert_eq!(send0::<Range>(a_view, c"selectedRange"), Range(2, 2));

    let mut actual = NONE;
    let substring: unsafe extern "C" fn(Id, Sel, Range, *mut Range) -> Id =
        std::mem::transmute(objc_msgSend as *const ());
    let selector = sel_registerName(c"attributedSubstringForProposedRange:actualRange:".as_ptr());
    let attributed = substring(a_view, selector, Range(1, 3), &mut actual);
    assert_eq!(actual, Range(1, 3));
    let native: Id = send0(attributed, c"string");
    let utf8 = send0(native, c"UTF8String");
    assert_eq!(std::ffi::CStr::from_ptr(utf8).to_str().unwrap(), "拼😀");
    assert!(substring(a_view, selector, Range(3, 0), &mut actual).is_null());
    assert_eq!(actual, NONE);

    let first = candidate(a_view, Range(1, 3), &mut actual);
    assert_eq!(actual, Range(2, 0));
    assert_eq!([first.width, first.height], CARET.size);
    let shifted = AppKitTextCaret {
        position: [41.0, 57.0],
        ..CARET
    };
    bridge.text_input().unwrap().set_caret(shifted).unwrap();
    let second = candidate(a_view, Range(1, 3), &mut actual);
    assert_eq!([second.x - first.x, second.y - first.y], [10.0, -10.0]);
    assert_eq!(candidate(a_view, Range(3, 0), &mut actual), Rect::default());
    assert_eq!(actual, NONE);

    // The host can retry delivery, and stale acknowledgements cannot
    // erase the head. Host updates wait for delivery and composition.
    assert!(!bridge.acknowledge_text_edit(initial));
    assert_eq!(bridge.pending_text_edit(), Some(preview.clone()));
    let version = preview.edit.version;
    assert_eq!(
        bridge.text_input().unwrap().update(version, "new", 0..0),
        Err(AppKitTextInputError::PendingEdits)
    );
    assert!(bridge.acknowledge_text_edit(version));
    assert_eq!(
        bridge.text_input().unwrap().update(version, "new", 0..0),
        Err(AppKitTextInputError::Composing)
    );

    let escape = events::key(&bridge, 53, 10, false, 0, events::number(&window)).unwrap();
    assert_eq!(
        bridge.route(&escape, &[], 1.0).unwrap().routed,
        mikui_core::input::Routed::Consumed
    );
    send1::<_, ()>(
        a_view,
        c"doCommandBySelector:",
        sel_registerName(c"cancelOperation:".as_ptr()),
    );
    let cancel = bridge.pending_text_edit().unwrap();
    assert_eq!(cancel.edit.kind, AppKitTextEditKind::Cancelled);
    assert_eq!(cancel.edit.state.text, "a😀中");
    assert_eq!(cancel.edit.state.selection, 1..5);
    assert!(bridge.acknowledge_text_edit(cancel.edit.version));

    mark(a_view, "旧", Range(1, 0), NONE);
    let old = bridge.pending_text_edit().unwrap();
    let b_version = bridge.focus_text_input(b, "B", 1..1, CARET).unwrap();
    let b_view: Id = send0(raw, c"firstResponder");
    send0::<Id>(b_view, c"retain");
    assert_ne!(b_view, a_view);
    assert_ne!(b_version.generation, initial.generation);
    insert(a_view, string("stale"), NONE);
    assert_eq!(send0::<Range>(a_view, c"selectedRange"), NONE);
    assert!(!bridge.acknowledge_text_edit(old.edit.version));
    assert!(bridge.pending_text_edit().is_none());

    // A caret/content update within B must allow a fresh commit-only edit.
    let text = bridge.text_input().unwrap();
    let updated = text.update(b_version, "B中", 4..4).unwrap();
    assert_eq!(updated.generation, b_version.generation);
    assert_eq!(
        text.update(b_version, "", 0..0),
        Err(AppKitTextInputError::StaleVersion)
    );
    let attributed: Id = send1(
        send0::<Id>(objc_getClass(c"NSAttributedString".as_ptr()), c"alloc"),
        c"initWithString:",
        string("😀"),
    );
    insert(b_view, attributed, NONE);
    send0::<()>(attributed, c"release");
    let commit = bridge.pending_text_edit().unwrap();
    assert_eq!(commit.node, b);
    assert_eq!(commit.edit.kind, AppKitTextEditKind::Committed);
    assert_eq!(commit.edit.state.text, "B中😀");
    assert!(bridge.acknowledge_text_edit(commit.edit.version));

    mark(b_view, "日", Range(1, 0), NONE);
    let preedit = bridge.pending_text_edit().unwrap();
    send0::<()>(b_view, c"unmarkText");
    send0::<()>(b_view, c"unmarkText");
    assert!(bridge.acknowledge_text_edit(preedit.edit.version));
    let committed = bridge.pending_text_edit().unwrap();
    assert_eq!(committed.edit.kind, AppKitTextEditKind::Committed);
    assert_eq!(committed.edit.state.text, "B中😀日");
    assert!(committed.edit.state.marked.is_none());
    assert!(bridge.acknowledge_text_edit(committed.edit.version));
    assert!(bridge.pending_text_edit().is_none());

    // Even B → none → B through the shared router revokes the old receiver.
    bridge.router_mut().blur_text();
    bridge.router_mut().focus_text(b);
    insert(b_view, string("late"), NONE);
    assert_eq!(send0::<Range>(b_view, c"selectedRange"), NONE);
    assert!(bridge.pending_text_edit().is_none());
    bridge.focus_text_input(a, "", 0..0, CARET).unwrap();
    let next: Id = send0(raw, c"firstResponder");
    key_down(next, 0, 0, "a");
    let typed = bridge.pending_text_edit().unwrap();
    assert_eq!(typed.node, a);
    assert_eq!(typed.edit.state.text, "a");

    // AppKit's key-window loss also fences callbacks before the host's
    // separate pointer/key focus notification is delivered.
    let center: Id = send0(
        objc_getClass(c"NSNotificationCenter".as_ptr()),
        c"defaultCenter",
    );
    let post: unsafe extern "C" fn(Id, Sel, Id, Id) =
        std::mem::transmute(objc_msgSend as *const ());
    post(
        center,
        sel_registerName(c"postNotificationName:object:".as_ptr()),
        string("NSWindowDidResignKeyNotification"),
        raw,
    );
    insert(next, string("late"), NONE);
    assert_eq!(send0::<Range>(next, c"selectedRange"), NONE);
    assert!(!bridge.acknowledge_text_edit(typed.edit.version));
    bridge.focus_lost();
    assert_eq!(
        bridge.focus_text_input(a, "", 0..0, CARET),
        Err(AppKitTextInputError::Inactive)
    );
    bridge.focus_gained();
    let again = bridge.focus_text_input(a, "", 0..0, CARET).unwrap();
    assert_ne!(again.generation, typed.edit.version.generation);

    window.close();
    assert!(bridge.text_input().is_none());
    assert_eq!(
        bridge.focus_text_input(a, "", 0..0, CARET),
        Err(AppKitTextInputError::Inactive)
    );
    send0::<()>(a_view, c"release");
    send0::<()>(b_view, c"release");
}
