use super::events::{self, objc_getClass, objc_msgSend, sel_registerName, send0, send1};
use super::events::{Bool, Id, Pool, ScopedSubclass, Sel};
use mikui_core::headless::{DialogCloseReason, DialogOpenReason};
use mikui_core::input::Routed;
use mikui_graphics::input_router::appkit::AppKitInputRouter;
use mikui_graphics::types::{Point, Rect as PanelRect, Size};
use mikui_native::appkit::{
    AppKitTextCaret, AppKitTextEditKind, AppKitTextInputError, AppKitWindow,
};
use mikui_runtime::NodeId;
use std::cell::{Cell, RefCell};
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

unsafe fn check_substring(view: Id, proposed: Range, expected: Option<(&str, Range)>) {
    let substring: unsafe extern "C" fn(Id, Sel, Range, *mut Range) -> Id =
        std::mem::transmute(objc_msgSend as *const ());
    let selector = sel_registerName(c"attributedSubstringForProposedRange:actualRange:".as_ptr());
    let mut actual = Range::default();
    let attributed = substring(view, selector, proposed, &mut actual);
    if let Some((text, range)) = expected {
        assert_eq!(actual, range, "proposed {proposed:?}");
        assert!(!attributed.is_null());
        let native: Id = send0(attributed, c"string");
        let utf8 = send0(native, c"UTF8String");
        assert_eq!(std::ffi::CStr::from_ptr(utf8).to_str().unwrap(), text);
    } else {
        assert!(attributed.is_null());
        assert_eq!(actual, NONE);
    }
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

unsafe fn key_event(
    kind: usize,
    repeat: bool,
    flags: usize,
    code: u16,
    number: isize,
    text: &str,
) -> Id {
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
        kind, Point(0.0, 0.0), flags, 0.0, number, ptr::null_mut(),
        value, value, repeat as Bool, code,
    );
    assert!(!event.is_null());
    event
}

extern "C" fn reject_responder(_: Id, _: Sel, _: Id) -> Bool {
    false as Bool
}

thread_local! {
    static HOST_KEYS: RefCell<Vec<(Sel, Id)>> = const { RefCell::new(Vec::new()) };
    static RETAINED_EDITOR: Cell<Id> = const { Cell::new(ptr::null_mut()) };
    static DEALLOC_SELECTION: Cell<Option<Range>> = const { Cell::new(None) };
}

// The last reference to this responder is a held Command press. Its release
// must not expose the outgoing editor, even during synchronous native reentry.
unsafe extern "C" fn reenter_on_dealloc(host: Id, selector: Sel) {
    let view = RETAINED_EDITOR.get();
    if !view.is_null() {
        insert(view, string("late"), NONE);
        DEALLOC_SELECTION.set(Some(send0(view, c"selectedRange")));
    }

    #[repr(C)]
    struct Super(Id, Id);
    extern "C" {
        fn objc_msgSendSuper();
    }
    let send: unsafe extern "C" fn(*mut Super, Sel) =
        std::mem::transmute(objc_msgSendSuper as *const ());
    send(
        &mut Super(host, objc_getClass(c"NSResponder".as_ptr())),
        selector,
    );
}

extern "C" fn accepts_responder(_: Id, _: Sel) -> Bool {
    true as Bool
}

extern "C" fn record_host_key(_: Id, selector: Sel, event: Id) {
    HOST_KEYS.with_borrow_mut(|keys| keys.push((selector, event)));
}

unsafe fn resign_key(raw: Id) {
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
}

unsafe fn check_host_key_delivery<'a>(
    window: &'a AppKitWindow,
    bridge: &mut AppKitInputRouter<'a>,
) {
    let raw = window.as_raw().as_ptr();
    let parent = window.content_view().as_raw().as_ptr();
    let host: Id = send0(objc_getClass(c"NSView".as_ptr()), c"new");
    send1::<_, ()>(parent, c"addSubview:", host);
    let boolean = if cfg!(target_arch = "aarch64") {
        c"B@:"
    } else {
        c"c@:"
    };
    let host_class = ScopedSubclass::new(
        host,
        c"MikuiProbeHostKeyView",
        &[
            (
                c"acceptsFirstResponder",
                accepts_responder as *const c_void,
                boolean,
            ),
            (c"keyDown:", record_host_key as *const c_void, c"v@:@"),
            (c"keyUp:", record_host_key as *const c_void, c"v@:@"),
        ],
    );
    assert!(send1::<_, Bool>(raw, c"makeFirstResponder:", host) != false as Bool);
    let node = NodeId::from_raw(1, 0);
    let version = bridge.focus_text_input(node, "Host", 4..4, CARET).unwrap();
    let view: Id = send0(raw, c"firstResponder");
    assert_ne!(view, host);
    let command = 1 << 20;
    let dispatch = |bridge: &mut AppKitInputRouter<'_>, kind, repeat, flags, expected| {
        let event = key_event(kind, repeat, flags, 6, events::number(window), "z");
        let snapshot = bridge.session().snapshot(event).unwrap();
        assert_eq!(bridge.route(&snapshot, &[], 1.0).unwrap().routed, expected);
        let selector = if kind == 10 { c"keyDown:" } else { c"keyUp:" };
        send1::<_, ()>(raw, c"sendEvent:", event);
        let host_event =
            (expected == Routed::Ignored).then(|| (sel_registerName(selector.as_ptr()), event));
        assert_eq!(
            HOST_KEYS.take(),
            host_event.as_slice(),
            "kind={kind} repeat={repeat} flags={flags}"
        );
    };
    // AppKit and the router must agree even when Command changes mid-press.
    dispatch(bridge, 10, false, command, Routed::Ignored);
    dispatch(bridge, 10, true, 0, Routed::Ignored);
    dispatch(bridge, 11, false, 0, Routed::Ignored);
    dispatch(bridge, 10, false, command, Routed::Ignored);
    dispatch(bridge, 11, false, command, Routed::Ignored);
    // A repeat with no remaining press must neither forward nor insert text.
    send1::<_, ()>(
        raw,
        c"sendEvent:",
        key_event(10, true, 0, 6, events::number(window), "z"),
    );
    assert!(HOST_KEYS.take().is_empty());
    assert_eq!(bridge.text_input().unwrap().version(), version);
    assert!(bridge.pending_text_edit().is_none());

    // A host in the responder chain must not see an unmatched key-up either.
    let next: Id = send0(view, c"nextResponder");
    send1::<_, ()>(view, c"setNextResponder:", host);
    dispatch(bridge, 10, false, 0, Routed::Consumed);
    dispatch(bridge, 10, true, command, Routed::Consumed);
    dispatch(bridge, 11, false, command, Routed::Consumed);
    assert_eq!(bridge.pending_text_edit().unwrap().edit.state.text, "Hostz");
    send1::<_, ()>(view, c"setNextResponder:", next);
    bridge.blur_text_input();
    assert_eq!(send0::<Id>(raw, c"firstResponder"), host);

    // A Command press in A stays with the host after B takes focus.
    let other = NodeId::from_raw(2, 0);
    let a = bridge.focus_text_input(node, "A", 1..1, CARET).unwrap();
    let a_view: Id = send0(raw, c"firstResponder");
    send0::<Id>(a_view, c"retain");
    dispatch(bridge, 10, false, command, Routed::Ignored);
    let b = bridge.focus_text_input(other, "B", 1..1, CARET).unwrap();
    let b_view: Id = send0(raw, c"firstResponder");
    assert_ne!(a.generation, b.generation);
    assert_ne!(a_view, b_view);
    assert_ne!(b_view, host);
    send0::<()>(a_view, c"release");
    dispatch(bridge, 10, true, 0, Routed::Ignored);
    dispatch(bridge, 11, false, 0, Routed::Ignored);
    assert_eq!(bridge.text_input().unwrap().version(), b);

    // In reverse, positively verify that B interpreted the press. Even
    // with Command down, neither A nor its next responder owns the tail.
    dispatch(bridge, 10, false, 0, Routed::Consumed);
    let edit = bridge.pending_text_edit().unwrap();
    assert_eq!(edit.node, other);
    assert_eq!(edit.edit.state.text, "Bz");
    assert!(bridge.acknowledge_text_edit(edit.edit.version));
    send0::<Id>(b_view, c"retain");
    let a = bridge.focus_text_input(node, "A", 1..1, CARET).unwrap();
    let view: Id = send0(raw, c"firstResponder");
    assert_ne!(a.generation, b.generation);
    assert_ne!(view, b_view);
    assert_ne!(view, host);
    send0::<()>(b_view, c"release");
    let next: Id = send0(view, c"nextResponder");
    send1::<_, ()>(view, c"setNextResponder:", host);
    dispatch(bridge, 10, true, command, Routed::Consumed);
    dispatch(bridge, 10, true, 0, Routed::Consumed);
    dispatch(bridge, 11, false, command, Routed::Consumed);
    assert_eq!(bridge.text_input().unwrap().version(), a);
    assert!(bridge.pending_text_edit().is_none());
    send1::<_, ()>(view, c"setNextResponder:", next);

    // With no editor the host is itself first responder. It must not
    // receive the tail of A's press, but can start a press that outlives blur.
    dispatch(bridge, 10, false, 0, Routed::Consumed);
    assert_eq!(bridge.pending_text_edit().unwrap().edit.state.text, "Az");
    bridge.blur_text_input();
    assert_eq!(send0::<Id>(raw, c"firstResponder"), host);
    dispatch(bridge, 10, true, command, Routed::Consumed);
    dispatch(bridge, 11, false, command, Routed::Consumed);
    dispatch(bridge, 10, false, 0, Routed::Ignored);
    let b = bridge.focus_text_input(other, "B", 1..1, CARET).unwrap();
    dispatch(bridge, 10, true, command, Routed::Ignored);
    dispatch(bridge, 11, false, command, Routed::Ignored);
    assert_eq!(bridge.text_input().unwrap().version(), b);
    bridge.blur_text_input();

    // A repeat during blur and a release after refocus still belong to
    // the original host, even if a different responder has taken its place.
    bridge.focus_text_input(node, "", 0..0, CARET).unwrap();
    dispatch(bridge, 10, false, command, Routed::Ignored);
    bridge.blur_text_input();
    assert!(send1::<_, Bool>(raw, c"makeFirstResponder:", raw) != false as Bool);
    dispatch(bridge, 10, true, 0, Routed::Ignored);
    bridge.focus_text_input(other, "", 0..0, CARET).unwrap();
    dispatch(bridge, 11, false, 0, Routed::Ignored);
    bridge.blur_text_input();
    assert!(send1::<_, Bool>(raw, c"makeFirstResponder:", host) != false as Bool);

    // A different attachment can have a host key held while this one
    // starts routing. Its teardown must retire only its own target.
    let mut previous = AppKitInputRouter::new(window);
    let down = key_event(10, false, 0, 7, events::number(window), "x");
    let snapshot = previous.session().snapshot(down).unwrap();
    assert_eq!(
        previous.route(&snapshot, &[], 1.0).unwrap().routed,
        Routed::Ignored
    );
    send1::<_, ()>(raw, c"sendEvent:", down);
    assert_eq!(
        HOST_KEYS.take(),
        [(sel_registerName(c"keyDown:".as_ptr()), down)]
    );
    let version = bridge.focus_text_input(node, "", 0..0, CARET).unwrap();
    dispatch(bridge, 10, false, command, Routed::Ignored);
    drop(previous);
    let up = key_event(11, false, 0, 7, events::number(window), "x");
    send1::<_, ()>(raw, c"sendEvent:", up);
    assert!(HOST_KEYS.take().is_empty());

    // An attachment that never handled the press cannot retire it either.
    drop(AppKitInputRouter::new(window));
    dispatch(bridge, 10, true, 0, Routed::Ignored);
    let mut unused = AppKitInputRouter::new(window);
    unused.focus_lost();
    dispatch(bridge, 11, false, 0, Routed::Ignored);
    assert_eq!(bridge.text_input().unwrap().version(), version);
    dispatch(bridge, 10, false, 0, Routed::Consumed);
    drop(AppKitInputRouter::new(window));
    dispatch(bridge, 10, true, 0, Routed::Consumed);
    dispatch(bridge, 11, false, command, Routed::Consumed);
    assert_eq!(bridge.text_input().unwrap().version().revision, 2);
    bridge.blur_text_input();

    let reentrant = events::register_subclass(
        objc_getClass(c"NSResponder".as_ptr()),
        c"MikuiProbeReentrantResponder",
        &[
            (
                c"acceptsFirstResponder",
                accepts_responder as *const c_void,
                boolean,
            ),
            (c"keyDown:", record_host_key as *const c_void, c"v@:@"),
            (c"dealloc", reenter_on_dealloc as *const c_void, c"v@:"),
        ],
    );

    // Each true input boundary independently forgets the host press.
    // Probe native resignation before the host reports focus loss.
    let mut check_reset = |reset: &dyn Fn(&mut AppKitInputRouter<'a>)| {
        bridge.focus_text_input(node, "", 0..0, CARET).unwrap();
        dispatch(bridge, 10, false, command, Routed::Ignored);
        reset(bridge);
        let fresh = bridge.focus_text_input(other, "", 0..0, CARET).unwrap();
        for (kind, repeat) in [(10, true), (11, false)] {
            let event = key_event(kind, repeat, 0, 6, events::number(window), "z");
            let snapshot = bridge.session().snapshot(event).unwrap();
            assert_eq!(
                bridge.route(&snapshot, &[], 1.0).unwrap().routed,
                Routed::Ignored
            );
            send1::<_, ()>(raw, c"sendEvent:", event);
            assert!(HOST_KEYS.take().is_empty());
            assert_eq!(bridge.text_input().unwrap().version(), fresh);
        }
        bridge.blur_text_input();

        // A reset may restore the host without installing another text view.
        // Cover both ways the old editor's press can end.
        for release in [true, false] {
            bridge.focus_text_input(node, "", 0..0, CARET).unwrap();
            dispatch(bridge, 10, false, 0, Routed::Consumed);
            assert_eq!(bridge.pending_text_edit().unwrap().edit.state.text, "z");
            reset(bridge);
            assert_eq!(send0::<Id>(raw, c"firstResponder"), host);
            dispatch(bridge, 10, true, command, Routed::Consumed);
            dispatch(bridge, 10, true, 0, Routed::Consumed);
            if release {
                dispatch(bridge, 11, false, command, Routed::Consumed);
                // After release, unrelated orphan events follow AppKit as usual.
                dispatch(bridge, 10, true, 0, Routed::Ignored);
            }
            dispatch(bridge, 10, false, 0, Routed::Ignored);
            dispatch(bridge, 10, true, 0, Routed::Ignored);
            dispatch(bridge, 11, false, 0, Routed::Ignored);
        }

        // Drop the previous Command target's last external reference, then
        // install another editor whose lease does not retain that target.
        let pool = Pool::new();
        let target: Id = send0(reentrant, c"new");
        assert!(send1::<_, Bool>(raw, c"makeFirstResponder:", target) != false as Bool);
        bridge.focus_text_input(node, "", 0..0, CARET).unwrap();
        dispatch(bridge, 10, false, command, Routed::Ignored);
        bridge.blur_text_input();
        assert!(send1::<_, Bool>(raw, c"makeFirstResponder:", host) != false as Bool);
        send0::<()>(target, c"release");
        drop(pool);
        bridge.focus_text_input(other, "B", 1..1, CARET).unwrap();
        let view: Id = send0(raw, c"firstResponder");
        RETAINED_EDITOR.set(send0(view, c"retain"));
        assert_eq!(send0::<Range>(view, c"selectedRange"), Range(1, 0));
        reset(bridge);
        send0::<()>(RETAINED_EDITOR.take(), c"release");
        assert_eq!(DEALLOC_SELECTION.take(), Some(NONE));
    };
    check_reset(&|bridge| {
        resign_key(raw);
        bridge.blur_text_input();
    });
    check_reset(&|bridge| {
        bridge.focus_lost();
        bridge.focus_gained();
    });
    check_reset(&|bridge| *bridge = AppKitInputRouter::new(window));

    // AppKit can assign focus elsewhere before the lease is dropped.
    bridge.focus_text_input(node, "", 0..0, CARET).unwrap();
    assert!(send1::<_, Bool>(raw, c"makeFirstResponder:", raw) != false as Bool);
    bridge.blur_text_input();
    assert_eq!(send0::<Id>(raw, c"firstResponder"), raw);

    drop(host_class);
    send0::<()>(host, c"removeFromSuperview");
    send0::<()>(host, c"release");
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

    check_host_key_delivery(&window, &mut bridge);
    let dialog = NodeId::from_raw(3, 0);
    bridge
        .router_mut()
        .open_dialog(
            dialog,
            DialogOpenReason::Programmatic { return_focus: None },
            PanelRect::new(Point::new(0.0, 0.0), Size::new(200.0, 100.0)),
            vec![a],
            &[],
        )
        .unwrap();
    let initial = bridge.focus_text_input(a, "a😀中", 1..5, CARET).unwrap();
    let a_view: Id = send0(raw, c"firstResponder");
    send0::<Id>(a_view, c"retain");
    assert_eq!(send0::<Range>(a_view, c"selectedRange"), Range(1, 2));
    assert!(!send0::<Id>(a_view, c"inputContext").is_null());

    // Only complete scalars inside the proposed UTF-16 range are returned.
    check_substring(a_view, Range(2, 20), Some(("中", Range(3, 1))));
    check_substring(a_view, Range(0, 2), Some(("a", Range(0, 1))));
    check_substring(a_view, Range(1, 1), None);
    check_substring(a_view, Range(2, 1), None);
    check_substring(a_view, Range(2, 0), None);
    check_substring(a_view, Range(4, 0), Some(("", Range(4, 0))));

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

    check_substring(a_view, Range(1, 3), Some(("拼😀", Range(1, 3))));
    check_substring(a_view, Range(2, 20), Some(("😀中", Range(2, 3))));
    check_substring(a_view, Range(6, 3), None);
    check_substring(a_view, Range(3, 0), None);

    let mut actual = NONE;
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

    let number = events::number(&window);
    let escape_event = key_event(10, false, 0, 53, number, "\u{1b}");
    let escape = bridge.session().snapshot(escape_event).unwrap();
    assert_eq!(
        bridge.route(&escape, &[], 1.0).unwrap().routed,
        Routed::Consumed
    );
    assert_eq!(bridge.router().top_modal(), Some(dialog));
    assert!(bridge.router_mut().take_dialog_dismissed().is_none());
    send1::<_, ()>(a_view, c"keyDown:", escape_event);
    let cancel = bridge.pending_text_edit().unwrap();
    assert_eq!(cancel.edit.kind, AppKitTextEditKind::Cancelled);
    assert_eq!(cancel.edit.state.text, "a😀中");
    assert_eq!(cancel.edit.state.selection, 1..5);
    assert!(bridge.acknowledge_text_edit(cancel.edit.version));
    let repeat = events::key(&bridge, 53, 10, true, 0, number).unwrap();
    assert_eq!(
        bridge.route(&repeat, &[], 1.0).unwrap().routed,
        Routed::Consumed
    );
    let release = events::key(&bridge, 53, 11, false, 0, number).unwrap();
    assert_eq!(
        bridge.route(&release, &[], 1.0).unwrap().routed,
        Routed::Consumed
    );
    assert_eq!(bridge.router().top_modal(), Some(dialog));
    assert_eq!(
        bridge.route(&escape, &[], 1.0).unwrap().routed,
        Routed::Consumed
    );
    let (closed_node, closed) = bridge.router_mut().take_dialog_dismissed().unwrap();
    assert_eq!(closed_node, dialog);
    assert_eq!(closed.reason, DialogCloseReason::Escape);

    bridge.blur_text_input();
    send0::<()>(a_view, c"release");
    let initial = bridge.focus_text_input(a, "a😀中", 1..5, CARET).unwrap();
    let a_view: Id = send0(raw, c"firstResponder");
    send0::<Id>(a_view, c"retain");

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
    send1::<_, ()>(next, c"keyDown:", key_event(10, false, 0, 0, number, "a"));
    let typed = bridge.pending_text_edit().unwrap();
    assert_eq!(typed.node, a);
    assert_eq!(typed.edit.state.text, "a");

    // AppKit's key-window loss also fences callbacks before the host's
    // separate pointer/key focus notification is delivered.
    resign_key(raw);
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
