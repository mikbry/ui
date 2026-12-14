use super::model::{NsRange, NOT_FOUND, TEXT_LIMIT};
use super::{
    AppKitTextEditKind, AppKitTextInputError, AppKitWindow, AutoreleasePool, Id, NSRect, Receiver,
};
use crate::macos::input::AppKitModifiers;
use crate::macos::{
    class, class_addMethod, class_addProtocol, from_objc_bool, ns_string, objc_allocateClassPair,
    objc_getProtocol, objc_msgSend, objc_registerClassPair, sel, send0, send0_rect, send1,
    to_objc_bool, ObjcBool, Sel,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr;
use std::rc::{Rc, Weak};
use std::sync::Once;

thread_local! {
    static RECEIVERS: RefCell<HashMap<Id, Weak<Receiver>>> = RefCell::default();
}

#[repr(C)]
struct Point {
    x: f64,
    y: f64,
}

// Clone the receiver before running Rust or calling into AppKit, so no
// registry borrow crosses native reentry. A retained retired view finds no
// receiver, even after a new focus entry has installed a replacement view.
fn callback<R: Copy>(view: Id, fallback: R, run: impl FnOnce(&Receiver) -> R) -> R {
    catch_unwind(AssertUnwindSafe(|| {
        let receiver =
            RECEIVERS.with(|receivers| receivers.borrow().get(&view).and_then(Weak::upgrade));
        match receiver {
            Some(receiver) if receiver.is_active() => run(&receiver),
            _ => fallback,
        }
    }))
    .unwrap_or(fallback)
}

unsafe fn string(mut value: Id) -> Option<String> {
    if value.is_null() {
        return None;
    }
    if from_objc_bool(send1(
        value,
        sel("isKindOfClass:"),
        class("NSAttributedString"),
    )) {
        value = send0(value, sel("string"));
    }
    if !from_objc_bool(send1(value, sel("isKindOfClass:"), class("NSString"))) {
        return None;
    }
    let length: usize = send0(value, sel("length"));
    if length > TEXT_LIMIT {
        return None;
    }
    let mut units = vec![0_u16; length];
    let get: unsafe extern "C" fn(Id, Sel, *mut u16, NsRange) =
        std::mem::transmute(objc_msgSend as *const ());
    get(
        value,
        sel("getCharacters:range:"),
        units.as_mut_ptr(),
        NsRange::new(0, length),
    );
    let text = String::from_utf16(&units).ok()?;
    (text.len() <= TEXT_LIMIT).then_some(text)
}

unsafe extern "C" fn insert(view: Id, _: Sel, value: Id, replacement: NsRange) {
    callback(view, (), |receiver| {
        if let Some(text) = string(value) {
            receiver.edit(AppKitTextEditKind::Committed, |editor| {
                editor.replace(&text, None, replacement)
            });
        }
    });
}

unsafe extern "C" fn mark(view: Id, _: Sel, value: Id, selected: NsRange, replacement: NsRange) {
    callback(view, (), |receiver| {
        if let Some(text) = string(value) {
            receiver.edit(AppKitTextEditKind::Marked, |editor| {
                editor.replace(&text, Some(selected), replacement)
            });
        }
    });
}

extern "C" fn unmark(view: Id, _: Sel) {
    callback(view, (), |receiver| {
        receiver.edit(AppKitTextEditKind::Committed, |editor| editor.unmark());
    });
}

extern "C" fn selected(view: Id, _: Sel) -> NsRange {
    callback(view, NsRange::NONE, |receiver| {
        let state = receiver.state.borrow();
        let text = &state.editor.state;
        NsRange::from_bytes(&text.text, text.selection.clone())
    })
}

extern "C" fn marked(view: Id, _: Sel) -> NsRange {
    callback(view, NsRange::NONE, |receiver| {
        let state = receiver.state.borrow();
        let text = &state.editor.state;
        text.marked.as_ref().map_or(NsRange::NONE, |marked| {
            NsRange::from_bytes(&text.text, marked.clone())
        })
    })
}

extern "C" fn has_mark(view: Id, selector: Sel) -> ObjcBool {
    to_objc_bool(marked(view, selector) != NsRange::NONE)
}

unsafe extern "C" fn attributes(_: Id, _: Sel) -> Id {
    send0(class("NSArray"), sel("array"))
}

unsafe extern "C" fn substring(view: Id, _: Sel, proposed: NsRange, actual: *mut NsRange) -> Id {
    if let Some(actual) = actual.as_mut() {
        *actual = NsRange::NONE;
    }
    callback(view, ptr::null_mut(), |receiver| {
        let (value, intersection) = {
            let state = receiver.state.borrow();
            let text = &state.editor.state.text;
            let Some(intersection) = proposed.intersect_text(text) else {
                return ptr::null_mut();
            };
            let Some(range) = intersection.bytes(text) else {
                return ptr::null_mut();
            };
            (text[range].to_owned(), intersection)
        };
        let allocated: Id = send0(class("NSAttributedString"), sel("alloc"));
        let result: Id = send1(allocated, sel("initWithString:"), ns_string(&value));
        if !result.is_null() {
            if let Some(actual) = actual.as_mut() {
                *actual = intersection;
            }
        }
        send0(result, sel("autorelease"))
    })
}

// NSRect returns use the indirect objc_msgSend_stret entry on Intel.
unsafe fn convert(view: Id, selector: Sel, rect: NSRect, other: Id) -> NSRect {
    #[cfg(target_arch = "aarch64")]
    {
        let call: unsafe extern "C" fn(Id, Sel, NSRect, Id) -> NSRect =
            std::mem::transmute(objc_msgSend as *const ());
        call(view, selector, rect, other)
    }
    #[cfg(target_arch = "x86_64")]
    {
        extern "C" {
            fn objc_msgSend_stret();
        }
        let call: unsafe extern "C" fn(*mut NSRect, Id, Sel, NSRect, Id) =
            std::mem::transmute(objc_msgSend_stret as *const ());
        let mut result = NSRect::default();
        call(&mut result, view, selector, rect, other);
        result
    }
}

unsafe extern "C" fn first_rect(
    view: Id,
    _: Sel,
    proposed: NsRange,
    actual: *mut NsRange,
) -> NSRect {
    if let Some(actual) = actual.as_mut() {
        *actual = NsRange::NONE;
    }
    callback(view, NSRect::default(), |receiver| {
        let caret_range = {
            let state = receiver.state.borrow();
            let text = &state.editor.state;
            if proposed.bytes(&text.text).is_none() {
                return NSRect::default();
            }
            NsRange::from_bytes(&text.text, text.selection.start..text.selection.start)
        };
        let window: Id = send0(view, sel("window"));
        if window.is_null() {
            return NSRect::default();
        }
        let rect = convert(
            view,
            sel("convertRect:toView:"),
            receiver.caret.get(),
            ptr::null_mut(),
        );
        let screen = super::super::send1_rect(window, sel("convertRectToScreen:"), rect);
        if let Some(actual) = actual.as_mut() {
            *actual = caret_range;
        }
        screen
    })
}

unsafe extern "C" fn index(view: Id, _: Sel, point: Point) -> usize {
    callback(view, NOT_FOUND, |receiver| {
        let window: Id = send0(view, sel("window"));
        if window.is_null() || !point.x.is_finite() || !point.y.is_finite() {
            return NOT_FOUND;
        }
        let rect = super::super::send1_rect(
            window,
            sel("convertRectFromScreen:"),
            NSRect {
                x: point.x,
                y: point.y,
                ..NSRect::default()
            },
        );
        let local = convert(view, sel("convertRect:fromView:"), rect, ptr::null_mut());
        let caret = receiver.caret.get();
        if (caret.x..=caret.x + caret.width).contains(&local.x)
            && (caret.y..=caret.y + caret.height).contains(&local.y)
        {
            selected(view, ptr::null()).location
        } else {
            NOT_FOUND
        }
    })
}

extern "C" fn accepts(view: Id, _: Sel) -> ObjcBool {
    callback(view, to_objc_bool(false), |_| to_objc_bool(true))
}

extern "C" fn flipped(_: Id, _: Sel) -> ObjcBool {
    to_objc_bool(true)
}

// This view owns text input only. Leave hit testing to the content view.
extern "C" fn hit_test(_: Id, _: Sel, _: Point) -> Id {
    ptr::null_mut()
}

extern "C" fn context(view: Id, _: Sel) -> Id {
    callback(view, ptr::null_mut(), |receiver| receiver.context.get())
}

extern "C" fn resign(view: Id, _: Sel) -> ObjcBool {
    callback(view, (), Receiver::revoke);
    to_objc_bool(true)
}

extern "C" fn command(view: Id, _: Sel, selector: Sel) {
    callback(view, (), |receiver| {
        if selector == sel("cancelOperation:")
            && receiver.edit(AppKitTextEditKind::Cancelled, |editor| editor.cancel())
        {
            discard(receiver, false);
        }
    });
}

#[derive(Clone, Copy)]
pub(super) enum KeyOwner {
    Host,
    Text,
}

unsafe extern "C" fn key_down(view: Id, selector: Sel, event: Id) {
    callback(view, (), |receiver| {
        let code: u16 = send0(event, sel("keyCode"));
        // Only a fresh press chooses an owner. A repeat can arrive in a
        // new focus generation without its press and must not start an edit.
        let owner = if from_objc_bool(send0(event, sel("isARepeat"))) {
            let Some(&owner) = receiver.state.borrow().key_owners.get(&code) else {
                return;
            };
            owner
        } else {
            // AppKit already processed menu equivalents before keyDown:.
            let flags = send0(event, sel("modifierFlags"));
            let owner = if AppKitModifiers::from_bits(flags).command() {
                KeyOwner::Host
            } else {
                KeyOwner::Text
            };
            receiver.state.borrow_mut().key_owners.insert(code, owner);
            owner
        };
        // Both paths can reenter the receiver. Release the state borrow first.
        match owner {
            KeyOwner::Host => forward_key(view, receiver, selector, event),
            KeyOwner::Text => {
                let events: Id = send1(class("NSArray"), sel("arrayWithObject:"), event);
                send1::<_, ()>(view, sel("interpretKeyEvents:"), events);
            }
        }
    });
}

unsafe extern "C" fn key_up(view: Id, selector: Sel, event: Id) {
    callback(view, (), |receiver| {
        let code: u16 = send0(event, sel("keyCode"));
        let owner = receiver.state.borrow_mut().key_owners.remove(&code);
        match owner {
            Some(KeyOwner::Host) => forward_key(view, receiver, selector, event),
            // The host may itself be nextResponder. It never saw this press.
            Some(KeyOwner::Text) => {}
            None => send1::<_, ()>(send0::<Id>(view, sel("nextResponder")), selector, event),
        }
    });
}

unsafe fn forward_key(view: Id, receiver: &Receiver, selector: Sel, event: Id) {
    let window = send0(view, sel("window"));
    let host = attached_responder(receiver.previous_responder.get(), window);
    let target = if host.is_null() {
        send0(view, sel("nextResponder"))
    } else {
        host
    };
    // Keep the receiver of this send alive if the host blurs the editor.
    send0::<Id>(target, sel("retain"));
    send1::<_, ()>(target, selector, event);
    send0::<()>(target, sel("release"));
}

unsafe fn attached_responder(responder: Id, window: Id) -> Id {
    if from_objc_bool(send1(responder, sel("isKindOfClass:"), class("NSView")))
        && send0::<Id>(responder, sel("window")) != window
    {
        ptr::null_mut()
    } else {
        responder
    }
}

pub(super) fn invalidate_coordinates(receiver: &Receiver) {
    unsafe {
        send0::<()>(
            receiver.context.get(),
            sel("invalidateCharacterCoordinates"),
        )
    };
}

pub(super) fn discard(receiver: &Receiver, deactivate: bool) {
    let context = receiver.context.get();
    if context.is_null() || receiver.context_retired.get() || receiver.discarding.replace(true) {
        return;
    }
    unsafe {
        send0::<()>(context, sel("discardMarkedText"));
        if deactivate || !receiver.is_active() {
            receiver.context_retired.set(true);
            send0::<()>(context, sel("deactivate"));
        }
    }
    receiver.discarding.set(false);
}

fn receiver_class() -> Id {
    const NAME: &str = "MikuiNativeTextInputView";
    static REGISTER: Once = Once::new();
    REGISTER.call_once(|| unsafe {
        let receiver =
            objc_allocateClassPair(class("NSView"), c"MikuiNativeTextInputView".as_ptr(), 0);
        assert!(!receiver.is_null());
        let protocol = objc_getProtocol(c"NSTextInputClient".as_ptr());
        assert!(!protocol.is_null());
        assert!(from_objc_bool(class_addProtocol(receiver, protocol)));
        // Layouts match the SDK audit in appkit-surface-probe.
        let boolean = if cfg!(target_arch = "aarch64") {
            c"B@:"
        } else {
            c"c@:"
        };
        for (selector, implementation, encoding) in [
            (
                "insertText:replacementRange:",
                insert as *const (),
                c"v@:@{_NSRange=QQ}",
            ),
            (
                "setMarkedText:selectedRange:replacementRange:",
                mark as *const (),
                c"v@:@{_NSRange=QQ}{_NSRange=QQ}",
            ),
            ("unmarkText", unmark as *const (), c"v@:"),
            ("selectedRange", selected as *const (), c"{_NSRange=QQ}@:"),
            ("markedRange", marked as *const (), c"{_NSRange=QQ}@:"),
            ("hasMarkedText", has_mark as *const (), boolean),
            (
                "attributedSubstringForProposedRange:actualRange:",
                substring as *const (),
                c"@@:{_NSRange=QQ}^{_NSRange=QQ}",
            ),
            (
                "validAttributesForMarkedText",
                attributes as *const (),
                c"@@:",
            ),
            (
                "firstRectForCharacterRange:actualRange:",
                first_rect as *const (),
                c"{CGRect={CGPoint=dd}{CGSize=dd}}@:{_NSRange=QQ}^{_NSRange=QQ}",
            ),
            (
                "characterIndexForPoint:",
                index as *const (),
                c"Q@:{CGPoint=dd}",
            ),
            ("doCommandBySelector:", command as *const (), c"v@::"),
            ("acceptsFirstResponder", accepts as *const (), boolean),
            ("becomeFirstResponder", accepts as *const (), boolean),
            ("resignFirstResponder", resign as *const (), boolean),
            ("isFlipped", flipped as *const (), boolean),
            ("hitTest:", hit_test as *const (), c"@@:{CGPoint=dd}"),
            ("inputContext", context as *const (), c"@@:"),
            ("keyDown:", key_down as *const (), c"v@:@"),
            ("keyUp:", key_up as *const (), c"v@:@"),
        ] {
            assert!(from_objc_bool(class_addMethod(
                receiver,
                sel(selector),
                implementation.cast(),
                encoding.as_ptr(),
            )));
        }
        objc_registerClassPair(receiver);
    });
    class(NAME)
}

pub(super) struct Lease {
    pub receiver: Rc<Receiver>,
    view: Id,
    window: Id,
}

impl Lease {
    pub fn install(
        window: &AppKitWindow,
        receiver: Rc<Receiver>,
    ) -> Result<Self, AppKitTextInputError> {
        let _pool = AutoreleasePool::new();
        let parent = window.content_view().as_raw().as_ptr();
        let window = window.as_raw().as_ptr();
        unsafe {
            let view: Id = send1(
                send0::<Id>(receiver_class(), sel("alloc")),
                sel("initWithFrame:"),
                send0_rect(parent, sel("bounds")),
            );
            if view.is_null() {
                return Err(AppKitTextInputError::ResponderUnavailable);
            }
            let lease = Self {
                receiver,
                view,
                window,
            };
            RECEIVERS.with(|receivers| {
                receivers
                    .borrow_mut()
                    .insert(view, Rc::downgrade(&lease.receiver))
            });
            let context: Id = send1(
                send0::<Id>(class("NSTextInputContext"), sel("alloc")),
                sel("initWithClient:"),
                view,
            );
            if context.is_null() {
                return Err(AppKitTextInputError::ResponderUnavailable);
            }
            lease.receiver.context.set(context);
            let previous: Id = send0(window, sel("firstResponder"));
            lease
                .receiver
                .previous_responder
                .set(send0(previous, sel("retain")));
            send1::<_, ()>(view, sel("setAutoresizingMask:"), 2_usize | 16);
            send1::<_, ()>(parent, sel("addSubview:"), view);
            if !from_objc_bool(send1(window, sel("makeFirstResponder:"), view))
                || send0::<Id>(window, sel("firstResponder")) != view
                || !lease.receiver.is_active()
            {
                return Err(AppKitTextInputError::ResponderUnavailable);
            }
            // AppKit activates the context when the view is its active responder.
            // A hidden window can accept a first responder without becoming key.
            Ok(lease)
        }
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        let _pool = AutoreleasePool::new();
        self.receiver.revoke();
        unsafe {
            let previous = self.receiver.previous_responder.replace(ptr::null_mut());
            if send0::<Id>(self.window, sel("firstResponder")) == self.view {
                let responder = attached_responder(previous, self.window);
                let restored =
                    from_objc_bool(send1(self.window, sel("makeFirstResponder:"), responder));
                if !restored && send0::<Id>(self.window, sel("firstResponder")) == self.view {
                    send1::<_, ObjcBool>(
                        self.window,
                        sel("makeFirstResponder:"),
                        ptr::null_mut::<()>(),
                    );
                }
            }
            send0::<()>(previous, sel("release"));
            let context = self.receiver.context.replace(ptr::null_mut());
            send0::<()>(context, sel("release"));
            RECEIVERS.with(|receivers| receivers.borrow_mut().remove(&self.view));
            send0::<()>(self.view, sel("removeFromSuperview"));
            send0::<()>(self.view, sel("release"));
        }
    }
}
