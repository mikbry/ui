//! Writes by assistive technology into the owned window's text editors, and
//! the caret and selection they publish. No window is shown.
#[cfg(target_os = "macos")]
mod appkit {
    use mikui_native::appkit::{
        AccessibilityAction, AccessibilityAttachment, AccessibilityEditor, AccessibilityExtras,
        AccessibilityNode, AccessibilityRole, AccessibilityTextRequest as Request,
        AccessibilityValue as Value, AppKitWindow,
    };
    use std::cell::RefCell;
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

    const fn range(location: usize, length: usize) -> NsRange {
        NsRange { location, length }
    }

    #[link(name = "objc")]
    extern "C" {
        fn objc_getClass(name: *const c_char) -> Id;
        fn sel_registerName(name: *const c_char) -> Sel;
        fn objc_msgSend();
        fn dlsym(handle: Id, symbol: *const c_char) -> Id;
    }

    #[link(name = "AppKit", kind = "framework")]
    extern "C" {
        static NSAccessibilityFocusedAttribute: Id;
        static NSAccessibilityValueAttribute: Id;
        static NSAccessibilitySelectedTextAttribute: Id;
        static NSAccessibilitySelectedTextRangeAttribute: Id;
        static NSAccessibilityValueChangedNotification: Id;
        static NSAccessibilitySelectedTextChangedNotification: Id;
    }

    thread_local! {
        static POSTS: RefCell<Vec<(Id, Id)>> = const { RefCell::new(Vec::new()) };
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
        POSTS.with(|posts| posts.borrow_mut().push((target, notification)));
        post(target, notification);
    }

    /// The value and selection notices since the last call.
    fn notices() -> (Vec<Id>, Vec<Id>) {
        let posts = POSTS.with(RefCell::take);
        let of = |name: Id| {
            posts
                .iter()
                .filter(|post| post.1 == name)
                .map(|post| post.0)
                .collect()
        };
        unsafe {
            (
                of(NSAccessibilityValueChangedNotification),
                of(NSAccessibilitySelectedTextChangedNotification),
            )
        }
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

    unsafe fn pass2<A, B, R>(object: Id, name: &CStr, first: A, second: B) -> R {
        let send: unsafe extern "C" fn(Id, Sel, A, B) -> R =
            std::mem::transmute(objc_msgSend as *const ());
        send(object, selector(name), first, second)
    }

    fn yes(value: Bool) -> bool {
        value != Bool::from(false)
    }

    unsafe fn class(name: &CStr) -> Id {
        objc_getClass(name.as_ptr())
    }

    unsafe fn utf16(units: &[u16]) -> Id {
        let string: Id = query(class(c"NSString"), c"alloc");
        let string: Id = pass2(
            string,
            c"initWithCharacters:length:",
            units.as_ptr(),
            units.len(),
        );
        query(string, c"autorelease")
    }

    unsafe fn ns_string(text: &str) -> Id {
        utf16(&text.encode_utf16().collect::<Vec<_>>())
    }

    unsafe fn string(object: Id) -> Option<String> {
        (!object.is_null()).then(|| {
            let bytes: *const c_char = query(object, c"UTF8String");
            CStr::from_ptr(bytes).to_str().unwrap().to_owned()
        })
    }

    unsafe fn number(value: isize) -> Id {
        pass(class(c"NSNumber"), c"numberWithInteger:", value)
    }

    // The client's three writes, by the setters.
    unsafe fn set_value(element: Id, value: Id) {
        pass::<_, ()>(element, c"setAccessibilityValue:", value);
    }
    unsafe fn replace(element: Id, value: Id) {
        pass::<_, ()>(element, c"setAccessibilitySelectedText:", value);
    }
    unsafe fn select(element: Id, selected: NsRange) {
        pass::<_, ()>(element, c"setAccessibilitySelectedTextRange:", selected);
    }

    /// The same by AppKit's older entry, which takes a range in an NSValue.
    unsafe fn set_attribute(element: Id, value: Id, attribute: Id) {
        pass2::<_, _, ()>(
            element,
            c"accessibilitySetValue:forAttribute:",
            value,
            attribute,
        );
    }
    unsafe fn range_value(selected: NsRange) -> Id {
        pass(class(c"NSValue"), c"valueWithRange:", selected)
    }

    unsafe fn allowed(element: Id, setter: &CStr) -> bool {
        yes(pass(
            element,
            c"isAccessibilitySelectorAllowed:",
            selector(setter),
        ))
    }
    unsafe fn settable(element: Id, attribute: Id) -> bool {
        yes(pass(
            element,
            c"accessibilityIsAttributeSettable:",
            attribute,
        ))
    }

    unsafe fn value(element: Id) -> Option<String> {
        string(query(element, c"accessibilityValue"))
    }
    unsafe fn selected_text(element: Id) -> Option<String> {
        string(query(element, c"accessibilitySelectedText"))
    }
    unsafe fn selected_range(element: Id) -> NsRange {
        query(element, c"accessibilitySelectedTextRange")
    }
    unsafe fn characters(element: Id) -> isize {
        query(element, c"accessibilityNumberOfCharacters")
    }
    unsafe fn role(element: Id) -> String {
        string(query(element, c"accessibilityRole")).unwrap()
    }

    unsafe fn elements(window: &AppKitWindow) -> Vec<Id> {
        let view = window.content_view().as_raw().as_ptr();
        let children: Id = query(view, c"accessibilityChildren");
        let count: usize = query(children, c"count");
        (0..count)
            .map(|index| pass(children, c"objectAtIndex:", index))
            .collect()
    }

    fn node(id: u64) -> AccessibilityNode {
        AccessibilityNode {
            id,
            parent: None,
            role: AccessibilityRole::StaticText,
            name: Some(format!("Editor {id}")),
            help: None,
            bounds: [20.0, 4.0 * id as f64, 100.0, 4.0],
            enabled: true,
            focusable: true,
            pressable: false,
        }
    }

    fn combobox(id: u64) -> AccessibilityNode {
        AccessibilityNode {
            role: AccessibilityRole::Disclosure { expanded: false },
            ..node(id)
        }
    }

    type Item = (AccessibilityNode, Value, Option<AccessibilityEditor>);

    fn editor(id: u64, value: Value, writable: bool, selection: Range<usize>) -> Item {
        let node = match value {
            Value::ComboboxText(_) => combobox(id),
            _ => node(id),
        };
        let editor = AccessibilityEditor::new(writable, selection);
        (node, value, Some(editor))
    }

    fn text(value: &str) -> Value {
        Value::TextField(value.into())
    }

    fn publish(attachment: &AccessibilityAttachment<'_>, items: &[Item]) {
        attachment.invalidate();
        let mut extras = AccessibilityExtras::default();
        for (node, _, editor) in items {
            if let Some(editor) = editor {
                extras.editors.insert(node.id, editor.clone());
            }
        }
        assert!(attachment.publish_with_editors(
            attachment.generation().unwrap(),
            items.iter().map(|item| item.0.clone()).collect(),
            None,
            items
                .iter()
                .map(|item| (item.0.id, item.1.clone()))
                .collect(),
            extras,
        ));
    }

    /// Every case of who may write what, by each way a client has to ask.
    unsafe fn check_who_may_write(window: &AppKitWindow) {
        let attachment = AccessibilityAttachment::attach(window).unwrap();
        let mut disabled = editor(6, text("abc"), true, 0..0);
        disabled.0.enabled = false;
        let mut unrouted = editor(7, text("abc"), true, 0..0);
        unrouted.0.focusable = false;
        let mut undeclared = editor(8, text("abc"), true, 0..0);
        undeclared.2 = None;
        // An entry does not make anything else an editor.
        let slider = Value::Slider {
            min: 0.0,
            value: 1.0,
            max: 2.0,
        };
        let items = [
            editor(1, text("abc"), true, 0..0),
            editor(2, Value::TextArea("a\nb".into()), true, 0..0),
            editor(3, Value::SecureTextField { characters: 3 }, true, 0..0),
            editor(4, Value::ComboboxText("abc".into()), true, 0..0),
            editor(5, text("abc"), false, 0..0),
            disabled,
            unrouted,
            undeclared,
            editor(9, slider, true, 0..0),
        ];
        publish(&attachment, &items);
        let elements = elements(window);
        assert_eq!(role(elements[0]), "AXTextField");
        assert_eq!(role(elements[1]), "AXTextArea");
        assert_eq!(value(elements[1]).as_deref(), Some("a\nb"));
        // What a client may write: the text, and the selection.
        let may = [
            (true, true),
            (true, true),
            (true, true),
            (true, true),
            (false, true),
            (false, false),
            (false, false),
            (false, false),
            (false, false),
        ];
        for ((element, item), (text, selection)) in elements.iter().zip(&items).zip(may) {
            let (element, id) = (*element, item.0.id);
            let before = (value_of(element), selected_range(element));
            assert_eq!(allowed(element, c"setAccessibilityValue:"), text, "{id}");
            assert_eq!(allowed(element, c"setAccessibilitySelectedText:"), text);
            assert_eq!(
                allowed(element, c"setAccessibilitySelectedTextRange:"),
                selection,
                "{id}"
            );
            assert_eq!(settable(element, NSAccessibilityValueAttribute), text);
            assert_eq!(
                settable(element, NSAccessibilitySelectedTextAttribute),
                text
            );
            assert_eq!(
                settable(element, NSAccessibilitySelectedTextRangeAttribute),
                selection
            );
            for setter in [
                c"setAccessibilityMinValue:",
                c"setAccessibilityMaxValue:",
                c"setAccessibilitySelectedTextRanges:",
                c"setAccessibilityVisibleCharacterRange:",
                c"setAccessibilityNumberOfCharacters:",
            ] {
                assert!(!allowed(element, setter), "{setter:?}");
            }

            let mut expected = Vec::new();
            if text {
                expected.push((id, Request::SetValue("new".into())));
                expected.push((id, Request::ReplaceSelection("typed".into())));
            }
            if selection {
                expected.push((
                    id,
                    Request::SetSelection {
                        location: 1,
                        length: 2,
                    },
                ));
            }
            window.take_redraw_request();
            set_value(element, ns_string("new"));
            replace(element, ns_string("typed"));
            select(element, range(1, 2));
            assert_eq!(window.take_redraw_request(), selection, "{id}");
            assert_eq!(attachment.has_text_requests(), selection);
            assert_eq!(attachment.take_text_requests(), expected, "{id}");
            assert!(!attachment.has_text_requests());

            set_attribute(element, ns_string("new"), NSAccessibilityValueAttribute);
            set_attribute(
                element,
                ns_string("typed"),
                NSAccessibilitySelectedTextAttribute,
            );
            set_attribute(
                element,
                range_value(range(1, 2)),
                NSAccessibilitySelectedTextRangeAttribute,
            );
            assert_eq!(attachment.take_text_requests(), expected, "older, {id}");
            // Nothing is written before the host publishes again.
            assert_eq!((value_of(element), selected_range(element)), before);
        }

        // Off the main thread nothing is done.
        let element = elements[0] as usize;
        std::thread::spawn(move || set_value(element as Id, ns_string("elsewhere")))
            .join()
            .unwrap();
        assert!(!attachment.has_text_requests());
        assert_eq!(value(elements[0]).as_deref(), Some("abc"));
    }

    /// The value as text, whatever its kind.
    unsafe fn value_of(element: Id) -> Option<String> {
        let value: Id = query(element, c"accessibilityValue");
        (!value.is_null())
            .then(|| string(query(value, c"description")))
            .flatten()
    }

    /// The older entry writes nothing into an element that is not published.
    unsafe fn check_retired_element(window: &AppKitWindow) {
        let attachment = AccessibilityAttachment::attach(window).unwrap();
        publish(&attachment, &[editor(1, text("abc"), true, 1..1)]);
        let element: Id = query(elements(window)[0], c"retain");
        let write = || {
            let before = (
                value_of(element),
                selected_text(element),
                selected_range(element),
            );
            set_attribute(element, ns_string("late"), NSAccessibilityValueAttribute);
            set_attribute(
                element,
                ns_string("late"),
                NSAccessibilitySelectedTextAttribute,
            );
            set_attribute(
                element,
                range_value(range(2, 1)),
                NSAccessibilitySelectedTextRangeAttribute,
            );
            let after = (
                value_of(element),
                selected_text(element),
                selected_range(element),
            );
            assert_eq!(after, before);
        };
        attachment.invalidate();
        write();
        assert_eq!(attachment.take_text_requests(), []);
        drop(attachment);
        write();
        query::<()>(element, c"release");
    }

    unsafe fn check_what_is_refused(window: &AppKitWindow) {
        let attachment = AccessibilityAttachment::attach(window).unwrap();
        publish(&attachment, &[editor(1, text("abc"), true, 1..1)]);
        let element = elements(window)[0];
        window.take_redraw_request();
        let long = "a".repeat(64 * 1024 + 1);
        // Few enough units, but too many bytes.
        let wide = "€".repeat(30_000);
        let refused = [
            std::ptr::null_mut(),
            number(7),
            utf16(&[0x61, 0xD800]),
            utf16(&[0xDC00]),
            ns_string(&long),
            ns_string(&wide),
        ];
        for bad in refused {
            set_value(element, bad);
            replace(element, bad);
            set_attribute(element, bad, NSAccessibilityValueAttribute);
            set_attribute(element, bad, NSAccessibilitySelectedTextAttribute);
        }
        let none = isize::MAX as usize;
        for bad in [
            range(none, 0),
            range(usize::MAX, 1),
            range(1, usize::MAX),
            range(1, none),
            range(none - 1, 2),
        ] {
            select(element, bad);
            set_attribute(
                element,
                range_value(bad),
                NSAccessibilitySelectedTextRangeAttribute,
            );
        }
        for bad in [std::ptr::null_mut(), number(1), ns_string("{1, 1}")] {
            set_attribute(element, bad, NSAccessibilitySelectedTextRangeAttribute);
        }
        set_attribute(element, ns_string("x"), ns_string("AXUnknown"));
        assert_eq!(attachment.take_text_requests(), []);
        assert!(!window.take_redraw_request());
        assert_eq!(value(element).as_deref(), Some("abc"));
        assert_eq!(selected_range(element), range(1, 0));
        set_attribute(element, number(1), NSAccessibilityFocusedAttribute);
        assert_eq!(
            attachment.take_action(),
            Some((1, AccessibilityAction::Focus))
        );

        // An attributed string gives its text, and a range may lie outside.
        let attributed: Id = query(class(c"NSAttributedString"), c"alloc");
        let attributed: Id = pass(attributed, c"initWithString:", ns_string("é👍"));
        set_value(element, query(attributed, c"autorelease"));
        replace(element, ns_string(""));
        select(element, range(500, 500));
        let taken = attachment.take_text_requests();
        assert_eq!(
            taken,
            [
                (1, Request::SetValue("é👍".into())),
                (1, Request::ReplaceSelection(String::new())),
                (
                    1,
                    Request::SetSelection {
                        location: 500,
                        length: 500
                    }
                ),
            ]
        );
        let shown = format!("{taken:?}");
        assert!(!shown.contains('é') && shown.contains("500"), "{shown}");
    }

    unsafe fn check_queue(window: &AppKitWindow) {
        let attachment = AccessibilityAttachment::attach(window).unwrap();
        let items = [
            editor(1, text("abc"), true, 0..0),
            editor(2, text("def"), true, 0..0),
        ];
        publish(&attachment, &items);
        let both = elements(window);
        let [first, second] = [both[0], both[1]];
        // In order across editors, with nothing merged.
        select(first, range(0, 1));
        set_value(second, ns_string("x"));
        set_value(second, ns_string("x"));
        replace(first, ns_string("y"));
        let expected = [
            (
                1,
                Request::SetSelection {
                    location: 0,
                    length: 1,
                },
            ),
            (2, Request::SetValue("x".into())),
            (2, Request::SetValue("x".into())),
            (1, Request::ReplaceSelection("y".into())),
        ];
        assert_eq!(attachment.take_text_requests(), expected);

        // The first 64 wait, and later ones are refused.
        for index in 0..70 {
            replace(first, ns_string(&index.to_string()));
        }
        let taken = attachment.take_text_requests();
        assert_eq!(taken.len(), 64);
        for (index, request) in taken.into_iter().enumerate() {
            assert_eq!(request, (1, Request::ReplaceSelection(index.to_string())));
        }

        // A new frame and a new geometry keep them, but not a press or focus.
        set_value(first, ns_string("kept"));
        pass::<_, ()>(first, c"setAccessibilityFocused:", Bool::from(true));
        attachment.invalidate();
        window.set_content_size([401.0, 241.0]);
        attachment.invalidate_between_frames();
        assert!(attachment.has_text_requests());
        assert!(attachment.take_action().is_none());
        publish(&attachment, &items);
        assert_eq!(
            attachment.take_text_requests(),
            [(1, Request::SetValue("kept".into()))]
        );

        // Nothing after detach, from an element a client still holds.
        let held: Id = query(first, c"retain");
        set_value(held, ns_string("dropped"));
        drop(attachment);
        set_value(held, ns_string("late"));
        let attachment = AccessibilityAttachment::attach(window).unwrap();
        assert!(!attachment.has_text_requests());
        assert_eq!(attachment.take_text_requests(), []);

        // And nothing after close.
        publish(&attachment, &items);
        let element = elements(window)[0];
        let element: Id = query(element, c"retain");
        set_value(element, ns_string("dropped"));
        window.close();
        set_value(element, ns_string("late"));
        assert!(!attachment.has_text_requests());
        assert_eq!(attachment.take_text_requests(), []);
        query::<()>(held, c"release");
        query::<()>(element, c"release");
    }

    unsafe fn check_caret_and_notices(window: &AppKitWindow) {
        let attachment = AccessibilityAttachment::attach(window).unwrap();
        let area =
            |value: &str, selection| [editor(1, Value::TextArea(value.into()), true, selection)];
        notices();
        // A new element reports nothing. The pair counts two units.
        publish(&attachment, &area("👍\nab", 5..5));
        assert_eq!(notices(), (vec![], vec![]));
        let element = elements(window)[0];
        assert_eq!(selected_range(element), range(3, 0));
        assert_eq!(selected_text(element).as_deref(), Some(""));
        assert_eq!(characters(element), 5);

        publish(&attachment, &area("👍\nab", 5..5));
        assert_eq!(notices(), (vec![], vec![]), "nothing changed");
        // The caret alone.
        publish(&attachment, &area("👍\nab", 6..6));
        assert_eq!(notices(), (vec![], vec![element]));
        assert_eq!(selected_range(element), range(4, 0));
        // A selection.
        publish(&attachment, &area("👍\nab", 0..6));
        assert_eq!(notices(), (vec![], vec![element]));
        assert_eq!(selected_range(element), range(0, 4));
        assert_eq!(selected_text(element).as_deref(), Some("👍\na"));
        publish(&attachment, &area("👍\nab", 7..7));
        assert_eq!(notices(), (vec![], vec![element]));
        // A typed character: one of each.
        publish(&attachment, &area("👍\nabc", 8..8));
        assert_eq!(notices(), (vec![element], vec![element]));
        assert_eq!(characters(element), 6);
        // A text that changes away from the caret.
        publish(&attachment, &area("👍\nabd", 8..8));
        assert_eq!(notices(), (vec![element], vec![]));
        publish(&attachment, &area("👍\nabd", 8..8));
        assert_eq!(notices(), (vec![], vec![]));

        // A selection that does not fit is left out, and the count is not.
        publish(&attachment, &area("👍", 2..2));
        assert_eq!(selected_text(element), None);
        assert_eq!(selected_range(element), range(0, 0));
        assert_eq!(characters(element), 2);

        // An element that stops being an editor keeps none of this.
        publish(&attachment, &area("abc", 0..2));
        let mut plain = editor(1, text("abc"), true, 0..0);
        plain.2 = None;
        publish(&attachment, &[plain]);
        assert_eq!(selected_text(element), None);
        assert_eq!(characters(element), 0);
    }

    unsafe fn check_password(window: &AppKitWindow) {
        let attachment = AccessibilityAttachment::attach(window).unwrap();
        let secure = |characters, selection| {
            [editor(
                1,
                Value::SecureTextField { characters },
                true,
                selection,
            )]
        };
        // The host counts characters: a pair is one bullet.
        publish(&attachment, &secure(4, 1..3));
        notices();
        let element = elements(window)[0];
        set_value(element, ns_string("hunter👍"));
        replace(element, ns_string("sesame"));
        set_attribute(
            element,
            ns_string("hunter👍"),
            NSAccessibilityValueAttribute,
        );
        let shown = format!("{:?}", attachment.take_text_requests());
        let check = |element| {
            for attribute in [
                c"accessibilityValue",
                c"accessibilitySelectedText",
                c"accessibilityLabel",
                c"accessibilityHelp",
                c"accessibilityTitle",
                c"accessibilityValueDescription",
                c"accessibilityPlaceholderValue",
            ] {
                let object: Id = query(element, attribute);
                if !object.is_null() {
                    let text = string(query(object, c"description")).unwrap();
                    assert!(!text.contains("hunter") && !text.contains("sesame"));
                }
            }
        };
        check(element);
        assert!(
            !shown.contains("hunter") && !shown.contains("sesame"),
            "{shown}"
        );
        assert_eq!(value(element).as_deref(), Some("••••"));
        assert_eq!(selected_text(element).as_deref(), Some("••"));
        assert_eq!(selected_range(element), range(1, 2));
        assert_eq!(characters(element), 4);
        publish(&attachment, &secure(4, 4..4));
        assert_eq!(notices(), (vec![], vec![element]));
        assert_eq!(selected_range(element), range(4, 0));
        publish(&attachment, &secure(5, 5..5));
        assert_eq!(notices(), (vec![element], vec![element]));
        publish(&attachment, &secure(2, 3..3));
        assert_eq!(selected_text(element), None);
        check(element);
    }

    /// The publication's own writes still reach AppKit for every other role,
    /// on a new element and on one that is published again.
    unsafe fn check_other_values(window: &AppKitWindow) {
        let attachment = AccessibilityAttachment::attach(window).unwrap();
        let leaf = |id, value| {
            let mut item = (node(id), value, None);
            item.0.focusable = false;
            item
        };
        let items = |at: i32| {
            let slider = Value::Slider {
                min: 0.0,
                value: f64::from(at),
                max: 9.0,
            };
            let progress = Value::Progress {
                value: f64::from(at),
                max: 9.0,
            };
            let mut checkbox = (node(2), Value::Checkbox(Some(at > 1)), None);
            checkbox.0.role = AccessibilityRole::Button;
            [
                (node(1), slider, None),
                checkbox,
                leaf(3, Value::Heading(at as u8)),
                leaf(4, progress),
                (combobox(5), Value::ComboboxText(at.to_string()), None),
                leaf(6, text(&at.to_string())),
            ]
        };
        let check = |at: i32, box_at: &str| {
            let elements = elements(window);
            let values: Vec<_> = elements.iter().map(|e| value_of(*e).unwrap()).collect();
            let at = at.to_string();
            assert_eq!(values, [&at, box_at, &at, &at, &at, &at]);
        };
        publish(&attachment, &items(1));
        check(1, "0");
        publish(&attachment, &items(2));
        check(2, "1");
        attachment.invalidate();
        attachment.invalidate_between_frames();
        publish(&attachment, &items(3));
        check(3, "1");

        // A static text's value is its name.
        let mut plain = node(7);
        for name in ["First", "Second"] {
            plain.name = Some(name.into());
            attachment.invalidate();
            assert!(attachment.publish(
                attachment.generation().unwrap(),
                vec![plain.clone()],
                None
            ));
            let element = elements(window)[0];
            assert_eq!(value(element).as_deref(), Some(name));
            assert!(!allowed(element, c"setAccessibilityValue:"));
            set_value(element, ns_string("written"));
            assert_eq!(value(element).as_deref(), Some(name));
            assert!(!attachment.has_text_requests());
        }
    }

    pub fn run() {
        let window = || AppKitWindow::new("Text", [100.0, 100.0], [400.0, 240.0]);
        unsafe {
            let pool: Id = query(class(c"NSAutoreleasePool"), c"new");
            check_who_may_write(&window());
            check_retired_element(&window());
            check_what_is_refused(&window());
            check_queue(&window());
            check_caret_and_notices(&window());
            check_password(&window());
            check_other_values(&window());
            query::<()>(pool, c"drain");
        }
        println!("macos_window_text: writes, caret, selection and notices passed");
    }
}

fn main() {
    #[cfg(target_os = "macos")]
    appkit::run();
    #[cfg(not(target_os = "macos"))]
    println!("macos_window_text: unsupported platform; no AppKit checks ran");
}
