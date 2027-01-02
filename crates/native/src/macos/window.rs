use super::input::AppKitInputSessionId;
use super::{
    assert_main_thread, class, class_addMethod, from_objc_bool, ns_string, objc_allocateClassPair,
    objc_msgSend, objc_registerClassPair, sel, send0, send0_rect, send1, shared_application,
    string_from_ns_string, to_objc_bool, AutoreleasePool, Id, NSRect, ObjcBool, Sel,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::{self, NonNull};
use std::rc::Rc;
use std::sync::Once;

mod accessibility;
mod application;
mod commands;
mod keys;
mod text_input;
#[doc(hidden)]
pub use accessibility::accessibility_tree_is_publishable;
pub use accessibility::{
    AccessibilityAction, AccessibilityAttachment, AccessibilityControls, AccessibilityEditor,
    AccessibilityExtras, AccessibilityGeneration, AccessibilityNode, AccessibilityRole,
    AccessibilityTextRequest, AccessibilityValue,
};
pub use application::{
    AppKitApplication, AppKitEvent, AppKitEventRef, AppKitRetainedEvent, AppKitWake,
};
pub use commands::{AppKitCommand, AppKitCommandAttachment};
pub use text_input::{
    AppKitTextCaret, AppKitTextEdit, AppKitTextEditKind, AppKitTextFocus, AppKitTextGeneration,
    AppKitTextInputError, AppKitTextInputSession, AppKitTextState, AppKitTextVersion,
};

#[link(name = "AppKit", kind = "framework")]
extern "C" {
    static NSWindowDidResizeNotification: Id;
    static NSWindowDidMoveNotification: Id;
    static NSWindowDidChangeBackingPropertiesNotification: Id;
    static NSWindowDidEndLiveResizeNotification: Id;
    static NSWindowDidChangeOcclusionStateNotification: Id;
    static NSWindowWillCloseNotification: Id;
    static NSWindowDidResignKeyNotification: Id;
}

#[repr(C)]
struct Size {
    width: f64,
    height: f64,
}

const WINDOW_STYLE: usize = 1 | 2 | 4 | 8; // titled, closable, miniaturizable, resizable
const FULL_SIZE_CONTENT_VIEW: usize = 1 << 15; // NSWindowStyleMaskFullSizeContentView
const TITLE_HIDDEN: isize = 1; // NSWindowTitleHidden
                               // AppKit documents a 10,000-point WindowServer size limit for setContentSize:.
const MAX_FRAME_SIZE: f64 = 10_000.0;
// Keep both frame corners in a conservative range of screen coordinates.
const MAX_FRAME_COORDINATE: f64 = 32_767.0;

#[derive(Default)]
struct Events {
    redraw: Cell<bool>,
    resigned: Cell<bool>,
    driver: Cell<Option<application::DriverRef>>,
    closed: Cell<bool>,
    /// A test without a screen has the window count as visible and key.
    assume_shown: Cell<bool>,
    accessibility: RefCell<std::rc::Weak<accessibility::Publication>>,
    key_session: Cell<Option<AppKitInputSessionId>>,
    key_owners: RefCell<HashMap<u16, keys::KeyOwner>>,
    text_receiver: RefCell<std::rc::Weak<text_input::Receiver>>,
    commands: RefCell<commands::Commands>,
    /// How many `sendEvent:` calls of the window are running.
    sending: Cell<usize>,
}

impl Events {
    fn deactivate_input(&self) {
        // Fence the receiver before releasing any retained host responders.
        let _targets = self.retire_keys(None);
        let receiver = self.text_receiver.borrow().upgrade();
        if let Some(receiver) = receiver {
            receiver.revoke();
        }
    }

    fn invalidate_text_coordinates(&self) {
        let receiver = self.text_receiver.borrow().upgrade();
        if let Some(receiver) = receiver {
            receiver.invalidate_coordinates();
        }
    }

    fn invalidate_accessibility(&self) {
        let publication = self.accessibility.borrow().upgrade();
        if let Some(publication) = publication {
            publication.invalidate_between_frames();
            self.redraw.set(true);
        }
    }

    fn detach_accessibility(&self) {
        let publication = self.accessibility.take().upgrade();
        if let Some(publication) = publication {
            publication.detach();
        }
    }
}

thread_local! {
    static WINDOW_EVENTS: RefCell<HashMap<Id, Rc<Events>>> = RefCell::default();
}

extern "C" fn needs_redraw(_observer: Id, _selector: Sel, notification: Id) {
    let name: Id = unsafe { send0(notification, sel("name")) };
    let moved =
        unsafe { from_objc_bool(send1(name, sel("isEqual:"), NSWindowDidMoveNotification)) };
    let occlusion = unsafe {
        from_objc_bool(send1(
            name,
            sel("isEqual:"),
            NSWindowDidChangeOcclusionStateNotification,
        ))
    };
    with_window_events(notification, |events| {
        // It counts as visible for the whole test: a window that covers it
        // must not discard an accessibility action that waits for its turn.
        if occlusion && events.assume_shown.get() {
            return;
        }
        events.invalidate_text_coordinates();
        if !moved || events.accessibility.borrow().strong_count() != 0 {
            events.redraw.set(true);
            events.invalidate_accessibility();
        }
    });
}

extern "C" fn resigned_key(_observer: Id, _selector: Sel, notification: Id) {
    with_window_events(notification, |events| {
        // It counts as key for the whole test: another application that takes
        // the keyboard must not end a press or an edit.
        if events.assume_shown.get() {
            return;
        }
        events.resigned.set(true);
        events.deactivate_input();
    });
}

extern "C" fn will_close(_observer: Id, _selector: Sel, notification: Id) {
    with_window_events(notification, |events| {
        events.closed.set(true);
        events.deactivate_input();
        events.detach_accessibility();
    });
}

fn with_window_events(notification: Id, update: impl FnOnce(&Events)) {
    let window: Id = unsafe { send0(notification, sel("object")) };
    if let Some(events) = window_events(window) {
        update(&events);
    }
}

fn window_events(window: Id) -> Option<Rc<Events>> {
    WINDOW_EVENTS
        .try_with(|windows| windows.borrow().get(&window).cloned())
        .ok()
        .flatten()
}

fn observer_class() -> Id {
    static REGISTER: Once = Once::new();
    const NAME: &str = "MikuiNativeWindowObserver";
    REGISTER.call_once(|| unsafe {
        let observer =
            objc_allocateClassPair(class("NSObject"), c"MikuiNativeWindowObserver".as_ptr(), 0);
        assert!(!observer.is_null(), "could not allocate {NAME}");
        assert!(from_objc_bool(class_addMethod(
            observer,
            sel("mikuiWindowNeedsRedraw:"),
            needs_redraw as *const c_void,
            c"v@:@".as_ptr(),
        )));
        assert!(from_objc_bool(class_addMethod(
            observer,
            sel("mikuiWindowWillClose:"),
            will_close as *const c_void,
            c"v@:@".as_ptr(),
        )));
        assert!(from_objc_bool(class_addMethod(
            observer,
            sel("mikuiWindowResignedKey:"),
            resigned_key as *const c_void,
            c"v@:@".as_ptr(),
        )));
        objc_registerClassPair(observer);
    });
    class(NAME)
}

fn check_size([width, height]: [f64; 2]) {
    assert!(
        [width, height]
            .into_iter()
            .all(|dimension| dimension > 0.0 && dimension <= MAX_FRAME_SIZE),
        "AppKit dimensions must be positive and at most {MAX_FRAME_SIZE} points"
    );
}

fn check_coordinates([x, y]: [f64; 2]) {
    assert!(
        x.abs() <= MAX_FRAME_COORDINATE && y.abs() <= MAX_FRAME_COORDINATE,
        "AppKit coordinates must be within ±{MAX_FRAME_COORDINATE} points"
    );
}

fn check_frame(frame: NSRect) {
    check_size([frame.width, frame.height]);
    check_coordinates([frame.x, frame.y]);
    check_coordinates([frame.x + frame.width, frame.y + frame.height]);
}

/// Content-view geometry observed from AppKit in a single main-thread turn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowMetrics {
    /// Width and height in AppKit points.
    pub logical_size: [f64; 2],
    /// Width and height in backing pixels, before rounding to a surface extent.
    pub backing_size: [f64; 2],
    /// The window's current ratio of backing pixels to AppKit points.
    pub scale_factor: f64,
    /// Whether AppKit is tracking a live resize of the view.
    pub in_live_resize: bool,
}

/// Title-bar presentation for an owned [`AppKitWindow`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AppKitWindowChrome {
    /// The standard opaque title bar above the content.
    #[default]
    Standard,
    /// Content extends under a transparent title bar with no title text.
    /// AppKit keeps the native close, minimize and zoom buttons, so
    /// dragging, full screen and the window menu behave as usual.
    Compact,
}

impl AppKitWindowChrome {
    fn style(self) -> usize {
        match self {
            Self::Standard => WINDOW_STYLE,
            Self::Compact => WINDOW_STYLE | FULL_SIZE_CONTENT_VIEW,
        }
    }
}

/// An owned, initially hidden AppKit window with a stable content view.
///
/// Create and use the window on the macOS main thread. The host controls
/// application launch, activation, menus and native event dispatch. AppKit
/// notifications coalesce into redraw requests without calling host Rust
/// code. From a host render turn, call [`Self::take_redraw_request`] and
/// read [`AppKitContentView::metrics`] before configuring a surface. Hosts
/// that render during native tracking must schedule their render turn in
/// the relevant run-loop modes.
///
/// An unsafe surface adapter must preserve the window borrow until the GPU
/// surface is destroyed. Dropping the owner closes the window and releases
/// its native objects on the main thread.
///
/// ```no_run
/// use mikui_native::appkit::AppKitWindow;
///
/// // Run on the main thread, with application setup and event dispatch
/// // supplied by the host.
/// let window = AppKitWindow::new("Preview", [120.0, 120.0], [640.0, 400.0]);
/// window.show();
/// // In a host render turn:
/// if !window.is_occluded() && window.take_redraw_request() {
///     let view = window.content_view();
///     let metrics = view.metrics();
///     assert!(metrics.scale_factor > 0.0);
/// }
/// ```
///
/// ```compile_fail
/// use mikui_native::appkit::AppKitWindow;
///
/// let window = AppKitWindow::new("Preview", [0.0, 0.0], [640.0, 400.0]);
/// std::thread::spawn(move || drop(window));
/// ```
pub struct AppKitWindow {
    window: NonNull<c_void>,
    content: NonNull<c_void>,
    observer: Id,
    center: Id,
    events: Rc<Events>,
}

impl AppKitWindow {
    /// Create a titled, closable, miniaturizable, resizable window.
    ///
    /// The origin and content size are in AppKit points. The shared
    /// application is initialized if needed. The host handles launch and
    /// activation policy.
    ///
    /// # Panics
    ///
    /// Panics off the main thread, for non-finite coordinates or non-positive
    /// sizes, or if AppKit fails to create the window. The decorated frame
    /// dimensions must be at most 10,000 points and both corners must be
    /// within ±32,767 points on each axis.
    pub fn new(title: &str, origin: [f64; 2], content_size: [f64; 2]) -> Self {
        Self::with_chrome(title, origin, content_size, AppKitWindowChrome::Standard)
    }

    /// Create a window like [`Self::new`] with the requested title-bar chrome.
    ///
    /// # Panics
    ///
    /// Panics under the same conditions as [`Self::new`].
    pub fn with_chrome(
        title: &str,
        [x, y]: [f64; 2],
        content_size: [f64; 2],
        chrome: AppKitWindowChrome,
    ) -> Self {
        let style = chrome.style();
        let [width, height] = content_size;
        let content_rect = NSRect {
            x,
            y,
            width,
            height,
        };
        check_frame(content_rect);
        assert_main_thread();
        let _pool = AutoreleasePool::new();
        unsafe {
            shared_application();
            let window_class = keys::window_class();
            check_frame(initial_frame_rect(window_class, content_rect, style));
            let observer_class = observer_class();
            let allocated: Id = send0(window_class, sel("alloc"));
            let init: unsafe extern "C" fn(Id, Sel, NSRect, usize, usize, ObjcBool) -> Id =
                std::mem::transmute(objc_msgSend as *const ());
            let window = init(
                allocated,
                sel("initWithContentRect:styleMask:backing:defer:"),
                content_rect,
                style,
                2, // NSBackingStoreBuffered
                to_objc_bool(false),
            );
            let window = NonNull::new(window).expect("AppKit could not create NSWindow");
            // Close orders the window out. This owner balances the +1 from init.
            send1::<_, ()>(
                window.as_ptr(),
                sel("setReleasedWhenClosed:"),
                to_objc_bool(false),
            );
            let content: Id = send0(window.as_ptr(), sel("contentView"));
            let Some(content) = NonNull::new(content) else {
                send0::<()>(window.as_ptr(), sel("release"));
                panic!("AppKit window has no content view");
            };
            // Replace AppKit's plain view with one whose accessibility hit
            // test reaches nested elements.
            let view: Id = send0(accessibility::content_view_class(), sel("alloc"));
            let init: unsafe extern "C" fn(Id, Sel, NSRect) -> Id =
                std::mem::transmute(objc_msgSend as *const ());
            let frame = send0_rect(content.as_ptr(), sel("frame"));
            let view = init(view, sel("initWithFrame:"), frame);
            send1::<_, ()>(window.as_ptr(), sel("setContentView:"), view);
            // The window retains its content view.
            send0::<()>(view, sel("release"));
            let content = NonNull::new(view).expect("AppKit could not create a content view");
            send0::<Id>(content.as_ptr(), sel("retain"));
            // Report the pointer leaving the content view while the window
            // stays key: AppKit sends no coordinate outside the view for it.
            // MouseEnteredAndExited | ActiveInActiveApp | InVisibleRect.
            let tracking: unsafe extern "C" fn(Id, Sel, NSRect, usize, Id, Id) -> Id =
                std::mem::transmute(objc_msgSend as *const ());
            let area = tracking(
                send0(class("NSTrackingArea"), sel("alloc")),
                sel("initWithRect:options:owner:userInfo:"),
                NSRect::default(),
                0x01 | 0x40 | 0x200,
                content.as_ptr(),
                ptr::null_mut(),
            );
            if !area.is_null() {
                send1::<_, ()>(content.as_ptr(), sel("addTrackingArea:"), area);
                send0::<()>(area, sel("release"));
            }
            send1::<_, ()>(window.as_ptr(), sel("setTitle:"), ns_string(title));
            if chrome == AppKitWindowChrome::Compact {
                send1::<_, ()>(
                    window.as_ptr(),
                    sel("setTitlebarAppearsTransparent:"),
                    to_objc_bool(true),
                );
                send1::<_, ()>(window.as_ptr(), sel("setTitleVisibility:"), TITLE_HIDDEN);
            }

            let events = Rc::new(Events::default());
            WINDOW_EVENTS
                .with(|windows| windows.borrow_mut().insert(window.as_ptr(), events.clone()));
            let observer: Id = send0(observer_class, sel("new"));
            let center: Id = send0(class("NSNotificationCenter"), sel("defaultCenter"));
            for name in [
                NSWindowDidResizeNotification,
                NSWindowDidMoveNotification,
                NSWindowDidChangeBackingPropertiesNotification,
                NSWindowDidEndLiveResizeNotification,
                NSWindowDidChangeOcclusionStateNotification,
                NSWindowWillCloseNotification,
                NSWindowDidResignKeyNotification,
            ] {
                let action = if name == NSWindowWillCloseNotification {
                    sel("mikuiWindowWillClose:")
                } else if name == NSWindowDidResignKeyNotification {
                    sel("mikuiWindowResignedKey:")
                } else {
                    sel("mikuiWindowNeedsRedraw:")
                };
                let add: unsafe extern "C" fn(Id, Sel, Id, Sel, Id, Id) =
                    std::mem::transmute(objc_msgSend as *const ());
                add(
                    center,
                    sel("addObserver:selector:name:object:"),
                    observer,
                    action,
                    name,
                    window.as_ptr(),
                );
            }
            Self {
                window,
                content,
                observer,
                center,
                events,
            }
        }
    }

    /// Show the window and make it key when the application is active.
    ///
    /// A closed window stays closed.
    pub fn show(&self) {
        if !self.is_closed() {
            let _pool = AutoreleasePool::new();
            unsafe {
                send1::<_, ()>(
                    self.window.as_ptr(),
                    sel("makeKeyAndOrderFront:"),
                    ptr::null_mut::<c_void>(),
                );
            }
            self.request_redraw();
        }
    }

    /// Keep the window above the others, so that a recorded run is not
    /// covered.
    #[doc(hidden)]
    pub fn __debug_keep_on_top(&self) {
        // NSFloatingWindowLevel, which winit's "always on top" is too.
        const FLOATING: isize = 3;
        let _pool = AutoreleasePool::new();
        unsafe { send1::<_, ()>(self.window.as_ptr(), sel("setLevel:"), FLOATING) };
    }

    /// Close the window. The owner keeps its native references until drop.
    pub fn close(&self) {
        if !self.events.closed.replace(true) {
            let _pool = AutoreleasePool::new();
            self.events.deactivate_input();
            self.events.detach_accessibility();
            unsafe { send0::<()>(self.window.as_ptr(), sel("close")) };
        }
    }

    /// Whether the window has closed, including through AppKit's close button.
    pub fn is_closed(&self) -> bool {
        self.events.closed.get()
    }

    /// Whether the window's effective appearance is a dark variant, so a
    /// host can follow the system light/dark setting. Read it on the main
    /// thread when AppKit reports an appearance change or before a frame.
    pub fn prefers_dark(&self) -> bool {
        let _pool = AutoreleasePool::new();
        unsafe {
            let appearance: Id = send0(self.window.as_ptr(), sel("effectiveAppearance"));
            if appearance.is_null() {
                return false;
            }
            let name: Id = send0(appearance, sel("name"));
            !name.is_null() && string_from_ns_string(name).contains("Dark")
        }
    }

    /// Whether AppKit reports no visible part of the window, including
    /// when it is hidden or closed.
    pub fn is_occluded(&self) -> bool {
        const VISIBLE: usize = 1 << 1; // NSWindowOcclusionStateVisible
        self.is_closed()
            || !self.events.assume_shown.get()
                && unsafe {
                    send0::<usize>(self.window.as_ptr(), sel("occlusionState")) & VISIBLE == 0
                }
    }

    /// Have [`Self::is_occluded`] answer false and [`Self::is_key`] true until
    /// the window closes, whatever resigns it, for tests that run where no
    /// window can be seen.
    #[doc(hidden)]
    pub fn __debug_assume_shown(&self) {
        self.events.assume_shown.set(true);
    }

    /// Report that the window resigned key, as AppKit does when another window
    /// or application takes it, for tests.
    #[doc(hidden)]
    pub fn __debug_post_resigned_key(&self) {
        let _pool = AutoreleasePool::new();
        unsafe {
            let post: unsafe extern "C" fn(Id, Sel, Id, Id) =
                std::mem::transmute(objc_msgSend as *const ());
            post(
                self.center,
                sel("postNotificationName:object:"),
                NSWindowDidResignKeyNotification,
                self.window.as_ptr(),
            );
        }
    }

    /// Request a content size in AppKit points. Read actual geometry from
    /// the view after AppKit applies its constraints. A closed window stays
    /// at its last size.
    ///
    /// # Panics
    ///
    /// Panics for non-positive or non-finite sizes or if the resulting
    /// decorated frame exceeds the geometry limits in [Self::new].
    pub fn set_content_size(&self, size: [f64; 2]) {
        check_size(size);
        if !self.is_closed() {
            let _pool = AutoreleasePool::new();
            let [width, height] = size;
            unsafe {
                let window = self.window.as_ptr();
                let current = send0_rect(window, sel("frame"));
                let decorated = send1_rect(
                    window,
                    sel("frameRectForContentRect:"),
                    NSRect {
                        x: 0.0,
                        y: 0.0,
                        width,
                        height,
                    },
                );
                // setContentSize: preserves the top-left frame corner.
                check_frame(NSRect {
                    x: current.x,
                    y: current.y + current.height - decorated.height,
                    ..decorated
                });
                self.events.invalidate_accessibility();
                send1::<_, ()>(window, sel("setContentSize:"), Size { width, height })
            };
        }
    }

    /// Invalidate the native view and queue a redraw for the next host render
    /// turn. Multiple requests coalesce into one host redraw. Call on the
    /// main thread.
    pub fn request_redraw(&self) {
        if !self.is_closed() {
            self.events.redraw.set(true);
            let _pool = AutoreleasePool::new();
            unsafe {
                send1::<_, ()>(
                    self.content.as_ptr(),
                    sel("setNeedsDisplay:"),
                    to_objc_bool(true),
                )
            };
        }
    }

    /// Take one pending redraw. Explicit invalidation, show, resize,
    /// backing changes, end of live resize and occlusion changes can
    /// each schedule work. A closed window returns false.
    /// Check [Self::is_occluded] first to leave the request pending while
    /// presentation is suspended.
    pub fn take_redraw_request(&self) -> bool {
        self.events.redraw.replace(false) && !self.is_closed()
    }

    /// Borrow the native content view for surface creation and measurement.
    pub fn content_view(&self) -> AppKitContentView<'_> {
        AppKitContentView(self)
    }

    /// Raw `NSWindow` pointer, valid on the main thread while this owner
    /// lives. Native interop must preserve the owner's close/release policy
    /// and leave the installed content view in place.
    pub fn as_raw(&self) -> NonNull<c_void> {
        self.window
    }
}

impl Drop for AppKitWindow {
    fn drop(&mut self) {
        let _pool = AutoreleasePool::new();
        self.close();
        unsafe {
            send1::<_, ()>(self.center, sel("removeObserver:"), self.observer);
            let _ = WINDOW_EVENTS
                .try_with(|windows| windows.borrow_mut().remove(&self.window.as_ptr()));
            send0::<()>(self.observer, sel("release"));
            send0::<()>(self.content.as_ptr(), sel("release"));
            send0::<()>(self.window.as_ptr(), sel("release"));
        }
    }
}

/// A main-thread borrow of an owned AppKit window's content view.
///
/// ```compile_fail
/// use mikui_native::appkit::AppKitWindow;
///
/// let window = AppKitWindow::new("Preview", [0.0, 0.0], [640.0, 400.0]);
/// let view = window.content_view();
/// drop(window);
/// let _ = view.as_raw();
/// ```
pub struct AppKitContentView<'window>(&'window AppKitWindow);

impl AppKitContentView<'_> {
    /// Raw `NSView` pointer for an AppKit surface adapter. Any use of the
    /// pointer must stay on the main thread within this borrow.
    pub fn as_raw(&self) -> NonNull<c_void> {
        self.0.content
    }

    /// Read content bounds, backing bounds and scale directly from AppKit.
    pub fn metrics(&self) -> WindowMetrics {
        let _pool = AutoreleasePool::new();
        let view = self.as_raw().as_ptr();
        unsafe {
            let bounds = send0_rect(view, sel("bounds"));
            let backing = send1_rect(view, sel("convertRectToBacking:"), bounds);
            WindowMetrics {
                logical_size: [bounds.width, bounds.height],
                backing_size: [backing.width, backing.height],
                scale_factor: send0(self.0.window.as_ptr(), sel("backingScaleFactor")),
                in_live_resize: from_objc_bool(send0(view, sel("inLiveResize"))),
            }
        }
    }
}

// A 32-byte NSRect return uses stret on Intel, as does send0_rect.
unsafe fn send1_rect(receiver: Id, selector: Sel, rect: NSRect) -> NSRect {
    #[cfg(target_arch = "aarch64")]
    {
        send1(receiver, selector, rect)
    }
    #[cfg(target_arch = "x86_64")]
    {
        extern "C" {
            fn objc_msgSend_stret();
        }
        let call: unsafe extern "C" fn(*mut NSRect, Id, Sel, NSRect) =
            std::mem::transmute(objc_msgSend_stret as *const ());
        let mut result = std::mem::MaybeUninit::uninit();
        call(result.as_mut_ptr(), receiver, selector, rect);
        result.assume_init()
    }
}

unsafe fn initial_frame_rect(window_class: Id, content: NSRect, style: usize) -> NSRect {
    let selector = sel("frameRectForContentRect:styleMask:");
    #[cfg(target_arch = "aarch64")]
    {
        let call: unsafe extern "C" fn(Id, Sel, NSRect, usize) -> NSRect =
            std::mem::transmute(objc_msgSend as *const ());
        call(window_class, selector, content, style)
    }
    #[cfg(target_arch = "x86_64")]
    {
        extern "C" {
            fn objc_msgSend_stret();
        }
        let call: unsafe extern "C" fn(*mut NSRect, Id, Sel, NSRect, usize) =
            std::mem::transmute(objc_msgSend_stret as *const ());
        let mut result = std::mem::MaybeUninit::uninit();
        call(result.as_mut_ptr(), window_class, selector, content, style);
        result.assume_init()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_chrome_keeps_native_buttons_and_resizing() {
        assert_eq!(AppKitWindowChrome::default(), AppKitWindowChrome::Standard);
        assert_eq!(AppKitWindowChrome::Standard.style(), WINDOW_STYLE);
        let compact = AppKitWindowChrome::Compact.style();
        // Titled, closable, miniaturizable and resizable stay set, so the
        // traffic lights, zoom, full screen and title-bar drag are native.
        assert_eq!(compact & WINDOW_STYLE, WINDOW_STYLE);
        assert_eq!(compact & FULL_SIZE_CONTENT_VIEW, FULL_SIZE_CONTENT_VIEW);
    }
}
