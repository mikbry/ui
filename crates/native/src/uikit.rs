//! One UIKit window for an application of its own, through hand-written
//! Objective-C FFI like the AppKit backend: no `objc2`, no winit.
//!
//! UIKit owns the main loop, and [`UIKitApplication::run`] never returns. The classes it needs
//! are registered at run time: an application delegate, which names the scene
//! delegate, a scene delegate, and a view whose layer is a `CAMetalLayer`. An
//! application built with the iOS 27 SDK does not launch without the scene
//! life cycle.
//!
//! The view lives as long as the process. A scene that the system drops and
//! connects again gets a new `UIWindow` around the same view.

use std::cell::{Cell, RefCell};
use std::ffi::{c_char, c_int, c_void, CString};
use std::marker::PhantomData;
use std::ptr::{self, NonNull};
use std::sync::Arc;
use std::time::Instant;

use crate::uikit_scene::{delay, ShownScene, NEVER};

type Id = *mut c_void;
type Sel = *const c_void;
type Cf = *const c_void;

/// Every target of iOS has the C `bool`, the Intel simulator included.
type ObjcBool = bool;

#[repr(C)]
#[derive(Clone, Copy)]
struct Rect([f64; 4]);

#[repr(C)]
#[derive(Clone, Copy)]
struct Point([f64; 2]);

/// A version 0 `CFRunLoopSourceContext` with `perform` alone.
#[repr(C)]
struct SourceContext {
    version: isize,
    info: Id,
    unused: [Option<unsafe extern "C" fn()>; 7],
    perform: unsafe extern "C" fn(Id),
}

extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn object_getClass(object: Id) -> Id;
    fn sel_registerName(name: *const c_char) -> Sel;
    /// Never called as declared: each call gives it its own signature.
    fn objc_msgSend();
    #[cfg(target_arch = "x86_64")]
    fn objc_msgSend_stret();
    fn objc_getProtocol(name: *const c_char) -> Id;
    fn objc_allocateClassPair(superclass: Id, name: *const c_char, extra: usize) -> Id;
    fn objc_registerClassPair(class: Id);
    fn class_addProtocol(class: Id, protocol: Id) -> ObjcBool;
    fn class_addMethod(class: Id, name: Sel, imp: *const c_void, types: *const c_char) -> ObjcBool;
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
}

#[link(name = "UIKit", kind = "framework")]
extern "C" {
    /// The role of a session that shows the application on a screen of the
    /// device, an `NSString`.
    static UIWindowSceneSessionRoleApplication: Id;
    fn UIApplicationMain(
        argc: c_int,
        argv: *mut *mut c_char,
        principal_class: Id,
        delegate_class: Id,
    ) -> c_int;
}

#[link(name = "Foundation", kind = "framework")]
extern "C" {}

#[link(name = "QuartzCore", kind = "framework")]
extern "C" {}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFRunLoopCommonModes: Cf;
    fn CFRunLoopGetMain() -> Cf;
    fn CFRunLoopSourceCreate(allocator: Cf, order: isize, context: *mut SourceContext) -> Cf;
    fn CFRunLoopAddSource(run_loop: Cf, source: Cf, mode: Cf);
    fn CFRunLoopSourceSignal(source: Cf);
    fn CFRunLoopWakeUp(run_loop: Cf);
    fn CFRunLoopObserverCreate(
        allocator: Cf,
        activities: usize,
        repeats: u8,
        order: isize,
        callback: unsafe extern "C" fn(Cf, usize, Id),
        context: *mut c_void,
    ) -> Cf;
    fn CFRunLoopAddObserver(run_loop: Cf, observer: Cf, mode: Cf);
    fn CFAbsoluteTimeGetCurrent() -> f64;
    fn CFRunLoopTimerCreate(
        allocator: Cf,
        fire_date: f64,
        interval: f64,
        flags: usize,
        order: isize,
        callback: unsafe extern "C" fn(Cf, Id),
        context: *mut c_void,
    ) -> Cf;
    fn CFRunLoopAddTimer(run_loop: Cf, timer: Cf, mode: Cf);
    fn CFRunLoopTimerSetNextFireDate(timer: Cf, fire_date: f64);
}

const BEFORE_WAITING: usize = 1 << 5;
/// `UIUserInterfaceStyleDark`.
const STYLE_DARK: isize = 2;

unsafe fn send0<R>(receiver: Id, selector: &str) -> R {
    let call: unsafe extern "C" fn(Id, Sel) -> R =
        unsafe { std::mem::transmute(objc_msgSend as *const ()) };
    unsafe { call(receiver, sel(selector)) }
}

unsafe fn send1<A, R>(receiver: Id, selector: &str, a: A) -> R {
    let call: unsafe extern "C" fn(Id, Sel, A) -> R =
        unsafe { std::mem::transmute(objc_msgSend as *const ()) };
    unsafe { call(receiver, sel(selector), a) }
}

unsafe fn send2<A, B, R>(receiver: Id, selector: &str, a: A, b: B) -> R {
    let call: unsafe extern "C" fn(Id, Sel, A, B) -> R =
        unsafe { std::mem::transmute(objc_msgSend as *const ()) };
    unsafe { call(receiver, sel(selector), a, b) }
}

/// A rectangle is returned through a pointer on the Intel simulator.
unsafe fn bounds(view: Id) -> Rect {
    #[cfg(target_arch = "x86_64")]
    {
        let mut rect = Rect([0.0; 4]);
        let call: unsafe extern "C" fn(*mut Rect, Id, Sel) =
            unsafe { std::mem::transmute(objc_msgSend_stret as *const ()) };
        unsafe { call(&mut rect, view, sel("bounds")) };
        rect
    }
    #[cfg(not(target_arch = "x86_64"))]
    unsafe {
        send0(view, "bounds")
    }
}

fn c_name(name: &str) -> CString {
    CString::new(name).expect("a name without NUL")
}

fn sel(name: &str) -> Sel {
    unsafe { sel_registerName(c_name(name).as_ptr()) }
}

fn class(name: &str) -> Id {
    let class = unsafe { objc_getClass(c_name(name).as_ptr()) };
    assert!(!class.is_null(), "mikui-native: no class {name}");
    class
}

fn assert_main_thread() {
    let main: ObjcBool = unsafe { send0(class("NSThread"), "isMainThread") };
    assert!(
        main,
        "mikui-native: UIKit must be driven from the main thread"
    );
}

struct Pool(*mut c_void);

impl Pool {
    fn new() -> Self {
        Self(unsafe { objc_autoreleasePoolPush() })
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        unsafe { objc_autoreleasePoolPop(self.0) }
    }
}

struct Source(Cf);

// SAFETY: signalling a run loop source and waking a run loop are allowed from
// any thread, and the source is never invalidated.
unsafe impl Send for Source {}
// SAFETY: as above.
unsafe impl Sync for Source {}

/// Wakes the main loop from any thread, for one turn. Wakes coalesce.
#[derive(Clone)]
pub struct UIKitWake(Arc<Source>);

impl UIKitWake {
    fn new() -> Self {
        // A turn is served before the loop sleeps. The source has only to
        // unblock it.
        unsafe extern "C" fn perform(_: Id) {}
        let mut context = SourceContext {
            version: 0,
            info: ptr::null_mut(),
            unused: [None; 7],
            perform,
        };
        unsafe {
            let source = CFRunLoopSourceCreate(ptr::null(), 0, &mut context);
            assert!(!source.is_null(), "mikui-native: no run loop source");
            CFRunLoopAddSource(CFRunLoopGetMain(), source, kCFRunLoopCommonModes);
            Self(Arc::new(Source(source)))
        }
    }

    pub fn wake(&self) {
        unsafe {
            CFRunLoopSourceSignal(self.0 .0);
            CFRunLoopWakeUp(CFRunLoopGetMain());
        }
    }
}

/// The size of the view in points, and the pixels of one point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UIKitMetrics {
    pub size: [f64; 2],
    pub scale: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UIKitTouchPhase {
    Began,
    Moved,
    Ended,
    Cancelled,
}

/// One finger on the view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UIKitTouch {
    /// The same from the beginning to the end of the touch. A later touch can
    /// have it again.
    pub finger: u64,
    pub phase: UIKitTouchPhase,
    /// In points, from the top left of the view.
    pub position: [f64; 2],
}

/// The view of the application and what the system said of its scene. It is
/// made when the first scene connects and stays on the main thread.
pub struct UIKitWindow {
    view: NonNull<c_void>,
    controller: Id,
    /// The `UIWindow` of the scene connected now.
    window: Cell<Id>,
    /// That scene, and whether it is in the foreground. The system ends an
    /// application that uses the GPU while it is not.
    scene: Cell<ShownScene>,
    redraw: Cell<bool>,
    touches: RefCell<Vec<UIKitTouch>>,
    wake: UIKitWake,
    timer: Cf,
}

impl UIKitWindow {
    fn new(wake: UIKitWake) -> Self {
        unsafe extern "C" fn fired(_: Cf, _: Id) {}
        unsafe {
            let view: Id = send0(send0(class("MikuiView"), "alloc"), "init");
            let colour: Id = send0(class("UIColor"), "systemBackgroundColor");
            send1::<_, ()>(view, "setBackgroundColor:", colour);
            send1::<ObjcBool, ()>(view, "setMultipleTouchEnabled:", true);
            let controller: Id = send0(send0(class("UIViewController"), "alloc"), "init");
            send1::<_, ()>(controller, "setView:", view);
            let timer = CFRunLoopTimerCreate(
                ptr::null(),
                CFAbsoluteTimeGetCurrent() + NEVER,
                NEVER,
                0,
                0,
                fired,
                ptr::null_mut(),
            );
            CFRunLoopAddTimer(CFRunLoopGetMain(), timer, kCFRunLoopCommonModes);
            Self {
                view: NonNull::new(view).expect("a view"),
                controller,
                window: Cell::new(ptr::null_mut()),
                scene: Cell::default(),
                redraw: Cell::new(true),
                touches: RefCell::default(),
                wake,
                timer,
            }
        }
    }

    /// The `UIView`, whose layer is a `CAMetalLayer`.
    pub fn view(&self) -> NonNull<c_void> {
        self.view
    }

    pub fn metrics(&self) -> UIKitMetrics {
        let _pool = Pool::new();
        unsafe {
            let Rect([_, _, width, height]) = bounds(self.view.as_ptr());
            UIKitMetrics {
                size: [width, height],
                scale: send0(self.view.as_ptr(), "contentScaleFactor"),
            }
        }
    }

    /// Whether the system may show a frame, and lets one be drawn.
    pub fn is_foreground(&self) -> bool {
        self.scene.get().is_foreground()
    }

    /// Whether the system shows the application in dark colours.
    pub fn prefers_dark(&self) -> bool {
        let _pool = Pool::new();
        unsafe {
            let traits: Id = send0(self.view.as_ptr(), "traitCollection");
            send0::<isize>(traits, "userInterfaceStyle") == STYLE_DARK
        }
    }

    /// Take the request for a frame that the system's changes made.
    pub fn take_redraw_request(&self) -> bool {
        self.redraw.replace(false)
    }

    /// Take what the fingers did since the last call, in its order.
    pub fn take_touches(&self) -> Vec<UIKitTouch> {
        self.touches.take()
    }

    /// Have the loop take a turn at `at`. One time is pending: this replaces
    /// it, and `None` clears it.
    pub fn wake_at(&self, at: Option<Instant>) {
        let delay = delay(at, Instant::now());
        unsafe { CFRunLoopTimerSetNextFireDate(self.timer, CFAbsoluteTimeGetCurrent() + delay) }
    }

    fn ask_redraw(&self) {
        self.redraw.set(true);
        self.wake.wake();
    }

    /// Change what is known of the shown scene. No borrow is left behind, so
    /// UIKit can call back at any time.
    fn update_scene<R>(&self, change: impl FnOnce(&mut ShownScene) -> R) -> R {
        let mut scene = self.scene.get();
        let result = change(&mut scene);
        self.scene.set(scene);
        result
    }

    /// Take the view out of its `UIWindow`, if it has one, and release that.
    fn close_window(&self) {
        let old = self.window.replace(ptr::null_mut());
        if !old.is_null() {
            unsafe {
                send1::<Id, ()>(old, "setRootViewController:", ptr::null_mut());
                send0::<()>(old, "release");
            }
        }
    }

    /// Show the view in `scene`, a `UIWindowScene`.
    fn show_in(&self, scene: Id) {
        // Before UIKit is called, which can call back about this scene.
        self.update_scene(|shown| shown.connect(scene as usize));
        unsafe {
            let window: Id = send0(class("UIWindow"), "alloc");
            let window: Id = send1(window, "initWithWindowScene:", scene);
            self.close_window();
            self.window.set(window);
            send1::<_, ()>(window, "setRootViewController:", self.controller);
            send0::<()>(window, "makeKeyAndVisible");
            // Before the first frame, which else has neither size nor scale.
            send0::<()>(window, "layoutIfNeeded");
        }
        self.ask_redraw();
    }
}

type Turn = dyn FnMut(&'static UIKitWindow);

thread_local! {
    static WINDOW: Cell<Option<&'static UIKitWindow>> = const { Cell::new(None) };
    static WAKE: RefCell<Option<UIKitWake>> = const { RefCell::new(None) };
    static TURN: RefCell<Option<Box<Turn>>> = const { RefCell::new(None) };
}

/// The one application of the process.
pub struct UIKitApplication {
    wake: UIKitWake,
    /// The application stays on the main thread: neither `Send` nor `Sync`.
    main_thread: PhantomData<*const ()>,
}

impl UIKitApplication {
    /// Register the classes and make the wake. Nothing of UIKit runs yet.
    ///
    /// # Panics
    ///
    /// Off the main thread, or the second time.
    pub fn launch() -> Self {
        assert_main_thread();
        assert!(
            WAKE.with_borrow(Option::is_none),
            "mikui-native: the UIKit application has already launched"
        );
        register_classes();
        let wake = UIKitWake::new();
        WAKE.set(Some(wake.clone()));
        Self {
            wake,
            main_thread: PhantomData,
        }
    }

    pub fn wake_handle(&self) -> UIKitWake {
        self.wake.clone()
    }

    /// Hand the process to UIKit. `turn` runs each time the loop is about to
    /// sleep, from the connection of the first scene on.
    ///
    /// # Panics
    ///
    /// Off the main thread.
    pub fn run(self, turn: impl FnMut(&'static UIKitWindow) + 'static) -> ! {
        unsafe extern "C" fn waiting(_: Cf, _: usize, _: Id) {
            let Some(window) = WINDOW.get() else { return };
            let _pool = Pool::new();
            TURN.with(|turn| {
                // A nested loop of the system must not enter the turn twice.
                if let Ok(mut turn) = turn.try_borrow_mut() {
                    if let Some(turn) = turn.as_mut() {
                        turn(window);
                    }
                }
            });
        }
        assert_main_thread();
        TURN.set(Some(Box::new(turn)));
        let _pool = Pool::new();
        unsafe {
            let observer = CFRunLoopObserverCreate(
                ptr::null(),
                BEFORE_WAITING,
                1,
                0,
                waiting,
                ptr::null_mut(),
            );
            CFRunLoopAddObserver(CFRunLoopGetMain(), observer, kCFRunLoopCommonModes);
            let name = c_name("MikuiAppDelegate");
            let delegate: Id = send1(class("NSString"), "stringWithUTF8String:", name.as_ptr());
            UIApplicationMain(0, ptr::null_mut(), ptr::null_mut(), delegate);
        }
        unreachable!("UIApplicationMain does not return")
    }
}

unsafe extern "C" fn did_finish_launching(_: Id, _: Sel, _: Id, _: Id) -> ObjcBool {
    true
}

/// The configuration of a new scene, which names its delegate, so that an
/// application needs none in its `Info.plist`.
unsafe extern "C" fn configuration(_: Id, _: Sel, _: Id, session: Id, _: Id) -> Id {
    unsafe {
        let role: Id = send0(session, "role");
        let configuration: Id = send2(
            class("UISceneConfiguration"),
            "configurationWithName:sessionRole:",
            ptr::null_mut::<c_void>(),
            role,
        );
        send1::<_, ()>(
            configuration,
            "setDelegateClass:",
            class("MikuiSceneDelegate"),
        );
        configuration
    }
}

unsafe extern "C" fn scene_connected(_: Id, _: Sel, scene: Id, session: Id, _: Id) {
    let shows: ObjcBool = unsafe { send1(scene, "isKindOfClass:", class("UIWindowScene")) };
    if !shows {
        return;
    }
    // The one view belongs on the device, not on another screen that the
    // system offers.
    let of_application: ObjcBool = unsafe {
        let role: Id = send0(session, "role");
        send1(
            role,
            "isEqualToString:",
            UIWindowSceneSessionRoleApplication,
        )
    };
    if !of_application {
        return;
    }
    let window = WINDOW.get().unwrap_or_else(|| {
        let wake = WAKE
            .with_borrow(Clone::clone)
            .expect("the application has launched");
        // UIKit never gives the process back, so this one is never freed.
        let window: &'static UIKitWindow = Box::leak(Box::new(UIKitWindow::new(wake)));
        WINDOW.set(Some(window));
        window
    });
    window.show_in(scene);
}

unsafe extern "C" fn scene_left(_: Id, _: Sel, scene: Id) {
    if let Some(window) = WINDOW.get() {
        window.update_scene(|shown| shown.left(scene as usize));
    }
}

unsafe extern "C" fn scene_returned(_: Id, _: Sel, scene: Id) {
    if let Some(window) = WINDOW.get() {
        if window.update_scene(|shown| shown.returned(scene as usize)) {
            window.ask_redraw();
        }
    }
}

unsafe extern "C" fn scene_disconnected(_: Id, _: Sel, scene: Id) {
    if let Some(window) = WINDOW.get() {
        if window.update_scene(|shown| shown.disconnected(scene as usize)) {
            window.close_window();
        }
    }
}

unsafe extern "C" fn layer_class(_: Id, _: Sel) -> Id {
    class("CAMetalLayer")
}

/// Draw `view` with the pixels of its screen.
unsafe fn follow_scale(view: Id) {
    unsafe {
        let traits: Id = send0(view, "traitCollection");
        let scale: f64 = send0(traits, "displayScale");
        // 0 until the view is on a screen.
        if scale > 0.0 {
            send1::<_, ()>(view, "setContentScaleFactor:", scale);
        }
    }
}

/// The size, the safe area or the screen changed.
unsafe extern "C" fn layout_subviews(view: Id, _: Sel) {
    unsafe { follow_scale(view) }
    if let Some(window) = WINDOW.get() {
        window.ask_redraw();
    }
}

/// The scale can change while the size stays.
unsafe extern "C" fn traits_changed(view: Id, _: Sel, _: Id) {
    unsafe { follow_scale(view) }
    if let Some(window) = WINDOW.get() {
        window.ask_redraw();
    }
}

/// Keep every touch of `touches`, an `NSSet`, for the next turn.
unsafe fn keep_touches(view: Id, touches: Id, phase: UIKitTouchPhase) {
    let Some(window) = WINDOW.get() else { return };
    unsafe {
        let all: Id = send0(touches, "allObjects");
        for index in 0..send0::<usize>(all, "count") {
            let touch: Id = send1(all, "objectAtIndex:", index);
            let Point(position) = send1(touch, "locationInView:", view);
            window.touches.borrow_mut().push(UIKitTouch {
                finger: touch as u64,
                phase,
                position,
            });
        }
    }
    window.wake.wake();
}

unsafe extern "C" fn touches_began(view: Id, _: Sel, touches: Id, _: Id) {
    unsafe { keep_touches(view, touches, UIKitTouchPhase::Began) }
}

unsafe extern "C" fn touches_moved(view: Id, _: Sel, touches: Id, _: Id) {
    unsafe { keep_touches(view, touches, UIKitTouchPhase::Moved) }
}

unsafe extern "C" fn touches_ended(view: Id, _: Sel, touches: Id, _: Id) {
    unsafe { keep_touches(view, touches, UIKitTouchPhase::Ended) }
}

unsafe extern "C" fn touches_cancelled(view: Id, _: Sel, touches: Id, _: Id) {
    unsafe { keep_touches(view, touches, UIKitTouchPhase::Cancelled) }
}

/// Add a class with `methods`: selector, implementation, type encoding.
fn register(
    name: &str,
    superclass: &str,
    protocol: Option<&str>,
    methods: &[(&str, *const c_void, &str)],
) {
    unsafe {
        let class = objc_allocateClassPair(class(superclass), c_name(name).as_ptr(), 0);
        assert!(!class.is_null(), "mikui-native: {name} exists already");
        if let Some(protocol) = protocol {
            // UIKit asks for the methods, not for the protocol, where the
            // runtime does not know it.
            let protocol = objc_getProtocol(c_name(protocol).as_ptr());
            if !protocol.is_null() {
                class_addProtocol(class, protocol);
            }
        }
        for &(selector, imp, types) in methods {
            add_method(class, selector, imp, types);
        }
        objc_registerClassPair(class);
    }
}

unsafe fn add_method(class: Id, selector: &str, imp: *const c_void, types: &str) {
    let added = unsafe { class_addMethod(class, sel(selector), imp, c_name(types).as_ptr()) };
    assert!(added, "mikui-native: {selector} was not added");
}

fn register_classes() {
    register(
        "MikuiAppDelegate",
        "UIResponder",
        Some("UIApplicationDelegate"),
        &[
            (
                "application:didFinishLaunchingWithOptions:",
                did_finish_launching as *const c_void,
                "B@:@@",
            ),
            (
                "application:configurationForConnectingSceneSession:options:",
                configuration as *const c_void,
                "@@:@@@",
            ),
        ],
    );
    register(
        "MikuiSceneDelegate",
        "UIResponder",
        Some("UIWindowSceneDelegate"),
        &[
            (
                "scene:willConnectToSession:options:",
                scene_connected as *const c_void,
                "v@:@@@",
            ),
            (
                "sceneDidEnterBackground:",
                scene_left as *const c_void,
                "v@:@",
            ),
            (
                "sceneDidDisconnect:",
                scene_disconnected as *const c_void,
                "v@:@",
            ),
            (
                "sceneWillEnterForeground:",
                scene_returned as *const c_void,
                "v@:@",
            ),
        ],
    );
    register(
        "MikuiView",
        "UIView",
        None,
        &[
            ("layoutSubviews", layout_subviews as *const c_void, "v@:"),
            (
                "traitCollectionDidChange:",
                traits_changed as *const c_void,
                "v@:@",
            ),
            (
                "touchesBegan:withEvent:",
                touches_began as *const c_void,
                "v@:@@",
            ),
            (
                "touchesMoved:withEvent:",
                touches_moved as *const c_void,
                "v@:@@",
            ),
            (
                "touchesEnded:withEvent:",
                touches_ended as *const c_void,
                "v@:@@",
            ),
            (
                "touchesCancelled:withEvent:",
                touches_cancelled as *const c_void,
                "v@:@@",
            ),
        ],
    );
    unsafe {
        // `layerClass` is a class method: it goes on the class of the class.
        add_method(
            object_getClass(class("MikuiView")),
            "layerClass",
            layer_class as *const c_void,
            "#@:",
        );
    }
}
