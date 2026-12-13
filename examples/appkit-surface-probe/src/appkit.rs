//! Private main-thread host and scoped child lease. Public SDK signatures;
//! no GPU dependency or production window/input API.

#[path = "appkit/attachment.rs"]
pub(super) mod attachment;
#[path = "appkit/chrome.rs"]
pub(super) mod chrome;
#[path = "appkit/text_input.rs"]
pub(super) mod text_input;

use std::ffi::{c_char, c_void, CStr};
use std::marker::PhantomData;
use std::ptr;
#[cfg(feature = "surface")]
use std::ptr::NonNull;
use std::rc::Rc;
use std::time::{Duration, Instant};

type Id = *mut c_void;
type Sel = *const c_void;
#[cfg(target_arch = "aarch64")]
type Bool = bool;
#[cfg(target_arch = "x86_64")]
type Bool = i8;
fn boolean(value: bool) -> Bool {
    value as Bool
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Point {
    x: f64,
    y: f64,
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Size {
    pub width: f64,
    pub height: f64,
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Rect {
    origin: Point,
    size: Size,
}
#[link(name = "AppKit", kind = "framework")]
extern "C" {
    static NSDefaultRunLoopMode: Id;
}
#[link(name = "QuartzCore", kind = "framework")]
#[cfg(feature = "surface")]
extern "C" {}
#[link(name = "objc")]
extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn sel_registerName(name: *const c_char) -> Sel;
    fn objc_msgSend();
    #[cfg(target_arch = "x86_64")]
    fn objc_msgSend_stret();
    fn objc_autoreleasePoolPush() -> Id;
    fn objc_autoreleasePoolPop(pool: Id);
}
extern "C" {
    fn pthread_main_np() -> i32;
}

// Monomorphic sends only; 32-byte NSRect returns use Intel's stret entry.
unsafe fn send0<R>(object: Id, name: &CStr) -> R {
    let call: unsafe extern "C" fn(Id, Sel) -> R = std::mem::transmute(objc_msgSend as *const ());
    call(object, sel_registerName(name.as_ptr()))
}
unsafe fn send1<A, R>(object: Id, name: &CStr, arg: A) -> R {
    let call: unsafe extern "C" fn(Id, Sel, A) -> R =
        std::mem::transmute(objc_msgSend as *const ());
    call(object, sel_registerName(name.as_ptr()), arg)
}
unsafe fn class(name: &CStr) -> Id {
    let result = objc_getClass(name.as_ptr());
    assert!(!result.is_null(), "missing class {name:?}");
    result
}
unsafe fn rect(object: Id, name: &CStr) -> Rect {
    #[cfg(target_arch = "aarch64")]
    {
        send0(object, name)
    }
    #[cfg(target_arch = "x86_64")]
    {
        let mut result = Rect::default();
        let call: unsafe extern "C" fn(*mut Rect, Id, Sel) =
            std::mem::transmute(objc_msgSend_stret as *const ());
        call(&mut result, object, sel_registerName(name.as_ptr()));
        result
    }
}
unsafe fn backing_rect(view: Id, value: Rect) -> Rect {
    let selector = sel_registerName(c"convertRectToBacking:".as_ptr());
    #[cfg(target_arch = "aarch64")]
    {
        let call: unsafe extern "C" fn(Id, Sel, Rect) -> Rect =
            std::mem::transmute(objc_msgSend as *const ());
        call(view, selector, value)
    }
    #[cfg(target_arch = "x86_64")]
    {
        let mut result = Rect::default();
        let call: unsafe extern "C" fn(*mut Rect, Id, Sel, Rect) =
            std::mem::transmute(objc_msgSend_stret as *const ());
        call(&mut result, view, selector, value);
        result
    }
}

pub(super) struct MainThread(PhantomData<Rc<()>>);
impl MainThread {
    pub fn acquire() -> Self {
        assert_ne!(unsafe { pthread_main_np() }, 0, "AppKit needs main thread");
        Self(PhantomData)
    }
}
pub(super) struct Pool<'a>(Id, PhantomData<&'a MainThread>);
impl<'a> Pool<'a> {
    pub fn new(_: &'a MainThread) -> Self {
        Self(unsafe { objc_autoreleasePoolPush() }, PhantomData)
    }
}
impl Drop for Pool<'_> {
    fn drop(&mut self) {
        unsafe { objc_autoreleasePoolPop(self.0) }
    }
}

pub(super) struct Host<'a> {
    app: Id,
    window: Id,
    main: &'a MainThread,
}
#[derive(Debug, PartialEq)]
pub(super) struct HostState {
    delegate: Id,
    window_delegate: Id,
    menu: Id,
    content: Id,
    children: Vec<Id>,
    policy: isize,
}
impl<'a> Host<'a> {
    // This executable owns process launch policy and this window only.
    pub fn new(main: &'a MainThread, require_retina: bool) -> Self {
        unsafe {
            let app: Id = send0(class(c"NSApplication"), c"sharedApplication");
            assert!(!app.is_null());
            assert!(send1::<_, Bool>(app, c"setActivationPolicy:", 0_isize) != boolean(false));
            send0::<()>(app, c"finishLaunching");
            Self::new_window(main, app, require_retina)
        }
    }
    // A second fixture-owned window reuses process setup; it must not repeat
    // activation-policy selection or finishLaunching in a running application.
    pub fn additional_window(&self) -> Host<'a> {
        Self::new_window(self.main, self.app, false)
    }
    // Private callers supply the checked singleton or a live Host's app.
    fn new_window(main: &'a MainThread, app: Id, require_retina: bool) -> Self {
        unsafe {
            // Select a real Retina screen when requested; never force a
            // synthetic scale onto a window on a scale-1 display.
            let screens: Id = send0(class(c"NSScreen"), c"screens");
            assert!(!screens.is_null());
            let mut retina_origin = None;
            for index in 0..send0::<usize>(screens, c"count") {
                let screen: Id = send1(screens, c"objectAtIndex:", index);
                assert!(!screen.is_null());
                let scale: f64 = send0(screen, c"backingScaleFactor");
                let visible = rect(screen, c"visibleFrame");
                println!("surface_probe screen {index}: scale={scale} visible={visible:?}");
                if scale > 1.0 && retina_origin.is_none() {
                    retina_origin = Some(Point {
                        x: visible.origin.x + 80.0,
                        y: visible.origin.y + 80.0,
                    });
                }
            }
            let allocated: Id = send0(class(c"NSWindow"), c"alloc");
            assert!(!allocated.is_null());
            let init: unsafe extern "C" fn(Id, Sel, Rect, usize, usize, Bool) -> Id =
                std::mem::transmute(objc_msgSend as *const ());
            let window = init(
                allocated,
                sel_registerName(c"initWithContentRect:styleMask:backing:defer:".as_ptr()),
                Rect {
                    origin: Point { x: 120.0, y: 120.0 },
                    size: Size {
                        width: 513.0,
                        height: 317.0,
                    },
                },
                1 | 2 | 4 | 8, // titled, closable, miniaturizable, resizable
                2,
                boolean(false),
            );
            assert!(!window.is_null());
            send1::<_, ()>(window, c"setReleasedWhenClosed:", boolean(false));
            send1::<_, ()>(
                window,
                c"setContentMinSize:",
                Size {
                    width: 161.0,
                    height: 97.0,
                },
            );
            if require_retina {
                if let Some(origin) = retina_origin {
                    send1::<_, ()>(window, c"setFrameOrigin:", origin);
                }
            }
            let title: Id = send1(
                class(c"NSString"),
                c"stringWithUTF8String:",
                c"Mikui AppKit surface probe".as_ptr(),
            );
            assert!(!title.is_null());
            send1::<_, ()>(window, c"setTitle:", title);
            send1::<_, ()>(window, c"makeKeyAndOrderFront:", ptr::null_mut::<c_void>());
            send1::<_, ()>(app, c"activateIgnoringOtherApps:", boolean(true));
            println!(
                "surface_probe host windowNumber={}",
                send0::<isize>(window, c"windowNumber")
            );
            Self { app, window, main }
        }
    }
    pub fn state(&self) -> HostState {
        unsafe {
            let content: Id = send0(self.window, c"contentView");
            assert!(!content.is_null());
            let children: Id = send0(content, c"subviews");
            HostState {
                delegate: send0(self.app, c"delegate"),
                window_delegate: send0(self.window, c"delegate"),
                menu: send0(self.app, c"mainMenu"),
                content,
                children: (0..send0::<usize>(children, c"count"))
                    .map(|index| send1(children, c"objectAtIndex:", index))
                    .collect(),
                policy: send0(self.app, c"activationPolicy"),
            }
        }
    }
    // Only this standalone host asks AppKit to resize. GPU dimensions must
    // come from subsequent view/backing observations, never this request.
    pub fn resize(&self, size: Size) {
        assert!(size.width.is_finite() && size.width >= 161.0 && size.width <= 901.0);
        assert!(size.height.is_finite() && size.height >= 97.0 && size.height <= 557.0);
        unsafe { send1::<_, ()>(self.window, c"setContentSize:", size) }
    }
    #[cfg(feature = "surface")]
    pub fn content_size(&self) -> Size {
        unsafe { rect(send0(self.window, c"contentView"), c"bounds").size }
    }
    // Bounded diagnostic event pump, not a production scheduler or run-loop
    // acceptance claim. Dispatch native events once, never interpret text.
    pub fn pump(&self, duration: Duration) {
        let deadline = Instant::now() + duration;
        while Instant::now() < deadline {
            let _pool = Pool::new(self.main);
            unsafe {
                let date: Id = send1(class(c"NSDate"), c"dateWithTimeIntervalSinceNow:", 0.02_f64);
                let next: unsafe extern "C" fn(Id, Sel, usize, Id, Id, Bool) -> Id =
                    std::mem::transmute(objc_msgSend as *const ());
                let event = next(
                    self.app,
                    sel_registerName(c"nextEventMatchingMask:untilDate:inMode:dequeue:".as_ptr()),
                    usize::MAX,
                    date,
                    NSDefaultRunLoopMode,
                    boolean(true),
                );
                if !event.is_null() {
                    send1::<_, ()>(self.app, c"sendEvent:", event);
                }
                send0::<()>(self.app, c"updateWindows");
            }
        }
    }
}
impl Drop for Host<'_> {
    fn drop(&mut self) {
        unsafe {
            send1::<_, ()>(self.window, c"orderOut:", ptr::null_mut::<c_void>());
            send0::<()>(self.window, c"close");
            send0::<()>(self.window, c"release");
        }
        println!("surface_probe host: window closed/released last");
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg(feature = "surface")]
pub(super) struct Metrics {
    pub logical: Size,
    pub backing: Size,
    pub scale: f64,
    pub in_live_resize: bool,
}
#[cfg(feature = "surface")]
pub(super) struct Child<'host, 'main> {
    view: Id,
    host: &'host Host<'main>,
    attached_state: HostState,
    layer: Id,
}
#[cfg(feature = "surface")]
impl<'host, 'main> Child<'host, 'main> {
    pub fn attach(host: &'host Host<'main>) -> Self {
        unsafe {
            let parent: Id = send0(host.window, c"contentView");
            assert!(!parent.is_null());
            let allocated: Id = send0(class(c"NSView"), c"alloc");
            assert!(!allocated.is_null());
            let view: Id = send1(allocated, c"initWithFrame:", rect(parent, c"bounds"));
            assert!(!view.is_null());
            // NSViewWidthSizable | NSViewHeightSizable: AppKit resizes the
            // rendering child with its host content; no requested-size copy.
            send1::<_, ()>(view, c"setAutoresizingMask:", 2_usize | 16);
            send1::<_, ()>(parent, c"addSubview:", view);
            // Supply a root CAMetalLayer so the surface adapter uses this
            // layer directly. The view retains it; release our allocation.
            let layer = metal_layer(view, host.window);
            assert_eq!(send0::<Id>(view, c"window"), host.window);
            Self {
                view,
                host,
                attached_state: host.state(),
                layer,
            }
        }
    }
    pub fn assert_attached(&self, original: &HostState) {
        let mut expected = HostState {
            children: original.children.clone(),
            ..*original
        };
        expected.children.push(self.view);
        assert_eq!(
            expected, self.attached_state,
            "attachment changed host ownership"
        );
        assert_eq!(
            self.attached_state,
            self.host.state(),
            "host state changed while attached"
        );
        unsafe {
            assert_eq!(send0::<Id>(self.view, c"superview"), original.content);
            assert_eq!(send0::<Id>(self.view, c"window"), self.host.window);
            assert_eq!(send0::<Id>(self.view, c"layer"), self.layer);
            assert_eq!(rect(self.view, c"frame"), rect(original.content, c"bounds"));
        }
        assert_eq!(
            self.metrics().logical,
            self.host.content_size(),
            "child did not follow host bounds"
        );
    }
    // Caller borrows this main-thread lease for the complete surface lifetime.
    pub fn raw_view(&self) -> NonNull<c_void> {
        NonNull::new(self.view).unwrap()
    }
    pub fn surface_target(&self) -> SurfaceTarget<'_> {
        SurfaceTarget {
            view: self.raw_view(),
            window: self.host.window,
            parent: self.attached_state.content,
            layer: self.layer,
            session: None,
            _lease: PhantomData,
        }
    }
    pub fn metrics(&self) -> Metrics {
        self.surface_target().metrics()
    }
}

// Scoped raw adapter shared by the owned and borrowed-host diagnostics. Only
// lease methods construct it; its lifetime prevents removal of its NSView.
#[cfg(feature = "surface")]
pub(super) struct SurfaceTarget<'lease> {
    view: NonNull<c_void>,
    window: Id,
    parent: Id,
    layer: Id,
    session: Option<(
        &'lease std::cell::RefCell<crate::text::Editor>,
        crate::text::Session,
    )>,
    _lease: PhantomData<&'lease MainThread>,
}
#[cfg(feature = "surface")]
impl SurfaceTarget<'_> {
    pub fn check(&self) -> Result<(), String> {
        if let Some((editor, session)) = self.session {
            editor
                .borrow()
                .check(session)
                .map_err(|error| format!("stale surface session: {error:?}"))?;
        }
        unsafe {
            let view = self.view.as_ptr();
            if send0::<Id>(view, c"window") != self.window
                || send0::<Id>(view, c"superview") != self.parent
                || send0::<Id>(view, c"layer") != self.layer
            {
                return Err("surface native ownership changed".into());
            }
        }
        Ok(())
    }
    pub fn raw_view(&self) -> NonNull<c_void> {
        self.view
    }
    pub fn metrics(&self) -> Metrics {
        unsafe {
            let bounds = rect(self.view.as_ptr(), c"bounds");
            Metrics {
                logical: bounds.size,
                backing: backing_rect(self.view.as_ptr(), bounds).size,
                scale: send0(self.window, c"backingScaleFactor"),
                in_live_resize: send0::<Bool>(self.view.as_ptr(), c"inLiveResize")
                    != boolean(false),
            }
        }
    }
    pub fn layer_metrics(&self) -> (Size, f64) {
        unsafe {
            let layer: Id = send0(self.view.as_ptr(), c"layer");
            assert!(!layer.is_null());
            assert!(
                send1::<_, Bool>(layer, c"isKindOfClass:", class(c"CAMetalLayer"))
                    != boolean(false)
            );
            (
                send0(layer, c"drawableSize"),
                send0(layer, c"contentsScale"),
            )
        }
    }
}
#[cfg(feature = "surface")]
unsafe fn metal_layer(view: Id, window: Id) -> Id {
    let layer: Id = send0(class(c"CAMetalLayer"), c"new");
    assert!(!layer.is_null());
    send1::<_, ()>(
        layer,
        c"setContentsScale:",
        send0::<f64>(window, c"backingScaleFactor"),
    );
    send1::<_, ()>(view, c"setLayer:", layer);
    send1::<_, ()>(view, c"setWantsLayer:", boolean(true));
    send0::<()>(layer, c"release");
    layer
}
#[cfg(feature = "surface")]
impl Drop for Child<'_, '_> {
    fn drop(&mut self) {
        unsafe {
            send0::<()>(self.view, c"removeFromSuperview");
            assert!(send0::<Id>(self.view, c"superview").is_null());
            assert!(send0::<Id>(self.view, c"window").is_null());
            send0::<()>(self.view, c"release");
        }
    }
}
