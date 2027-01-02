//! The platform's Copy and Select all on an owned window, the menu items that
//! send them, and the selected text of its accessibility elements. No window
//! is shown and no pasteboard is touched.
#[cfg(target_os = "macos")]
mod appkit {
    use mikui_native::appkit::{
        AccessibilityAttachment, AccessibilityNode, AccessibilityRole, AccessibilityValue,
        AppKitApplication, AppKitCommand, AppKitEvent, AppKitTextCaret, AppKitWindow,
    };
    use mikui_native::{install_menu_bar, poll_actions, Menu, MenuBar, MenuItem};
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;
    use std::ffi::{c_char, c_void, CStr};
    use std::ops::Range;
    use std::sync::OnceLock;

    type Id = *mut c_void;
    type Sel = *const c_void;
    #[cfg(target_arch = "aarch64")]
    type Bool = bool;
    #[cfg(target_arch = "x86_64")]
    type Bool = i8;

    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq)]
    struct NsRange {
        location: usize,
        length: usize,
    }

    #[link(name = "objc")]
    extern "C" {
        fn objc_getClass(name: *const c_char) -> Id;
        fn sel_registerName(name: *const c_char) -> Sel;
        fn objc_msgSend();
        fn object_getClass(object: Id) -> Id;
        fn object_setClass(object: Id, class: Id) -> Id;
        fn objc_allocateClassPair(superclass: Id, name: *const c_char, extra_bytes: usize) -> Id;
        fn objc_registerClassPair(class: Id);
        fn class_addMethod(class: Id, name: Sel, imp: *const c_void, types: *const c_char) -> Bool;
        fn dlsym(handle: Id, symbol: *const c_char) -> Id;
    }

    #[link(name = "AppKit", kind = "framework")]
    extern "C" {
        static NSAccessibilitySelectedTextChangedNotification: Id;
    }

    thread_local! {
        static SELECTION_POSTS: RefCell<Vec<Id>> = const { RefCell::new(Vec::new()) };
    }

    #[export_name = "NSAccessibilityPostNotification"]
    unsafe extern "C" fn record(target: Id, notification: Id) {
        type Post = unsafe extern "C" fn(Id, Id);
        static POST: OnceLock<Post> = OnceLock::new();
        let post = POST.get_or_init(|| {
            let original = dlsym(-1isize as Id, c"NSAccessibilityPostNotification".as_ptr());
            assert!(!original.is_null()); // RTLD_NEXT resolves AppKit's implementation.
            std::mem::transmute::<Id, Post>(original)
        });
        if notification == NSAccessibilitySelectedTextChangedNotification {
            SELECTION_POSTS.with(|posts| posts.borrow_mut().push(target));
        }
        post(target, notification);
    }

    fn selector(name: &CStr) -> Sel {
        unsafe { sel_registerName(name.as_ptr()) }
    }

    unsafe fn query<R>(object: Id, name: &CStr) -> R {
        let send: unsafe extern "C" fn(Id, Sel) -> R =
            std::mem::transmute(objc_msgSend as *const ());
        send(object, selector(name))
    }

    unsafe fn pass<A, R>(object: Id, name: &CStr, argument: A) -> R {
        let send: unsafe extern "C" fn(Id, Sel, A) -> R =
            std::mem::transmute(objc_msgSend as *const ());
        send(object, selector(name), argument)
    }

    fn yes(value: Bool) -> bool {
        value != Bool::from(false)
    }

    unsafe fn class(name: &CStr) -> Id {
        objc_getClass(name.as_ptr())
    }

    unsafe fn string(object: Id) -> Option<String> {
        (!object.is_null()).then(|| {
            let bytes: *const c_char = query(object, c"UTF8String");
            CStr::from_ptr(bytes).to_str().unwrap().to_owned()
        })
    }

    unsafe fn ns_string(text: &CStr) -> Id {
        pass(class(c"NSString"), c"stringWithUTF8String:", text.as_ptr())
    }

    unsafe fn item_at(menu: Id, index: isize) -> Id {
        pass(menu, c"itemAtIndex:", index)
    }

    /// A menu item as AppKit's validation hands it over.
    unsafe fn item_with(action: &CStr) -> Id {
        let item: Id = query(class(c"NSMenuItem"), c"new");
        pass::<_, ()>(item, c"setAction:", selector(action));
        item
    }

    unsafe fn enabled(window: Id, action: &CStr) -> bool {
        let item = item_with(action);
        let menu: Bool = pass(window, c"validateMenuItem:", item);
        let other: Bool = pass(window, c"validateUserInterfaceItem:", item);
        assert_eq!(menu, other);
        yes(menu)
    }

    /// Send `action` from `responder` up the chain, as AppKit does.
    unsafe fn perform(responder: Id, action: &CStr) -> bool {
        let send: unsafe extern "C" fn(Id, Sel, Sel, Id) -> Bool =
            std::mem::transmute(objc_msgSend as *const ());
        yes(send(
            responder,
            selector(c"tryToPerform:with:"),
            selector(action),
            std::ptr::null_mut(),
        ))
    }

    fn window(title: &str) -> AppKitWindow {
        AppKitWindow::new(title, [100.0, 100.0], [400.0, 240.0])
    }

    unsafe fn commands() {
        let owned = window("Commands");
        let raw = owned.as_raw().as_ptr();
        for action in [c"copy:", c"selectAll:"] {
            assert!(yes(pass(raw, c"respondsToSelector:", selector(action))));
            assert!(!enabled(raw, action), "no owner");
        }
        // NSWindow still answers for its own actions.
        assert!(enabled(raw, c"performClose:"));

        // Without an owner nothing is recorded.
        assert!(perform(raw, c"copy:"));
        let lease = owned.attach_commands().unwrap();
        assert!(owned.attach_commands().is_none());
        assert_eq!(lease.take(), []);

        for (copy, select_all) in [(true, false), (false, true), (true, true)] {
            lease.set_available(copy, select_all);
            assert_eq!(enabled(raw, c"copy:"), copy);
            assert_eq!(enabled(raw, c"selectAll:"), select_all);
        }

        owned.take_redraw_request();
        // With the native text input view as first responder.
        let input = owned
            .begin_text_input(
                "text",
                0..0,
                AppKitTextCaret {
                    position: [0.0, 0.0],
                    size: [1.0, 10.0],
                },
            )
            .unwrap();
        let first: Id = query(raw, c"firstResponder");
        assert_ne!(first, raw);
        assert!(perform(first, c"selectAll:"));
        assert!(perform(first, c"copy:"));
        assert!(owned.take_redraw_request());
        assert_eq!(
            lease.take(),
            [AppKitCommand::SelectAll, AppKitCommand::Copy]
        );
        assert_eq!(lease.take(), [], "given once");
        assert_eq!(input.pending_edit(), None);
        drop(input);

        assert!(perform(raw, c"copy:"));
        drop(lease);
        let lease = owned.attach_commands().unwrap();
        assert_eq!(lease.take(), []);
        assert!(!enabled(raw, c"copy:"), "answers go with their owner");

        lease.set_available(true, true);
        assert!(perform(raw, c"copy:"));
        owned.close();
        assert_eq!(lease.take(), []);
        assert!(!enabled(raw, c"copy:"));
    }

    thread_local! {
        static KEY_WINDOW: Cell<Id> = const { Cell::new(std::ptr::null_mut()) };
        static KEY_DOWNS: Cell<usize> = const { Cell::new(0) };
    }

    unsafe extern "C" fn key_window(_: Id, _: Sel) -> Id {
        KEY_WINDOW.with(Cell::get)
    }

    unsafe extern "C" fn is_key(_: Id, _: Sel) -> Bool {
        Bool::from(true)
    }

    /// Counts the key presses that reach the window, and takes them.
    unsafe extern "C" fn count_keys(_: Id, _: Sel, event: Id) {
        if query::<usize>(event, c"type") == 10 {
            KEY_DOWNS.with(|downs| downs.set(downs.get() + 1));
        }
    }

    unsafe fn application() -> Id {
        query(
            objc_getClass(c"NSApplication".as_ptr()),
            c"sharedApplication",
        )
    }

    unsafe fn subclass(object: Id, name: &CStr, methods: &[(&CStr, *const c_void, &CStr)]) -> Id {
        let own = object_getClass(object);
        let mut class = objc_getClass(name.as_ptr());
        if class.is_null() {
            class = objc_allocateClassPair(own, name.as_ptr(), 0);
            assert!(!class.is_null());
            for &(method, implementation, types) in methods {
                class_addMethod(class, selector(method), implementation, types.as_ptr());
            }
            objc_registerClassPair(class);
        }
        object_setClass(object, class);
        own
    }

    /// A hidden window is never key. Report this one as key, so that the
    /// application dispatches a key press as it does for a shown window:
    /// through the menu, else to the window. `_keyWindow` is what AppKit's own
    /// dispatch asks.
    struct Keyed {
        window: Id,
        classes: [Id; 2],
    }

    impl Keyed {
        unsafe fn new(window: Id) -> Self {
            KEY_WINDOW.with(|key| key.set(window));
            let get = key_window as *const c_void;
            let app = subclass(
                application(),
                c"MikuiKeyedTestApplication",
                &[(c"keyWindow", get, c"@@:"), (c"_keyWindow", get, c"@@:")],
            );
            let own = subclass(
                window,
                c"MikuiKeyedTestWindow",
                &[
                    (c"isKeyWindow", is_key as *const c_void, c"B@:"),
                    (c"sendEvent:", count_keys as *const c_void, c"v@:@"),
                ],
            );
            Self {
                window,
                classes: [app, own],
            }
        }

        /// Dispatch a key with Command held. Returns how many times it
        /// reached the window.
        unsafe fn press(&self, key: &CStr, code: u16) -> usize {
            #[repr(C)]
            struct Point(f64, f64);
            let number: isize = query(self.window, c"windowNumber");
            let string = objc_getClass(c"NSString".as_ptr());
            let text: Id = pass(string, c"stringWithUTF8String:", key.as_ptr());
            let make: unsafe extern "C" fn(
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
            let event = make(
                objc_getClass(c"NSEvent".as_ptr()),
                selector(c"keyEventWithType:location:modifierFlags:timestamp:windowNumber:context:characters:charactersIgnoringModifiers:isARepeat:keyCode:"),
                10,
                Point(0.0, 0.0),
                1 << 20,
                0.0,
                number,
                std::ptr::null_mut(),
                text,
                text,
                Bool::from(false),
                code,
            );
            KEY_DOWNS.with(|downs| downs.set(0));
            pass::<_, ()>(application(), c"sendEvent:", event);
            KEY_DOWNS.with(Cell::get)
        }
    }

    impl Drop for Keyed {
        fn drop(&mut self) {
            unsafe {
                object_setClass(application(), self.classes[0]);
                object_setClass(self.window, self.classes[1]);
            }
            KEY_WINDOW.with(|key| key.set(std::ptr::null_mut()));
        }
    }

    unsafe fn menus() {
        let owned = window("Menus");
        let raw = owned.as_raw().as_ptr();
        // Without a menu the press does reach the window.
        install_menu_bar(&MenuBar::new());
        assert_eq!(Keyed::new(raw).press(c"c", 8), 1);
        let edit = Menu::new("Edit")
            .item(MenuItem::copy("Copy"))
            .item(MenuItem::select_all("Select All"))
            .item(MenuItem::new(7, "Ordinary"))
            .item(MenuItem::new(8, "Off").enabled(false));
        let file = Menu::new("File").item(MenuItem::new(9, "Open"));
        install_menu_bar(&MenuBar::new().menu(edit).menu(file));
        let app: Id = query(class(c"NSApplication"), c"sharedApplication");
        let bar: Id = query(app, c"mainMenu");
        let edit: Id = query(item_at(bar, 0), c"submenu");
        let file: Id = query(item_at(bar, 1), c"submenu");
        assert!(yes(query(edit, c"autoenablesItems")));
        assert!(
            !yes(query(file, c"autoenablesItems")),
            "a menu without a standard command"
        );

        for (index, action, key) in [(0, c"copy:", "c"), (1, c"selectAll:", "a")] {
            let item = item_at(edit, index);
            assert!(query::<Id>(item, c"target").is_null());
            assert_eq!(query::<Sel>(item, c"action"), selector(action));
            let equivalent = string(query(item, c"keyEquivalent"));
            assert_eq!(equivalent.as_deref(), Some(key));
            let command = 1_usize << 20;
            let mask: usize = query(item, c"keyEquivalentModifierMask");
            assert_eq!(mask, command);
        }
        query::<()>(edit, c"update");
        assert!(yes(query(item_at(edit, 2), c"isEnabled")));
        assert!(!yes(query(item_at(edit, 3), c"isEnabled")));
        pass::<isize, ()>(edit, c"performActionForItemAtIndex:", 2);
        assert_eq!(poll_actions(), [7]);

        // One press, one command, and the menu keeps the key from the window:
        // whether the item is enabled or not.
        let lease = owned.attach_commands().unwrap();
        let keyed = Keyed::new(raw);
        for (copy, select_all) in [(true, false), (false, true), (true, true), (false, false)] {
            lease.set_available(copy, select_all);
            assert_eq!(keyed.press(c"c", 8), 0);
            let taken: &[AppKitCommand] = if copy { &[AppKitCommand::Copy] } else { &[] };
            assert_eq!(lease.take(), taken);
            assert_eq!(keyed.press(c"a", 0), 0);
            let taken: &[AppKitCommand] = if select_all {
                &[AppKitCommand::SelectAll]
            } else {
                &[]
            };
            assert_eq!(lease.take(), taken);
        }
        assert_eq!(poll_actions(), Vec::<u64>::new());
        pass::<_, ()>(app, c"setMainMenu:", std::ptr::null_mut::<c_void>());
    }

    /// NSApplication and the window as they are for a window on screen, while
    /// nothing is shown, activated or given a Dock icon. Events take their own
    /// way through the queue and through the window's `sendEvent:`.
    mod staged {
        use super::*;

        unsafe extern "C" fn ignore(_: Id, _: Sel, _: Id) {}
        unsafe extern "C" fn ignore_flag(_: Id, _: Sel, _: Bool) {}
        unsafe extern "C" fn regular(_: Id, _: Sel) -> isize {
            0
        }

        /// Call before the application is launched.
        pub unsafe fn application_stays_back() {
            subclass(
                application(),
                c"MikuiStagedTestApplication",
                &[
                    (c"keyWindow", key_window as *const c_void, c"@@:"),
                    (c"_keyWindow", key_window as *const c_void, c"@@:"),
                    (c"activationPolicy", regular as *const c_void, c"q@:"),
                    (
                        c"activateIgnoringOtherApps:",
                        ignore_flag as *const c_void,
                        c"v@:B",
                    ),
                ],
            );
        }

        /// Adds to the class of owned windows, for the rest of the process.
        /// AppKit observes a window through its class, so the window keeps it.
        pub unsafe fn window_stays_hidden(window: Id) {
            KEY_WINDOW.with(|key| key.set(window));
            let class = class(c"MikuiNativeWindow");
            for (method, implementation, types) in [
                (c"isKeyWindow", is_key as *const c_void, c"B@:"),
                (c"makeKeyAndOrderFront:", ignore as *const c_void, c"v@:@"),
            ] {
                let added =
                    class_addMethod(class, selector(method), implementation, types.as_ptr());
                assert!(yes(added));
            }
        }

        /// Queue a key event behind those already there.
        pub unsafe fn post(window: Id, kind: usize, flags: usize, key: &CStr, code: u16) {
            #[repr(C)]
            struct Point(f64, f64);
            let number: isize = query(window, c"windowNumber");
            let text = ns_string(key);
            let make: unsafe extern "C" fn(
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
            let event = make(
                class(c"NSEvent"),
                selector(c"keyEventWithType:location:modifierFlags:timestamp:windowNumber:context:characters:charactersIgnoringModifiers:isARepeat:keyCode:"),
                kind,
                Point(0.0, 0.0),
                flags,
                0.0,
                number,
                std::ptr::null_mut(),
                text,
                text,
                Bool::from(false),
                code,
            );
            let post: unsafe extern "C" fn(Id, Sel, Id, Bool) =
                std::mem::transmute(objc_msgSend as *const ());
            post(
                application(),
                selector(c"postEvent:atStart:"),
                event,
                Bool::from(false),
            );
        }
    }

    const COMMAND: usize = 1 << 20;
    const KEY_DOWN: usize = 10;
    const KEY_UP: usize = 11;

    thread_local! {
        static TURNS: Cell<usize> = const { Cell::new(0) };
        static TURNS_INSIDE_KEY_DOWN: Cell<Option<usize>> = const { Cell::new(None) };
    }

    /// A host view that asks its window to copy from inside `keyDown:`.
    unsafe extern "C" fn copy_on_key(view: Id, _: Sel, _: Id) {
        let turns = TURNS.with(Cell::get);
        let window: Id = query(view, c"window");
        assert!(perform(window, c"copy:"));
        TURNS_INSIDE_KEY_DOWN.with(|seen| seen.set(Some(TURNS.with(Cell::get) - turns)));
    }

    unsafe extern "C" fn accepts(_: Id, _: Sel) -> Bool {
        Bool::from(true)
    }

    unsafe fn copying_view() -> Id {
        let own = objc_allocateClassPair(class(c"NSView"), c"MikuiCopyingTestView".as_ptr(), 0);
        assert!(!own.is_null());
        class_addMethod(
            own,
            selector(c"keyDown:"),
            copy_on_key as *const c_void,
            c"v@:@".as_ptr(),
        );
        class_addMethod(
            own,
            selector(c"acceptsFirstResponder"),
            accepts as *const c_void,
            c"B@:".as_ptr(),
        );
        objc_registerClassPair(own);
        query(own, c"new")
    }

    fn edit_menu() {
        let edit = Menu::new("Edit")
            .item(MenuItem::copy("Copy"))
            .item(MenuItem::select_all("Select All"));
        install_menu_bar(&MenuBar::new().menu(edit));
    }

    /// The commands of an owned window under its own loop.
    unsafe fn driven(scenario: &str) {
        staged::application_stays_back();
        let standalone = AppKitApplication::launch().unwrap();
        edit_menu();
        let owned = window("Driven");
        let raw = owned.as_raw().as_ptr();
        staged::window_stays_hidden(raw);
        let lease = owned.attach_commands().unwrap();
        lease.set_available(true, true);
        let view = copying_view();
        pass::<_, ()>(query::<Id>(raw, c"contentView"), c"addSubview:", view);

        let mut log: Vec<String> = Vec::new();
        let mut step = 0;
        // The batch ends with a release that nothing else reacts to.
        let batch = |events: &[(usize, usize, &CStr, u16)]| {
            for &(kind, flags, key, code) in events {
                unsafe { staged::post(raw, kind, flags, key, code) };
            }
            unsafe { staged::post(raw, KEY_UP, 0, c"z", 6) };
        };
        let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            standalone.run(&owned, |event| {
                TURNS.with(|turns| turns.set(turns.get() + 1));
                let taken = lease.take();
                let key = unsafe {
                    let current: Id = query(application(), c"currentEvent");
                    !current.is_null()
                        && matches!(query::<usize>(current, c"type"), KEY_DOWN | KEY_UP)
                };
                match event {
                    AppKitEvent::BeforeDispatch(_) | AppKitEvent::AfterDispatch
                        if !key && taken.is_empty() =>
                    {
                        return
                    }
                    AppKitEvent::BeforeDispatch(_) => log.push(format!("before {taken:?}")),
                    AppKitEvent::AfterDispatch => log.push(format!("after {taken:?}")),
                    _ if !taken.is_empty() => log.push(format!("waiting {taken:?}")),
                    AppKitEvent::BeforeWaiting => {}
                    _ => return,
                }
                if scenario != "order" {
                    if step == 0 {
                        step = 1;
                        batch(&[(KEY_DOWN, COMMAND, c"c", 8), (KEY_DOWN, 0, c"x", 7)]);
                    } else if !taken.is_empty() {
                        log.push("served".into());
                        if scenario == "close" {
                            owned.close();
                        } else {
                            panic!("from the command");
                        }
                    }
                    return;
                }
                let waiting = matches!(event, AppKitEvent::BeforeWaiting);
                // Each step starts once the queue of the one before is empty.
                let released = log.iter().filter(|line| line.starts_with("before")).count();
                match step {
                    0 if waiting => {
                        step = 1;
                        batch(&[(KEY_DOWN, COMMAND, c"a", 0), (KEY_DOWN, 0, c"x", 7)]);
                    }
                    1 if waiting && released == 2 => {
                        assert_eq!(
                            log,
                            [
                                "after [SelectAll]",
                                "before []",
                                "after []",
                                "before []",
                                "after []"
                            ],
                            "served before the key that followed it"
                        );
                        log.clear();
                        // From inside a callback: no second entry, and kept.
                        let turns = TURNS.with(Cell::get);
                        assert!(unsafe { perform(raw, c"copy:") });
                        assert_eq!(TURNS.with(Cell::get), turns);
                        step = 2;
                        batch(&[]);
                    }
                    2 if released == 1 && waiting => {
                        // The loop may have a turn before it takes the event.
                        assert!(
                            log == ["before [Copy]", "after []"]
                                || log == ["waiting [Copy]", "before []", "after []"],
                            "kept for the next turn, and given once: {log:?}"
                        );
                        log.clear();
                        assert!(yes(unsafe { pass(raw, c"makeFirstResponder:", view) }));
                        step = 3;
                        batch(&[(KEY_DOWN, 0, c"x", 7)]);
                    }
                    3 if waiting && released == 2 => {
                        assert_eq!(TURNS_INSIDE_KEY_DOWN.with(Cell::get), Some(0));
                        assert_eq!(log[..2], ["before []", "after [Copy]"], "{log:?}");
                        step = 4;
                        owned.close();
                    }
                    _ => {}
                }
            });
        }));
        match scenario {
            "order" => {
                run.unwrap();
                assert_eq!(step, 4);
            }
            "close" => {
                run.unwrap();
                assert_eq!(log, ["after [Copy]", "served"], "nothing after the close");
            }
            _ => {
                let payload = run.unwrap_err();
                assert_eq!(payload.downcast_ref::<&str>(), Some(&"from the command"));
                assert_eq!(log, ["after [Copy]", "served"]);
            }
        }
        pass::<_, ()>(
            application(),
            c"setMainMenu:",
            std::ptr::null_mut::<c_void>(),
        );
    }

    /// Run one scenario of [driven] in its own process: an application is run
    /// once. A scenario that hangs is ended.
    fn drive(scenario: &str) {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .env(SCENARIO, scenario)
            .spawn()
            .unwrap();
        let limit = std::time::Instant::now() + std::time::Duration::from_secs(20);
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                assert!(status.success(), "scenario {scenario} failed");
                return;
            }
            if std::time::Instant::now() > limit {
                child.kill().unwrap();
                panic!("scenario {scenario} did not finish");
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    /// Print each Objective-C exception and where it was raised. One that
    /// reaches Rust ends the process without a word about itself.
    unsafe fn report_exceptions() {
        extern "C" {
            fn objc_setExceptionPreprocessor(
                report: unsafe extern "C" fn(Id) -> Id,
            ) -> *const c_void;
            fn backtrace(frames: *mut Id, count: i32) -> i32;
            fn backtrace_symbols_fd(frames: *const Id, count: i32, file: i32);
        }
        unsafe extern "C" fn report(exception: Id) -> Id {
            let text: Id = query(exception, c"description");
            let bytes: *const c_char = query(text, c"UTF8String");
            if !bytes.is_null() {
                eprintln!("exception: {}", CStr::from_ptr(bytes).to_string_lossy());
            }
            let mut frames = [std::ptr::null_mut(); 48];
            let count = backtrace(frames.as_mut_ptr(), 48);
            backtrace_symbols_fd(frames.as_ptr(), count, 2);
            exception
        }
        objc_setExceptionPreprocessor(report);
    }

    const SCENARIO: &str = "MIKUI_COMMAND_SCENARIO";

    fn node(id: u64, name: &str) -> AccessibilityNode {
        AccessibilityNode {
            id,
            parent: None,
            role: AccessibilityRole::StaticText,
            name: Some(name.to_owned()),
            help: None,
            bounds: [10.0, 10.0 * id as f64, 200.0, 10.0],
            enabled: true,
            focusable: false,
            pressable: false,
        }
    }

    /// The elements, in the order of their nodes.
    unsafe fn elements(window: &AppKitWindow) -> Vec<Id> {
        let view = window.content_view().as_raw().as_ptr();
        let children: Id = query(view, c"accessibilityChildren");
        let count: usize = query(children, c"count");
        (0..count)
            .map(|index| pass(children, c"objectAtIndex:", index))
            .collect()
    }

    unsafe fn selected(element: Id) -> (Option<String>, (usize, usize)) {
        let range: NsRange = query(element, c"accessibilitySelectedTextRange");
        (
            string(query(element, c"accessibilitySelectedText")),
            (range.location, range.length),
        )
    }

    fn answer(text: &str, location: usize, length: usize) -> (Option<String>, (usize, usize)) {
        (Some(text.to_owned()), (location, length))
    }

    unsafe fn selections() {
        let owned = window("Selections");
        let attachment = AccessibilityAttachment::attach(&owned).unwrap();
        // An emoji is two UTF-16 units; the accented letter is two bytes.
        let text = "é 😀 abc";
        let nodes = [
            node(1, text),
            node(2, "Héading"),
            node(3, "untouched"),
            node(4, "no entry"),
            node(5, "Field"),
            node(6, "é"),
        ];
        let values = HashMap::from([
            (2, AccessibilityValue::Heading(2)),
            (5, AccessibilityValue::TextField("typed".into())),
        ]);
        let publish = |nodes: &[AccessibilityNode], ranges: &[(u64, Range<usize>)]| {
            attachment.invalidate();
            let values = values
                .iter()
                .filter(|(id, _)| nodes.iter().any(|node| node.id == **id))
                .map(|(id, value)| (*id, value.clone()))
                .collect();
            assert!(attachment.publish_with_selection(
                attachment.generation().unwrap(),
                nodes.to_vec(),
                None,
                values,
                HashMap::new(),
                ranges.iter().cloned().collect(),
            ));
            let posts = SELECTION_POSTS.with(RefCell::take);
            let elements = elements(&owned);
            posts
                .iter()
                .map(|target| {
                    let at = elements.iter().position(|element| element == target);
                    nodes[at.unwrap()].id
                })
                .collect::<Vec<_>>()
        };
        let after_emoji = text.find("abc").unwrap();
        let heading = "Héading".len();
        let ranges = [
            (1, after_emoji..after_emoji + 2),
            (2, 0..heading),
            (3, 0..0),
            (5, 0..3),
            // Inside a character: no answer rather than a wrong one.
            (6, 0..1),
        ];
        assert_eq!(publish(&nodes, &ranges), [0u64; 0], "new elements");
        let live = elements(&owned);
        assert_eq!(selected(live[0]), answer("ab", 5, 2));
        assert_eq!(selected(live[1]), answer("Héading", 0, 7));
        assert_eq!(selected(live[2]), answer("", 0, 0));
        for element in &live[3..] {
            assert_eq!(selected(*element), (None, (0, 0)));
        }
        assert_eq!(
            string(query(live[0], c"accessibilityValue")).as_deref(),
            Some(text)
        );
        assert_eq!(
            string(query(live[1], c"accessibilityLabel")).as_deref(),
            Some("Héading")
        );
        for setter in [
            c"setAccessibilitySelectedText:",
            c"setAccessibilitySelectedTextRange:",
        ] {
            let allowed: Bool = pass(
                live[0],
                c"isAccessibilitySelectorAllowed:",
                selector(setter),
            );
            assert!(!yes(allowed));
        }
        for attribute in [c"AXSelectedText", c"AXSelectedTextRange"] {
            let settable: Bool = pass(
                live[0],
                c"accessibilityIsAttributeSettable:",
                ns_string(attribute),
            );
            assert!(!yes(settable));
        }

        assert_eq!(publish(&nodes, &ranges), [0u64; 0], "unchanged");
        let mut changed = ranges.clone();
        changed[0].1 = after_emoji..text.len();
        changed[2].1 = 0..2;
        assert_eq!(publish(&nodes, &changed), [1, 3]);
        assert_eq!(selected(elements(&owned)[0]), answer("abc", 5, 3));
        assert_eq!(publish(&nodes, &changed), [0u64; 0], "once");
        let cleared = [(1, 0..0), (2, 0..0), (3, 0..0)];
        assert_eq!(publish(&nodes, &cleared), [1, 2, 3]);
        assert_eq!(selected(elements(&owned)[0]), answer("", 0, 0));
        assert_eq!(publish(&nodes, &cleared), [0u64; 0]);
        // An element that loses its answer says so too, one that leaves cannot.
        assert_eq!(publish(&nodes, &ranges), [1, 2]);
        assert_eq!(publish(&nodes[1..], &[]), [2]);
        assert_eq!(selected(elements(&owned)[0]), (None, (0, 0)));

        // A publication without selections answers as before.
        attachment.invalidate();
        assert!(attachment.publish(attachment.generation().unwrap(), vec![node(1, text)], None));
        assert_eq!(selected(elements(&owned)[0]), (None, (0, 0)));
    }

    pub fn run() {
        if let Ok(scenario) = std::env::var(SCENARIO) {
            unsafe {
                report_exceptions();
                driven(&scenario);
            }
            return;
        }
        unsafe {
            commands();
            menus();
            selections();
        }
        for scenario in ["order", "close", "panic"] {
            drive(scenario);
        }
        println!("macos_window_commands: commands, menu items and selected text passed");
    }
}

fn main() {
    #[cfg(target_os = "macos")]
    appkit::run();
    #[cfg(not(target_os = "macos"))]
    println!("macos_window_commands: unsupported platform; no AppKit checks ran");
}
