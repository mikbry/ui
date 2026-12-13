//! Controlled standalone window chrome/material proof. All pointers remain here.
use super::*;
use crate::chrome::{
    hit, select, window_access, Applied, Authority, Blend, Error, Fallback, Hit, Material, Region,
    State,
};

const FULL_SIZE: usize = 1 << 15;
#[repr(C)]
#[derive(Clone, Copy)]
struct Version {
    major: isize,
    minor: isize,
    patch: isize,
}
unsafe fn responds(object: Id, selector: &CStr) -> bool {
    send1::<_, Bool>(
        object,
        c"respondsToSelector:",
        sel_registerName(selector.as_ptr()),
    ) != boolean(false)
}
unsafe fn at_least(minor: isize) -> bool {
    let info: Id = send0(class(c"NSProcessInfo"), c"processInfo");
    !info.is_null()
        && responds(info, c"isOperatingSystemAtLeastVersion:")
        && send1::<_, Bool>(
            info,
            c"isOperatingSystemAtLeastVersion:",
            Version {
                major: 10,
                minor,
                patch: 0,
            },
        ) != boolean(false)
}
unsafe fn convert(view: Id, value: Rect, from: Id) -> Rect {
    let sel = sel_registerName(c"convertRect:fromView:".as_ptr());
    #[cfg(target_arch = "aarch64")]
    {
        let call: unsafe extern "C" fn(Id, Sel, Rect, Id) -> Rect =
            std::mem::transmute(objc_msgSend as *const ());
        call(view, sel, value, from)
    }
    #[cfg(target_arch = "x86_64")]
    {
        let mut result = Rect::default();
        let call: unsafe extern "C" fn(*mut Rect, Id, Sel, Rect, Id) =
            std::mem::transmute(objc_msgSend_stret as *const ());
        call(&mut result, view, sel, value, from);
        result
    }
}
fn region(r: Rect) -> Region {
    Region([r.origin.x, r.origin.y, r.size.width, r.size.height])
}
fn center(r: Region) -> [f64; 2] {
    let [x, y, w, h] = r.0;
    [x + w / 2., y + h / 2.]
}
pub(super) unsafe fn children(view: Id) -> Vec<Id> {
    let array: Id = send0(view, c"subviews");
    (0..send0::<usize>(array, c"count"))
        .map(|i| send1(array, c"objectAtIndex:", i))
        .collect()
}
pub(super) unsafe fn insert_below(parent: Id, child: Id, sibling: Id) {
    let call: unsafe extern "C" fn(Id, Sel, Id, isize, Id) =
        std::mem::transmute(objc_msgSend as *const ());
    call(
        parent,
        sel_registerName(c"addSubview:positioned:relativeTo:".as_ptr()),
        child,
        -1,
        sibling,
    );
}
pub(super) unsafe fn new_view(name: &CStr, bounds: Rect) -> Id {
    let allocated: Id = send0(class(name), c"alloc");
    assert!(!allocated.is_null());
    let view: Id = send1(allocated, c"initWithFrame:", bounds);
    assert!(!view.is_null());
    view
}
pub(super) unsafe fn remove_release(view: Id) {
    send0::<()>(view, c"removeFromSuperview");
    assert!(send0::<Id>(view, c"superview").is_null());
    assert!(send0::<Id>(view, c"window").is_null());
    send0::<()>(view, c"release");
}

#[derive(Debug, PartialEq)]
pub(super) struct WindowState {
    style: usize,
    title: isize,
    transparent: bool,
    opaque: bool,
    movable: bool,
    background: Id,
    frame: Rect,
    hidden: [bool; 3],
}
impl WindowState {
    pub(super) unsafe fn read(window: Id) -> Self {
        Self {
            style: send0(window, c"styleMask"),
            title: send0(window, c"titleVisibility"),
            transparent: send0::<Bool>(window, c"titlebarAppearsTransparent") != boolean(false),
            opaque: send0::<Bool>(window, c"isOpaque") != boolean(false),
            movable: send0::<Bool>(window, c"isMovableByWindowBackground") != boolean(false),
            background: send0(window, c"backgroundColor"),
            frame: rect(window, c"frame"),
            hidden: std::array::from_fn(|i| {
                let button: Id = send1(window, c"standardWindowButton:", i);
                assert!(!button.is_null());
                send0::<Bool>(button, c"isHidden") != boolean(false)
            }),
        }
    }
    unsafe fn restore(&self, window: Id) {
        send1::<_, ()>(window, c"setStyleMask:", self.style);
        send1::<_, ()>(window, c"setTitleVisibility:", self.title);
        send1::<_, ()>(
            window,
            c"setTitlebarAppearsTransparent:",
            boolean(self.transparent),
        );
        send1::<_, ()>(window, c"setOpaque:", boolean(self.opaque));
        send1::<_, ()>(window, c"setBackgroundColor:", self.background);
        send1::<_, ()>(
            window,
            c"setMovableByWindowBackground:",
            boolean(self.movable),
        );
        for (i, hidden) in self.hidden.iter().enumerate() {
            let button: Id = send1(window, c"standardWindowButton:", i);
            send1::<_, ()>(button, c"setHidden:", boolean(*hidden));
        }
        let call: unsafe extern "C" fn(Id, Sel, Rect, Bool) =
            std::mem::transmute(objc_msgSend as *const ());
        call(
            window,
            sel_registerName(c"setFrame:display:".as_ptr()),
            self.frame,
            boolean(true),
        );
    }
}
#[derive(Debug)]
struct Geometry {
    bounds: Rect,
    layout: Rect,
    titlebar: Rect,
    insets: [f64; 4],
    buttons: [Region; 3],
}
impl Geometry {
    unsafe fn read(host: &Host<'_>) -> Self {
        let content: Id = send0(host.window, c"contentView");
        let bounds = rect(content, c"bounds");
        let layout_window = rect(host.window, c"contentLayoutRect");
        let layout = convert(content, layout_window, ptr::null_mut());
        let frame = rect(host.window, c"frame");
        let titlebar = convert(
            content,
            Rect {
                origin: Point {
                    x: 0.,
                    y: layout_window.origin.y + layout_window.size.height,
                },
                size: Size {
                    width: frame.size.width,
                    height: frame.size.height - layout_window.origin.y - layout_window.size.height,
                },
            },
            ptr::null_mut(),
        );
        let insets = [
            layout.origin.x - bounds.origin.x,
            layout.origin.y - bounds.origin.y,
            bounds.origin.x + bounds.size.width - layout.origin.x - layout.size.width,
            bounds.origin.y + bounds.size.height - layout.origin.y - layout.size.height,
        ];
        assert!(insets.iter().all(|v| v.is_finite() && *v >= -0.01));
        assert!(layout.size.width > 100. && layout.size.height > 50. && titlebar.size.height > 0.);
        let buttons = std::array::from_fn(|i| {
            let b: Id = send1(host.window, c"standardWindowButton:", i);
            assert!(!b.is_null());
            assert_eq!(send0::<Id>(b, c"window"), host.window);
            assert_eq!(
                send0::<Bool>(b, c"isHiddenOrHasHiddenAncestor"),
                boolean(false)
            );
            assert_ne!(send0::<Bool>(b, c"isEnabled"), boolean(false));
            let r = convert(content, rect(b, c"bounds"), b);
            assert!(r.size.width > 0. && r.size.height > 0.);
            let root: Id = send0(content, c"superview");
            assert!(!root.is_null());
            let hit_rect = convert(root, rect(b, c"bounds"), b);
            let [x, y] = center(region(hit_rect));
            let root_frame = rect(root, c"frame");
            let root_bounds = rect(root, c"bounds");
            // hitTest: accepts its receiver's superview coordinates.
            let native_hit: Id = send1(
                root,
                c"hitTest:",
                Point {
                    x: x + root_frame.origin.x - root_bounds.origin.x,
                    y: y + root_frame.origin.y - root_bounds.origin.y,
                },
            );
            assert_eq!(native_hit, b, "content/material obscured a traffic light");
            let r = region(r);
            assert!(
                region(titlebar).contains(center(r)),
                "traffic light outside measured titlebar"
            );
            r
        });
        Self {
            bounds,
            layout,
            titlebar,
            insets,
            buttons,
        }
    }
    fn drag(&self) -> Region {
        Region([
            self.layout.origin.x,
            self.layout.origin.y + self.layout.size.height - 44.,
            self.layout.size.width,
            44.,
        ])
    }
}

// Owns only the inserted container, stable foreground and replaceable backdrop.
// A borrowed-host lease cannot mutate any NSWindow property or start dragging.
struct Chrome<'host, 'main> {
    host: &'host Host<'main>,
    authority: Authority,
    original: WindowState,
    host_state: HostState,
    container: Id,
    foreground: Id,
    backdrop: Id,
    disposed: bool,
}
impl<'host, 'main> Chrome<'host, 'main> {
    fn attach(host: &'host Host<'main>, authority: Authority) -> Self {
        unsafe {
            let host_state = host.state();
            let original = WindowState::read(host.window);
            send0::<Id>(original.background, c"retain");
            let content: Id = send0(host.window, c"contentView");
            let container = new_view(c"NSView", rect(content, c"bounds"));
            send1::<_, ()>(container, c"setAutoresizingMask:", 2_usize | 16);
            send1::<_, ()>(container, c"setWantsLayer:", boolean(true));
            send1::<_, ()>(content, c"addSubview:", container);
            let foreground = new_view(
                c"NSButton",
                Rect {
                    origin: Point { x: 160., y: 30. },
                    size: Size {
                        width: 140.,
                        height: 28.,
                    },
                },
            );
            let title: Id = send1(
                class(c"NSString"),
                c"stringWithUTF8String:",
                c"Interactive control".as_ptr(),
            );
            send1::<_, ()>(foreground, c"setTitle:", title);
            send1::<_, ()>(container, c"addSubview:", foreground);
            Self {
                host,
                authority,
                original,
                host_state,
                container,
                foreground,
                backdrop: ptr::null_mut(),
                disposed: false,
            }
        }
    }
    fn assert_ownership(&self) {
        let mut expected = HostState {
            children: self.host_state.children.clone(),
            ..self.host_state
        };
        expected.children.push(self.container);
        assert_eq!(
            self.host.state(),
            expected,
            "chrome changed host identities or process policy"
        );
    }
    fn set_chrome(&self, full: bool) -> Result<(), Error> {
        window_access(self.authority, self.disposed)?;
        unsafe {
            if !at_least(10)
                || ![
                    c"setStyleMask:",
                    c"setTitleVisibility:",
                    c"setTitlebarAppearsTransparent:",
                    c"contentLayoutRect",
                ]
                .iter()
                .all(|s| responds(self.host.window, s))
            {
                return Err(Error::Unavailable);
            }
            send1::<_, ()>(
                self.host.window,
                c"setStyleMask:",
                (self.original.style & !FULL_SIZE) | if full { FULL_SIZE } else { 0 },
            );
            send1::<_, ()>(
                self.host.window,
                c"setTitleVisibility:",
                if full { 1_isize } else { 0 },
            );
            send1::<_, ()>(
                self.host.window,
                c"setTitlebarAppearsTransparent:",
                boolean(full),
            );
            send1::<_, ()>(
                self.host.window,
                c"setMovableByWindowBackground:",
                boolean(false),
            );
        }
        Ok(())
    }
    fn material(
        &mut self,
        material: Material,
        blend: Blend,
        state: State,
        fallback: Fallback,
        force_unavailable: bool,
    ) -> Result<Applied, Error> {
        if self.disposed {
            return Err(Error::Disposed);
        }
        if blend == Blend::BehindWindow {
            window_access(self.authority, false)?;
        }
        unsafe {
            let effect = objc_getClass(c"NSVisualEffectView".as_ptr());
            let (raw, minimum) = material.sdk();
            let available = !force_unavailable
                && at_least(minimum)
                && !effect.is_null()
                && [
                    c"setMaterial:",
                    c"material",
                    c"setBlendingMode:",
                    c"blendingMode",
                    c"setState:",
                    c"state",
                ]
                .iter()
                .all(|s| {
                    send1::<_, Bool>(
                        effect,
                        c"instancesRespondToSelector:",
                        sel_registerName(s.as_ptr()),
                    ) != boolean(false)
                });
            let workspace: Id = send0(class(c"NSWorkspace"), c"sharedWorkspace");
            let reduced = responds(workspace, c"accessibilityDisplayShouldReduceTransparency")
                && send0::<Bool>(workspace, c"accessibilityDisplayShouldReduceTransparency")
                    != boolean(false);
            let applied = select(available, reduced, fallback)?;
            // Decide before mutation: strict/host-owned rejection preserves the live backdrop.
            let view = if applied == Applied::Native {
                new_view(c"NSVisualEffectView", rect(self.container, c"bounds"))
            } else {
                new_view(c"NSView", rect(self.container, c"bounds"))
            };
            send1::<_, ()>(view, c"setAutoresizingMask:", 2_usize | 16);
            if applied == Applied::Native {
                let blend_raw = if blend == Blend::BehindWindow {
                    0_isize
                } else {
                    1
                };
                let state_raw = match state {
                    State::FollowsWindow => 0_isize,
                    State::Active => 1,
                    State::Inactive => 2,
                };
                send1::<_, ()>(view, c"setMaterial:", raw);
                send1::<_, ()>(view, c"setBlendingMode:", blend_raw);
                send1::<_, ()>(view, c"setState:", state_raw);
                assert_eq!(send0::<isize>(view, c"material"), raw);
                assert_eq!(send0::<isize>(view, c"blendingMode"), blend_raw);
                assert_eq!(send0::<isize>(view, c"state"), state_raw);
            } else {
                send1::<_, ()>(view, c"setWantsLayer:", boolean(true));
                let layer: Id = send0(view, c"layer");
                assert!(!layer.is_null());
                let color: Id = send0(class(c"NSColor"), c"windowBackgroundColor");
                let cg: Id = send0(color, c"CGColor");
                assert!(!cg.is_null());
                send1::<_, ()>(layer, c"setBackgroundColor:", cg);
                send1::<_, ()>(layer, c"setOpaque:", boolean(true));
            }
            insert_below(self.container, view, self.foreground);
            if !self.backdrop.is_null() {
                remove_release(self.backdrop);
            }
            self.backdrop = view;
            if self.authority == Authority::ProofWindow {
                let clear = applied == Applied::Native && blend == Blend::BehindWindow;
                send1::<_, ()>(self.host.window, c"setOpaque:", boolean(!clear));
                let color: Id = send0(
                    class(c"NSColor"),
                    if clear {
                        c"clearColor"
                    } else {
                        c"windowBackgroundColor"
                    },
                );
                send1::<_, ()>(self.host.window, c"setBackgroundColor:", color);
            }
            self.assert_ownership();
            assert_eq!(children(self.container), [self.backdrop, self.foreground]);
            assert_eq!(send0::<Id>(self.foreground, c"window"), self.host.window);
            println!("chrome material={material:?} blend={blend:?} state={state:?} available={available} reduceTransparency={reduced} applied={applied:?}; foreground stable");
            Ok(applied)
        }
    }
    fn layout_control(&self, geometry: &Geometry) -> Region {
        let Region([x, y, _, _]) = geometry.drag();
        let r = Rect {
            origin: Point {
                x: x + 160.,
                y: y + 8.,
            },
            size: Size {
                width: 140.,
                height: 28.,
            },
        };
        unsafe {
            send1::<_, ()>(self.foreground, c"setFrame:", r);
        }
        region(r)
    }
    // Only real dequeued single mouse-down events can reach the drag call.
    // Native titlebar/double-clicks and controls retain AppKit dispatch.
    fn drag_event(&self, event: Id) -> bool {
        if window_access(self.authority, self.disposed).is_err() || event.is_null() {
            return false;
        }
        unsafe {
            if send0::<usize>(event, c"type") != 1
                || send0::<isize>(event, c"windowNumber")
                    != send0::<isize>(self.host.window, c"windowNumber")
                || send0::<isize>(event, c"clickCount") != 1
            {
                return false;
            }
            let geometry = Geometry::read(self.host);
            let interactive = self.layout_control(&geometry);
            let p: Point = send0(event, c"locationInWindow");
            let content: Id = send0(self.host.window, c"contentView");
            let p = convert(
                content,
                Rect {
                    origin: p,
                    size: Size::default(),
                },
                ptr::null_mut(),
            )
            .origin;
            if hit([p.x, p.y], &geometry.buttons, interactive, geometry.drag()) != Hit::Drag {
                return false;
            }
            if !at_least(11) || !responds(self.host.window, c"performWindowDragWithEvent:") {
                return false;
            }
            send1::<_, ()>(self.host.window, c"performWindowDragWithEvent:", event);
            true
        }
    }
    fn dispose(&mut self) {
        if self.disposed {
            return;
        }
        self.disposed = true; // reject ingress before native detach
        unsafe {
            if !self.backdrop.is_null() {
                remove_release(self.backdrop);
                self.backdrop = ptr::null_mut();
            }
            remove_release(self.foreground);
            remove_release(self.container);
            if self.authority == Authority::ProofWindow {
                self.original.restore(self.host.window);
            }
            send0::<()>(self.original.background, c"release");
            assert_eq!(self.host.state(), self.host_state);
        }
    }
}
impl Drop for Chrome<'_, '_> {
    fn drop(&mut self) {
        self.dispose();
    }
}

fn observe(lease: &Chrome<'_, '_>, full: bool, stage: &str) {
    lease.assert_ownership();
    unsafe {
        let geometry = Geometry::read(lease.host);
        assert_eq!(geometry.insets[3] > 0.5, full);
        assert_eq!(
            send0::<usize>(lease.host.window, c"styleMask") & FULL_SIZE != 0,
            full
        );
        assert_eq!(rect(lease.container, c"frame"), geometry.bounds);
        let interactive = lease.layout_control(&geometry);
        for b in geometry.buttons {
            assert_eq!(
                hit(center(b), &geometry.buttons, interactive, geometry.drag()),
                Hit::NativeControl
            );
        }
        assert_eq!(
            hit(
                center(interactive),
                &geometry.buttons,
                interactive,
                geometry.drag()
            ),
            Hit::Interactive
        );
        let point = center(interactive);
        let native_hit: Id = send1(
            lease.container,
            c"hitTest:",
            Point {
                x: point[0],
                y: point[1],
            },
        );
        assert_eq!(
            native_hit, lease.foreground,
            "material intercepted interactive control"
        );
        let Region([x, y, w, h]) = geometry.drag();
        for (p, expected) in [
            ([x, y], Hit::Drag),
            ([x + w - 0.01, y + h - 0.01], Hit::Drag),
            ([x + w, y], Hit::Content),
            ([x, y + h], Hit::Content),
            ([x - 0.01, y], Hit::Content),
        ] {
            assert_eq!(
                hit(p, &geometry.buttons, interactive, geometry.drag()),
                expected
            );
        }
        let scale: f64 = send0(lease.host.window, c"backingScaleFactor");
        let content: Id = send0(lease.host.window, c"contentView");
        let backing = backing_rect(content, geometry.bounds);
        assert!((backing.size.width - geometry.bounds.size.width * scale).abs() < 0.01);
        assert!((backing.size.height - geometry.bounds.size.height * scale).abs() < 0.01);
        let active = send0::<Bool>(lease.host.app, c"isActive") != boolean(false);
        let key = send0::<Bool>(lease.host.window, c"isKeyWindow") != boolean(false);
        let visible = send0::<Bool>(lease.host.window, c"isVisible") != boolean(false);
        let occlusion: usize = send0(lease.host.window, c"occlusionState");
        println!("chrome {stage} full={full} scale={scale} backing={backing:?} active={active} key={key} visible={visible} occlusion={occlusion:#x} geometry={geometry:?}; measured native controls/hit boundaries passed");
        // Read this explicitly as evidence; titlebar and layout are in content points.
        assert!(geometry.titlebar.size.height > 0.);
    }
}

pub(crate) fn run(interactive: bool) {
    let main = MainThread::acquire();
    let _pool = Pool::new(&main);
    let host = Host::new(&main, false);
    host.pump(Duration::from_millis(80));
    let original = host.state();
    let window_original = unsafe { WindowState::read(host.window) };
    let mut completed = 0;
    for round in 0..3 {
        let _turn = Pool::new(&main);
        // This is a borrowed attachment inside our controlled fixture, never an external app.
        {
            let mut borrowed = Chrome::attach(&host, Authority::BorrowedHost);
            assert_eq!(borrowed.set_chrome(true), Err(Error::HostOwned));
            assert_eq!(
                borrowed.material(
                    Material::Sidebar,
                    Blend::BehindWindow,
                    State::Active,
                    Fallback::Opaque,
                    false
                ),
                Err(Error::HostOwned)
            );
            borrowed
                .material(
                    Material::Content,
                    Blend::WithinWindow,
                    State::FollowsWindow,
                    Fallback::Opaque,
                    false,
                )
                .unwrap();
            assert_eq!(unsafe { WindowState::read(host.window) }, window_original);
            borrowed.dispose();
            assert_eq!(borrowed.set_chrome(false), Err(Error::Disposed));
            assert!(!borrowed.drag_event(ptr::null_mut()));
        }
        assert_eq!(host.state(), original);
        let mut lease = Chrome::attach(&host, Authority::ProofWindow);
        for full in [false, true, false] {
            lease.set_chrome(full).expect("chrome API unavailable");
            for size in [
                Size {
                    width: 513.,
                    height: 317.,
                },
                Size {
                    width: 701.,
                    height: 401.,
                },
            ] {
                host.resize(size);
                host.pump(Duration::from_millis(30));
                observe(&lease, full, "resize");
            }
            for (material, blend, state) in [
                (Material::Sidebar, Blend::BehindWindow, State::FollowsWindow),
                (Material::Content, Blend::WithinWindow, State::Active),
                (Material::Sidebar, Blend::BehindWindow, State::Inactive),
            ] {
                lease
                    .material(material, blend, state, Fallback::Opaque, false)
                    .unwrap();
                host.pump(Duration::from_millis(30));
                observe(&lease, full, "material");
            }
            let old = lease.backdrop;
            assert_eq!(
                lease.material(
                    Material::Sidebar,
                    Blend::WithinWindow,
                    State::Active,
                    Fallback::Strict,
                    true
                ),
                Err(Error::Unavailable)
            );
            assert_eq!(lease.backdrop, old, "strict failure mutated backdrop");
            assert_eq!(
                lease.material(
                    Material::Content,
                    Blend::WithinWindow,
                    State::Inactive,
                    Fallback::Opaque,
                    true
                ),
                Ok(Applied::Opaque)
            );
            observe(&lease, full, "forced-opaque-fallback");
        }
        if interactive && round == 0 {
            lease.set_chrome(true).unwrap();
            lease
                .material(
                    Material::Sidebar,
                    Blend::BehindWindow,
                    State::FollowsWindow,
                    Fallback::Opaque,
                    false,
                )
                .unwrap();
            observe(&lease, true, "interactive-start");
            println!("chrome: 15s observation; drag empty 44-point strip below native titlebar; interactive button and traffic lights excluded");
            let deadline = Instant::now() + Duration::from_secs(15);
            while Instant::now() < deadline {
                let _pool = Pool::new(&main);
                unsafe {
                    if send0::<Bool>(host.window, c"isVisible") == boolean(false) {
                        break;
                    }
                    let date: Id =
                        send1(class(c"NSDate"), c"dateWithTimeIntervalSinceNow:", 0.02_f64);
                    let next: unsafe extern "C" fn(Id, Sel, usize, Id, Id, Bool) -> Id =
                        std::mem::transmute(objc_msgSend as *const ());
                    let event = next(
                        host.app,
                        sel_registerName(
                            c"nextEventMatchingMask:untilDate:inMode:dequeue:".as_ptr(),
                        ),
                        usize::MAX,
                        date,
                        NSDefaultRunLoopMode,
                        boolean(true),
                    );
                    if !event.is_null() && !lease.drag_event(event) {
                        send1::<_, ()>(host.app, c"sendEvent:", event);
                    }
                    send0::<()>(host.app, c"updateWindows");
                }
            }
        }
        lease.dispose();
        lease.dispose();
        assert_eq!(
            lease.material(
                Material::Sidebar,
                Blend::WithinWindow,
                State::Active,
                Fallback::Opaque,
                false
            ),
            Err(Error::Disposed)
        );
        assert_eq!(lease.set_chrome(true), Err(Error::Disposed));
        assert_eq!(host.state(), original);
        assert_eq!(unsafe { WindowState::read(host.window) }, window_original);
        host.pump(Duration::from_millis(30));
        assert_eq!(host.state(), original);
        println!("chrome round {round}: borrowed restrictions, disposed rejection, idempotent detach and original window/host restoration passed");
        completed += 1;
        if unsafe { send0::<Bool>(host.window, c"isVisible") } == boolean(false) {
            break; // an operator close ends the optional observation cleanly
        }
    }
    if !interactive {
        assert_eq!(completed, 3);
    }
    drop(host);
    println!("chrome: {completed} controlled lifetimes passed; physical dragging/double-click, Retina and visible vibrancy require operator acceptance");
}
