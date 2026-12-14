//! In-process AppKit assertions shared by the foreground examples.
//! Use on process main with the current publication or a retained child.
use std::ffi::{c_char, c_void, CStr};

pub(super) type Id = *mut c_void;
pub(super) type Sel = *const c_void;
#[cfg(target_arch = "aarch64")]
pub(super) type Bool = bool;
#[cfg(target_arch = "x86_64")]
pub(super) type Bool = i8;

#[link(name = "objc")]
extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    pub(super) fn objc_msgSend();
    pub(super) fn sel_registerName(name: *const c_char) -> Sel;
}

pub(super) unsafe fn class(name: &CStr) -> Id {
    objc_getClass(name.as_ptr())
}

// Fixed ABI shims shared by the host and its in-process AX smoke.
pub(super) unsafe fn send0<R>(object: Id, selector: &CStr) -> R {
    let send: unsafe extern "C" fn(Id, Sel) -> R = std::mem::transmute(objc_msgSend as *const ());
    send(object, sel_registerName(selector.as_ptr()))
}

pub(super) unsafe fn send1<A, R>(object: Id, selector: &CStr, value: A) -> R {
    let send: unsafe extern "C" fn(Id, Sel, A) -> R =
        std::mem::transmute(objc_msgSend as *const ());
    send(object, sel_registerName(selector.as_ptr()), value)
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Frame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

pub(super) unsafe fn frame(object: Id) -> Frame {
    #[cfg(target_arch = "aarch64")]
    {
        send0(object, c"accessibilityFrame")
    }
    #[cfg(target_arch = "x86_64")]
    {
        extern "C" {
            fn objc_msgSend_stret();
        }
        let send: unsafe extern "C" fn(*mut Frame, Id, Sel) =
            std::mem::transmute(objc_msgSend_stret as *const ());
        let mut frame = Frame::default();
        send(
            &mut frame,
            object,
            sel_registerName(c"accessibilityFrame".as_ptr()),
        );
        frame
    }
}

pub(super) unsafe fn children(element: Id) -> Vec<Id> {
    let array: Id = send0(element, c"accessibilityChildren");
    (0..send0::<usize>(array, c"count"))
        .map(|index| send1(array, c"objectAtIndex:", index))
        .collect()
}

pub(super) unsafe fn text(element: Id, selector: &CStr) -> String {
    let value: Id = send0(element, selector);
    assert!(!value.is_null(), "missing value for {selector:?}");
    let bytes: *const c_char = send0(value, c"UTF8String");
    CStr::from_ptr(bytes).to_str().unwrap().to_owned()
}

pub(super) fn press(button: Id) -> bool {
    unsafe { send0::<Bool>(button, c"accessibilityPerformPress") != Bool::from(false) }
}

pub(super) struct Retained(pub(super) Id);
impl Retained {
    pub(super) unsafe fn new(element: Id) -> Self {
        Self(send0(element, c"retain"))
    }

    pub(super) fn assert_detached(&self) {
        assert!(!press(self.0));
        assert!(unsafe { send0::<Id>(self.0, c"accessibilityParent") }.is_null());
        assert_eq!(unsafe { frame(self.0) }, Frame::default());
        assert_eq!(
            unsafe { send0::<Bool>(self.0, c"isAccessibilityFocused") },
            Bool::from(false)
        );
    }
}
impl Drop for Retained {
    fn drop(&mut self) {
        unsafe { send0::<()>(self.0, c"release") };
    }
}

const NAMES: [&str; 22] = [
    "Taxing Laughter: The Joke Tax Chronicles",
    "The People of the Kingdom",
    "The Joke Tax",
    "People stopped telling jokes",
    "The king, seeing how much happier his subjects were, realized the error of his ways and repealed the joke tax.",
    r#""After all," he said, "everyone enjoys a good joke, so it's only fair that they should pay for the privilege.""#,
    "King's Treasury", "People's happiness",
    "Empty", "Overflowing", "Modest", "Satisfied", "Full", "Ecstatic",
    "- 1st level of puns: 5 gold coins",
    "- 2nd level of jokes: 10 gold coins",
    "- 3rd level of one-liners : 20 gold coins",
    "@radix-ui/react-alert-dialog",
    "A modal dialog that interrupts the user with important content and expects a response.",
    "Are you absolutely sure?",
    "Email address",
    "Enter your email address.",
];

#[derive(Default)]
pub(super) struct Document(Vec<Retained>);

impl Document {
    /// Check one overlapping viewport. Returns true at the last sample.
    pub(super) fn read(&mut self, preview: Id) -> bool {
        let viewport = unsafe { frame(preview) };
        let mut read = self.0.len();
        // Adjacent viewports overlap. Each must contain a contiguous slice of
        // the document, and the same visible leaf must keep its native object.
        let mut previous = None;
        for leaf in unsafe { children(preview) } {
            unsafe {
                assert_eq!(send0::<Id>(leaf, c"accessibilityParent"), preview);
                let bounds = frame(leaf);
                assert!(bounds.height > 0.0 && bounds.y >= viewport.y);
                assert!(bounds.y + bounds.height <= viewport.y + viewport.height);
                assert!(!press(leaf));
                assert_eq!(
                    send1::<_, Bool>(
                        leaf,
                        c"isAccessibilitySelectorAllowed:",
                        sel_registerName(c"setAccessibilityFocused:".as_ptr())
                    ),
                    Bool::from(false)
                );
                let role = text(leaf, c"accessibilityRole");
                let name = match role.as_str() {
                    "AXHeading" => text(leaf, c"accessibilityLabel"),
                    "AXStaticText" => text(leaf, c"accessibilityValue"),
                    _ => panic!("unexpected role {role}"),
                };
                let index = NAMES
                    .iter()
                    .position(|&n| n == name)
                    .unwrap_or_else(|| panic!("unexpected text {name}"));
                assert_eq!(role == "AXHeading", index < 4);
                if index < 4 {
                    let level: Id = send0(leaf, c"accessibilityValue");
                    assert_eq!(send0::<i32>(level, c"intValue"), index as i32 + 1);
                }
                if let Some(last) = previous {
                    assert_eq!(index, last + 1);
                }
                previous = Some(index);
                assert!(index <= read, "missing {}", NAMES[read]);
                if index == read {
                    self.0.push(Retained::new(leaf));
                    read += 1;
                } else {
                    assert_eq!(self.0[index].0, leaf);
                }
            }
        }
        read == NAMES.len()
    }

    pub(super) fn assert_complete(&self) {
        assert_eq!(self.0.len(), NAMES.len());
        self.0[0].assert_detached();
    }

    pub(super) fn assert_removed(self) {
        for leaf in self.0 {
            leaf.assert_detached();
            for selector in [c"accessibilityLabel", c"accessibilityValue"] {
                assert!(unsafe { send0::<Id>(leaf.0, selector) }.is_null());
            }
        }
    }
}
