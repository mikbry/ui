//! What the live NSAccessibility elements below a content view answer, as one
//! line of text per element, indented by depth, in the order of
//! `accessibilityChildren`. Objective-C only: nothing here knows the toolkit.
//!
//! A line: role[/subrole], then only the answers that are not the default:
//!
//! | written           | left out when the answer is                  |
//! |-------------------|----------------------------------------------|
//! | `label=".."`      | nil (`label=""` is an empty text)            |
//! | `title=".."`      | nil, as a plain element answers              |
//! | `value=text:".."` | nil; `value=number:N` is an `NSNumber`,      |
//! |                   | `value=other:C` an object of the class `C`   |
//! | `placeholder=".."`| nil, as a plain element answers              |
//! | `help=".."`       | nil                                          |
//! | `disabled`        | enabled                                      |
//! | `focused`         | not focused                                  |
//! | `expanded`        | not expanded                                 |
//! | `selected`        | not selected                                 |
//! | `min=`, `max=`    | nil; typed as `value`                        |
//! | `orientation=N`   | 0, unknown (1 vertical, 2 horizontal)        |
//! | `description=".."`| nil (the value description)                  |
//! | `characters=N`    | 0                                            |
//! | `selection=".."`  | nil (the selected text)                      |
//! | `range=L+N`       | location 0, length 0 (`none` is NSNotFound)  |
//! | `actions=..`      | nothing is allowed                           |
//!
//! `press`, `increment` and `decrement` are what
//! `isAccessibilitySelectorAllowed:` answers. A plain `NSAccessibilityElement`
//! answers yes for `accessibilityPerformShowMenu` too, and raises when it is
//! called, so `menu` is written only for an element that has its own method
//! and allows it. `set-focus` (the element can
//! take the focus), `set-value`, `set-selection` and `set-range` are also asked
//! of `accessibilityIsAttributeSettable:`; where the two differ, the name says
//! which one said yes.
//!
//! Not stored: the localized role description, and frames, which move with
//! the layout.

use std::ffi::{c_char, c_void, CStr};
use std::fmt::Write as _;

pub type Id = *mut c_void;
pub(super) type Sel = *const c_void;
#[cfg(target_arch = "aarch64")]
pub(super) type Bool = bool;
#[cfg(target_arch = "x86_64")]
pub(super) type Bool = i8;

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Range {
    pub location: usize,
    pub length: usize,
}

#[link(name = "objc")]
extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn sel_registerName(name: *const c_char) -> Sel;
    fn object_getClassName(object: Id) -> *const c_char;
    fn object_getClass(object: Id) -> Id;
    fn class_getMethodImplementation(class: Id, name: Sel) -> *const c_void;
    fn objc_msgSend();
}

pub(super) fn selector(name: &CStr) -> Sel {
    unsafe { sel_registerName(name.as_ptr()) }
}

pub(super) unsafe fn send0<R>(object: Id, name: &CStr) -> R {
    let send: unsafe extern "C" fn(Id, Sel) -> R = std::mem::transmute(objc_msgSend as *const ());
    send(object, selector(name))
}

pub(super) unsafe fn send1<A, R>(object: Id, name: &CStr, argument: A) -> R {
    let send: unsafe extern "C" fn(Id, Sel, A) -> R =
        std::mem::transmute(objc_msgSend as *const ());
    send(object, selector(name), argument)
}

#[allow(clippy::useless_conversion)]
pub(super) fn yes(value: Bool) -> bool {
    #[cfg(target_arch = "aarch64")]
    return value;
    #[cfg(target_arch = "x86_64")]
    return value != 0;
}

pub(super) unsafe fn responds(object: Id, name: &CStr) -> bool {
    yes(send1(object, c"respondsToSelector:", selector(name)))
}

unsafe fn is_kind(object: Id, class: &CStr) -> bool {
    yes(send1(
        object,
        c"isKindOfClass:",
        objc_getClass(class.as_ptr()),
    ))
}

/// The object `element` answers to `name`, nil when it has no such method.
pub(super) unsafe fn object(element: Id, name: &CStr) -> Id {
    if responds(element, name) {
        send0(element, name)
    } else {
        std::ptr::null_mut()
    }
}

unsafe fn flag(element: Id, name: &CStr) -> bool {
    responds(element, name) && yes(send0(element, name))
}

unsafe fn integer(element: Id, name: &CStr) -> isize {
    if responds(element, name) {
        send0(element, name)
    } else {
        0
    }
}

unsafe fn utf8(string: Id) -> String {
    let bytes: *const c_char = send0(string, c"UTF8String");
    CStr::from_ptr(bytes).to_string_lossy().into_owned()
}

/// A text answer, quoted; another object is named by its class.
pub(super) unsafe fn text(answer: Id) -> Option<String> {
    if answer.is_null() {
        None
    } else if is_kind(answer, c"NSString") {
        Some(format!("{:?}", utf8(answer)))
    } else {
        typed(answer)
    }
}

/// An answer of any type, with that type.
pub(super) unsafe fn typed(answer: Id) -> Option<String> {
    if answer.is_null() {
        None
    } else if is_kind(answer, c"NSString") {
        Some(format!("text:{:?}", utf8(answer)))
    } else if is_kind(answer, c"NSNumber") {
        let number: f64 = send0(answer, c"doubleValue");
        Some(format!("number:{number}"))
    } else {
        let class = CStr::from_ptr(object_getClassName(answer));
        Some(format!("other:{}", class.to_string_lossy()))
    }
}

/// Whether `element` has a method of its own for `name`, not the one of
/// `NSAccessibilityElement`.
pub(super) unsafe fn own(element: Id, name: &CStr) -> bool {
    let base = objc_getClass(c"NSAccessibilityElement".as_ptr());
    let method = selector(name);
    responds(element, name)
        && class_getMethodImplementation(object_getClass(element), method)
            != class_getMethodImplementation(base, method)
}

pub(super) unsafe fn allowed(element: Id, method: &CStr) -> bool {
    yes(send1(
        element,
        c"isAccessibilitySelectorAllowed:",
        selector(method),
    ))
}

unsafe fn actions(element: Id) -> Vec<String> {
    let settable = |attribute: &CStr| {
        let string: Id = send1(
            objc_getClass(c"NSString".as_ptr()),
            c"stringWithUTF8String:",
            attribute.as_ptr(),
        );
        responds(element, c"accessibilityIsAttributeSettable:")
            && yes(send1(element, c"accessibilityIsAttributeSettable:", string))
    };
    let mut actions = Vec::new();
    for (name, method) in [
        ("press", c"accessibilityPerformPress"),
        ("increment", c"accessibilityPerformIncrement"),
        ("decrement", c"accessibilityPerformDecrement"),
    ] {
        if allowed(element, method) {
            actions.push(name.to_owned());
        }
    }
    let menu = c"accessibilityPerformShowMenu";
    if own(element, menu) && allowed(element, menu) {
        actions.push("menu".to_owned());
    }
    for (name, setter, attribute) in [
        ("set-focus", c"setAccessibilityFocused:", c"AXFocused"),
        ("set-value", c"setAccessibilityValue:", c"AXValue"),
        (
            "set-selection",
            c"setAccessibilitySelectedText:",
            c"AXSelectedText",
        ),
        (
            "set-range",
            c"setAccessibilitySelectedTextRange:",
            c"AXSelectedTextRange",
        ),
    ] {
        match (allowed(element, setter), settable(attribute)) {
            (true, true) => actions.push(name.to_owned()),
            (true, false) => actions.push(format!("{name}(selector only)")),
            (false, true) => actions.push(format!("{name}(attribute only)")),
            (false, false) => {}
        }
    }
    actions
}

/// The line of one element, without its children.
///
/// # Safety
/// `element` is a live accessibility element, asked on the thread it is used on.
pub unsafe fn line(element: Id) -> String {
    let mut line = text_or(object(element, c"accessibilityRole"), "no-role");
    if let subrole @ Some(_) = text(object(element, c"accessibilitySubrole")) {
        let _ = write!(line, "/{}", subrole.unwrap().trim_matches('"'));
    }
    for (key, answer) in [
        ("label", text(object(element, c"accessibilityLabel"))),
        ("title", text(object(element, c"accessibilityTitle"))),
        ("value", typed(object(element, c"accessibilityValue"))),
        (
            "placeholder",
            text(object(element, c"accessibilityPlaceholderValue")),
        ),
        ("help", text(object(element, c"accessibilityHelp"))),
    ] {
        if let Some(answer) = answer {
            let _ = write!(line, " {key}={answer}");
        }
    }
    if responds(element, c"isAccessibilityEnabled") && !flag(element, c"isAccessibilityEnabled") {
        line.push_str(" disabled");
    }
    for (key, name) in [
        ("focused", c"isAccessibilityFocused"),
        ("expanded", c"isAccessibilityExpanded"),
        ("selected", c"isAccessibilitySelected"),
    ] {
        if flag(element, name) {
            let _ = write!(line, " {key}");
        }
    }
    for (key, name) in [
        ("min", c"accessibilityMinValue"),
        ("max", c"accessibilityMaxValue"),
    ] {
        if let Some(answer) = typed(object(element, name)) {
            let _ = write!(line, " {key}={answer}");
        }
    }
    let orientation = integer(element, c"accessibilityOrientation");
    if orientation != 0 {
        let _ = write!(line, " orientation={orientation}");
    }
    if let Some(answer) = text(object(element, c"accessibilityValueDescription")) {
        let _ = write!(line, " description={answer}");
    }
    let characters = integer(element, c"accessibilityNumberOfCharacters");
    if characters != 0 {
        let _ = write!(line, " characters={characters}");
    }
    if let Some(answer) = text(object(element, c"accessibilitySelectedText")) {
        let _ = write!(line, " selection={answer}");
    }
    if responds(element, c"accessibilitySelectedTextRange") {
        let range: Range = send0(element, c"accessibilitySelectedTextRange");
        if range.location == isize::MAX as usize {
            let _ = write!(line, " range=none+{}", range.length);
        } else if range.location != 0 || range.length != 0 {
            let _ = write!(line, " range={}+{}", range.location, range.length);
        }
    }
    let actions = actions(element);
    if !actions.is_empty() {
        let _ = write!(line, " actions={}", actions.join(","));
    }
    line
}

pub(super) unsafe fn text_or(answer: Id, missing: &str) -> String {
    match text(answer) {
        Some(text) => text.trim_matches('"').to_owned(),
        None => missing.to_owned(),
    }
}

unsafe fn walk(parent: Id, depth: usize, into: &mut String) {
    let children = object(parent, c"accessibilityChildren");
    if children.is_null() {
        return;
    }
    for index in 0..send0::<usize>(children, c"count") {
        let child: Id = send1(children, c"objectAtIndex:", index);
        let _ = writeln!(into, "{:1$}{2}", "", depth * 2, line(child));
        walk(child, depth + 1, into);
    }
}

/// Every element below `root`, which is not written itself.
///
/// # Safety
/// `root` is the live content view of a window, asked on the main thread.
pub unsafe fn tree(root: Id) -> String {
    let mut tree = String::new();
    walk(root, 0, &mut tree);
    tree
}
