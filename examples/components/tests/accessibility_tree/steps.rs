//! One call on one element, as an assistive application makes it. Objective-C
//! only, as `reader.rs`.
//!
//! A step is `call|role|name[|argument]`, or `key|shift+f10`. The name is the
//! label of the one element with that role, or `#N`: the Nth element of that
//! role, in the order of the whole tree, among those without a label. The
//! calls: `press`, `increment`, `decrement`, `show-menu`, `focus`,
//! `set-value` (a text), `set-range` (`location+length`), `set-selection` (a
//! text) and `selection`, which asks for the selected text.
//!
//! `isAccessibilitySelectorAllowed:` is asked and written down, and the call
//! is made whatever it answers. One exception: `NSAccessibilityElement`'s own
//! method for an action raises, so an element without its own is not called.

use super::reader::{
    allowed, line, object, own, responds, send0, send1, text, typed, yes, Bool, Id, Range, Sel,
};
use std::ffi::{c_char, c_void, CStr, CString};
use std::fmt::Write as _;

#[link(name = "objc")]
extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn sel_registerName(name: *const c_char) -> Sel;
    fn objc_msgSend();
}

pub struct Done {
    /// The lines of the record, each starting with `>`.
    pub text: String,
    /// A key was sent to the window.
    pub key: bool,
}

unsafe fn collect(parent: Id, role: &str, into: &mut Vec<Id>) {
    let children = object(parent, c"accessibilityChildren");
    if children.is_null() {
        return;
    }
    for index in 0..send0::<usize>(children, c"count") {
        let child: Id = send1(children, c"objectAtIndex:", index);
        if text(object(child, c"accessibilityRole")) == Some(format!("{role:?}")) {
            into.push(child);
        }
        collect(child, role, into);
    }
}

/// The one element below `root` with this role and name.
///
/// # Safety
/// As for `reader::tree`.
pub unsafe fn find(root: Id, role: &str, name: &str) -> Result<Id, String> {
    let mut of_role = Vec::new();
    collect(root, role, &mut of_role);
    let label = |element: Id| text(object(element, c"accessibilityLabel"));
    if let Some(position) = name.strip_prefix('#') {
        let position: usize = position.parse().map_err(|_| format!("no number: {name}"))?;
        return of_role
            .into_iter()
            .filter(|&element| label(element).is_none())
            .nth(position.wrapping_sub(1))
            .ok_or_else(|| format!("no {role} without a label is number {position}"));
    }
    let wanted = Some(format!("{name:?}"));
    let found: Vec<Id> = of_role
        .into_iter()
        .filter(|&element| label(element) == wanted)
        .collect();
    match found[..] {
        [element] => Ok(element),
        _ => Err(format!("{} elements are {role} {name:?}", found.len())),
    }
}

unsafe fn string(text: &str) -> Id {
    let text = CString::new(text).expect("no NUL");
    send1(
        objc_getClass(c"NSString".as_ptr()),
        c"stringWithUTF8String:",
        text.as_ptr(),
    )
}

/// Makes the call, and returns what it returned.
unsafe fn call(element: Id, call: &str, method: &CStr, argument: &str) -> Result<String, String> {
    if !responds(element, method) {
        return Ok("not called: no such method".to_owned());
    }
    Ok(match call {
        "press" | "increment" | "decrement" | "show-menu" => {
            if own(element, method) {
                format!("returned {}", yes(send0::<Bool>(element, method)))
            } else {
                "not called: only the method of NSAccessibilityElement, which raises".to_owned()
            }
        }
        "focus" => {
            send1::<_, ()>(element, method, Bool::from(true));
            "returned void".to_owned()
        }
        "set-value" | "set-selection" => {
            send1::<_, ()>(element, method, string(argument));
            "returned void".to_owned()
        }
        "set-range" => {
            let (location, length) = argument
                .split_once('+')
                .and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)))
                .ok_or_else(|| format!("no range: {argument}"))?;
            send1::<_, ()>(element, method, Range { location, length });
            "returned void".to_owned()
        }
        "selection" => {
            let answer: Id = send0(element, method);
            format!("returned {}", typed(answer).as_deref().unwrap_or("nil"))
        }
        _ => unreachable!(),
    })
}

/// Shift+F10, down and up, given to this window alone once the caller has
/// returned: the host takes no event while it is drawing.
unsafe fn shift_f10(window: Id) {
    #[repr(C)]
    struct Point(f64, f64);
    type Make =
        unsafe extern "C" fn(Id, Sel, usize, Point, usize, f64, isize, Id, Id, Id, Bool, u16) -> Id;
    let make: Make = std::mem::transmute(objc_msgSend as *const ());
    let number: isize = send0(window, c"windowNumber");
    let characters = string("\u{f70d}");
    // NSEventTypeKeyDown, then NSEventTypeKeyUp.
    for kind in [10, 11] {
        let event = make(
            objc_getClass(c"NSEvent".as_ptr()),
            sel_registerName(
                c"keyEventWithType:location:modifierFlags:timestamp:windowNumber:context:characters:charactersIgnoringModifiers:isARepeat:keyCode:"
                    .as_ptr(),
            ),
            kind,
            Point(0.0, 0.0),
            // NSEventModifierFlagShift and NSEventModifierFlagFunction.
            (1 << 17) | (1 << 23),
            0.0,
            number,
            std::ptr::null_mut::<c_void>(),
            characters,
            characters,
            Bool::from(false),
            109,
        );
        let later: unsafe extern "C" fn(Id, Sel, Sel, Id, f64) =
            std::mem::transmute(objc_msgSend as *const ());
        later(
            window,
            sel_registerName(c"performSelector:withObject:afterDelay:".as_ptr()),
            sel_registerName(c"sendEvent:".as_ptr()),
            event,
            0.0,
        );
    }
}

/// Does one step.
///
/// # Safety
/// `root` is the live content view of `window`, asked on the main thread.
pub unsafe fn run(root: Id, window: Id, step: &str) -> Result<Done, String> {
    if step == "key|shift+f10" {
        shift_f10(window);
        return Ok(Done {
            text: "> key Shift+F10: sent to the window\n".to_owned(),
            key: true,
        });
    }
    let parts: Vec<&str> = step.split('|').collect();
    let (&[verb, role, name], argument) = (parts.get(..3).ok_or("too short")?, parts.get(3)) else {
        return Err("too short".to_owned());
    };
    let method = match verb {
        "press" => c"accessibilityPerformPress",
        "increment" => c"accessibilityPerformIncrement",
        "decrement" => c"accessibilityPerformDecrement",
        "show-menu" => c"accessibilityPerformShowMenu",
        "focus" => c"setAccessibilityFocused:",
        "set-value" => c"setAccessibilityValue:",
        "set-range" => c"setAccessibilitySelectedTextRange:",
        "set-selection" => c"setAccessibilitySelectedText:",
        "selection" => c"accessibilitySelectedText",
        _ => return Err(format!("no call {verb:?}")),
    };
    let element = find(root, role, name)?;
    let mut record = format!("> {verb} {role} ");
    if name.starts_with('#') {
        record.push_str(name);
    } else {
        let _ = write!(record, "{name:?}");
    }
    let before = line(element);
    if let Some(argument) = argument {
        // What is written to a password field stays in the step.
        if matches!(verb, "set-value" | "set-selection") && before.contains("/AXSecureTextField") {
            record.push_str(" with (not stored)");
        } else {
            let _ = write!(record, " with {argument:?}");
        }
    }
    let allowed = if allowed(element, method) {
        "yes"
    } else {
        "no"
    };
    let returned = call(element, verb, method, argument.copied().unwrap_or(""))?;
    let _ = writeln!(record, ": allowed {allowed}, {returned}\n>   on {before}");
    Ok(Done {
        text: record,
        key: false,
    })
}
