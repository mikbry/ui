//! Exercise the public window API on AppKit's main thread.
#[cfg(target_os = "macos")]
mod appkit {
    use mikui_native::appkit::{
        AccessibilityAction, AccessibilityAttachment, AccessibilityControls, AccessibilityNode,
        AccessibilityRole, AccessibilityValue, AppKitWindow,
    };
    use std::cell::{Cell, RefCell};
    use std::ffi::{c_char, c_void, CStr};
    use std::sync::OnceLock;

    type Id = *mut c_void;
    type Sel = *const c_void;
    #[cfg(target_arch = "aarch64")]
    type Bool = bool;
    #[cfg(target_arch = "x86_64")]
    type Bool = i8;

    extern "C" {
        fn objc_getClass(name: *const c_char) -> Id;
        fn object_getClass(object: Id) -> Id;
        fn object_setClass(object: Id, class: Id) -> Id;
        fn objc_allocateClassPair(superclass: Id, name: *const c_char, extra_bytes: usize) -> Id;
        fn objc_registerClassPair(class: Id);
        fn class_addMethod(class: Id, name: Sel, imp: *const c_void, types: *const c_char) -> Bool;
        fn sel_registerName(name: *const c_char) -> Sel;
        fn objc_msgSend();
        fn dlsym(handle: Id, symbol: *const c_char) -> Id;
        static NSAccessibilityLayoutChangedNotification: Id;
        static NSAccessibilityValueChangedNotification: Id;
        static NSAccessibilityFocusedUIElementChangedNotification: Id;
        static NSAccessibilityFocusedAttribute: Id;
        static NSAccessibilityValueAttribute: Id;
        static NSWindowDidChangeBackingPropertiesNotification: Id;
        static NSWindowDidChangeOcclusionStateNotification: Id;
        static NSWindowDidEndLiveResizeNotification: Id;
        static NSWindowDidResizeNotification: Id;
    }

    const INVALID_SIZES: [[f64; 2]; 7] = [
        [0.0, 317.0],
        [513.0, -1.0],
        [f64::NAN, 317.0],
        [513.0, f64::INFINITY],
        [1e15, 317.0],
        [513.0, 1e15],
        [1e15, 1e15],
    ];

    thread_local! {
        static INVALIDATIONS: Cell<usize> = const { Cell::new(0) };
        static RESIZE_AFTER: Cell<Option<(Id, Id)>> = const { Cell::new(None) };
        static AX_NOTIFICATIONS: RefCell<Vec<(Id, Id)>> = const { RefCell::new(Vec::new()) };
        // A view and a screen point to hit test at the next layout change.
        static HIT_DURING_LAYOUT: Cell<Option<(Id, f64, f64)>> = const { Cell::new(None) };
        static HIT_FOUND: Cell<Option<Id>> = const { Cell::new(None) };
    }

    unsafe fn hit_test(view: Id, x: f64, y: f64) -> Id {
        #[repr(C)]
        struct At {
            x: f64,
            y: f64,
        }
        let hit: unsafe extern "C" fn(Id, Sel, At) -> Id =
            std::mem::transmute(objc_msgSend as *const ());
        hit(
            view,
            sel_registerName(c"accessibilityHitTest:".as_ptr()),
            At { x, y },
        )
    }

    // Capture the adapter's calls at the AppKit boundary without requiring an
    // AX client with Accessibility permission. Still post through AppKit.
    #[export_name = "NSAccessibilityPostNotification"]
    unsafe extern "C" fn record_ax_notification(target: Id, notification: Id) {
        type Post = unsafe extern "C" fn(Id, Id);
        static POST: OnceLock<Post> = OnceLock::new();
        let post = POST.get_or_init(|| {
            let original = dlsym(-1isize as Id, c"NSAccessibilityPostNotification".as_ptr());
            assert!(!original.is_null()); // RTLD_NEXT resolves AppKit's implementation.
            std::mem::transmute::<Id, Post>(original)
        });
        AX_NOTIFICATIONS
            .with(|notifications| notifications.borrow_mut().push((target, notification)));
        post(target, notification);
        if notification == NSAccessibilityLayoutChangedNotification {
            if let Some((view, x, y)) = HIT_DURING_LAYOUT.with(Cell::take) {
                HIT_FOUND.with(|found| found.set(Some(hit_test(view, x, y))));
            }
        }
        if let Some((window, event)) = RESIZE_AFTER.with(Cell::get) {
            if event == notification {
                RESIZE_AFTER.with(|next| next.set(None));
                post_window_notification(window, NSWindowDidResizeNotification);
            }
        }
    }

    extern "C" fn record_invalidation(_view: Id, _selector: Sel, invalidated: Bool) {
        if invalidated != false as Bool {
            INVALIDATIONS.with(|count| count.set(count.get() + 1));
        }
    }

    unsafe fn post(window: &AppKitWindow, name: Id) {
        post_window_notification(window.as_raw().as_ptr(), name);
    }

    unsafe fn post_window_notification(window: Id, name: Id) {
        let class = objc_getClass(c"NSNotificationCenter".as_ptr());
        let send: unsafe extern "C" fn(Id, Sel) -> Id =
            std::mem::transmute(objc_msgSend as *const ());
        let center = send(class, sel_registerName(c"defaultCenter".as_ptr()));
        let post: unsafe extern "C" fn(Id, Sel, Id, Id) =
            std::mem::transmute(objc_msgSend as *const ());
        post(
            center,
            sel_registerName(c"postNotificationName:object:".as_ptr()),
            name,
            window,
        );
    }

    unsafe fn send_void(window: &AppKitWindow, name: &CStr) {
        let send: unsafe extern "C" fn(Id, Sel) = std::mem::transmute(objc_msgSend as *const ());
        send(window.as_raw().as_ptr(), sel_registerName(name.as_ptr()));
    }

    unsafe fn query<R>(object: Id, name: &CStr) -> R {
        let send: unsafe extern "C" fn(Id, Sel) -> R =
            std::mem::transmute(objc_msgSend as *const ());
        send(object, sel_registerName(name.as_ptr()))
    }

    unsafe fn check_accessibility_lease(window: &AppKitWindow, other: &AppKitWindow) {
        let view = window.content_view().as_raw().as_ptr();
        let child = || -> Id {
            let children: Id = query(view, c"accessibilityChildren");
            query(children, c"firstObject")
        };
        let press =
            |object| query::<Bool>(object, c"accessibilityPerformPress") != Bool::from(false);
        assert!(child().is_null());
        let attachment = AccessibilityAttachment::attach(window).unwrap();
        let unrelated = AccessibilityAttachment::attach(other).unwrap();
        assert!(AccessibilityAttachment::attach(window).is_none());
        let mut node = AccessibilityNode {
            id: 1,
            parent: None,
            role: AccessibilityRole::Button,
            name: Some("Owned accessibility action".to_owned()),
            help: None,
            bounds: [20.0, 30.0, 100.0, 40.0],
            enabled: true,
            focusable: true,
            pressable: true,
        };
        assert!(!attachment.publish(unrelated.generation().unwrap(), vec![node.clone()], None));
        let stale = attachment.generation().unwrap();
        post(window, NSWindowDidResizeNotification);
        assert!(!attachment.publish(stale, vec![node.clone()], None));
        assert!(attachment.publish(
            attachment.generation().unwrap(),
            vec![node.clone()],
            Some(1)
        ));
        let element = query::<Id>(child(), c"retain");
        assert!(!element.is_null());
        assert_eq!(query::<Id>(element, c"accessibilityParent"), view);
        assert_eq!(
            query::<Bool>(element, c"isAccessibilityFocused"),
            Bool::from(true)
        );
        let allowed: unsafe extern "C" fn(Id, Sel, Sel) -> Bool =
            std::mem::transmute(objc_msgSend as *const ());
        let settable: unsafe extern "C" fn(Id, Sel, Id) -> Bool =
            std::mem::transmute(objc_msgSend as *const ());
        let writable = |attribute| {
            settable(
                element,
                sel_registerName(c"accessibilityIsAttributeSettable:".as_ptr()),
                attribute,
            ) != Bool::from(false)
        };
        assert!(writable(NSAccessibilityFocusedAttribute));
        assert!(!writable(NSAccessibilityValueAttribute));
        for selector in [c"setAccessibilityValue:", c"setAccessibilitySelectedText:"] {
            assert_eq!(
                allowed(
                    element,
                    sel_registerName(c"isAccessibilitySelectorAllowed:".as_ptr()),
                    sel_registerName(selector.as_ptr())
                ),
                Bool::from(false)
            );
        }
        assert!(press(element));
        assert!(!press(element));
        assert_eq!(
            attachment.take_action(),
            Some((1, AccessibilityAction::Press))
        );
        let set_focus: unsafe extern "C" fn(Id, Sel, Bool) =
            std::mem::transmute(objc_msgSend as *const ());
        set_focus(
            element,
            sel_registerName(c"setAccessibilityFocused:".as_ptr()),
            Bool::from(true),
        );
        assert_eq!(
            attachment.take_action(),
            Some((1, AccessibilityAction::Focus))
        );

        let publish_same = || {
            assert!(attachment.publish(
                attachment.generation().unwrap(),
                vec![node.clone()],
                Some(1)
            ));
            assert_eq!(child(), element);
        };
        let take_notifications = || AX_NOTIFICATIONS.with(RefCell::take);
        let restored = [
            (view, NSAccessibilityLayoutChangedNotification),
            (element, NSAccessibilityFocusedUIElementChangedNotification),
        ];
        assert_eq!(take_notifications(), restored);

        // An ordinary turn clears and immediately republishes the same graph.
        // A native event during that turn finds the children already empty.
        attachment.invalidate();
        post(window, NSWindowDidResizeNotification);
        publish_same();
        assert!(take_notifications().is_empty());

        // Resize away and back without a host turn, returning to the same geometry.
        assert!(press(element));
        let stale = attachment.generation().unwrap();
        let metrics = window.content_view().metrics();
        window.set_content_size([401.0, 241.0]);
        assert!(child().is_null());
        window.set_content_size([400.0, 240.0]);
        assert_eq!(window.content_view().metrics(), metrics);
        assert!(attachment.take_action().is_none());
        assert!(!press(element));
        assert!(take_notifications().is_empty());
        attachment.invalidate(); // The first host turn after the gap.
        publish_same();
        assert_eq!(take_notifications(), restored);
        assert!(!attachment.publish(stale, vec![node.clone()], Some(1)));
        assert!(take_notifications().is_empty());

        // Deliver AppKit's occlusion event twice with no host redraw between
        // them, without depending on WindowServer visibility in this test.
        post(window, NSWindowDidChangeOcclusionStateNotification);
        assert!(child().is_null());
        post(window, NSWindowDidChangeOcclusionStateNotification);
        assert!(take_notifications().is_empty());
        attachment.invalidate();
        publish_same();
        assert_eq!(take_notifications(), restored);
        attachment.invalidate();
        publish_same();
        assert!(take_notifications().is_empty());

        attachment.invalidate();
        let mut invalid = node.clone();
        invalid.bounds[2] = 0.0;
        assert!(!attachment.publish(attachment.generation().unwrap(), vec![invalid], None));
        assert!(child().is_null());
        assert!(!press(element));
        assert!(attachment.publish(
            attachment.generation().unwrap(),
            vec![node.clone()],
            Some(1)
        ));
        assert_eq!(child(), element);
        assert!(query::<Bool>(element, c"isAccessibilityFocused") != Bool::from(false));

        assert!(press(element));
        assert!(window.take_redraw_request());
        window.set_content_size([401.0, 241.0]);
        assert!(window.take_redraw_request());
        assert!(attachment.take_action().is_none());
        assert!(child().is_null());
        assert!(!press(element));
        assert!(!writable(NSAccessibilityFocusedAttribute));
        node.name = Some("Updated".to_owned());
        node.focusable = false;
        assert!(attachment.publish(attachment.generation().unwrap(), vec![node.clone()], None));
        assert!(!writable(NSAccessibilityFocusedAttribute));
        assert!(press(element));
        attachment.invalidate();
        node.focusable = true;
        node.enabled = false;
        assert!(attachment.publish(
            attachment.generation().unwrap(),
            vec![node.clone()],
            Some(1)
        ));
        assert!(!writable(NSAccessibilityFocusedAttribute));
        assert_eq!(child(), element);
        assert!(!press(element));
        assert_eq!(
            query::<Bool>(element, c"isAccessibilityFocused"),
            Bool::from(false)
        );

        // Where a test has the window count as shown, a window that covers it
        // does not discard the action that waits. This holds until it closes.
        attachment.invalidate();
        node.enabled = true;
        assert!(attachment.publish(
            attachment.generation().unwrap(),
            vec![node.clone()],
            Some(1)
        ));
        assert!(press(element));
        post(window, NSWindowDidChangeOcclusionStateNotification);
        assert!(attachment.take_action().is_none());
        attachment.invalidate();
        assert!(attachment.publish(attachment.generation().unwrap(), vec![node], Some(1)));
        window.__debug_assume_shown();
        assert!(press(element));
        post(window, NSWindowDidChangeOcclusionStateNotification);
        assert!(attachment.take_action().is_some());

        // Native close must retire the graph before the content view releases.
        send_void(window, c"close");
        assert!(window.is_closed());
        assert!(attachment.generation().is_none());
        assert!(child().is_null());
        assert!(query::<Id>(element, c"accessibilityParent").is_null());
        assert!(!press(element));
        query::<()>(element, c"release");
        assert!(unrelated.generation().is_some());
        println!("macos_window_owner: AX lease, generation fencing and retained callbacks passed");
    }

    unsafe fn check_pending_resize_invalidation(window: &AppKitWindow) {
        // Observe the actual native message. AppKit can handle invalidation
        // through a backing layer, so NSView.needsDisplay alone is ambiguous.
        let view = window.content_view().as_raw().as_ptr();
        let base = object_getClass(view);
        let observer = objc_allocateClassPair(base, c"MikuiTestInvalidationView".as_ptr(), 0);
        assert!(!observer.is_null());
        #[cfg(target_arch = "aarch64")]
        let encoding = c"v@:B";
        #[cfg(target_arch = "x86_64")]
        let encoding = c"v@:c";
        assert!(
            class_addMethod(
                observer,
                sel_registerName(c"setNeedsDisplay:".as_ptr()),
                record_invalidation as *const c_void,
                encoding.as_ptr(),
            ) != false as Bool
        );
        objc_registerClassPair(observer);
        object_setClass(view, observer);
        post(window, NSWindowDidResizeNotification);
        post(window, NSWindowDidResizeNotification);
        let from_notifications = INVALIDATIONS.with(Cell::get);
        window.request_redraw();
        let after_explicit_request = INVALIDATIONS.with(Cell::get);
        object_setClass(view, base);
        assert_eq!(from_notifications, 0);
        assert_eq!(after_explicit_request, 1);
    }

    unsafe fn check_checkbox_notifications(window: &AppKitWindow) {
        let attachment = AccessibilityAttachment::attach(window).unwrap();
        let view = window.content_view().as_raw().as_ptr();
        let node = |id| AccessibilityNode {
            id,
            parent: None,
            role: AccessibilityRole::Button,
            name: Some(format!("Option {id}")),
            help: None,
            bounds: [20.0, id as f64 * 40.0, 100.0, 32.0],
            enabled: true,
            focusable: true,
            pressable: true,
        };
        // A downstream exhaustive match must still compile without a wildcard.
        let is_button = |role| match role {
            AccessibilityRole::Button => true,
            AccessibilityRole::Group
            | AccessibilityRole::StaticText
            | AccessibilityRole::Navigation
            | AccessibilityRole::Disclosure { .. }
            | AccessibilityRole::Link { .. } => false,
        };
        assert!(is_button(node(1).role));
        let take = || AX_NOTIFICATIONS.with(RefCell::take);
        take();
        for (role, key) in [
            (AccessibilityRole::Group, 1),
            (AccessibilityRole::Button, 2),
        ] {
            assert!(!attachment.publish_with_checkboxes(
                attachment.generation().unwrap(),
                vec![AccessibilityNode { role, ..node(1) }],
                None,
                [(key, None)].into(),
            ));
        }
        // A popup command and a checkbox both lower to Button. Reject
        // conflicting metadata before publishing any elements or values.
        assert!(!attachment.publish_with_controls(
            attachment.generation().unwrap(),
            vec![
                AccessibilityNode {
                    role: AccessibilityRole::Group,
                    ..node(1)
                },
                AccessibilityNode {
                    parent: Some(1),
                    ..node(2)
                },
            ],
            None,
            [(2, None)].into(),
            &[],
            Some(1),
        ));
        assert!(take().is_empty());

        let publish = |value, interrupt: Option<Id>| {
            attachment.invalidate();
            RESIZE_AFTER
                .with(|next| next.set(interrupt.map(|event| (window.as_raw().as_ptr(), event))));
            let result = attachment.publish_with_checkboxes(
                attachment.generation().unwrap(),
                vec![node(1), node(2)],
                Some(1),
                [(1, value), (2, value)].into(),
            );
            assert_eq!(result, interrupt.is_none());
            take()
        };
        let layout = (view, NSAccessibilityLayoutChangedNotification);
        let initial = publish(None, None);
        let children: Id = query(view, c"accessibilityChildren");
        let first = query::<Id>(children, c"firstObject");
        let second = query::<Id>(children, c"lastObject");
        assert_ne!(first, second);
        let focus = (first, NSAccessibilityFocusedUIElementChangedNotification);
        let a = (first, NSAccessibilityValueChangedNotification);
        let b = (second, NSAccessibilityValueChangedNotification);
        assert_eq!(initial, [layout, focus]);

        // Layout reentry must leave both changes pending. Retry in preorder.
        assert_eq!(publish(Some(true), Some(layout.1)), [layout]);
        assert_eq!(publish(Some(true), None), [layout, a, b, focus]);
        assert!(publish(Some(true), None).is_empty());
        // Reentry during the first value post must not repeat that post.
        assert_eq!(publish(Some(false), Some(a.1)), [layout, a]);
        assert_eq!(publish(Some(false), None), [layout, b, focus]);
        // A superseded change that reverts before retry stays silent.
        assert_eq!(publish(None, Some(layout.1)), [layout]);
        assert_eq!(publish(Some(false), None), [layout, focus]);
        assert_eq!(publish(None, None), [layout, a, b]);

        // Only a committed omission resets the baseline for a reused ID.
        attachment.invalidate();
        RESIZE_AFTER.with(|next| next.set(Some((window.as_raw().as_ptr(), layout.1))));
        assert!(!attachment.publish(attachment.generation().unwrap(), vec![], None));
        assert_eq!(take(), [layout]);
        assert_eq!(publish(Some(true), None), [layout, a, b, focus]);
        attachment.invalidate();
        assert!(attachment.publish(attachment.generation().unwrap(), vec![], None));
        take();
        let restored = publish(Some(false), None);
        let children: Id = query(view, c"accessibilityChildren");
        let replacement = query::<Id>(children, c"firstObject");
        assert_eq!(restored, [layout, (replacement, focus.1)]);
        println!("macos_window_owner: checkbox value notification ordering and retry passed");

        use AccessibilityValue::{Checkbox, IndeterminateProgress, Progress, TextField};
        let editor = AccessibilityNode {
            role: AccessibilityRole::StaticText,
            pressable: false,
            ..node(3)
        };
        attachment.invalidate();
        for invalid in [
            node(3),
            AccessibilityNode {
                pressable: true,
                ..editor.clone()
            },
        ] {
            assert!(!attachment.publish_with_values(
                attachment.generation().unwrap(),
                vec![invalid],
                None,
                [(3, TextField(String::new()))].into(),
            ));
        }
        // A valid editor must not masquerade as a popup command either.
        assert!(!attachment.publish_with_values_and_menus(
            attachment.generation().unwrap(),
            vec![
                AccessibilityNode {
                    role: AccessibilityRole::Group,
                    ..node(1)
                },
                AccessibilityNode {
                    parent: Some(1),
                    ..editor.clone()
                },
            ],
            None,
            [(3, TextField("Draft".into()))].into(),
            &[],
            Some(1),
        ));
        assert!(take().is_empty());

        // Reentry during the text notification must leave both the checkbox
        // and progress change pending, in tree order and before focus.
        let indicator = AccessibilityNode {
            role: AccessibilityRole::StaticText,
            focusable: false,
            pressable: false,
            ..node(4)
        };
        let publish_controls = |text: &str, checked, interrupt: bool| {
            let progress = if checked {
                Progress {
                    value: 1.0,
                    max: 4.0,
                }
            } else {
                IndeterminateProgress
            };
            attachment.invalidate();
            RESIZE_AFTER
                .with(|next| next.set(interrupt.then_some((window.as_raw().as_ptr(), a.1))));
            assert_eq!(
                attachment.publish_with_values(
                    attachment.generation().unwrap(),
                    vec![editor.clone(), node(1), indicator.clone()],
                    Some(3),
                    [
                        (1, Checkbox(Some(checked))),
                        (3, TextField(text.into())),
                        (4, progress)
                    ]
                    .into(),
                ),
                !interrupt
            );
            take()
        };
        let initial = publish_controls("", false, false);
        let children: Id = query(view, c"accessibilityChildren");
        let field = query::<Id>(children, c"firstObject");
        let progress = query::<Id>(children, c"lastObject");
        let focused = (field, focus.1);
        let changed = (field, a.1);
        assert_eq!(initial, [layout, focused]);
        assert_eq!(publish_controls("é", true, true), [layout, changed]);
        assert_eq!(
            publish_controls("é", true, false),
            [layout, (replacement, a.1), (progress, a.1), focused]
        );
        assert!(publish_controls("é", true, false).is_empty());
        assert_eq!(publish_controls("", true, false), [layout, changed]);

        // A role-only change on the same disclosure needs a layout notification,
        // without repeating either sibling's value notification.
        let disclosure = AccessibilityNode {
            role: AccessibilityRole::Disclosure { expanded: false },
            pressable: false,
            ..node(4)
        };
        for (is_combo, expected) in [
            (false, vec![layout]),
            (true, vec![layout]),
            (true, vec![]),
            (false, vec![layout]),
        ] {
            attachment.invalidate();
            let mut values = [(1, Checkbox(Some(true))), (3, TextField(String::new()))]
                .into_iter()
                .collect::<std::collections::HashMap<_, _>>();
            if is_combo {
                values.insert(4, AccessibilityValue::Combobox);
            }
            assert!(attachment.publish_with_values(
                attachment.generation().unwrap(),
                vec![editor.clone(), node(1), disclosure.clone()],
                Some(3),
                values,
            ));
            assert_eq!(take(), expected);
        }
        println!("macos_window_owner: TextField, Checkbox and Progress retry passed");
    }

    unsafe fn check_progress(window: &AppKitWindow) {
        use AccessibilityValue::{IndeterminateProgress, Progress};
        let attachment = AccessibilityAttachment::attach(window).unwrap();
        let view = window.content_view().as_raw().as_ptr();
        let node = AccessibilityNode {
            id: 1,
            parent: None,
            role: AccessibilityRole::StaticText,
            name: Some("Upload".into()),
            help: Some("15%".into()),
            bounds: [20., 30., 100., 8.],
            enabled: true,
            focusable: false,
            pressable: false,
        };
        let take = || AX_NOTIFICATIONS.with(RefCell::take);
        take();
        let submit = |node, value| {
            attachment.publish_with_values(
                attachment.generation().unwrap(),
                vec![node],
                Some(1),
                [(1, value)].into(),
            )
        };
        let initial = Progress {
            value: 1.125,
            max: 7.5,
        };
        for bad in [
            Progress {
                value: 8.,
                max: 7.5,
            },
            Progress {
                value: f64::NAN,
                max: 1.,
            },
            Progress {
                value: 0.,
                max: f64::INFINITY,
            },
        ] {
            assert!(!submit(node.clone(), bad));
        }
        assert!(!submit(
            AccessibilityNode {
                focusable: true,
                ..node.clone()
            },
            initial.clone()
        ));
        for (bars, popup) in [(&[1][..], None), (&[][..], Some(1))] {
            assert!(!attachment.publish_with_values_and_menus(
                attachment.generation().unwrap(),
                vec![node.clone()],
                None,
                [(1, IndeterminateProgress)].into(),
                bars,
                popup,
            ));
        }
        assert!(take().is_empty());
        let publish = |value| {
            attachment.invalidate();
            let help = if value == IndeterminateProgress {
                "In progress"
            } else {
                "15%"
            };
            assert!(submit(
                AccessibilityNode {
                    help: Some(help.into()),
                    ..node.clone()
                },
                value
            ));
            take()
        };
        let layout = (view, NSAccessibilityLayoutChangedNotification);
        assert_eq!(publish(initial.clone()), [layout]);
        let child = || query::<Id>(query(view, c"accessibilityChildren"), c"firstObject");
        let el = query::<Id>(child(), c"retain");
        let changed = (el, NSAccessibilityValueChangedNotification);
        let text = |selector| {
            CStr::from_ptr(query(query(el, selector), c"UTF8String"))
                .to_str()
                .unwrap()
        };
        let number = |selector| {
            let value: Id = query(el, selector);
            assert!(!value.is_null(), "missing number for {selector:?}");
            query::<f64>(value, c"doubleValue")
        };
        assert_eq!(text(c"accessibilityRole"), "AXProgressIndicator");
        assert_eq!(text(c"accessibilityLabel"), "Upload");
        assert_eq!(number(c"accessibilityValue"), 1.125);
        assert_eq!(number(c"accessibilityMinValue"), 0.);
        assert_eq!(number(c"accessibilityMaxValue"), 7.5);
        let allowed: unsafe extern "C" fn(Id, Sel, Sel) -> Bool =
            std::mem::transmute(objc_msgSend as *const ());
        for selector in [
            c"setAccessibilityValue:",
            c"setAccessibilityMinValue:",
            c"setAccessibilityMaxValue:",
            c"setAccessibilityFocused:",
            c"accessibilityPerformPress",
        ] {
            assert_eq!(
                allowed(
                    el,
                    sel_registerName(c"isAccessibilitySelectorAllowed:".as_ptr()),
                    sel_registerName(selector.as_ptr())
                ),
                Bool::from(false)
            );
        }
        assert_eq!(
            query::<Bool>(el, c"accessibilityPerformPress"),
            Bool::from(false)
        );
        assert!(attachment.take_action().is_none());
        assert!(publish(initial.clone()).is_empty());
        // Both values round to 15%. Reentry before the value post must
        // leave it pending on retry, even with an unchanged label and help.
        let next = Progress {
            value: 1.126,
            max: 7.5,
        };
        attachment.invalidate();
        RESIZE_AFTER.with(|r| r.set(Some((window.as_raw().as_ptr(), layout.1))));
        assert!(!submit(node.clone(), next.clone()));
        assert_eq!(take(), [layout]);
        assert_eq!(publish(next.clone()), [layout, changed]);
        assert_eq!(number(c"accessibilityValue"), 1.126);
        assert_eq!(
            publish(Progress {
                value: 1.126,
                max: 7.51
            }),
            [layout, changed]
        );
        assert_eq!(publish(IndeterminateProgress), [layout, changed]);
        assert_eq!(child(), el);
        assert_eq!(text(c"accessibilityHelp"), "In progress");
        let no_numbers = || {
            for selector in [
                c"accessibilityValue",
                c"accessibilityMinValue",
                c"accessibilityMaxValue",
            ] {
                assert!(query::<Id>(el, selector).is_null());
            }
        };
        no_numbers();
        assert!(publish(IndeterminateProgress).is_empty());
        assert_eq!(publish(initial.clone()), [layout, changed]);
        attachment.invalidate();
        assert!(attachment.publish(attachment.generation().unwrap(), vec![], None));
        assert_eq!(take(), [layout]);
        no_numbers();
        assert!(query::<Id>(el, c"accessibilityParent").is_null());
        assert_eq!(publish(next), [layout]);
        assert_ne!(child(), el);
        drop(attachment);
        no_numbers();
        query::<()>(el, c"release");
        println!(
            "macos_window_owner: read-only progress, exact range, retry and retirement passed"
        );
    }

    unsafe fn check_control_roles(window: &AppKitWindow) {
        let view = window.content_view().as_raw().as_ptr();
        let attachment = AccessibilityAttachment::attach(window).unwrap();
        let node = |id, parent, role, name: &str, focusable| AccessibilityNode {
            id,
            parent,
            role,
            name: Some(name.into()),
            help: None,
            bounds: [20.0, 30.0, 100.0, 40.0],
            enabled: true,
            focusable,
            pressable: focusable,
        };
        let title = node(1, None, AccessibilityRole::StaticText, "Été", false);
        for (id, level) in [(1, 0), (1, 7), (2, 1)] {
            assert!(!attachment.publish_with_values(
                attachment.generation().unwrap(),
                vec![title.clone()],
                None,
                [(id, AccessibilityValue::Heading(level))].into(),
            ));
        }
        for (role, focusable, pressable) in [
            (AccessibilityRole::Button, false, false),
            (AccessibilityRole::StaticText, true, false),
            (AccessibilityRole::StaticText, false, true),
        ] {
            assert!(!attachment.publish_with_values(
                attachment.generation().unwrap(),
                vec![AccessibilityNode {
                    role,
                    focusable,
                    pressable,
                    ..title.clone()
                }],
                None,
                [(1, AccessibilityValue::Heading(4))].into(),
            ));
        }
        assert!(attachment.publish_with_values(
            attachment.generation().unwrap(),
            vec![title],
            None,
            [(1, AccessibilityValue::Heading(4))].into(),
        ));
        let heading: Id = query(query(view, c"accessibilityChildren"), c"firstObject");
        let role: Id = query(heading, c"accessibilityRole");
        assert_eq!(CStr::from_ptr(query(role, c"UTF8String")), c"AXHeading");
        let value: Id = query(heading, c"accessibilityValue");
        assert_eq!(query::<i32>(value, c"intValue"), 4);
        let label: Id = query(heading, c"accessibilityLabel");
        assert_eq!(CStr::from_ptr(query(label, c"UTF8String")), c"Été");
        assert_eq!(
            query::<Bool>(heading, c"accessibilityPerformPress"),
            Bool::from(false)
        );
        attachment.invalidate();
        assert!(query::<Id>(heading, c"accessibilityLabel").is_null());
        assert!(query::<Id>(heading, c"accessibilityValue").is_null());

        // A dialog and an alert dialog are groups that say which they are.
        for (value, subrole) in [
            (AccessibilityValue::Dialog, c"AXDialog"),
            (AccessibilityValue::AlertDialog, c"AXApplicationAlertDialog"),
        ] {
            let panel = AccessibilityNode {
                help: Some("This is final".into()),
                ..node(1, None, AccessibilityRole::Group, "Delete it?", false)
            };
            assert!(attachment.publish_with_values(
                attachment.generation().unwrap(),
                vec![panel],
                None,
                [(1, value)].into(),
            ));
            let group: Id = query(query(view, c"accessibilityChildren"), c"firstObject");
            for (key, want) in [
                (c"accessibilityRole", c"AXGroup"),
                (c"accessibilitySubrole", subrole),
                (c"accessibilityLabel", c"Delete it?"),
                (c"accessibilityHelp", c"This is final"),
            ] {
                let found: Id = query(group, key);
                assert_eq!(CStr::from_ptr(query(found, c"UTF8String")), want);
            }
            attachment.invalidate();
        }

        // A password exposes secure semantics and bullets, also when it is
        // edited, cleared and typed again, and a change notification reads the
        // same bullets. The same element drops both when the editor becomes an
        // ordinary text field.
        let editor = AccessibilityNode {
            pressable: false,
            ..node(1, None, AccessibilityRole::StaticText, "Password", true)
        };
        let secure = |characters| AccessibilityValue::SecureTextField { characters };
        AX_NOTIFICATIONS.with(RefCell::take);
        let mut previous: Option<Id> = None;
        for (value, is_secure, changed, shown) in [
            (secure(3), true, false, c"•••"),
            (secure(4), true, true, c"••••"),
            (secure(4), true, false, c"••••"),
            (secure(0), true, true, c""),
            (secure(2), true, true, c"••"),
            (
                AccessibilityValue::TextField("abc".into()),
                false,
                false,
                c"abc",
            ),
        ] {
            attachment.invalidate();
            assert!(attachment.publish_with_values(
                attachment.generation().unwrap(),
                vec![editor.clone()],
                None,
                [(1, value)].into(),
            ));
            let field: Id = query(query(view, c"accessibilityChildren"), c"firstObject");
            assert!(previous.replace(field).is_none_or(|last| last == field));
            let notified = AX_NOTIFICATIONS
                .with(RefCell::take)
                .contains(&(field, NSAccessibilityValueChangedNotification));
            assert_eq!(notified, changed, "{shown:?}");
            let text = |name| CStr::from_ptr(query(query::<Id>(field, name), c"UTF8String"));
            assert_eq!(text(c"accessibilityRole"), c"AXTextField");
            assert_eq!(text(c"accessibilityLabel"), c"Password");
            assert_eq!(text(c"accessibilityValue"), shown);
            for other in [
                c"accessibilityTitle",
                c"accessibilityHelp",
                c"accessibilityPlaceholderValue",
                c"accessibilityValueDescription",
                c"accessibilitySelectedText",
            ] {
                let other: Id = query(field, other);
                assert!(
                    other.is_null() || CStr::from_ptr(query(other, c"UTF8String")).is_empty(),
                    "unexpected text beside the value"
                );
            }
            let subrole: Id = query(field, c"accessibilitySubrole");
            assert_eq!(
                !subrole.is_null()
                    && CStr::from_ptr(query(subrole, c"UTF8String")) == c"AXSecureTextField",
                is_secure
            );
        }
        attachment.invalidate();
        println!("macos_window_owner: password field is secure text, bullets only, passed");

        let landmark = node(
            1,
            None,
            AccessibilityRole::Navigation,
            "Main navigation",
            false,
        );
        let mut trigger = node(
            2,
            Some(1),
            AccessibilityRole::Disclosure { expanded: true },
            "Learn",
            true,
        );
        let link = node(
            3,
            Some(1),
            AccessibilityRole::Link { current: true },
            "Documentation",
            true,
        );
        let mut combo = node(
            4,
            None,
            AccessibilityRole::Disclosure { expanded: true },
            "Fruit",
            true,
        );
        for id in [1, 4, 5] {
            assert!(!attachment.publish_with_roles(
                attachment.generation().unwrap(),
                vec![landmark.clone(), combo.clone()],
                None,
                AccessibilityControls {
                    comboboxes: [id].into(),
                    ..Default::default()
                },
                &[],
                None,
            ));
        }
        combo.pressable = false;

        // Typed buttons share a publication with the editor without taking
        // over its disclosure role or its native focus handling.
        use mikui_native::appkit::AccessibilityValue::{Combobox, Radio, ToggleButton};
        for value in [Radio(true), ToggleButton(false)] {
            assert!(!attachment.publish_with_values(
                attachment.generation().unwrap(),
                vec![combo.clone()],
                None,
                [(4, value)].into(),
            ));
        }
        let toggle = node(5, None, AccessibilityRole::Button, "Bold", true);
        let radio = node(6, None, AccessibilityRole::Button, "Right", true);
        for pressed in [false, true] {
            attachment.invalidate();
            assert!(attachment.publish_with_values(
                attachment.generation().unwrap(),
                vec![toggle.clone(), combo.clone(), radio.clone()],
                Some(4),
                [
                    (4, Combobox),
                    (5, ToggleButton(pressed)),
                    (6, Radio(!pressed))
                ]
                .into(),
            ));
            let children = query::<Id>(view, c"accessibilityChildren");
            for (selector, role, expected) in [
                (c"firstObject", c"AXButton", pressed),
                (c"lastObject", c"AXRadioButton", !pressed),
            ] {
                let button = query::<Id>(children, selector);
                let actual = query::<Id>(button, c"accessibilityRole");
                assert_eq!(CStr::from_ptr(query(actual, c"UTF8String")), role);
                let value = query::<Id>(button, c"accessibilityValue");
                assert!(!value.is_null());
                assert_eq!(query::<Bool>(value, c"boolValue"), Bool::from(expected));
                assert_eq!(
                    query::<Bool>(button, c"isAccessibilityFocused"),
                    Bool::from(false)
                );
            }
        }
        attachment.invalidate();
        // A single editor cannot also publish a checkbox value.
        assert!(!attachment.publish_with_roles(
            attachment.generation().unwrap(),
            vec![combo.clone()],
            None,
            AccessibilityControls {
                checkboxes: [(4, None)].into(),
                comboboxes: [4].into(),
            },
            &[],
            None,
        ));
        // A disclosure under a bar is a menu trigger, never a combo box editor.
        assert!(!attachment.publish_with_roles(
            attachment.generation().unwrap(),
            vec![
                node(1, None, AccessibilityRole::Group, "Commands", false),
                AccessibilityNode {
                    parent: Some(1),
                    ..combo.clone()
                },
            ],
            None,
            AccessibilityControls {
                comboboxes: [4].into(),
                ..Default::default()
            },
            &[1],
            None,
        ));
        assert!(attachment.publish_with_roles(
            attachment.generation().unwrap(),
            vec![landmark.clone(), trigger.clone(), link, combo],
            Some(3),
            AccessibilityControls {
                comboboxes: [4].into(),
                ..Default::default()
            },
            &[],
            None,
        ));
        trigger.role = AccessibilityRole::Disclosure { expanded: false };
        let closed_menu = vec![landmark, trigger];
        let first = |parent| query::<Id>(query(parent, c"accessibilityChildren"), c"firstObject");
        let press =
            |object| query::<Bool>(object, c"accessibilityPerformPress") != Bool::from(false);
        let landmark = first(view);
        let trigger = query::<Id>(first(landmark), c"retain");
        let link = query::<Id>(query(landmark, c"accessibilityChildren"), c"lastObject");
        let link = query::<Id>(link, c"retain");
        let property = |object, selector| {
            let value: Id = query(object, selector);
            CStr::from_ptr(query(value, c"UTF8String"))
        };
        assert_eq!(
            property(landmark, c"accessibilitySubrole"),
            c"AXLandmarkNavigation"
        );
        assert_eq!(property(trigger, c"accessibilityRole"), c"AXButton");
        assert_eq!(property(link, c"accessibilityRole"), c"AXLink");
        let combo = query::<Id>(query(view, c"accessibilityChildren"), c"lastObject");
        assert_eq!(property(combo, c"accessibilityRole"), c"AXComboBox");
        assert_eq!(property(combo, c"accessibilityLabel"), c"Fruit");
        assert!(!press(combo));
        assert_eq!(
            query::<Bool>(combo, c"isAccessibilityExpanded"),
            Bool::from(true)
        );
        assert_eq!(
            query::<Bool>(trigger, c"isAccessibilityExpanded"),
            Bool::from(true)
        );
        assert_eq!(
            query::<Bool>(link, c"isAccessibilityFocused"),
            Bool::from(true)
        );
        assert!(press(link));
        assert_eq!(
            attachment.take_action(),
            Some((3, AccessibilityAction::Press))
        );

        // Collapsing retires the link but keeps the disclosure alive and focused.
        attachment.invalidate();
        assert!(attachment.publish(attachment.generation().unwrap(), closed_menu, Some(2)));
        assert_eq!(first(view), landmark);
        assert_eq!(first(landmark), trigger);
        assert_eq!(query::<Id>(trigger, c"accessibilityParent"), landmark);
        assert_eq!(
            query::<Bool>(trigger, c"isAccessibilityExpanded"),
            Bool::from(false)
        );
        assert_eq!(
            query::<Bool>(trigger, c"isAccessibilityFocused"),
            Bool::from(true)
        );
        assert!(query::<Id>(link, c"accessibilityParent").is_null());
        assert!(!press(link));
        query::<()>(link, c"release");

        assert!(press(trigger));

        // Menus, lists, pop-up buttons and help tags, as AppKit reads them.
        attachment.invalidate();
        let item = |id, parent, role, name: &str| AccessibilityNode {
            parent: Some(parent),
            ..node(id, None, role, name, true)
        };
        let button = AccessibilityRole::Button;
        let disclosure = AccessibilityRole::Disclosure { expanded: true };
        let group = AccessibilityRole::Group;
        let nodes = vec![
            node(10, None, group, "Bar", false),
            item(11, 10, disclosure, "File"),
            node(20, None, group, "Menu", false),
            item(21, 20, button, "Ticked"),
            node(30, None, group, "List", false),
            item(31, 30, button, "Plum"),
            node(40, None, disclosure, "Fruit", true),
            AccessibilityNode {
                focusable: false,
                pressable: false,
                ..node(50, None, AccessibilityRole::StaticText, "Saves it", false)
            },
            AccessibilityNode {
                pressable: false,
                ..node(60, None, disclosure, "Dessert", true)
            },
            node(70, None, group, "Saved", false),
            item(71, 70, button, "Dismiss"),
            node(80, None, group, "Sections", false),
            item(81, 80, button, "Account"),
        ];
        let values = [
            (10, AccessibilityValue::MenuBar),
            (11, AccessibilityValue::MenuItem { checked: None }),
            (20, AccessibilityValue::Menu),
            (
                21,
                AccessibilityValue::MenuItem {
                    checked: Some(true),
                },
            ),
            (30, AccessibilityValue::ListBox),
            (31, AccessibilityValue::ListOption { selected: true }),
            (
                40,
                AccessibilityValue::PopUpButton {
                    selected: "Plum".into(),
                },
            ),
            (50, AccessibilityValue::HelpTag),
            (60, AccessibilityValue::ComboboxText("Pear".into())),
            (80, AccessibilityValue::TabList),
            (81, AccessibilityValue::Tab { selected: true }),
        ];
        assert!(attachment.publish_with_values(
            attachment.generation().unwrap(),
            nodes,
            None,
            values.into(),
        ));
        let child = |parent, index: usize| {
            let children = query::<Id>(parent, c"accessibilityChildren");
            let at = sel_registerName(c"objectAtIndex:".as_ptr());
            let send: unsafe extern "C" fn(Id, Sel, usize) -> Id =
                std::mem::transmute(objc_msgSend as *const ());
            send(children, at, index)
        };
        let [bar, menu, list, popup, help, combo, toast, tabs] =
            [0, 1, 2, 3, 4, 5, 6, 7].map(|index| child(view, index));
        for (object, role) in [
            (bar, c"AXMenuBar"),
            (child(bar, 0), c"AXMenuBarItem"),
            (menu, c"AXMenu"),
            (child(menu, 0), c"AXMenuItem"),
            (list, c"AXList"),
            (child(list, 0), c"AXStaticText"),
            (popup, c"AXPopUpButton"),
            (help, c"AXHelpTag"),
            (combo, c"AXComboBox"),
            (toast, c"AXGroup"),
            (child(toast, 0), c"AXButton"),
            (tabs, c"AXTabGroup"),
            (child(tabs, 0), c"AXRadioButton"),
        ] {
            assert_eq!(property(object, c"accessibilityRole"), role);
        }
        assert_eq!(
            property(child(tabs, 0), c"accessibilitySubrole"),
            c"AXTabButton"
        );
        let selected: Id = query(child(tabs, 0), c"accessibilityValue");
        assert_eq!(query::<isize>(selected, c"integerValue"), 1);
        let checked: Id = query(child(menu, 0), c"accessibilityValue");
        assert_eq!(query::<isize>(checked, c"integerValue"), 1);
        assert_eq!(property(popup, c"accessibilityValue"), c"Plum");
        assert_eq!(property(help, c"accessibilityValue"), c"Saves it");
        assert_eq!(property(combo, c"accessibilityValue"), c"Pear");
        assert_eq!(
            query::<Bool>(child(list, 0), c"isAccessibilitySelected"),
            Bool::from(true)
        );
        // A combo box that no longer holds its text keeps no old value.
        attachment.invalidate();
        let editor = AccessibilityNode {
            pressable: false,
            ..node(60, None, disclosure, "Dessert", true)
        };
        assert!(attachment.publish_with_values(
            attachment.generation().unwrap(),
            vec![editor],
            None,
            [(60, AccessibilityValue::Combobox)].into(),
        ));
        assert!(query::<Id>(child(view, 0), c"accessibilityValue").is_null());

        // A menu item that opens a submenu holds it.
        attachment.invalidate();
        let at = |bounds, node: AccessibilityNode| AccessibilityNode { bounds, ..node };
        let menu_item = || AccessibilityValue::MenuItem { checked: None };
        let nodes = vec![
            at(
                [10.0, 10.0, 80.0, 40.0],
                node(20, None, group, "Menu", false),
            ),
            at([10.0, 10.0, 80.0, 20.0], item(21, 20, button, "Copy")),
            at([10.0, 30.0, 80.0, 20.0], item(22, 20, disclosure, "More")),
            at(
                [120.0, 30.0, 80.0, 20.0],
                node(60, Some(22), group, "More", false),
            ),
            at([120.0, 30.0, 80.0, 20.0], item(61, 60, button, "Nested")),
            // A page control the menu covers, later in order.
            at(
                [10.0, 10.0, 80.0, 20.0],
                AccessibilityNode {
                    parent: None,
                    ..item(70, 20, button, "Behind")
                },
            ),
        ];
        let values = [
            (20, AccessibilityValue::Menu),
            (21, menu_item()),
            (22, menu_item()),
            (60, AccessibilityValue::Menu),
            (61, menu_item()),
        ];
        // Only a menu hangs from an item, and only from one that opens it.
        for (refused, parent) in [(61, 22), (60, 21)] {
            let mut wrong = nodes.clone();
            wrong.iter_mut().find(|n| n.id == refused).unwrap().parent = Some(parent);
            assert!(!attachment.publish_with_values(
                attachment.generation().unwrap(),
                wrong,
                None,
                values.clone().into(),
            ));
        }
        let mut over_rows = nodes.clone();
        for node in over_rows.iter_mut().filter(|n| n.id == 60 || n.id == 61) {
            node.bounds = [10.0, 10.0, 80.0, 20.0];
        }
        let painted = (nodes.clone(), over_rows.clone(), values.clone());
        assert!(attachment.publish_with_values(
            attachment.generation().unwrap(),
            nodes,
            None,
            values.clone().into(),
        ));
        let menu = child(view, 0);
        let (row, opener) = (child(menu, 0), child(menu, 1));
        let submenu = child(opener, 0);
        assert_eq!(property(submenu, c"accessibilityRole"), c"AXMenu");
        assert_eq!(query::<Id>(submenu, c"accessibilityParent"), opener);
        let nested = child(submenu, 0);
        assert_eq!(query::<Id>(nested, c"accessibilityParent"), submenu);
        // The submenu lies outside its opener's frame, and the covered control
        // under the first row.
        // The frame getter returns a struct, which x86_64 sends another way.
        #[cfg(target_arch = "aarch64")]
        {
            #[repr(C)]
            #[derive(Clone, Copy)]
            struct Frame {
                x: f64,
                y: f64,
                width: f64,
                height: f64,
            }
            #[repr(C)]
            struct At {
                x: f64,
                y: f64,
            }
            let at_center = |element: Id| -> Id {
                let frame: Frame = query(element, c"accessibilityFrame");
                let hit: unsafe extern "C" fn(Id, Sel, At) -> Id =
                    std::mem::transmute(objc_msgSend as *const ());
                hit(
                    view,
                    sel_registerName(c"accessibilityHitTest:".as_ptr()),
                    At {
                        x: frame.x + frame.width / 2.0,
                        y: frame.y + frame.height / 2.0,
                    },
                )
            };
            assert_eq!(at_center(row), row, "a row, over a covered control");
            assert_eq!(at_center(nested), nested, "a submenu row");
            // A submenu over its parent's rows is above them.
            attachment.invalidate();
            assert!(attachment.publish_with_values(
                attachment.generation().unwrap(),
                over_rows,
                None,
                values.into(),
            ));
            let nested = child(child(child(child(view, 0), 1), 0), 0);
            assert_eq!(at_center(child(child(view, 0), 0)), nested);
            // Where the publisher says what was painted last, that wins, not
            // the role: a status over a menu row.
            attachment.invalidate();
            let nodes = vec![
                node(20, None, group, "Menu", false),
                item(21, 20, button, "Copy"),
                node(70, None, group, "Saved", false),
            ];
            let nodes = nodes
                .into_iter()
                .map(|node| at([10.0, 10.0, 80.0, 20.0], node))
                .collect();
            assert!(attachment.publish_in_paint_order(
                attachment.generation().unwrap(),
                nodes,
                None,
                [
                    (20, AccessibilityValue::Menu),
                    (21, menu_item()),
                    (70, AccessibilityValue::Dialog),
                ]
                .into(),
                [(20, 1), (21, 2), (70, 3)].into(),
            ));
            let above = child(view, 1);
            assert_eq!(property(above, c"accessibilitySubrole"), c"AXDialog");
            assert_eq!(at_center(child(child(view, 0), 0)), above);
            // With paint ranks, as an application publishes: a submenu is
            // still found outside its opener, and over its parent's rows.
            let (outside, over, values) = painted;
            let ranks = [(70, 0), (20, 1), (21, 2), (22, 3), (60, 4), (61, 5)];
            for (nodes, covering) in [(outside, false), (over, true)] {
                attachment.invalidate();
                assert!(attachment.publish_in_paint_order(
                    attachment.generation().unwrap(),
                    nodes,
                    None,
                    values.clone().into(),
                    ranks.into(),
                ));
                let menu = child(view, 0);
                let nested = child(child(child(menu, 1), 0), 0);
                if covering {
                    assert_eq!(at_center(child(menu, 0)), nested);
                } else {
                    assert_eq!(at_center(nested), nested, "a ranked submenu row");
                    assert_eq!(at_center(child(menu, 0)), child(menu, 0));
                }
            }
            // The ranks of a frame are in force when it is announced: a hit
            // test from the callback must not use those of the frame before.
            let pair = |second: &str| {
                vec![
                    at(
                        [10.0, 10.0, 80.0, 20.0],
                        node(80, None, group, "Under", false),
                    ),
                    at(
                        [10.0, 10.0, 80.0, 20.0],
                        node(81, None, group, second, false),
                    ),
                ]
            };
            let ordered = |nodes, ranks: [(u64, u32); 2]| {
                attachment.invalidate();
                attachment.publish_in_paint_order(
                    attachment.generation().unwrap(),
                    nodes,
                    None,
                    Default::default(),
                    ranks.into(),
                )
            };
            assert!(ordered(pair("Over"), [(80, 2), (81, 1)]));
            let first_on_top = child(view, 0);
            assert_eq!(at_center(first_on_top), first_on_top);
            let frame: Frame = query(first_on_top, c"accessibilityFrame");
            let center = (
                view,
                frame.x + frame.width / 2.0,
                frame.y + frame.height / 2.0,
            );
            HIT_DURING_LAYOUT.with(|at| at.set(Some(center)));
            assert!(ordered(pair("Renamed"), [(80, 1), (81, 2)]));
            let second = child(view, 1);
            assert_eq!(HIT_FOUND.with(Cell::take), Some(second), "during the post");
            assert_eq!(at_center(second), second);
            // Neither a refused candidate nor one interrupted at its first
            // post leaves an element to hit, and the retry has its own ranks.
            let (x, y) = (center.1, center.2);
            let elements = |found: Id| found == first_on_top || found == second;
            assert!(!ordered(
                vec![node(0, None, group, "Refused", false)],
                [(80, 9), (81, 1)]
            ));
            assert!(!elements(hit_test(view, x, y)), "after a refusal");
            RESIZE_AFTER.with(|next| {
                next.set(Some((
                    window.as_raw().as_ptr(),
                    NSAccessibilityLayoutChangedNotification,
                )))
            });
            assert!(!ordered(pair("Interrupted"), [(80, 2), (81, 1)]));
            assert!(!elements(hit_test(view, x, y)), "after an interruption");
            assert!(ordered(pair("Retried"), [(80, 2), (81, 1)]));
            assert_eq!(hit_test(view, x, y), child(view, 0));
        }

        window.close();
        assert!(attachment.take_action().is_none());
        assert!(first(view).is_null());
        assert!(query::<Id>(trigger, c"accessibilityParent").is_null());
        assert!(!press(trigger));
        query::<()>(trigger, c"release");
        println!(
            "macos_window_owner: navigation focus, link removal and disclosure teardown passed"
        );
    }

    pub fn run() {
        assert!(std::thread::spawn(|| {
            std::panic::catch_unwind(|| AppKitWindow::new("Worker", [0.0, 0.0], [400.0, 300.0]))
                .is_err()
        })
        .join()
        .unwrap());

        for size in INVALID_SIZES.into_iter().chain([[513.0, 10_000.0]]) {
            assert!(
                std::panic::catch_unwind(|| AppKitWindow::new("Invalid", [0.0; 2], size)).is_err()
            );
        }
        for origin in [
            [f64::NAN, 0.0],
            [0.0, f64::INFINITY],
            [1e15, 0.0],
            [0.0, -1e15],
            // The input origin is in range but the far frame edge is not.
            [32_700.0, 0.0],
            // The content fits here, but the title bar extends past the limit.
            [0.0, 32_450.0],
        ] {
            assert!(std::panic::catch_unwind(|| AppKitWindow::new(
                "Invalid",
                origin,
                [513.0, 317.0]
            ))
            .is_err());
        }

        let window = AppKitWindow::new("Owned window", [100.0, 100.0], [513.0, 317.0]);
        let other = AppKitWindow::new("Independent window", [200.0, 200.0], [400.0, 300.0]);
        let view = window.content_view();
        let metrics = view.metrics();
        assert!(window.is_occluded());
        assert_eq!(metrics.logical_size, [513.0, 317.0]);
        assert!(!metrics.in_live_resize);
        assert!(metrics.scale_factor.is_finite() && metrics.scale_factor > 0.0);
        for (points, pixels) in metrics.logical_size.into_iter().zip(metrics.backing_size) {
            assert_eq!(points * metrics.scale_factor, pixels);
        }
        assert!(!window.take_redraw_request());

        for size in INVALID_SIZES.into_iter().chain([[513.0, 10_000.0]]) {
            assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                window.set_content_size(size);
            }))
            .is_err());
            assert_eq!(view.metrics(), metrics);
            assert!(!window.take_redraw_request());
        }

        window.request_redraw();
        window.request_redraw();
        assert!(window.take_redraw_request());
        assert!(!window.take_redraw_request());

        window.set_content_size([640.0, 400.0]);
        window.set_content_size([400.0, 240.0]);
        assert_eq!(view.as_raw(), window.content_view().as_raw());
        assert_eq!(view.metrics().logical_size, [400.0, 240.0]);
        assert!(window.take_redraw_request());
        assert!(!window.take_redraw_request());
        assert!(!other.take_redraw_request());

        window.show();
        assert!(window.take_redraw_request());
        assert!(!window.take_redraw_request());
        assert!(!other.take_redraw_request());

        unsafe { check_pending_resize_invalidation(&window) };
        assert!(window.take_redraw_request());
        assert!(!window.take_redraw_request());

        // Exercise the real filtered AppKit notification registrations.
        // Physical display transitions and tracking are interactive checks.
        unsafe {
            post(&window, NSWindowDidChangeBackingPropertiesNotification);
            post(&window, NSWindowDidEndLiveResizeNotification);
        }
        assert!(window.take_redraw_request());
        assert!(!window.take_redraw_request());
        assert!(!other.take_redraw_request());

        unsafe { send_void(&window, c"close") };
        let closed_size = view.metrics().logical_size;
        assert!(window.is_closed());
        assert!(window.is_occluded());
        assert!(!other.is_closed());
        window.close();
        window.show();
        window.request_redraw();
        assert!(!window.take_redraw_request());
        window.set_content_size([300.0, 200.0]);
        assert_eq!(view.metrics().logical_size, closed_size);
        drop(window);

        other.close();
        other.close();
        assert!(other.is_closed());
        let replacement = AppKitWindow::new("Replacement", [100.0, 100.0], [400.0, 300.0]);
        replacement.request_redraw();
        assert!(replacement.take_redraw_request());
        let accessibility_window =
            AppKitWindow::new("Owned AX lease", [100.0, 100.0], [400.0, 240.0]);
        unsafe {
            check_accessibility_lease(&accessibility_window, &replacement);
            check_checkbox_notifications(&replacement);
            check_progress(&replacement);
            check_control_roles(&replacement);
        }
        println!("macos_window_owner: lifecycle, backing metrics and redraw checks passed");
    }
}

fn main() {
    #[cfg(target_os = "macos")]
    appkit::run();
    #[cfg(not(target_os = "macos"))]
    println!("macos_window_owner: unsupported platform; no AppKit checks ran");
}
