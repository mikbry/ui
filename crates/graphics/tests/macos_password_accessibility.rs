//! A built-in password field through the shipped AppKit accessibility owner:
//! what the live element answers after each change, and at the moment each
//! notification is posted (#1297). AppKit needs the process main thread.
#[cfg(target_os = "macos")]
mod appkit {
    use mikui_core::components::{Mikui, TextField, TextFieldKind};
    use mikui_graphics::app::AppKitAccessibility;
    use mikui_graphics::{WgpuApp, WgpuRendererRegistry};
    use mikui_native::appkit::AppKitWindow;
    use mikui_runtime::NodeKind;
    use std::cell::RefCell;
    use std::ffi::{c_char, c_void, CStr};
    use std::sync::OnceLock;

    type Id = *mut c_void;
    type Sel = *const c_void;
    #[cfg(target_arch = "aarch64")]
    type Bool = bool;
    #[cfg(target_arch = "x86_64")]
    type Bool = i8;

    #[link(name = "objc")]
    extern "C" {
        fn sel_registerName(name: *const c_char) -> Sel;
        fn objc_msgSend();
        fn object_getClass(object: Id) -> Id;
        fn object_setClass(object: Id, class: Id) -> Id;
        fn objc_allocateClassPair(superclass: Id, name: *const c_char, extra_bytes: usize) -> Id;
        fn objc_registerClassPair(class: Id);
        fn class_addMethod(class: Id, name: Sel, imp: *const c_void, types: *const c_char) -> Bool;
        fn dlsym(handle: Id, symbol: *const c_char) -> Id;
    }

    unsafe fn query<R>(object: Id, selector: &CStr) -> R {
        let send: unsafe extern "C" fn(Id, Sel) -> R =
            std::mem::transmute(objc_msgSend as *const ());
        send(object, sel_registerName(selector.as_ptr()))
    }

    unsafe fn responds(object: Id, selector: &CStr) -> bool {
        let send: unsafe extern "C" fn(Id, Sel, Sel) -> Bool =
            std::mem::transmute(objc_msgSend as *const ());
        let name = |selector: &CStr| sel_registerName(selector.as_ptr());
        send(object, name(c"respondsToSelector:"), name(selector)) != Bool::from(false)
    }

    /// A string as it is, any other object by its description.
    unsafe fn string(object: Id) -> Option<String> {
        if object.is_null() {
            return None;
        }
        let object = if responds(object, c"UTF8String") {
            object
        } else {
            query(object, c"description")
        };
        let bytes: *const c_char = query(object, c"UTF8String");
        Some(CStr::from_ptr(bytes).to_str().unwrap().to_owned())
    }

    /// Every attribute of an element that carries text.
    const TEXT: [&CStr; 9] = [
        c"accessibilityRole",
        c"accessibilitySubrole",
        c"accessibilityLabel",
        c"accessibilityValue",
        c"accessibilityTitle",
        c"accessibilityHelp",
        c"accessibilityPlaceholderValue",
        c"accessibilityValueDescription",
        c"accessibilitySelectedText",
    ];

    unsafe fn read(element: Id) -> Vec<Option<String>> {
        TEXT.iter()
            .map(|name| {
                responds(element, name)
                    .then(|| string(query(element, name)))
                    .flatten()
            })
            .collect()
    }

    /// One posted notification: its name, and the text of its target then.
    type Posted = (String, Vec<Option<String>>);
    thread_local! {
        static POSTED: RefCell<Vec<Posted>> = const { RefCell::new(Vec::new()) };
    }

    // Stand in front of AppKit's function: read the target as an observer
    // would when the event fires, then post it.
    #[export_name = "NSAccessibilityPostNotification"]
    unsafe extern "C" fn record(target: Id, notification: Id) {
        type Post = unsafe extern "C" fn(Id, Id);
        static POST: OnceLock<Post> = OnceLock::new();
        let post = POST.get_or_init(|| {
            let original = dlsym(-1isize as Id, c"NSAccessibilityPostNotification".as_ptr());
            assert!(!original.is_null()); // RTLD_NEXT resolves AppKit's implementation.
            std::mem::transmute::<Id, Post>(original)
        });
        let name = string(notification).unwrap();
        POSTED.with(|posted| posted.borrow_mut().push((name, read(target))));
        post(target, notification);
    }

    /// NSWindowOcclusionStateVisible: the owner publishes only presented
    /// frames, and this window is never put on the screen. Give the window its
    /// own class back before it closes: AppKit observes it by class.
    unsafe extern "C" fn visible(_: Id, _: Sel) -> usize {
        1 << 1
    }

    unsafe fn report_visible(window: Id) -> Id {
        static CLASS: OnceLock<usize> = OnceLock::new();
        let class = *CLASS.get_or_init(|| {
            let name = c"MikuiPasswordTestWindow".as_ptr();
            let class = objc_allocateClassPair(object_getClass(window), name, 0);
            assert!(!class.is_null());
            let selector = sel_registerName(c"occlusionState".as_ptr());
            class_addMethod(class, selector, visible as *const c_void, c"Q@:".as_ptr());
            objc_registerClassPair(class);
            class as usize
        });
        object_setClass(window, class as Id)
    }

    /// Text, caret, selection anchor.
    type Edit = (&'static str, usize, Option<usize>);

    /// What changes the field before a frame.
    #[derive(Clone, Copy)]
    enum Step {
        Program(Edit),
        User(Edit),
        /// A client's write of the value, through the element.
        Client(&'static str),
        /// The program shows or hides the text.
        Kind(TextFieldKind),
    }

    /// Take a field through edits. Returns, for each state, the live
    /// element's text and what each notification's target answered.
    fn publish(kind: TextFieldKind, edits: &[Edit]) -> Vec<(Vec<Option<String>>, Vec<Posted>)> {
        let steps: Vec<_> = edits.iter().map(|&edit| Step::Program(edit)).collect();
        run_steps(kind, edits[0].0, &steps)
    }

    fn run_steps(
        kind: TextFieldKind,
        start: &str,
        steps: &[Step],
    ) -> Vec<(Vec<Option<String>>, Vec<Posted>)> {
        let core = Mikui::new().child(
            TextField::new(start)
                .accessible_name("Secret")
                .kind(kind)
                .class("w-40 h-12"),
        );
        let app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        let core = app.core().unwrap().clone();
        let field = {
            let core = core.borrow();
            let tree = core.tree();
            tree.get(tree.root()).unwrap().children[0]
        };
        let window = AppKitWindow::new("Password", [100.0, 100.0], [400.0, 240.0]);
        let view = window.content_view().as_raw().as_ptr();
        let own_class = unsafe { report_visible(window.as_raw().as_ptr()) };
        assert!(!window.is_occluded());
        let mut owner = AppKitAccessibility::new(&window, app);
        assert!(owner.set_enabled(true));
        POSTED.with(RefCell::take);
        let element = || unsafe {
            let children: Id = query(view, c"accessibilityChildren");
            assert_eq!(query::<usize>(children, c"count"), 1);
            query::<Id>(children, c"firstObject")
        };
        let states = steps
            .iter()
            .enumerate()
            .map(|(index, &step)| {
                if let Step::Client(text) = step {
                    unsafe { set_value(element(), text) };
                }
                let frame = owner.update(
                    |_| {
                        let mut core = core.borrow_mut();
                        let tree = core.tree_mut();
                        match step {
                            Step::Program((text, caret, anchor)) => {
                                tree.set_text_field_value(field, text, caret, anchor);
                            }
                            Step::User((text, caret, anchor)) => {
                                tree.edit_text_field(field, text, caret, anchor);
                            }
                            Step::Client(_) => {}
                            Step::Kind(kind) => {
                                let NodeKind::TextField(props) =
                                    &mut tree.get_mut(field).unwrap().kind
                                else {
                                    panic!("a field")
                                };
                                props.kind = kind;
                                tree.mark_dirty();
                            }
                        }
                    },
                    |_| true,
                );
                assert!(frame.published, "step {index} was not published");
                (unsafe { read(element()) }, POSTED.with(RefCell::take))
            })
            .collect();
        unsafe { object_setClass(window.as_raw().as_ptr(), own_class) };
        states
    }

    unsafe fn set_value(element: Id, text: &str) {
        extern "C" {
            fn objc_getClass(name: *const c_char) -> Id;
        }
        let make: unsafe extern "C" fn(Id, Sel, *const c_char) -> Id =
            std::mem::transmute(objc_msgSend as *const ());
        let text = std::ffi::CString::new(text).unwrap();
        let string = make(
            objc_getClass(c"NSString".as_ptr()),
            sel_registerName(c"stringWithUTF8String:".as_ptr()),
            text.as_ptr(),
        );
        let set: unsafe extern "C" fn(Id, Sel, Id) = std::mem::transmute(objc_msgSend as *const ());
        set(
            element,
            sel_registerName(c"setAccessibilityValue:".as_ptr()),
            string,
        );
    }

    /// A password replaced by another of the same length reads as the same
    /// bullets, and is still announced, once.
    fn same_length() {
        use Step::{Client, Program, User};
        let steps = [
            Program(("abc", 3, None)),
            Program(("def", 3, None)),
            Program(("def", 3, None)),
            Program(("def", 1, Some(0))),
            User(("ghi", 3, None)),
            User(("ghi", 0, None)),
            Client("jkl"),
            Client("jkl"),
            Program(("jkl", 3, None)),
        ];
        let states = run_steps(TextFieldKind::Password, "abc", &steps);
        let counts: Vec<_> = states
            .iter()
            .map(|(element, posted)| {
                assert_eq!(element[3].as_deref(), Some("•••"));
                posted
                    .iter()
                    .filter(|(name, _)| name == "AXValueChanged")
                    .count()
            })
            .collect();
        assert_eq!(counts, [0, 1, 0, 0, 1, 0, 1, 0, 0]);
        println!("macos_password_accessibility: a same-length replacement is announced, passed");

        // Showing and hiding it is no change of the text, also once it has
        // been changed. The element stays.
        let steps = [
            Program(("abc", 3, None)),
            Program(("def", 3, None)),
            Step::Kind(TextFieldKind::Text),
            Step::Kind(TextFieldKind::Password),
            Program(("ghi", 3, None)),
        ];
        let states = run_steps(TextFieldKind::Password, "abc", &steps);
        let values: Vec<_> = states
            .iter()
            .map(|(element, _)| element[3].clone().unwrap())
            .collect();
        assert_eq!(values, ["•••", "•••", "def", "•••", "•••"]);
        let counts: Vec<_> = states
            .iter()
            .map(|(_, posted)| {
                posted
                    .iter()
                    .filter(|(name, _)| name == "AXValueChanged")
                    .count()
            })
            .collect();
        assert_eq!(counts, [0, 1, 0, 0, 1]);
        println!("macos_password_accessibility: showing a password is no change, passed");
    }

    pub fn run() {
        same_length();
        // Shown, edited, selected, cleared, typed again.
        let edits: [Edit; 5] = [
            ("privé", 6, None),
            ("privéx", 7, None),
            ("privéx", 7, Some(0)),
            ("", 0, None),
            ("zq", 2, None),
        ];
        let changed = |posted: &[Posted]| {
            posted
                .iter()
                .filter(|(name, _)| name == "AXValueChanged")
                .count()
        };

        let states = publish(TextFieldKind::Password, &edits);
        for ((text, ..), (element, posted)) in edits.iter().zip(&states) {
            for answer in posted.iter().map(|(_, text)| text).chain([element]) {
                // Also the texts of the other states: clearing must leave none.
                for (typed, ..) in edits.iter().filter(|(typed, ..)| !typed.is_empty()) {
                    assert!(
                        !answer.iter().flatten().any(|part| part.contains(typed)),
                        "at {text:?}, the typed text {typed:?} is in {answer:?}"
                    );
                }
            }
            let value = |answer: &Vec<Option<String>>| answer[3].clone().unwrap_or_default();
            let bullets = "•".repeat(text.chars().count());
            assert_eq!(element[0].as_deref(), Some("AXTextField"));
            assert_eq!(element[1].as_deref(), Some("AXSecureTextField"));
            assert_eq!(element[2].as_deref(), Some("Secret"));
            assert_eq!(value(element), bullets);
            for (_, target) in posted.iter().filter(|(name, _)| name == "AXValueChanged") {
                assert_eq!(value(target), bullets, "at the notification");
            }
        }
        let counts: Vec<_> = states.iter().map(|(_, posted)| changed(posted)).collect();
        assert_eq!(counts, [0, 1, 0, 1, 1], "value notifications");
        println!("macos_password_accessibility: password text never reaches AppKit, passed");

        for kind in [TextFieldKind::Text, TextFieldKind::Search] {
            let states = publish(kind, &edits);
            for ((text, ..), (element, _)) in edits.iter().zip(&states) {
                assert_eq!(element[0].as_deref(), Some("AXTextField"));
                assert_ne!(element[1].as_deref(), Some("AXSecureTextField"));
                assert_eq!(element[3].as_deref().unwrap_or_default(), *text, "{kind:?}");
            }
            let counts: Vec<_> = states.iter().map(|(_, posted)| changed(posted)).collect();
            assert_eq!(counts, [0, 1, 0, 1, 1], "{kind:?} value notifications");
        }
        println!("macos_password_accessibility: text and search fields keep their value, passed");
    }
}

fn main() {
    #[cfg(target_os = "macos")]
    appkit::run();
    #[cfg(not(target_os = "macos"))]
    println!("macos_password_accessibility: unsupported platform; no AppKit checks ran");
}
