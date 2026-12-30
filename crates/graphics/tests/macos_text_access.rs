//! A client's writes into text fields through the shipped AppKit
//! accessibility owner (#1394): what the app's tree holds, what is reported,
//! and what the live elements answer and post after the turn. AppKit needs the
//! process main thread.
#[cfg(target_os = "macos")]
mod appkit {
    use mikui_core::components::input_otp::InputOtp;
    use mikui_core::components::{
        AlertDialog, Button, Combobox, Mikui, ScrollArea, TextField, TextFieldKind, Textarea,
    };
    use mikui_core::platform::{apply_composition, CompositionEvent};
    use mikui_graphics::app::{AppKitAccessibility, AppKitFrame, AppKitRetainedInput};
    use mikui_graphics::{WgpuApp, WgpuRendererRegistry};
    use mikui_native::appkit::AppKitWindow;
    use mikui_runtime::{NodeId, NodeKind};
    use std::cell::RefCell;
    use std::ffi::{c_char, c_void, CStr};
    use std::rc::Rc;
    use std::sync::OnceLock;

    type Id = *mut c_void;
    type Sel = *const c_void;
    #[cfg(target_arch = "aarch64")]
    type Bool = bool;
    #[cfg(target_arch = "x86_64")]
    type Bool = i8;

    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq)]
    struct Range {
        location: usize,
        length: usize,
    }

    const NOT_FOUND: usize = isize::MAX as usize;

    #[link(name = "objc")]
    extern "C" {
        fn sel_registerName(name: *const c_char) -> Sel;
        fn objc_getClass(name: *const c_char) -> Id;
        fn objc_msgSend();
        fn object_getClass(object: Id) -> Id;
        fn object_setClass(object: Id, class: Id) -> Id;
        fn objc_allocateClassPair(superclass: Id, name: *const c_char, extra_bytes: usize) -> Id;
        fn objc_registerClassPair(class: Id);
        fn class_addMethod(class: Id, name: Sel, imp: *const c_void, types: *const c_char) -> Bool;
        fn dlsym(handle: Id, symbol: *const c_char) -> Id;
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

    unsafe fn pass_two<A, B>(object: Id, name: &CStr, first: A, second: B) {
        let send: unsafe extern "C" fn(Id, Sel, A, B) =
            std::mem::transmute(objc_msgSend as *const ());
        send(object, selector(name), first, second)
    }

    unsafe fn pass_three<A, B, C>(object: Id, name: &CStr, first: A, second: B, third: C) {
        let send: unsafe extern "C" fn(Id, Sel, A, B, C) =
            std::mem::transmute(objc_msgSend as *const ());
        send(object, selector(name), first, second, third)
    }

    unsafe fn ns(text: &str) -> Id {
        let text = std::ffi::CString::new(text).unwrap();
        pass(
            objc_getClass(c"NSString".as_ptr()),
            c"stringWithUTF8String:",
            text.as_ptr(),
        )
    }

    unsafe fn string(object: Id) -> Option<String> {
        if object.is_null() {
            return None;
        }
        let bytes: *const c_char = query(object, c"UTF8String");
        Some(CStr::from_ptr(bytes).to_str().unwrap().to_owned())
    }

    thread_local! {
        static POSTED: RefCell<Vec<(usize, String)>> = const { RefCell::new(Vec::new()) };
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
        POSTED.with(|posted| posted.borrow_mut().push((target as usize, name)));
        post(target, notification);
    }

    unsafe extern "C" fn visible(_: Id, _: Sel) -> usize {
        1 << 1
    }

    /// A window that says it is visible, so that frames are published.
    unsafe fn report_visible(window: Id) -> Id {
        static CLASS: OnceLock<usize> = OnceLock::new();
        let class = *CLASS.get_or_init(|| {
            let name = c"MikuiTextAccessTestWindow".as_ptr();
            let class = objc_allocateClassPair(object_getClass(window), name, 0);
            assert!(!class.is_null());
            let types = c"Q@:".as_ptr();
            let imp = visible as *const c_void;
            class_addMethod(class, selector(c"occlusionState"), imp, types);
            objc_registerClassPair(class);
            class as usize
        });
        object_setClass(window, class as Id)
    }

    type Reports = Rc<RefCell<Vec<(&'static str, String)>>>;

    fn log(reports: &Reports, name: &'static str) -> impl Fn(String) + 'static {
        let reports = reports.clone();
        move |text| reports.borrow_mut().push((name, text))
    }

    struct Page<'w> {
        window: &'w AppKitWindow,
        owner: AppKitAccessibility<'w>,
        core: Rc<RefCell<Mikui>>,
        reports: Reports,
        own_class: Id,
    }

    impl<'w> Page<'w> {
        fn new(window: &'w AppKitWindow, build: impl FnOnce(&Reports) -> Mikui) -> Self {
            let reports = Reports::default();
            let core = build(&reports);
            let app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
            let core = app.core().unwrap().clone();
            let own_class = unsafe { report_visible(window.as_raw().as_ptr()) };
            assert!(!window.is_occluded());
            let mut owner = AppKitAccessibility::new(window, app);
            assert!(owner.set_enabled(true));
            let mut page = Self {
                window,
                owner,
                core,
                reports,
                own_class,
            };
            page.turn();
            page.forget();
            page
        }

        fn turn(&mut self) -> AppKitFrame {
            let frame = self.owner.redraw(|_| true);
            assert!(frame.published);
            frame
        }

        /// Drop what was reported and posted so far.
        fn forget(&self) {
            self.reports.borrow_mut().clear();
            POSTED.with(RefCell::take);
        }

        fn node(&self, at: usize) -> NodeId {
            let core = self.core.borrow();
            let tree = core.tree();
            tree.get(tree.root()).unwrap().children[at]
        }

        /// The live element with this name.
        fn element(&self, name: &str) -> Id {
            self.find(name)
                .unwrap_or_else(|| panic!("no element {name}"))
        }

        fn find(&self, name: &str) -> Option<Id> {
            unsafe fn find(element: Id, name: &str) -> Option<Id> {
                let children: Id = query(element, c"accessibilityChildren");
                if children.is_null() {
                    return None;
                }
                (0..query::<usize>(children, c"count")).find_map(|at| {
                    let child: Id = pass(children, c"objectAtIndex:", at);
                    if string(query(child, c"accessibilityLabel")).as_deref() == Some(name) {
                        Some(child)
                    } else {
                        find(child, name)
                    }
                })
            }
            let view = self.window.content_view().as_raw().as_ptr();
            unsafe { find(view, name) }
        }

        fn set_value(&self, name: &str, text: &str) {
            unsafe { pass(self.element(name), c"setAccessibilityValue:", ns(text)) }
        }

        fn set_selected_text(&self, name: &str, text: &str) {
            unsafe {
                pass(
                    self.element(name),
                    c"setAccessibilitySelectedText:",
                    ns(text),
                )
            }
        }

        fn set_range(&self, name: &str, location: usize, length: usize) {
            let range = Range { location, length };
            let element = self.element(name);
            unsafe { pass(element, c"setAccessibilitySelectedTextRange:", range) }
        }

        fn value(&self, name: &str) -> String {
            unsafe { string(query(self.element(name), c"accessibilityValue")) }.unwrap_or_default()
        }

        fn selected(&self, name: &str) -> (Range, String) {
            let element = self.element(name);
            unsafe {
                (
                    query(element, c"accessibilitySelectedTextRange"),
                    string(query(element, c"accessibilitySelectedText")).unwrap_or_default(),
                )
            }
        }

        fn role(&self, name: &str) -> String {
            unsafe { string(query(self.element(name), c"accessibilityRole")) }.unwrap()
        }

        /// The value and selection notifications of an element since the last
        /// call of [Self::forget].
        fn posted(&self, name: &str) -> (usize, usize) {
            let element = self.element(name) as usize;
            POSTED.with(|posted| {
                let count = |kind: &str| {
                    let posted = posted.borrow();
                    let of = posted
                        .iter()
                        .filter(|(target, name)| *target == element && name == kind);
                    of.count()
                };
                (count("AXValueChanged"), count("AXSelectedTextChanged"))
            })
        }

        fn reported(&self) -> Vec<(&'static str, String)> {
            self.reports.borrow().clone()
        }

        fn text(&self, id: NodeId) -> String {
            match &self.core.borrow().tree().get(id).unwrap().kind {
                NodeKind::TextField(field) => field.value.clone(),
                NodeKind::Custom { props, .. } => props["value"].as_str().unwrap().to_owned(),
                _ => panic!("an editor"),
            }
        }

        fn finish(mut self) {
            self.owner.set_enabled(false);
            drop(self.owner);
            unsafe { object_setClass(self.window.as_raw().as_ptr(), self.own_class) };
        }
    }

    fn range(location: usize, length: usize) -> Range {
        Range { location, length }
    }

    fn window() -> AppKitWindow {
        AppKitWindow::new("Text access", [100.0, 100.0], [480.0, 640.0])
    }

    fn editors(reports: &Reports) -> Mikui {
        let picked = log(reports, "picked");
        let code = log(reports, "Code");
        Mikui::new()
            .child(
                TextField::new("one")
                    .accessible_name("Name")
                    .on_change(log(reports, "Name")),
            )
            .child(
                Textarea::new("two")
                    .accessible_name("Notes")
                    .on_change(log(reports, "Notes")),
            )
            .child(
                Combobox::new("Fruit")
                    .item("Apple")
                    .item("Banana")
                    .item("Cherry")
                    .on_select(move |at| picked(at.to_string())),
            )
            .child(
                InputOtp::new(4)
                    .display_slots()
                    .accessible_name("Code")
                    .on_change(move |text| code(text.to_owned())),
            )
            .child(
                TextField::new("")
                    .accessible_name("Find")
                    .kind(TextFieldKind::Search)
                    .on_change(log(reports, "Find")),
            )
            .child(
                TextField::new("é😀")
                    .accessible_name("Secret")
                    .kind(TextFieldKind::Password)
                    .on_change(log(reports, "Secret")),
            )
    }

    /// Open the Alert Dialog of this app.
    fn open_dialog(core: &mut Mikui) {
        let tree = core.tree_mut();
        let trigger = tree.nodes().find(|node| {
            matches!(&node.kind, NodeKind::Custom { type_name, .. }
                if type_name == "alert_dialog_trigger")
        });
        let trigger = trigger.unwrap();
        let (id, NodeKind::Custom { props, .. }) = (trigger.id, &trigger.kind) else {
            unreachable!()
        };
        let mut props = props.clone();
        props["open"] = true.into();
        tree.set_custom_props(id, &props);
    }

    /// Set the value, the range, then the selected text, a turn each.
    fn write_all(page: &mut Page<'_>, name: &'static str, id: NodeId, text: &str) {
        page.forget();
        let before = page.value(name);
        page.set_value(name, text);
        assert!(page.owner.has_pending_commands(), "{name}");
        assert_eq!(page.value(name), before, "{name}: until the turn");
        page.turn();
        assert!(!page.owner.has_pending_commands());
        let end = text.encode_utf16().count();
        assert_eq!(page.text(id), text);
        assert_eq!(page.value(name), text);
        assert_eq!(
            page.selected(name),
            (range(end, 0), String::new()),
            "{name}"
        );
        assert_eq!(page.reported(), [(name, text.to_owned())]);
        assert_eq!(page.posted(name), (1, 1), "{name} value");

        page.forget();
        page.set_value(name, text);
        page.turn();
        assert!(page.reported().is_empty(), "{name}: an equal text");
        assert_eq!(page.posted(name), (0, 0));

        page.set_range(name, 0, 1);
        page.turn();
        let first: String = text.chars().take(1).collect();
        assert_eq!(page.selected(name), (range(0, 1), first.clone()), "{name}");
        assert!(page.reported().is_empty(), "{name}: a selection");
        assert_eq!(page.posted(name), (0, 1), "{name} selection");

        page.forget();
        page.set_selected_text(name, "Z");
        page.turn();
        let after = text.replacen(&first, "Z", 1);
        assert_eq!(page.text(id), after);
        assert_eq!(page.value(name), after);
        assert_eq!(page.selected(name), (range(1, 0), String::new()));
        assert_eq!(page.reported(), [(name, after)]);
        assert_eq!(page.posted(name), (1, 1), "{name} selected text");
    }

    fn each_editor_takes_a_value_a_range_and_a_selected_text() {
        let window = window();
        let mut page = Page::new(&window, editors);
        assert_eq!(page.role("Name"), "AXTextField");
        assert_eq!(page.role("Notes"), "AXTextArea");
        let (name, notes, find) = (page.node(0), page.node(1), page.node(4));
        write_all(&mut page, "Name", name, "hello");
        write_all(&mut page, "Notes", notes, "first\nsecond\n");
        write_all(&mut page, "Find", find, "needle");

        // Outside the basic plane: two units each.
        page.set_value("Name", "a😀b");
        page.turn();
        page.forget();
        page.set_range("Name", 1, 2);
        page.turn();
        assert_eq!(page.selected("Name"), (range(1, 2), "😀".to_owned()));
        // Inside the pair, past the end, and no place at all.
        for (location, length) in [(2, 0), (1, 1), (0, 9), (9, 0), (NOT_FOUND, 0)] {
            page.set_range("Name", location, length);
            page.turn();
            assert_eq!(page.selected("Name").0, range(1, 2), "{location} {length}");
        }
        assert!(page.reported().is_empty());

        // In order, before one turn: the range only fits the new value.
        page.forget();
        page.set_value("Notes", "a longer text\nof two lines");
        page.set_range("Notes", 14, 2);
        page.set_selected_text("Notes", "on");
        page.turn();
        assert_eq!(page.value("Notes"), "a longer text\non two lines");
        let reported: Vec<_> = page.reported().into_iter().map(|report| report.1).collect();
        assert_eq!(
            reported,
            ["a longer text\nof two lines", "a longer text\non two lines"]
        );
        assert_eq!(page.posted("Notes"), (1, 1));

        // A password shows bullets, and counts in them.
        let secret = page.node(5);
        assert_eq!(page.value("Secret"), "••");
        page.forget();
        page.set_range("Secret", 1, 1);
        page.turn();
        assert_eq!(page.selected("Secret"), (range(1, 1), "•".to_owned()));
        page.set_selected_text("Secret", "xy");
        page.turn();
        assert_eq!(page.text(secret), "éxy");
        assert_eq!(page.value("Secret"), "•••");
        assert_eq!(page.reported(), [("Secret", "éxy".into())]);
        page.forget();
        page.set_value("Secret", "pass");
        page.turn();
        assert_eq!(page.posted("Secret").0, 1);
        assert_eq!(page.text(secret), "pass");
        assert_eq!(page.value("Secret"), "••••");
        assert_eq!(page.reported(), [("Secret", "pass".into())]);
        page.finish();
        println!("macos_text_access: fields, textarea, search and password, passed");
    }

    fn a_closed_combobox_filters_and_opens() {
        let window = window();
        let mut page = Page::new(&window, editors);
        let editor = {
            let combobox = page.node(2);
            let core = page.core.borrow();
            core.tree().get(combobox).unwrap().children[0]
        };
        assert_eq!(page.role("Fruit"), "AXComboBox");
        page.set_value("Fruit", "an");
        page.turn();
        page.turn();
        assert_eq!(page.value("Fruit"), "an");
        assert_eq!(page.text(editor), "an");
        assert_eq!(page.core.borrow().tree().focused_text_field(), None);
        // The open list holds the only option that fits.
        page.element("Banana");
        // Open: the next write filters again.
        page.forget();
        page.set_value("Fruit", "ch");
        page.turn();
        page.turn();
        assert_eq!(page.value("Fruit"), "ch");
        page.element("Cherry");
        page.set_range("Fruit", 0, 2);
        page.turn();
        assert_eq!(page.selected("Fruit"), (range(0, 2), "ch".to_owned()));
        page.set_selected_text("Fruit", "an");
        page.turn();
        page.turn();
        assert_eq!(page.value("Fruit"), "an");
        page.element("Banana");
        assert_eq!(page.core.borrow().tree().focused_text_field(), None);
        assert!(page.reported().is_empty(), "nothing is selected");

        page.finish();
        println!("macos_text_access: combobox, passed");
    }

    fn what_may_not_be_written_is_left_alone() {
        let window = window();
        let mut page = Page::new(&window, |reports| {
            Mikui::new()
                .child(
                    TextField::new("off")
                        .accessible_name("Off")
                        .disabled(true)
                        .on_change(log(reports, "Off")),
                )
                .child(
                    TextField::new("kept")
                        .accessible_name("Kept")
                        .class("readonly")
                        .on_change(log(reports, "Kept")),
                )
                .child(
                    TextField::new("behind")
                        .accessible_name("Behind")
                        .on_change(log(reports, "Behind")),
                )
                .child(
                    Textarea::new("gone")
                        .accessible_name("Gone")
                        .on_change(log(reports, "Gone")),
                )
                .child(AlertDialog::new("Open").description("It asks."))
        });
        for name in ["Off", "Kept"] {
            page.set_value(name, "new");
            page.set_selected_text(name, "new");
            assert!(!page.owner.has_pending_commands(), "{name}");
        }
        page.set_range("Off", 0, 1);
        assert!(!page.owner.has_pending_commands());
        page.set_range("Kept", 0, 2);
        page.turn();
        assert_eq!(page.selected("Kept"), (range(0, 2), "ke".to_owned()));
        assert_eq!(page.value("Kept"), "kept");

        // Removed between the write and the turn.
        let gone = page.node(3);
        page.set_value("Gone", "new");
        let frame = page.owner.update(
            |_| page.core.borrow_mut().tree_mut().remove_nodes(&[gone]),
            |_| true,
        );
        assert!(frame.published);
        assert!(!page.owner.has_pending_commands());

        // A dialog opened between the write and the turn.
        let behind = page.node(2);
        page.set_value("Behind", "new");
        let frame = page
            .owner
            .update(|_| open_dialog(&mut page.core.borrow_mut()), |_| true);
        assert!(frame.published);
        assert_eq!(page.text(behind), "behind");
        // And one asked of the field behind the open dialog.
        if page.find("Behind").is_some() {
            page.set_value("Behind", "new");
            assert!(!page.owner.has_pending_commands());
        }
        assert!(page.reported().is_empty());
        page.finish();

        // A tree replaced between the write and the turn.
        let replaced = |reports: &Reports| {
            Mikui::new().child(
                TextField::new("old")
                    .accessible_name("Name")
                    .on_change(log(reports, "Name")),
            )
        };
        let window = self::window();
        let mut page = Page::new(&window, replaced);
        page.set_value("Name", "new");
        let reports = page.reports.clone();
        page.owner
            .update(|_| *page.core.borrow_mut() = replaced(&reports), |_| true);
        assert_eq!(page.text(page.node(0)), "old");
        assert!(page.reported().is_empty());
        page.finish();

        // Also when the replacing turn published nothing.
        let window = self::window();
        let mut page = Page::new(&window, replaced);
        page.set_value("Name", "new");
        let reports = page.reports.clone();
        let core = page.core.clone();
        page.owner
            .update(|_| *core.borrow_mut() = replaced(&reports), |_| false);
        page.turn();
        assert_eq!(page.text(page.node(0)), "old");
        assert!(page.reported().is_empty());
        page.finish();
        println!("macos_text_access: disabled, read-only, modal, removed, replaced, passed");
    }

    /// A turn with what the native input method delivered.
    fn drain<'w>(page: &mut Page<'w>, keyboard: &mut AppKitRetainedInput<'w>) {
        assert!(keyboard.has_edits());
        let frame = page
            .owner
            .redraw_with_input(|app| keyboard.drain_edits(app).unwrap(), |_| true);
        assert!(frame.published);
        page.owner.sync_text_input(keyboard).unwrap();
    }

    fn a_write_during_a_composition_waits_for_its_end() {
        let window = window();
        let mut page = Page::new(&window, editors);
        let (name, notes) = (page.node(0), page.node(1));
        let mut keyboard = AppKitRetainedInput::new(&window);
        keyboard.focus_gained();
        unsafe {
            let yes = Bool::from(true);
            pass::<_, ()>(page.element("Name"), c"setAccessibilityFocused:", yes);
        }
        page.turn();
        page.owner.sync_text_input(&mut keyboard).unwrap();
        page.turn();
        page.owner.sync_text_input(&mut keyboard).unwrap();
        let responder: Id = unsafe { query(window.as_raw().as_ptr(), c"firstResponder") };
        let nowhere = range(NOT_FOUND, 0);
        let mark = |text: &str| unsafe {
            let selected = range(text.encode_utf16().count(), 0);
            let name = c"setMarkedText:selectedRange:replacementRange:";
            pass_three(responder, name, ns(text), selected, nowhere);
        };
        let insert = |text: &str| unsafe {
            pass_two(
                responder,
                c"insertText:replacementRange:",
                ns(text),
                nowhere,
            );
        };

        // Held, and dropped as the text changed.
        mark("に");
        drain(&mut page, &mut keyboard);
        page.forget();
        page.set_value("Name", "tool");
        page.turn();
        assert_eq!(page.text(name), "one");
        assert_eq!(page.value("Name"), "one");
        assert!(page.reported().is_empty());
        insert("日");
        drain(&mut page, &mut keyboard);
        assert_eq!(page.text(name), "one日");
        assert_eq!(page.reported(), [("Name", "one日".into())]);

        // Held, and shown as the composition left no change.
        page.owner.sync_text_input(&mut keyboard).unwrap();
        mark("に");
        drain(&mut page, &mut keyboard);
        page.forget();
        page.set_value("Name", "tool");
        page.turn();
        mark("");
        drain(&mut page, &mut keyboard);
        page.turn();
        assert_eq!(page.text(name), "tool");
        assert_eq!(page.value("Name"), "tool");
        assert_eq!(page.reported(), [("Name", "tool".into())]);

        // A textarea composes in the tree.
        let compose = |page: &mut Page<'_>, event: CompositionEvent| {
            let core = page.core.clone();
            page.owner.update(
                |_| {
                    let mut core = core.borrow_mut();
                    let tree = core.tree_mut();
                    tree.focus_text_field(notes);
                    assert!(apply_composition(tree, &event));
                    while let Some((action, value)) = tree.take_action_report() {
                        tree.fire_action_with(action, value);
                    }
                },
                |_| true,
            );
        };
        let composing = CompositionEvent::Update {
            text: "X".into(),
            selection: None,
        };
        compose(&mut page, composing);
        page.forget();
        assert_eq!(page.value("Notes"), "two");
        assert_eq!(page.selected("Notes").0, range(3, 0));
        page.set_value("Notes", "tool");
        page.turn();
        assert_eq!(page.text(notes), "twoX");
        assert_eq!(page.value("Notes"), "two");
        assert!(page.reported().is_empty());
        compose(&mut page, CompositionEvent::Cancel);
        assert_eq!(page.text(notes), "tool");
        assert_eq!(page.value("Notes"), "tool");
        assert_eq!(page.reported(), [("Notes", "tool".into())]);
        page.finish();
        println!("macos_text_access: writes during a composition, passed");
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct ScreenRect {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    }

    #[cfg(target_arch = "aarch64")]
    unsafe fn rect(object: Id, name: &CStr) -> ScreenRect {
        query(object, name)
    }

    #[cfg(target_arch = "x86_64")]
    unsafe fn rect(object: Id, name: &CStr) -> ScreenRect {
        extern "C" {
            fn objc_msgSend_stret();
        }
        let send: unsafe extern "C" fn(*mut ScreenRect, Id, Sel) =
            std::mem::transmute(objc_msgSend_stret as *const ());
        let mut rect = ScreenRect::default();
        send(&mut rect, object, selector(name));
        rect
    }

    /// Where the input method is told to put its candidates.
    unsafe fn candidate_rect(responder: Id) -> ScreenRect {
        let name = selector(c"firstRectForCharacterRange:actualRange:");
        let nowhere = std::ptr::null_mut::<Range>();
        #[cfg(target_arch = "aarch64")]
        {
            let send: unsafe extern "C" fn(Id, Sel, Range, *mut Range) -> ScreenRect =
                std::mem::transmute(objc_msgSend as *const ());
            send(responder, name, range(0, 0), nowhere)
        }
        #[cfg(target_arch = "x86_64")]
        {
            extern "C" {
                fn objc_msgSend_stret();
            }
            let send: unsafe extern "C" fn(*mut ScreenRect, Id, Sel, Range, *mut Range) =
                std::mem::transmute(objc_msgSend_stret as *const ());
            let mut rect = ScreenRect::default();
            send(&mut rect, responder, name, range(0, 0), nowhere);
            rect
        }
    }

    /// The native input method composes in a textarea, which composes in the
    /// tree.
    fn a_textarea_composes_through_the_native_session() {
        let window = window();
        let mut page = Page::new(&window, editors);
        let notes = page.node(1);
        let mut keyboard = AppKitRetainedInput::new(&window);
        keyboard.focus_gained();
        unsafe {
            let yes = Bool::from(true);
            pass::<_, ()>(page.element("Notes"), c"setAccessibilityFocused:", yes);
        }
        page.turn();
        page.owner.sync_text_input(&mut keyboard).unwrap();
        page.turn();
        page.owner.sync_text_input(&mut keyboard).unwrap();
        page.forget();
        let responder: Id = unsafe { query(window.as_raw().as_ptr(), c"firstResponder") };
        let nowhere = range(NOT_FOUND, 0);
        let mark = |text: &str| unsafe {
            let selected = range(text.encode_utf16().count(), 0);
            let name = c"setMarkedText:selectedRange:replacementRange:";
            pass_three(responder, name, ns(text), selected, nowhere);
        };
        let insert = |text: &str| unsafe {
            pass_two(
                responder,
                c"insertText:replacementRange:",
                ns(text),
                nowhere,
            );
        };
        let before = page.text(notes);
        mark("に");
        drain(&mut page, &mut keyboard);
        mark("日本");
        drain(&mut page, &mut keyboard);
        assert!(page.core.borrow().tree().is_composing(notes));
        assert!(page.text(notes).contains("日本"), "{:?}", page.text(notes));
        assert_eq!(page.value("Notes"), before, "the committed text");
        assert!(page.reported().is_empty());
        insert("日本");
        drain(&mut page, &mut keyboard);
        assert!(!page.core.borrow().tree().is_composing(notes));
        let after = page.text(notes);
        assert_eq!(page.value("Notes"), after);
        assert_eq!(page.reported(), [("Notes", after.clone())]);
        // Cancelled by an empty marked text.
        page.owner.sync_text_input(&mut keyboard).unwrap();
        page.forget();
        mark("に");
        drain(&mut page, &mut keyboard);
        mark("");
        drain(&mut page, &mut keyboard);
        assert_eq!(page.text(notes), after);
        assert!(!page.core.borrow().tree().is_composing(notes));
        assert!(page.reported().is_empty());
        // Cancelled by a window that resigns.
        page.owner.sync_text_input(&mut keyboard).unwrap();
        mark("に");
        drain(&mut page, &mut keyboard);
        keyboard.focus_lost();
        page.owner
            .redraw_with_input(|app| keyboard.apply(app, None), |_| true);
        assert_eq!(page.text(notes), after);
        assert!(!page.core.borrow().tree().is_composing(notes));
        assert!(page.reported().is_empty());
        // The candidates follow the painted caret, to the next line and with
        // the UI scale.
        keyboard.focus_gained();
        unsafe {
            let yes = Bool::from(true);
            pass::<_, ()>(page.element("Notes"), c"setAccessibilityFocused:", yes);
        }
        page.turn();
        page.owner.sync_text_input(&mut keyboard).unwrap();
        let responder: Id = unsafe { query(window.as_raw().as_ptr(), c"firstResponder") };
        let mark = |text: &str| unsafe {
            let selected = range(text.encode_utf16().count(), 0);
            let name = c"setMarkedText:selectedRange:replacementRange:";
            pass_three(responder, name, ns(text), selected, nowhere);
        };
        mark("に");
        drain(&mut page, &mut keyboard);
        let first = unsafe { candidate_rect(responder) };
        mark("に\nに");
        drain(&mut page, &mut keyboard);
        let second = unsafe { candidate_rect(responder) };
        assert!(first.height > 1.0 && second.height == first.height);
        assert!(second.y <= first.y - first.height / 2.0, "a line lower");
        page.owner.update(|app| app.set_ui_scale(1.5), |_| true);
        page.owner.sync_text_input(&mut keyboard).unwrap();
        let scaled = unsafe { candidate_rect(responder) };
        assert!((scaled.height - second.height * 1.5).abs() < 0.5);
        page.finish();
        println!("macos_text_access: a textarea composes, passed");
    }

    /// The text that the native document of this responder has.
    unsafe fn native_text(responder: Id) -> String {
        let send: unsafe extern "C" fn(Id, Sel, Range, *mut Range) -> Id =
            std::mem::transmute(objc_msgSend as *const ());
        let name = selector(c"attributedSubstringForProposedRange:actualRange:");
        let found = send(responder, name, range(0, 1000), std::ptr::null_mut());
        assert!(!found.is_null());
        string(query(found, c"string")).unwrap()
    }

    /// A native edit that the tree does not take as it is leaves the native
    /// document ahead of it: it is written again, and typing goes on.
    fn a_document_that_the_tree_did_not_follow_is_written_again() {
        let window = window();
        let mut page = Page::new(&window, editors);
        let notes = page.node(1);
        let mut keyboard = AppKitRetainedInput::new(&window);
        keyboard.focus_gained();
        unsafe {
            let yes = Bool::from(true);
            pass::<_, ()>(page.element("Notes"), c"setAccessibilityFocused:", yes);
        }
        page.turn();
        page.owner.sync_text_input(&mut keyboard).unwrap();
        page.turn();
        page.owner.sync_text_input(&mut keyboard).unwrap();
        let responder: Id = unsafe { query(window.as_raw().as_ptr(), c"firstResponder") };
        let nowhere = range(NOT_FOUND, 0);
        let insert = |text: &str| unsafe {
            pass_two(
                responder,
                c"insertText:replacementRange:",
                ns(text),
                nowhere,
            );
        };
        let class = |page: &mut Page<'_>, class: &str| {
            let core = page.core.clone();
            let class = class.to_owned();
            page.owner.update(
                |_| {
                    let mut core = core.borrow_mut();
                    core.tree_mut().set_class(notes, &class).unwrap();
                },
                |_| true,
            );
        };

        // Refused: the tree keeps its revision.
        class(&mut page, "readonly");
        page.owner.sync_text_input(&mut keyboard).unwrap();
        insert("x");
        drain(&mut page, &mut keyboard);
        assert_eq!(page.text(notes), "two");
        assert_eq!(unsafe { native_text(responder) }, "two");
        class(&mut page, "");
        page.owner.sync_text_input(&mut keyboard).unwrap();
        insert("!");
        drain(&mut page, &mut keyboard);
        assert_eq!(page.text(notes), "two!");

        // A selection held over a cancel is where the next text goes.
        page.owner.sync_text_input(&mut keyboard).unwrap();
        unsafe {
            let selected = range(1, 0);
            let name = c"setMarkedText:selectedRange:replacementRange:";
            pass_three(responder, name, ns("に"), selected, nowhere);
        }
        drain(&mut page, &mut keyboard);
        page.set_range("Notes", 0, 1);
        page.turn();
        page.owner.sync_text_input(&mut keyboard).unwrap();
        unsafe {
            let selected = range(0, 0);
            let name = c"setMarkedText:selectedRange:replacementRange:";
            pass_three(responder, name, ns(""), selected, nowhere);
        }
        drain(&mut page, &mut keyboard);
        assert_eq!(page.text(notes), "two!");
        insert("T");
        drain(&mut page, &mut keyboard);
        assert_eq!(page.text(notes), "Two!");
        page.finish();
        println!("macos_text_access: a document is written again, passed");
    }

    fn typing_before_and_after_a_write_keeps_the_order() {
        let window = window();
        let mut page = Page::new(&window, editors);
        let name = page.node(0);
        let mut keyboard = AppKitRetainedInput::new(&window);
        keyboard.focus_gained();
        unsafe {
            let yes = Bool::from(true);
            pass::<_, ()>(page.element("Name"), c"setAccessibilityFocused:", yes);
        }
        page.turn();
        page.owner.sync_text_input(&mut keyboard).unwrap();
        page.turn();
        page.owner.sync_text_input(&mut keyboard).unwrap();
        let insert = |text: &str| unsafe {
            let responder: Id = query(window.as_raw().as_ptr(), c"firstResponder");
            let nowhere = range(NOT_FOUND, 0);
            pass_two(
                responder,
                c"insertText:replacementRange:",
                ns(text),
                nowhere,
            );
        };
        // Typed, then written, both before one turn.
        insert("!");
        page.set_selected_text("Name", "?");
        drain(&mut page, &mut keyboard);
        assert_eq!(page.text(name), "one!?");
        // Written, then typed: the host has a turn between, for it is pending.
        page.set_selected_text("Name", "+");
        assert!(page.owner.has_pending_commands());
        page.turn();
        page.owner.sync_text_input(&mut keyboard).unwrap();
        insert("-");
        drain(&mut page, &mut keyboard);
        assert_eq!(page.text(name), "one!?+-");
        page.finish();
        println!("macos_text_access: the order of keys and writes, passed");
    }

    fn a_write_in_an_occluded_window_runs() {
        let window = window();
        let mut page = Page::new(&window, editors);
        let name = page.node(0);
        page.set_value("Name", "hidden");
        unsafe { object_setClass(window.as_raw().as_ptr(), page.own_class) };
        assert!(window.is_occluded());
        assert!(page.owner.has_pending_commands());
        page.owner.redraw(|_| false);
        assert!(!page.owner.has_pending_commands());
        assert_eq!(page.text(name), "hidden");
        assert_eq!(page.reported(), [("Name", "hidden".into())]);
        page.finish();
        println!("macos_text_access: an occluded window, passed");
    }

    /// The editor of a slotted code is transparent: its element is where the
    /// slots are painted, and the slots are not published beside it.
    fn a_slotted_code_is_written() {
        let window = window();
        let mut page = Page::new(&window, editors);
        let code = {
            let root = page.node(3);
            let core = page.core.borrow();
            let tree = core.tree();
            let editor = tree.nodes().find(|node| {
                matches!(node.kind, NodeKind::TextField(_))
                    && std::iter::successors(node.parent, |&id| tree.get(id)?.parent)
                        .any(|id| id == root)
            });
            editor.unwrap().id
        };
        assert_eq!(page.role("Code"), "AXTextField");
        let frame: ScreenRect = unsafe { rect(page.element("Code"), c"accessibilityFrame") };
        assert!(frame.width > 100.0 && frame.height > 20.0);
        // No element for the text of a slot.
        unsafe {
            let parent: Id = query(page.element("Code"), c"accessibilityParent");
            let children: Id = query(parent, c"accessibilityChildren");
            assert_eq!(query::<usize>(children, c"count"), 1);
        }

        page.set_value("Code", "12");
        page.turn();
        assert_eq!(page.text(code), "12");
        assert_eq!(page.value("Code"), "12");
        assert_eq!(page.reported(), [("Code", "12".to_owned())]);
        assert_eq!(page.posted("Code").0, 1);
        assert_eq!(page.core.borrow().tree().focused_text_field(), None);

        // The pattern takes digits only.
        page.forget();
        page.set_value("Code", "ab");
        page.turn();
        assert_eq!(page.text(code), "12");
        assert!(page.reported().is_empty());

        // No more than the four slots, and replaced, not appended.
        page.set_value("Code", "987654");
        page.turn();
        assert_eq!(page.text(code), "9876");
        assert_eq!(page.value("Code"), "9876");
        assert_eq!(page.reported(), [("Code", "9876".to_owned())]);

        page.forget();
        page.set_range("Code", 1, 2);
        page.turn();
        assert_eq!(page.selected("Code"), (range(1, 2), "87".to_owned()));
        page.set_selected_text("Code", "0");
        page.turn();
        assert_eq!(page.text(code), "906");
        assert_eq!(page.reported(), [("Code", "906".to_owned())]);

        unsafe {
            let yes = Bool::from(true);
            pass::<_, ()>(page.element("Code"), c"setAccessibilityFocused:", yes);
        }
        page.turn();
        assert_eq!(page.core.borrow().tree().focused_text_field(), Some(code));
        page.finish();

        // A disabled code has its element, and takes nothing.
        let window = self::window();
        let page = Page::new(&window, |reports| {
            let off = log(reports, "Off");
            Mikui::new().child(
                InputOtp::new(4)
                    .value("12")
                    .disabled(true)
                    .display_slots()
                    .accessible_name("Off")
                    .on_change(move |text| off(text.to_owned())),
            )
        });
        let enabled: Bool = unsafe { query(page.element("Off"), c"isAccessibilityEnabled") };
        assert_eq!(enabled, Bool::from(false));
        page.set_value("Off", "34");
        assert!(!page.owner.has_pending_commands());
        assert_eq!(page.value("Off"), "12");
        assert!(page.reported().is_empty());
        page.finish();

        // Not shown: hidden, transparent as a whole, scrolled away or behind
        // a modal.
        let code = |name: &str| {
            InputOtp::new(4)
                .display_slots()
                .accessible_name(name.to_owned())
        };
        let window = self::window();
        let page = Page::new(&window, |_| {
            let fields = (0..6).map(|_| TextField::new(""));
            let area = fields
                .fold(ScrollArea::new().class("h-24"), ScrollArea::child)
                .child(code("Below"));
            let mut core = Mikui::new()
                .child(code("Shown"))
                .child(code("Hidden").class("hidden"))
                .child(code("Faded"))
                .child(area);
            let tree = core.tree_mut();
            let faded = tree.get(tree.root()).unwrap().children[2];
            tree.set_opacity(faded, 0.0);
            core
        });
        page.element("Shown");
        for name in ["Hidden", "Faded", "Below"] {
            assert!(page.find(name).is_none(), "{name}");
        }
        page.finish();
        let window = self::window();
        let page = Page::new(&window, |_| {
            let mut core = Mikui::new()
                .child(code("Behind"))
                .child(AlertDialog::new("Open").description("It asks."));
            open_dialog(&mut core);
            core
        });
        assert!(page.find("Behind").is_none());
        page.finish();
        println!("macos_text_access: a slotted one-time code, passed");
    }

    /// A turn's input and frame, as the owner runs them: a press is applied, one
    /// for a changed tree is refused, and a focus that stays is not announced
    /// again.
    fn a_press_is_applied_and_focus_is_announced_once() {
        let window = window();
        let presses = Rc::new(std::cell::Cell::new(0));
        let count = presses.clone();
        let mut page = Page::new(&window, |_| {
            Mikui::new()
                .child(Button::new("Go").on_press(move || count.set(count.get() + 1)))
                .child(TextField::new("one").accessible_name("Name"))
        });
        let focus_announced = || {
            POSTED.with(|posted| {
                let posted = posted.borrow();
                let focus = posted
                    .iter()
                    .filter(|(_, name)| name == "AXFocusedUIElementChanged");
                focus.count()
            })
        };
        unsafe {
            let yes = Bool::from(true);
            pass::<_, ()>(page.element("Name"), c"setAccessibilityFocused:", yes);
        }
        assert!(page.turn().action_applied);
        assert_eq!(focus_announced(), 1, "the focus moved");
        page.forget();
        page.turn();
        page.turn();
        assert_eq!(focus_announced(), 0, "it did not");

        let _: Bool = unsafe { query(page.element("Go"), c"accessibilityPerformPress") };
        assert!(page.turn().action_applied);
        assert_eq!(presses.get(), 1);

        let _: Bool = unsafe { query(page.element("Go"), c"accessibilityPerformPress") };
        let button = page.node(0);
        assert!(page
            .core
            .borrow_mut()
            .tree_mut()
            .set_button_label(button, "Stop"));
        assert!(!page.turn().action_applied);
        assert_eq!(presses.get(), 1);
        page.element("Stop");
        page.finish();
        println!("macos_text_access: press and focus announcements, passed");
    }

    pub fn run() {
        a_press_is_applied_and_focus_is_announced_once();
        each_editor_takes_a_value_a_range_and_a_selected_text();
        a_closed_combobox_filters_and_opens();
        a_slotted_code_is_written();
        what_may_not_be_written_is_left_alone();
        a_write_during_a_composition_waits_for_its_end();
        a_textarea_composes_through_the_native_session();
        a_document_that_the_tree_did_not_follow_is_written_again();
        typing_before_and_after_a_write_keeps_the_order();
        a_write_in_an_occluded_window_runs();
    }
}

fn main() {
    #[cfg(target_os = "macos")]
    appkit::run();
    #[cfg(not(target_os = "macos"))]
    println!("macos_text_access: unsupported platform; no AppKit checks ran");
}
