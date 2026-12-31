//! The live accessibility elements of a test window: finding them, asking and
//! writing them as a client does, and what was posted about them.

use std::cell::{Cell, RefCell};
use std::ffi::{c_char, c_void, CStr, CString};
use std::sync::OnceLock;

pub type Id = *mut c_void;
type Sel = *mut c_void;
#[cfg(target_arch = "aarch64")]
type Bool = bool;
#[cfg(target_arch = "x86_64")]
type Bool = i8;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Range {
    pub location: usize,
    pub length: usize,
}

const NOT_FOUND: usize = isize::MAX as usize;

#[link(name = "objc")]
extern "C" {
    fn sel_registerName(name: *const c_char) -> Sel;
    fn objc_getClass(name: *const c_char) -> Id;
    fn objc_msgSend();
    #[cfg(target_arch = "x86_64")]
    fn objc_msgSend_stret();
    fn dlsym(handle: Id, symbol: *const c_char) -> Id;
}

#[repr(C)]
struct ObserverContext {
    version: isize,
    info: Id,
    retain: *const c_void,
    release: *const c_void,
    description: *const c_void,
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFRunLoopCommonModes: Id;
    fn CFRunLoopGetMain() -> Id;
    fn CFRunLoopObserverCreate(
        allocator: Id,
        activities: usize,
        repeats: u8,
        order: isize,
        call: unsafe extern "C" fn(Id, usize, Id),
        context: *mut ObserverContext,
    ) -> Id;
    fn CFRunLoopAddObserver(run_loop: Id, observer: Id, mode: Id);
    fn CFRelease(object: Id);
}

fn selector(name: &CStr) -> Sel {
    unsafe { sel_registerName(name.as_ptr()) }
}

unsafe fn query<R>(object: Id, name: &CStr) -> R {
    let send: unsafe extern "C" fn(Id, Sel) -> R = std::mem::transmute(objc_msgSend as *const ());
    send(object, selector(name))
}

unsafe fn pass<A, R>(object: Id, name: &CStr, argument: A) -> R {
    let send: unsafe extern "C" fn(Id, Sel, A) -> R =
        std::mem::transmute(objc_msgSend as *const ());
    send(object, selector(name), argument)
}

unsafe fn ns(text: &str) -> Id {
    let text = CString::new(text).unwrap();
    pass(
        objc_getClass(c"NSString".as_ptr()),
        c"stringWithUTF8String:",
        text.as_ptr(),
    )
}

/// The text of an `NSString`, or of nothing for another object.
unsafe fn string(object: Id) -> Option<String> {
    let class = objc_getClass(c"NSString".as_ptr());
    if object.is_null() || !yes(pass(object, c"isKindOfClass:", class)) {
        return None;
    }
    let bytes: *const c_char = query(object, c"UTF8String");
    Some(CStr::from_ptr(bytes).to_str().unwrap().to_owned())
}

#[allow(clippy::useless_conversion)]
fn yes(value: Bool) -> bool {
    #[cfg(target_arch = "aarch64")]
    return value;
    #[cfg(target_arch = "x86_64")]
    return value != 0;
}

/// The `NSRect` that `object` answers to `name`: left, bottom, width, height.
pub fn frame_of(object: Id, name: &CStr) -> [f64; 4] {
    unsafe {
        #[cfg(target_arch = "aarch64")]
        return query(object, name);
        #[cfg(target_arch = "x86_64")]
        {
            let send: unsafe extern "C" fn(*mut [f64; 4], Id, Sel) =
                std::mem::transmute(objc_msgSend_stret as *const ());
            let mut frame = [0.0; 4];
            send(&mut frame, object, selector(name));
            frame
        }
    }
}

/// A live element, retained: its address is not another's while the test
/// holds it, so equal pointers are the same object.
#[derive(Debug, PartialEq)]
pub struct Element(Id);

impl Element {
    fn retain(object: Id) -> Self {
        Self(unsafe { query(object, c"retain") })
    }

    /// The label of a control, or the text of a static text.
    pub fn name(&self) -> Option<String> {
        unsafe {
            string(query(self.0, c"accessibilityLabel"))
                .filter(|label| !label.is_empty())
                .or_else(|| string(query(self.0, c"accessibilityValue")))
        }
    }

    pub fn value(&self) -> String {
        unsafe { string(query(self.0, c"accessibilityValue")) }.unwrap_or_default()
    }

    pub fn frame(&self) -> [f64; 4] {
        frame_of(self.0, c"accessibilityFrame")
    }

    pub fn is_focused(&self) -> bool {
        unsafe { yes(query(self.0, c"isAccessibilityFocused")) }
    }

    pub fn press(&self) -> bool {
        unsafe { yes(query(self.0, c"accessibilityPerformPress")) }
    }

    pub fn focus(&self) {
        unsafe { pass(self.0, c"setAccessibilityFocused:", Bool::from(true)) }
    }

    pub fn set_value(&self, text: &str) {
        unsafe { pass(self.0, c"setAccessibilityValue:", ns(text)) }
    }

    pub fn selection(&self) -> Range {
        unsafe { query(self.0, c"accessibilitySelectedTextRange") }
    }

    pub fn set_selection(&self, range: Range) {
        unsafe { pass(self.0, c"setAccessibilitySelectedTextRange:", range) }
    }
}

unsafe fn children(object: Id) -> Vec<Id> {
    let children: Id = query(object, c"accessibilityChildren");
    if children.is_null() {
        return Vec::new();
    }
    (0..query::<usize>(children, c"count"))
        .map(|at| pass(children, c"objectAtIndex:", at))
        .collect()
}

/// Every element below the content view `root`.
pub fn all(root: Id) -> Vec<Element> {
    fn walk(object: Id, into: &mut Vec<Element>) {
        for child in unsafe { children(object) } {
            into.push(Element::retain(child));
            walk(child, into);
        }
    }
    let mut elements = Vec::new();
    walk(root, &mut elements);
    elements
}

/// The one element below `root` with this name.
pub fn find(root: Id, name: &str) -> Option<Element> {
    let mut found = all(root)
        .into_iter()
        .filter(|element| element.name().as_deref() == Some(name));
    let first = found.next();
    assert!(found.next().is_none(), "several elements named {name}");
    first
}

thread_local! {
    static POSTED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

#[export_name = "NSAccessibilityPostNotification"]
unsafe extern "C" fn record(target: Id, notification: Id) {
    type Post = unsafe extern "C" fn(Id, Id);
    static POST: OnceLock<Post> = OnceLock::new();
    let post = POST.get_or_init(|| {
        let original = dlsym(-1isize as Id, c"NSAccessibilityPostNotification".as_ptr());
        assert!(!original.is_null());
        std::mem::transmute::<Id, Post>(original)
    });
    let name = string(notification).unwrap();
    POSTED.with(|posted| posted.borrow_mut().push(name));
    post(target, notification);
}

/// Drop what was posted so far.
pub fn forget() {
    POSTED.with(RefCell::take);
}

pub fn all_posted() -> Vec<String> {
    POSTED.with(|posted| posted.borrow().clone())
}

pub fn posted(kind: &str) -> usize {
    all_posted().iter().filter(|name| *name == kind).count()
}

thread_local! {
    /// How often the run loop was looked at, and the fewest children seen.
    static WATCHED: Cell<(u32, usize)> = const { Cell::new((0, usize::MAX)) };
}

unsafe extern "C" fn look(_: Id, _: usize, root: Id) {
    let count = children(root).len();
    let (samples, least) = WATCHED.get();
    WATCHED.set((samples + 1, least.min(count)));
}

/// From now on count the children of `root` whenever the run loop, and so
/// AppKit, has control: after the other observers of each of its activities.
pub fn watch(root: Id) {
    let mut context = ObserverContext {
        version: 0,
        info: root,
        retain: std::ptr::null(),
        release: std::ptr::null(),
        description: std::ptr::null(),
    };
    // SAFETY: on the main thread; `root` lives as long as the window, and the
    // process ends with its case.
    unsafe {
        let observer = CFRunLoopObserverCreate(
            std::ptr::null_mut(),
            0x0fff_ffff,
            1,
            isize::MAX,
            look,
            &mut context,
        );
        CFRunLoopAddObserver(CFRunLoopGetMain(), observer, kCFRunLoopCommonModes);
        CFRelease(observer);
    }
}

pub fn watched() -> (u32, usize) {
    WATCHED.get()
}

fn responder(window: Id) -> Id {
    unsafe { query(window, c"firstResponder") }
}

const NOWHERE: Range = Range {
    location: NOT_FOUND,
    length: 0,
};

/// Have the window's text input mark `text`, as an input method does.
pub fn mark(window: Id, text: &str) {
    let selected = Range {
        location: text.encode_utf16().count(),
        length: 0,
    };
    unsafe {
        let send: unsafe extern "C" fn(Id, Sel, Id, Range, Range) =
            std::mem::transmute(objc_msgSend as *const ());
        let name = selector(c"setMarkedText:selectedRange:replacementRange:");
        send(responder(window), name, ns(text), selected, NOWHERE);
    }
}

/// Commit `text`.
pub fn insert(window: Id, text: &str) {
    unsafe {
        let send: unsafe extern "C" fn(Id, Sel, Id, Range) =
            std::mem::transmute(objc_msgSend as *const ());
        let name = selector(c"insertText:replacementRange:");
        send(responder(window), name, ns(text), NOWHERE);
    }
}

/// The range of the marked text, if there is any.
pub fn marked(window: Id) -> Option<Range> {
    let responder = responder(window);
    unsafe { yes(query(responder, c"hasMarkedText")).then(|| query(responder, c"markedRange")) }
}
