use super::native::{frame, send0, send1, Application, Bool, Frame, Id, Pool};
use super::{tree, Surface};
use mikui_native::appkit::{AccessibilityAttachment, AppKitWindow};
use mikui_runtime::NodeId;
use mikui_wgpu::app::AppKitAccessibility;
use std::cell::Cell;
use std::ffi::{c_char, CStr};
use std::time::{Duration, Instant};

unsafe fn children(element: Id) -> Vec<Id> {
    let array: Id = send0(element, c"accessibilityChildren");
    (0..send0::<usize>(array, c"count"))
        .map(|index| send1(array, c"objectAtIndex:", index))
        .collect()
}

unsafe fn text(element: Id, selector: &CStr) -> String {
    let value: Id = send0(element, selector);
    assert!(!value.is_null(), "missing value for {selector:?}");
    let bytes: *const c_char = send0(value, c"UTF8String");
    CStr::from_ptr(bytes).to_str().unwrap().to_owned()
}

fn press(button: Id) -> bool {
    unsafe { send0::<Bool>(button, c"accessibilityPerformPress") != Bool::from(false) }
}

struct Retained(Id);
impl Retained {
    unsafe fn new(element: Id) -> Self {
        Self(send0(element, c"retain"))
    }
}
impl Drop for Retained {
    fn drop(&mut self) {
        unsafe { send0::<()>(self.0, c"release") };
    }
}

pub(super) fn exercise(
    application: &Application,
    window: &AppKitWindow,
    owner: &mut AppKitAccessibility<'_>,
    surface: &mut Surface<'_>,
    button_id: NodeId,
    count: &Cell<u32>,
) {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut foreground = application.foreground(window);
    while !foreground.ready() && !window.is_closed() && Instant::now() < deadline {
        let _pool = Pool::new();
        application.pump_one();
        foreground = application.foreground(window);
    }
    assert!(
        foreground.ready(),
        "AppKit window did not reach the foreground: {foreground:?}"
    );
    eprintln!("AppKit window ready: {foreground:?}");
    let view = window.content_view().as_raw().as_ptr();
    let frame_result = owner.redraw(|app| surface.present(app));
    assert!(frame_result.presented && !frame_result.published);
    assert!(unsafe { children(view) }.is_empty());
    assert!(owner.set_enabled(true));
    assert!(AccessibilityAttachment::attach(window).is_none());
    let failed = owner.redraw(|_| false);
    assert!(!failed.presented && !failed.published);
    assert!(unsafe { children(view) }.is_empty());
    let result = owner.redraw(|app| surface.present(app));
    assert!(result.presented && result.published);

    let roots = unsafe { children(view) };
    assert_eq!(roots.len(), 1);
    let controls = unsafe { children(roots[0]) };
    assert_eq!(controls.len(), 2);
    let button = unsafe { Retained::new(controls[1]) };
    let first_frame = unsafe { frame(button.0) };
    unsafe {
        assert_eq!(text(roots[0], c"accessibilityRole"), "AXGroup");
        assert_eq!(text(controls[0], c"accessibilityRole"), "AXStaticText");
        assert_eq!(
            text(controls[0], c"accessibilityValue"),
            "Owned WGPU accessibility"
        );
        assert_eq!(text(button.0, c"accessibilityRole"), "AXButton");
        assert_eq!(text(button.0, c"accessibilityLabel"), "Count: 0");
        assert_eq!(send0::<Id>(button.0, c"accessibilityParent"), roots[0]);
        assert!(first_frame.width > 0.0 && first_frame.height > 0.0);
        send1::<_, ()>(button.0, c"setAccessibilityFocused:", Bool::from(true));
    }
    assert!(window.take_redraw_request());
    let result = owner.redraw(|app| surface.present(app));
    assert!(result.action_applied && result.presented && result.published);
    assert_eq!(
        unsafe { send0::<Bool>(button.0, c"isAccessibilityFocused") },
        Bool::from(true)
    );
    assert_eq!(count.get(), 0);

    assert!(press(button.0));
    assert!(!press(button.0));
    assert!(window.take_redraw_request());
    let result = owner.redraw(|app| {
        assert!(
            unsafe { children(view) }.is_empty(),
            "AX publication preceded presentation"
        );
        surface.present(app)
    });
    assert!(result.action_applied && result.presented && result.published);
    assert_eq!(count.get(), 1);
    assert_eq!(unsafe { children(roots[0]) }[1], button.0);
    assert_eq!(unsafe { text(button.0, c"accessibilityLabel") }, "Count: 1");

    assert!(press(button.0));
    window.set_content_size([520.0, 330.0]);
    assert!(unsafe { children(view) }.is_empty());
    assert!(!press(button.0));
    let result = owner.redraw(|app| surface.present(app));
    assert!(!result.action_applied && result.presented && result.published);
    assert_eq!(unsafe { children(roots[0]) }[1], button.0);

    assert!(press(button.0));
    let (replacement, same_id) = tree("Replacement");
    assert_eq!(button_id, same_id);
    let result = owner.update(
        |app| {
            *app.core().unwrap().borrow_mut().tree_mut() = replacement;
        },
        |app| surface.present(app),
    );
    assert!(!result.action_applied && result.presented && result.published);
    assert_eq!(count.get(), 1);
    let new_root = unsafe { children(view) }[0];
    let new_button = unsafe { Retained::new(children(new_root)[1]) };
    assert_ne!(new_button.0, button.0);
    assert_eq!(
        unsafe { text(new_button.0, c"accessibilityLabel") },
        "Replacement"
    );
    assert!(!press(button.0));
    assert!(!press(new_button.0));
    assert_eq!(unsafe { frame(button.0) }, Frame::default());

    assert!(owner.set_enabled(false));
    assert!(unsafe { children(view) }.is_empty());
    assert!(owner.set_enabled(true));
    let result = owner.redraw(|app| surface.present(app));
    assert!(result.presented && result.published);
    let new_root = unsafe { children(view) }[0];
    let newest = unsafe { Retained::new(children(new_root)[1]) };
    assert_ne!(newest.0, new_button.0);
    // The replacement has no Press handler. Check the live parent and frame
    // as well, so rejecting Press alone cannot pass the close check.
    assert_eq!(
        unsafe { send0::<Id>(newest.0, c"accessibilityParent") },
        new_root
    );
    let live = unsafe { frame(newest.0) };
    assert!(live.width > 0.0 && live.height > 0.0);
    let foreground = application.foreground(window);
    assert!(foreground.ready(), "lost foreground: {foreground:?}");
    window.close();
    assert!(window.is_closed());
    assert!(unsafe { children(view) }.is_empty());
    assert!(!press(newest.0));
    assert!(unsafe { send0::<Id>(newest.0, c"accessibilityParent") }.is_null());
    assert_eq!(unsafe { frame(newest.0) }, Frame::default());
    assert!(!owner.set_enabled(true));
    println!("AppKit accessibility smoke passed on a presented Metal surface");
}
