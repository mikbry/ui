//! One immutable native receiver/context per session. Old receivers are never
//! relabelled with current focus. This is a private executable proof only.
use super::*;
use crate::text::{self, Editor, NsRange, Reject, Session, Stamp};
use std::cell::{Cell, RefCell};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::OnceLock;

#[link(name = "objc")]
extern "C" {
    fn objc_allocateClassPair(parent: Id, name: *const c_char, extra: usize) -> Id;
    fn objc_registerClassPair(class: Id);
    fn objc_getProtocol(name: *const c_char) -> Id;
    fn class_addProtocol(class: Id, protocol: Id) -> Bool;
    fn class_addIvar(
        class: Id,
        name: *const c_char,
        size: usize,
        align: u8,
        types: *const c_char,
    ) -> Bool;
    fn class_addMethod(
        class: Id,
        selector: Sel,
        implementation: *const c_void,
        types: *const c_char,
    ) -> Bool;
    fn object_getInstanceVariable(object: Id, name: *const c_char, value: *mut Id) -> Id;
    fn object_setInstanceVariable(object: Id, name: *const c_char, value: Id) -> Id;
}

#[derive(Default)]
pub(super) struct Evidence {
    calls: Cell<usize>,
    drops: Cell<usize>,
    pub(super) failed: Cell<bool>,
    commands: Cell<usize>,
}
struct Receiver {
    editor: Rc<RefCell<Editor>>,
    session: Session,
    context: Cell<Id>, // borrowed from ReceiverLease, cleared before context release
    caret: Cell<Rect>, // view points; the fixture supplies this layout observation
    evidence: Rc<Evidence>,
}
impl Drop for Receiver {
    fn drop(&mut self) {
        self.evidence
            .drops
            .set(self.evidence.drops.get().saturating_add(1));
    }
}
impl Receiver {
    fn apply(&self, edit: impl FnOnce(&mut Editor, Session) -> Result<(), Reject>) {
        let mut editor = self.editor.borrow_mut();
        if let Err(error) = edit(&mut editor, self.session) {
            editor.reject(error);
        }
    }
    fn active(&self) -> bool {
        self.editor.borrow().check(self.session).is_ok()
    }
}

// Every installed callback enters this panic boundary, including queries and
// responder methods. No RefCell borrow survives a message into AppKit.
unsafe fn callback<R>(view: Id, fallback: R, f: impl FnOnce(&Receiver) -> R) -> R {
    let mut data = ptr::null_mut();
    object_getInstanceVariable(view, c"_mikuiTextReceiver".as_ptr(), &mut data);
    let Some(receiver) = data.cast::<Receiver>().as_ref() else {
        return fallback;
    };
    receiver
        .evidence
        .calls
        .set(receiver.evidence.calls.get().saturating_add(1));
    match catch_unwind(AssertUnwindSafe(|| f(receiver))) {
        Ok(result) => result,
        Err(_) => {
            receiver.evidence.failed.set(true);
            fallback
        }
    }
}

unsafe fn read_string(mut string: Id) -> Result<String, Reject> {
    if string.is_null() {
        return Err(Reject::InvalidText);
    }
    if send1::<_, Bool>(string, c"isKindOfClass:", class(c"NSAttributedString")) != boolean(false) {
        string = send0(string, c"string");
    }
    if string.is_null()
        || send1::<_, Bool>(string, c"isKindOfClass:", class(c"NSString")) == boolean(false)
    {
        return Err(Reject::InvalidText);
    }
    let length: usize = send0(string, c"length");
    if length > text::LIMIT {
        return Err(Reject::TooLarge);
    }
    let mut units = vec![0_u16; length];
    let get: unsafe extern "C" fn(Id, Sel, *mut u16, NsRange) =
        std::mem::transmute(objc_msgSend as *const ());
    get(
        string,
        sel_registerName(c"getCharacters:range:".as_ptr()),
        units.as_mut_ptr(),
        NsRange::new(0, length),
    );
    let result = String::from_utf16(&units).map_err(|_| Reject::InvalidText)?;
    if result.len() > text::LIMIT {
        return Err(Reject::TooLarge);
    }
    Ok(result)
}
pub(super) unsafe fn string(text: &str) -> Id {
    let units: Vec<u16> = text.encode_utf16().collect();
    let make: unsafe extern "C" fn(Id, Sel, *const u16, usize) -> Id =
        std::mem::transmute(objc_msgSend as *const ());
    let result = make(
        class(c"NSString"),
        sel_registerName(c"stringWithCharacters:length:".as_ptr()),
        units.as_ptr(),
        units.len(),
    );
    assert!(!result.is_null());
    result
}
unsafe extern "C" fn insert(view: Id, _: Sel, value: Id, range: NsRange) {
    callback(view, (), |r| {
        // Check the immutable receiver token before decoding an external value.
        if !r.active() {
            r.apply(|e, s| e.check(s));
            return;
        }
        match read_string(value) {
            Ok(value) => r.apply(|e, s| e.replace(e.stamp(s)?, &value, None, range)),
            Err(error) => r.editor.borrow_mut().reject(error),
        }
    });
}
unsafe extern "C" fn mark(view: Id, _: Sel, value: Id, selected: NsRange, range: NsRange) {
    callback(view, (), |r| {
        if !r.active() {
            r.apply(|e, s| e.check(s));
            return;
        }
        match read_string(value) {
            Ok(value) => r.apply(|e, s| e.replace(e.stamp(s)?, &value, Some(selected), range)),
            Err(error) => r.editor.borrow_mut().reject(error),
        }
    });
}
unsafe extern "C" fn unmark(view: Id, _: Sel) {
    callback(view, (), |r| r.apply(|e, s| e.unmark(s)));
}
unsafe extern "C" fn selected(view: Id, _: Sel) -> NsRange {
    callback(view, NsRange::NONE, |r| {
        if r.active() {
            r.editor.borrow().selected()
        } else {
            NsRange::NONE
        }
    })
}
unsafe extern "C" fn marked(view: Id, _: Sel) -> NsRange {
    callback(view, NsRange::NONE, |r| {
        if r.active() {
            r.editor.borrow().marked()
        } else {
            NsRange::NONE
        }
    })
}
unsafe extern "C" fn has_mark(view: Id, _: Sel) -> Bool {
    callback(view, boolean(false), |r| {
        boolean(r.active() && r.editor.borrow().marked() != NsRange::NONE)
    })
}
unsafe extern "C" fn attributes(view: Id, _: Sel) -> Id {
    callback(view, ptr::null_mut(), |_| {
        send0(class(c"NSArray"), c"array")
    })
}
unsafe extern "C" fn substring(view: Id, _: Sel, proposed: NsRange, actual: *mut NsRange) -> Id {
    if !actual.is_null() {
        *actual = NsRange::NONE;
    }
    callback(view, ptr::null_mut(), |r| {
        if !r.active() {
            return ptr::null_mut();
        }
        let value = {
            let e = r.editor.borrow();
            let Ok(range) = text::bytes(&e.snapshot.text, proposed) else {
                return ptr::null_mut();
            };
            e.snapshot.text[range].to_owned()
        };
        let allocated: Id = send0(class(c"NSAttributedString"), c"alloc");
        let result: Id = send1(allocated, c"initWithString:", string(&value));
        if result.is_null() {
            return result;
        }
        if !actual.is_null() {
            *actual = proposed;
        }
        send0(result, c"autorelease")
    })
}

// Large struct sends use the Intel stret entry. Rust extern callbacks returning
// Rect already use the target C ABI (including its implicit Intel result ptr).
unsafe fn convert(view: Id, selector: &CStr, value: Rect, other: Id) -> Rect {
    #[cfg(target_arch = "aarch64")]
    {
        let call: unsafe extern "C" fn(Id, Sel, Rect, Id) -> Rect =
            std::mem::transmute(objc_msgSend as *const ());
        call(view, sel_registerName(selector.as_ptr()), value, other)
    }
    #[cfg(target_arch = "x86_64")]
    {
        let mut result = Rect::default();
        let call: unsafe extern "C" fn(*mut Rect, Id, Sel, Rect, Id) =
            std::mem::transmute(objc_msgSend_stret as *const ());
        call(
            &mut result,
            view,
            sel_registerName(selector.as_ptr()),
            value,
            other,
        );
        result
    }
}
unsafe fn screen_rect(window: Id, selector: &CStr, value: Rect) -> Rect {
    #[cfg(target_arch = "aarch64")]
    {
        send1(window, selector, value)
    }
    #[cfg(target_arch = "x86_64")]
    {
        let mut result = Rect::default();
        let call: unsafe extern "C" fn(*mut Rect, Id, Sel, Rect) =
            std::mem::transmute(objc_msgSend_stret as *const ());
        call(
            &mut result,
            window,
            sel_registerName(selector.as_ptr()),
            value,
        );
        result
    }
}
unsafe extern "C" fn first_rect(view: Id, _: Sel, proposed: NsRange, actual: *mut NsRange) -> Rect {
    if !actual.is_null() {
        *actual = NsRange::NONE;
    }
    callback(view, Rect::default(), |r| {
        if !r.active() {
            return Rect::default();
        }
        let caret_range = {
            let e = r.editor.borrow();
            // Only a single fixture caret is laid out. Do not invent glyph boxes.
            if text::bytes(&e.snapshot.text, proposed).is_err() {
                return Rect::default();
            }
            let caret = e.selected().location;
            if proposed.location != caret {
                return Rect::default();
            }
            NsRange::new(caret, 0)
        };
        let window: Id = send0(view, c"window");
        if window.is_null() {
            return Rect::default();
        }
        let in_window = convert(view, c"convertRect:toView:", r.caret.get(), ptr::null_mut());
        let result = screen_rect(window, c"convertRectToScreen:", in_window);
        if !actual.is_null() {
            *actual = caret_range;
        }
        result
    })
}
unsafe extern "C" fn index(view: Id, _: Sel, point: Point) -> usize {
    callback(view, text::NOT_FOUND, |r| {
        if !r.active() || !point.x.is_finite() || !point.y.is_finite() {
            return text::NOT_FOUND;
        }
        let window: Id = send0(view, c"window");
        if window.is_null() {
            return text::NOT_FOUND;
        }
        let in_window = screen_rect(
            window,
            c"convertRectFromScreen:",
            Rect {
                origin: point,
                size: Size::default(),
            },
        );
        let local = convert(view, c"convertRect:fromView:", in_window, ptr::null_mut()).origin;
        let caret = r.caret.get();
        // This fixture only knows its caret. Unsupported point queries fail explicitly.
        if local.x >= caret.origin.x
            && local.x <= caret.origin.x + caret.size.width
            && local.y >= caret.origin.y
            && local.y <= caret.origin.y + caret.size.height
        {
            r.editor.borrow().selected().location
        } else {
            text::NOT_FOUND
        }
    })
}
unsafe extern "C" fn accepts(view: Id, _: Sel) -> Bool {
    callback(view, boolean(false), |r| boolean(r.active()))
}
unsafe extern "C" fn flipped(view: Id, _: Sel) -> Bool {
    callback(view, boolean(false), |_| boolean(true))
}
unsafe extern "C" fn context(view: Id, _: Sel) -> Id {
    callback(view, ptr::null_mut(), |r| {
        if r.active() {
            r.context.get()
        } else {
            ptr::null_mut()
        }
    })
}
unsafe extern "C" fn resign(view: Id, _: Sel) -> Bool {
    callback(view, boolean(true), |r| {
        if r.active() {
            r.apply(|e, s| e.finish(s, false));
        }
        let context = r.context.get();
        if !context.is_null() {
            send0::<()>(context, c"discardMarkedText");
            send0::<()>(context, c"deactivate");
        }
        boolean(true)
    })
}
unsafe extern "C" fn command(view: Id, _: Sel, selector: Sel) {
    callback(view, (), |r| {
        if !r.active() {
            r.apply(|e, s| e.check(s));
            return;
        }
        r.evidence
            .commands
            .set(r.evidence.commands.get().saturating_add(1));
        if selector == sel_registerName(c"cancelOperation:".as_ptr()) {
            r.apply(|e, s| e.finish(s, false));
            let context = r.context.get();
            if !context.is_null() {
                send0::<()>(context, c"discardMarkedText");
            }
        }
        // Other edit/navigation commands are deliberately outside this proof.
    });
}
unsafe extern "C" fn key_down(view: Id, _: Sel, event: Id) {
    callback(view, (), |r| {
        if !r.active() {
            return;
        }
        let modifiers: usize = send0(event, c"modifierFlags");
        if modifiers & (1 << 20) != 0 {
            return;
        } // Command shortcuts never insert raw text.
        let events: Id = send1(class(c"NSArray"), c"arrayWithObject:", event);
        send1::<_, ()>(view, c"interpretKeyEvents:", events);
    });
}

unsafe fn receiver_class() -> Id {
    static CLASS: OnceLock<usize> = OnceLock::new();
    *CLASS.get_or_init(|| {
        let cls = objc_allocateClassPair(class(c"NSView"), c"Mikui676TextInputProbeV1".as_ptr(), 0);
        assert!(!cls.is_null());
        assert!(
            class_addIvar(
                cls,
                c"_mikuiTextReceiver".as_ptr(),
                std::mem::size_of::<Id>(),
                std::mem::align_of::<Id>().trailing_zeros() as u8,
                c"^v".as_ptr()
            ) != boolean(false)
        );
        let protocol = objc_getProtocol(c"NSTextInputClient".as_ptr());
        assert!(!protocol.is_null());
        assert!(class_addProtocol(cls, protocol) != boolean(false));
        // These exact encodings are checked by tools/audit_text_input.py against
        // the installed SDK on both targets. Offsets in encodings are optional.
        let b = if cfg!(target_arch = "aarch64") {
            c"B@:"
        } else {
            c"c@:"
        };
        for (selector, implementation, encoding) in [
            (
                c"insertText:replacementRange:",
                insert as *const (),
                c"v@:@{_NSRange=QQ}",
            ),
            (
                c"setMarkedText:selectedRange:replacementRange:",
                mark as *const (),
                c"v@:@{_NSRange=QQ}{_NSRange=QQ}",
            ),
            (c"unmarkText", unmark as *const (), c"v@:"),
            (c"selectedRange", selected as *const (), c"{_NSRange=QQ}@:"),
            (c"markedRange", marked as *const (), c"{_NSRange=QQ}@:"),
            (c"hasMarkedText", has_mark as *const (), b),
            (
                c"attributedSubstringForProposedRange:actualRange:",
                substring as *const (),
                c"@@:{_NSRange=QQ}^{_NSRange=QQ}",
            ),
            (
                c"validAttributesForMarkedText",
                attributes as *const (),
                c"@@:",
            ),
            (
                c"firstRectForCharacterRange:actualRange:",
                first_rect as *const (),
                c"{CGRect={CGPoint=dd}{CGSize=dd}}@:{_NSRange=QQ}^{_NSRange=QQ}",
            ),
            (
                c"characterIndexForPoint:",
                index as *const (),
                c"Q@:{CGPoint=dd}",
            ),
            (c"doCommandBySelector:", command as *const (), c"v@::"),
            (c"acceptsFirstResponder", accepts as *const (), b),
            (c"becomeFirstResponder", accepts as *const (), b),
            (c"resignFirstResponder", resign as *const (), b),
            (c"isFlipped", flipped as *const (), b),
            (c"inputContext", context as *const (), c"@@:"),
            (c"keyDown:", key_down as *const (), c"v@:@"),
        ] {
            assert!(
                class_addMethod(
                    cls,
                    sel_registerName(selector.as_ptr()),
                    implementation.cast(),
                    encoding.as_ptr()
                ) != boolean(false)
            );
        }
        objc_registerClassPair(cls);
        cls as usize
    }) as Id
}

pub(super) struct ReceiverLease<'host, 'main> {
    pub(super) view: Id,
    context: Id,
    receiver: Box<Receiver>,
    host: &'host Host<'main>,
}
impl<'host, 'main> ReceiverLease<'host, 'main> {
    fn new(
        host: &'host Host<'main>,
        editor: &Rc<RefCell<Editor>>,
        evidence: &Rc<Evidence>,
        session: Session,
    ) -> Self {
        // SAFETY: Host owns its content view for this complete lease.
        unsafe {
            Self::new_in(
                host,
                send0(host.window, c"contentView"),
                editor,
                evidence,
                session,
            )
        }
    }
    // SAFETY: parent must belong to host.window and outlive the returned lease.
    // The attachment wrapper borrows its host-owned target for that lifetime.
    pub(super) unsafe fn new_in(
        host: &'host Host<'main>,
        parent: Id,
        editor: &Rc<RefCell<Editor>>,
        evidence: &Rc<Evidence>,
        session: Session,
    ) -> Self {
        assert!(!parent.is_null());
        assert_eq!(send0::<Id>(parent, c"window"), host.window);
        let mut receiver = Box::new(Receiver {
            editor: editor.clone(),
            evidence: evidence.clone(),
            session,
            context: Cell::new(ptr::null_mut()),
            caret: Cell::new(Rect {
                origin: Point { x: 31.0, y: 47.0 },
                size: Size {
                    width: 2.0,
                    height: 19.0,
                },
            }),
        });
        unsafe {
            let view: Id = send1(
                send0::<Id>(receiver_class(), c"alloc"),
                c"initWithFrame:",
                rect(parent, c"bounds"),
            );
            assert!(!view.is_null());
            object_setInstanceVariable(
                view,
                c"_mikuiTextReceiver".as_ptr(),
                (&mut *receiver as *mut Receiver).cast(),
            );
            let context: Id = send1(
                send0::<Id>(class(c"NSTextInputContext"), c"alloc"),
                c"initWithClient:",
                view,
            );
            assert!(!context.is_null());
            receiver.context.set(context);
            send1::<_, ()>(view, c"setAutoresizingMask:", 2_usize | 16);
            send1::<_, ()>(parent, c"addSubview:", view);
            Self {
                view,
                context,
                receiver,
                host,
            }
        }
    }
    pub(super) fn focus(&self) {
        unsafe {
            assert!(
                send1::<_, Bool>(self.host.window, c"makeFirstResponder:", self.view)
                    != boolean(false)
            );
            assert_eq!(send0::<Id>(self.host.window, c"firstResponder"), self.view);
            send0::<()>(self.context, c"activate");
        }
    }
    pub(super) fn finish(&self, commit: bool) {
        self.receiver.apply(|e, s| e.finish(s, commit));
        unsafe {
            // The token is already revoked before any synchronous native reentry.
            send0::<()>(self.context, c"discardMarkedText");
            send0::<()>(self.context, c"deactivate");
        }
    }
    fn update(&self, stamp: Stamp, value: &str, selection: NsRange) -> Result<(), Reject> {
        self.receiver
            .editor
            .borrow_mut()
            .update(stamp, value, selection)?;
        unsafe {
            send0::<()>(self.context, c"invalidateCharacterCoordinates");
        }
        Ok(())
    }
    pub(super) unsafe fn mark(&self, value: Id, selected: NsRange, replacement: NsRange) {
        let call: unsafe extern "C" fn(Id, Sel, Id, NsRange, NsRange) =
            std::mem::transmute(objc_msgSend as *const ());
        call(
            self.view,
            sel_registerName(c"setMarkedText:selectedRange:replacementRange:".as_ptr()),
            value,
            selected,
            replacement,
        );
    }
    pub(super) unsafe fn insert(&self, value: Id, replacement: NsRange) {
        let call: unsafe extern "C" fn(Id, Sel, Id, NsRange) =
            std::mem::transmute(objc_msgSend as *const ());
        call(
            self.view,
            sel_registerName(c"insertText:replacementRange:".as_ptr()),
            value,
            replacement,
        );
    }
    unsafe fn candidate(&self, range: NsRange, actual: *mut NsRange) -> Rect {
        let selector = sel_registerName(c"firstRectForCharacterRange:actualRange:".as_ptr());
        #[cfg(target_arch = "aarch64")]
        {
            let call: unsafe extern "C" fn(Id, Sel, NsRange, *mut NsRange) -> Rect =
                std::mem::transmute(objc_msgSend as *const ());
            call(self.view, selector, range, actual)
        }
        #[cfg(target_arch = "x86_64")]
        {
            let mut result = Rect::default();
            let call: unsafe extern "C" fn(*mut Rect, Id, Sel, NsRange, *mut NsRange) =
                std::mem::transmute(objc_msgSend_stret as *const ());
            call(&mut result, self.view, selector, range, actual);
            result
        }
    }
}
impl Drop for ReceiverLease<'_, '_> {
    fn drop(&mut self) {
        if self.receiver.active() {
            self.finish(false);
        }
        unsafe {
            if send0::<Id>(self.host.window, c"firstResponder") == self.view {
                assert!(
                    send1::<_, Bool>(
                        self.host.window,
                        c"makeFirstResponder:",
                        ptr::null_mut::<c_void>()
                    ) != boolean(false)
                );
            }
            send0::<()>(self.context, c"discardMarkedText");
            send0::<()>(self.context, c"deactivate");
            self.receiver.context.set(ptr::null_mut());
            // Context has a non-retained client per SDK. Release it first, while
            // the receiver is alive, then tombstone the native ivar before free.
            send0::<()>(self.context, c"release");
            object_setInstanceVariable(self.view, c"_mikuiTextReceiver".as_ptr(), ptr::null_mut());
            send0::<()>(self.view, c"removeFromSuperview");
            assert!(send0::<Id>(self.view, c"window").is_null());
            send0::<()>(self.view, c"release");
        }
    }
}

#[path = "text_input/proof.rs"]
mod proof;
pub(crate) use proof::run;
