//! Copy and Select all from an Edit menu through the shipped AppKit owner, and
//! the selected text of the elements it publishes. The window stays hidden and
//! the clipboard only records. AppKit needs the process main thread.
#[cfg(target_os = "macos")]
mod appkit {
    use mikui_core::components::{Button, Mikui, Text, TextField, View};
    use mikui_core::error::MikuiError;
    use mikui_core::platform::{PlatformHost, ShareRequest};
    use mikui_graphics::app::AppKitAccessibility;
    use mikui_graphics::appkit_host::{AppKitHost, NoHooks};
    use mikui_graphics::{WgpuApp, WgpuRendererRegistry};
    use mikui_native::appkit::{AppKitApplication, AppKitEvent, AppKitWindow};
    use mikui_native::{install_menu_bar, Menu, MenuBar, MenuItem};
    use mikui_runtime::{AppTree, NodeId, NodeKind};
    use std::cell::{Cell, RefCell};
    use std::ffi::{c_char, c_void, CStr};
    use std::rc::Rc;
    use std::sync::OnceLock;

    type Id = *mut c_void;
    type Sel = *const c_void;
    #[cfg(target_arch = "aarch64")]
    type Bool = bool;
    #[cfg(target_arch = "x86_64")]
    type Bool = i8;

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

    /// A clipboard that only records, so the computer's is left alone.
    #[derive(Default)]
    struct Clipboard(RefCell<Vec<String>>);

    impl PlatformHost for Clipboard {
        fn copy_to_clipboard(&self, text: &str) -> Result<(), MikuiError> {
            self.0.borrow_mut().push(text.to_owned());
            Ok(())
        }

        fn share(&self, _: ShareRequest) -> Result<(), MikuiError> {
            Ok(())
        }
    }

    /// NSWindowOcclusionStateVisible: the owner publishes only presented
    /// frames, and this window is never put on the screen.
    unsafe extern "C" fn visible(_: Id, _: Sel) -> usize {
        1 << 1
    }

    /// Returns the window's own class, to give back before it closes.
    unsafe fn report_visible(window: Id) -> Id {
        static CLASS: OnceLock<usize> = OnceLock::new();
        let class = *CLASS.get_or_init(|| {
            let name = c"MikuiCommandTestWindow".as_ptr();
            let class = objc_allocateClassPair(object_getClass(window), name, 0);
            assert!(!class.is_null());
            let occlusion = selector(c"occlusionState");
            class_addMethod(class, occlusion, visible as *const c_void, c"Q@:".as_ptr());
            objc_registerClassPair(class);
            class as usize
        });
        object_setClass(window, class as Id)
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
        let class = objc_allocateClassPair(own, name.as_ptr(), 0);
        assert!(!class.is_null());
        for &(method, implementation, types) in methods {
            class_addMethod(class, selector(method), implementation, types.as_ptr());
        }
        objc_registerClassPair(class);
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

    /// The Edit menu, with its items' nil targets.
    struct EditMenu(Id);

    impl EditMenu {
        unsafe fn install() -> Self {
            install_menu_bar(
                &MenuBar::new().menu(
                    Menu::new("Edit")
                        .item(MenuItem::copy("Copy"))
                        .item(MenuItem::select_all("Select All")),
                ),
            );
            let bar: Id = query(application(), c"mainMenu");
            let item: Id = pass(bar, c"itemAtIndex:", 0_isize);
            Self(query(item, c"submenu"))
        }

        /// Whether Copy and Select all are enabled.
        unsafe fn enabled(&self) -> (bool, bool) {
            query::<()>(self.0, c"update");
            let enabled = |index: isize| {
                let item: Id = pass(self.0, c"itemAtIndex:", index);
                query::<Bool>(item, c"isEnabled") != Bool::from(false)
            };
            (enabled(0), enabled(1))
        }

        unsafe fn choose(&self, index: isize) {
            query::<()>(self.0, c"update");
            pass::<_, ()>(self.0, c"performActionForItemAtIndex:", index);
        }
    }

    const COPY: isize = 0;
    const SELECT_ALL: isize = 1;

    /// The selected text of each element that answers with one.
    unsafe fn selected(window: &AppKitWindow) -> Vec<String> {
        fn walk(element: Id, found: &mut Vec<String>) {
            unsafe {
                let children: Id = query(element, c"accessibilityChildren");
                if children.is_null() {
                    return;
                }
                for index in 0..query::<usize>(children, c"count") {
                    let child: Id = pass(children, c"objectAtIndex:", index);
                    let text: Id = query(child, c"accessibilitySelectedText");
                    if !text.is_null() {
                        let bytes: *const c_char = query(text, c"UTF8String");
                        found.push(CStr::from_ptr(bytes).to_str().unwrap().to_owned());
                    }
                    walk(child, found);
                }
            }
        }
        let mut found = Vec::new();
        walk(window.content_view().as_raw().as_ptr(), &mut found);
        found
    }

    fn page() -> Mikui {
        Mikui::new().child(
            View::new()
                .class("flex flex-col")
                .selectable(true)
                .child(Text::new("first"))
                .child(Text::new("second"))
                .child(Button::new("Act").on_press(|| {})),
        )
    }

    unsafe fn owner() {
        let core = page();
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        let clipboard = Rc::new(Clipboard::default());
        app.set_platform_host(clipboard.clone());
        let core = app.core().unwrap().clone();
        let button = {
            let core = core.borrow();
            let tree = core.tree();
            let view = tree.get(tree.root()).unwrap().children[0];
            tree.get(view).unwrap().children[2]
        };
        let window = AppKitWindow::new("Commands", [100.0, 100.0], [400.0, 240.0]);
        let raw = window.as_raw().as_ptr();
        let menu = EditMenu::install();
        assert_eq!(menu.enabled(), (false, false), "no owner");
        let own_class = report_visible(raw);
        let keyed = Keyed::new(raw);
        let mut owner = AppKitAccessibility::new(&window, app);
        assert!(owner.set_enabled(true));
        let written = || clipboard.0.borrow().clone();
        let turn = |owner: &mut AppKitAccessibility<'_>| {
            assert!(owner.redraw(|_| true).published);
        };

        turn(&mut owner);
        assert_eq!(menu.enabled(), (false, false), "no container is known");
        assert_eq!(selected(&window), ["", ""]);
        // The focus names the container.
        owner.update(|app| assert!(app.focus_node(button)), |_| true);
        assert_eq!(menu.enabled(), (false, true));

        window.take_redraw_request();
        menu.choose(SELECT_ALL);
        assert!(window.take_redraw_request(), "the command asks for a turn");
        assert_eq!(selected(&window), ["", ""], "not before that turn");
        turn(&mut owner);
        assert_eq!(selected(&window), ["first", "second"]);
        assert_eq!(menu.enabled(), (true, true));

        // One press of Command+C: the menu takes it, and it is copied once.
        assert_eq!(keyed.press(c"c", 8), 0);
        assert_eq!(written(), Vec::<String>::new(), "not before the turn");
        turn(&mut owner);
        turn(&mut owner);
        assert_eq!(written(), ["first\nsecond"]);

        // Both commands before one turn run in order, without accessibility.
        owner.set_enabled(false);
        menu.choose(SELECT_ALL);
        menu.choose(COPY);
        owner.redraw(|_| true);
        assert_eq!(written().len(), 2);

        // A tree that replaces this one does not get its command, although a
        // copy there would write.
        menu.choose(COPY);
        owner.update(|_| *core.borrow_mut() = field_with_range(), |_| true);
        assert_eq!(written().len(), 2);
        assert_eq!(menu.enabled(), (true, true));
        menu.choose(COPY);
        owner.redraw(|_| true);
        assert_eq!(written()[2..], ["abc"]);

        // Nor does a window that closes before the turn.
        menu.choose(COPY);
        drop(keyed);
        object_setClass(raw, own_class);
        window.close();
        owner.redraw(|_| true);
        assert_eq!(written().len(), 3);
        assert_eq!(menu.enabled(), (false, false));
    }

    /// A focused field with all of "abc" selected.
    fn field_with_range() -> Mikui {
        let mut tree = AppTree::new();
        let field = tree
            .push_text_field(tree.root(), "abc", "Name", "w-40 h-12", false, false, None)
            .unwrap();
        tree.set_text_field_value(field, "abc", 3, Some(0));
        tree.focus_text_field(field);
        Mikui::with_tree(tree)
    }

    thread_local! {
        static COVERED: Cell<bool> = const { Cell::new(false) };
    }

    unsafe extern "C" fn occlusion(_: Id, _: Sel) -> usize {
        usize::from(!COVERED.with(Cell::get)) << 1
    }

    unsafe extern "C" fn ignore(_: Id, _: Sel, _: Id) {}
    unsafe extern "C" fn ignore_flag(_: Id, _: Sel, _: Bool) {}
    unsafe extern "C" fn regular(_: Id, _: Sel) -> isize {
        0
    }

    /// Queue a key event behind those already there.
    unsafe fn post(window: Id, kind: usize, flags: usize, key: &CStr, code: u16) {
        #[repr(C)]
        struct Point(f64, f64);
        let number: isize = query(window, c"windowNumber");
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
        let send: unsafe extern "C" fn(Id, Sel, Id, Bool) =
            std::mem::transmute(objc_msgSend as *const ());
        send(
            application(),
            selector(c"postEvent:atStart:"),
            event,
            Bool::from(false),
        );
    }

    const COMMAND: usize = 1 << 20;

    /// What one scenario of the standalone loop starts from and ends with.
    struct Page {
        app: WgpuApp,
        clipboard: Rc<Clipboard>,
        field: Option<NodeId>,
    }

    fn selectable_page() -> Page {
        let (mut app, clipboard) = app(page());
        let button = {
            let core = app.core().unwrap().borrow();
            let tree = core.tree();
            let view = tree.get(tree.root()).unwrap().children[0];
            tree.get(view).unwrap().children[2]
        };
        app.update_frame();
        // The focus names the container.
        assert!(app.focus_node(button));
        Page {
            app,
            clipboard,
            field: None,
        }
    }

    fn filled_field() -> Page {
        let (mut app, clipboard) = app(Mikui::new().child(TextField::new("field value")));
        let field = {
            let core = app.core().unwrap().borrow();
            let tree = core.tree();
            tree.get(tree.root()).unwrap().children[0]
        };
        app.update_frame();
        assert!(app.focus_node(field));
        Page {
            app,
            clipboard,
            field: Some(field),
        }
    }

    fn app(core: Mikui) -> (WgpuApp, Rc<Clipboard>) {
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.set_surface_size(400, 240, 1.0);
        let clipboard = Rc::new(Clipboard::default());
        app.set_platform_host(clipboard.clone());
        (app, clipboard)
    }

    /// Add methods to the class of owned windows, for the rest of the process.
    /// AppKit observes a window through its class, so the window keeps it.
    unsafe fn stage_windows(methods: &[(&CStr, *const c_void, &CStr)]) {
        let class = objc_getClass(c"MikuiNativeWindow".as_ptr());
        assert!(!class.is_null());
        for &(method, implementation, types) in methods {
            let added = class_addMethod(class, selector(method), implementation, types.as_ptr());
            assert_eq!(added, Bool::from(true));
        }
    }

    /// One batch of events through the shipped host and the standalone loop,
    /// with the Edit menu installed. The window is never shown.
    unsafe fn driven(scenario: &str) {
        let get = key_window as *const c_void;
        subclass(
            application(),
            c"MikuiStagedTestApplication",
            &[
                (c"keyWindow", get, c"@@:"),
                (c"_keyWindow", get, c"@@:"),
                (c"activationPolicy", regular as *const c_void, c"q@:"),
                (
                    c"activateIgnoringOtherApps:",
                    ignore_flag as *const c_void,
                    c"v@:B",
                ),
            ],
        );
        let application = AppKitApplication::launch().unwrap();
        let _menu = EditMenu::install();
        let window = AppKitWindow::new("Driven", [100.0, 100.0], [400.0, 240.0]);
        let raw = window.as_raw().as_ptr();
        KEY_WINDOW.with(|key| key.set(raw));
        stage_windows(&[
            (c"isKeyWindow", is_key as *const c_void, c"B@:"),
            (c"occlusionState", occlusion as *const c_void, c"Q@:"),
            (c"makeKeyAndOrderFront:", ignore as *const c_void, c"v@:@"),
        ]);
        let page = if scenario == "copy" {
            selectable_page()
        } else {
            filled_field()
        };
        let core = page.app.core().unwrap().clone();
        let value = |field: NodeId| match &core.borrow().tree().get(field).unwrap().kind {
            NodeKind::TextField(field) => field.value.clone(),
            _ => panic!("not a field"),
        };
        let mut host = AppKitHost::new(&window, page.app).unwrap();
        let (mut step, mut released) = (0, 0);
        application.run(&window, |event| {
            let waiting = matches!(event, AppKitEvent::BeforeWaiting);
            let before = matches!(event, AppKitEvent::BeforeDispatch(_));
            host.handle(event, &mut NoHooks).unwrap();
            // The release that ends a batch reaches the window.
            if before {
                let current: Id = query(self::application(), c"currentEvent");
                released += usize::from(query::<usize>(current, c"type") == 11);
            }
            if !waiting {
                return;
            }
            if step == 0 {
                step = 1;
                if scenario == "covered" {
                    COVERED.with(|covered| covered.set(true));
                }
                // A client's write, then a key: the write is applied first.
                if scenario == "written" {
                    let view = window.content_view().as_raw().as_ptr();
                    let children: Id = query(view, c"accessibilityChildren");
                    let field: Id = query(children, c"firstObject");
                    let string = objc_getClass(c"NSString".as_ptr());
                    let text: Id = pass(string, c"stringWithUTF8String:", c"tool".as_ptr());
                    pass::<_, ()>(field, c"setAccessibilityValue:", text);
                    post(raw, 10, 0, c"x", 7);
                    post(raw, 11, 0, c"z", 6);
                    return;
                }
                // A key that came before the command is applied before it.
                if scenario == "typed" {
                    post(raw, 10, 0, c"x", 7);
                }
                post(raw, 10, COMMAND, c"a", 0);
                if scenario == "copy" || scenario == "typed" {
                    post(raw, 10, COMMAND, c"c", 8);
                } else {
                    post(raw, 10, 0, c"x", 7);
                }
                post(raw, 11, 0, c"z", 6);
            } else if step == 1 && released == 1 {
                step = 2;
                if scenario == "covered" {
                    // Uncovered again, and another event to draw after.
                    COVERED.with(|covered| covered.set(false));
                    window.request_redraw();
                    post(raw, 11, 0, c"z", 6);
                    return;
                }
                window.close();
            } else if step == 2 && released == 2 {
                step = 3;
                window.close();
            }
        });
        host.finish();
        match page.field {
            Some(_) if scenario == "typed" => {
                assert_eq!(*page.clipboard.0.borrow(), ["field valuex"]);
            }
            Some(field) if scenario == "written" => assert_eq!(value(field), "toolx"),
            None => assert_eq!(*page.clipboard.0.borrow(), ["first\nsecond"]),
            Some(field) => assert_eq!(value(field), "x", "{scenario}"),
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

    /// Run one scenario of [driven] in its own process: an application is run
    /// once. A scenario that hangs is ended. Returns whether it passed.
    fn drive(scenario: &str) -> bool {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .env(SCENARIO, scenario)
            .spawn()
            .unwrap();
        let limit = std::time::Instant::now() + std::time::Duration::from_secs(60);
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                return status.success();
            }
            if std::time::Instant::now() > limit {
                child.kill().unwrap();
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    pub fn run() {
        if let Ok(scenario) = std::env::var(SCENARIO) {
            unsafe {
                report_exceptions();
                driven(&scenario);
            }
            return;
        }
        unsafe { owner() };
        let instance = wgpu::Instance::default();
        match pollster::block_on(instance.request_adapter(&Default::default())) {
            Ok(_) => {
                let failed: Vec<_> = ["copy", "letter", "covered", "typed", "written"]
                    .into_iter()
                    .filter(|scenario| !drive(scenario))
                    .collect();
                assert!(failed.is_empty(), "failed: {failed:?}");
            }
            Err(error) => println!("macos_text_commands: no GPU adapter ({error}); no loop checks"),
        }
        println!("macos_text_commands: menu commands and selected text passed");
    }
}

fn main() {
    #[cfg(target_os = "macos")]
    appkit::run();
    #[cfg(not(target_os = "macos"))]
    println!("macos_text_commands: unsupported platform; no AppKit checks ran");
}
