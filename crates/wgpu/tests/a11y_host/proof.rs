//! One attached button in a host-owned modal scope. No production adapter.
use super::ffi::*;
use mikui_a11y::compute_accessibility_tree;
use mikui_a11y::native::{
    HostActions, NativeAction, NativeNodeId, NativeProjection, NativeSnapshot,
};
use mikui_runtime::{AppTree, ButtonVariant, NodeId, NodeKind, RuntimeCtx};
use mikui_text::BitmapTextSystem;
use mikui_wgpu::bridge::WgpuRendererRegistry;
use mikui_wgpu::components::BlendSpace;
use mikui_wgpu::input_router::InputRouter;
use mikui_wgpu::theme::WgpuTheme;
use mikui_wgpu::types::{Point as UiPoint, Rect as UiRect, Size as UiSize};
use mikui_wgpu::walker::{walk_app_tree_with_snapshot, WalkOptions, WalkOutput, WalkSnapshot};
use std::cell::{Cell, RefCell};
use std::ptr;
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock, Weak};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Request {
    session: u64,
    generation: u64,
    sequence: u64,
    target: NativeNodeId,
    action: NativeAction,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    Applied,
    Rejected,
    Superseded, // handler executed, but reentrant publication fenced its result
}
#[derive(Default)]
struct Mailbox {
    session: u64,
    generation: u64,
    sequence: u64,
    snapshot: Option<NativeSnapshot>,
    pending: Option<Request>,
    running: bool,
    closed: bool,
    ack: Option<(Request, Verdict)>,
}
impl Mailbox {
    fn current(&self, request: Request) -> bool {
        !self.closed && self.session == request.session && self.generation == request.generation
    }
    fn submit(&mut self, target: NativeNodeId, action: NativeAction) -> Option<Request> {
        if self.closed || self.running || self.pending.is_some() {
            return None;
        }
        let node = self.snapshot.as_ref()?.get(target)?;
        if node.disabled || !node.actions.contains(&action) {
            return None;
        }
        let sequence = self.sequence.checked_add(1)?;
        let request = Request {
            session: self.session,
            generation: self.generation,
            sequence,
            target,
            action,
        };
        self.sequence = sequence;
        self.pending = Some(request);
        self.ack = None;
        Some(request)
    }
    fn fence(&mut self) {
        self.generation = self.generation.checked_add(1).unwrap();
        if let Some(request) = self.pending.take() {
            self.ack = Some((request, Verdict::Rejected));
        }
        self.snapshot = None;
        // Preserve running until the outer owner acknowledges: no reentrant drain.
    }
}
type Shared = Arc<Mutex<Mailbox>>;
// Native callbacks hold only a weak mailbox, never an AppTree or host pointer.
type Entry = (Id, NativeNodeId, Weak<Mutex<Mailbox>>);
thread_local! {
    static ENTRY: RefCell<Option<Entry>> = const { RefCell::new(None) };
}
fn with_mailbox(object: Id, action: impl FnOnce(&mut Mailbox, NativeNodeId) -> bool) -> bool {
    if unsafe { pthread_main_np() } == 0 {
        return false;
    }
    ENTRY
        .try_with(|entry| {
            let Ok(entry) = entry.try_borrow() else {
                return false;
            };
            let Some((pointer, target, weak)) = entry.as_ref() else {
                return false;
            };
            if *pointer != object {
                return false;
            }
            let target = *target;
            let Some(shared) = weak.upgrade() else {
                return false;
            };
            drop(entry);
            let Ok(mut mailbox) = shared.try_lock() else {
                return false;
            };
            action(&mut mailbox, target)
        })
        .unwrap_or(false)
}
unsafe extern "C" fn press(object: Id, _: Sel) -> Bool {
    boolean(with_mailbox(object, |mailbox, target| {
        mailbox.submit(target, NativeAction::Press).is_some()
    }))
}
unsafe extern "C" fn focus(object: Id, _: Sel, focused: Bool) {
    if focused != boolean(false) {
        with_mailbox(object, |mailbox, target| {
            mailbox.submit(target, NativeAction::Focus).is_some()
        });
    }
}
unsafe extern "C" fn focused(object: Id, _: Sel) -> Bool {
    boolean(with_mailbox(object, |mailbox, target| {
        mailbox
            .snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.focus == target)
    }))
}
unsafe extern "C" fn allowed(object: Id, _: Sel, selector: Sel) -> Bool {
    let action = if selector == sel_registerName(c"setAccessibilityFocused:".as_ptr()) {
        NativeAction::Focus
    } else if selector == sel_registerName(c"accessibilityPerformPress".as_ptr()) {
        NativeAction::Press
    } else {
        return boolean(true);
    };
    boolean(with_mailbox(object, |mailbox, target| {
        !mailbox.closed
            && mailbox
                .snapshot
                .as_ref()
                .and_then(|s| s.get(target))
                .is_some_and(|node| !node.disabled && node.actions.contains(&action))
    }))
}
fn element_class() -> Id {
    static CLASS: OnceLock<usize> = OnceLock::new();
    *CLASS.get_or_init(|| unsafe {
        let class = objc_allocateClassPair(
            class(c"NSAccessibilityElement"),
            c"Mikui605WgpuHostElement".as_ptr(),
            0,
        );
        assert!(!class.is_null());
        // Same selectors and signatures audited in #782; setters return void.
        #[cfg(target_arch = "aarch64")]
        let (get, set, allow) = (c"B16@0:8", c"v20@0:8B16", c"B24@0:8:16");
        #[cfg(target_arch = "x86_64")]
        let (get, set, allow) = (c"c16@0:8", c"v20@0:8c16", c"c24@0:8:16");
        for (selector, imp, encoding) in [
            (c"accessibilityPerformPress", press as *const _, get),
            (c"setAccessibilityFocused:", focus as *const _, set),
            (c"isAccessibilityFocused", focused as *const _, get),
            (
                c"isAccessibilitySelectorAllowed:",
                allowed as *const _,
                allow,
            ),
        ] {
            assert_ne!(
                class_addMethod(
                    class,
                    sel_registerName(selector.as_ptr()),
                    imp,
                    encoding.as_ptr()
                ),
                boolean(false)
            );
        }
        objc_registerClassPair(class);
        class as usize
    }) as Id
}

struct Owner {
    tree: AppTree,
    text: BitmapTextSystem,
    router: InputRouter,
    source: NodeId,
    projection: NativeProjection,
    walk: Option<WalkSnapshot>,
    output: Option<WalkOutput>,
    revision: Option<u64>,
    routes: HostActions,
    shared: Shared,
}
impl Owner {
    fn new(session: u64, count: Rc<Cell<usize>>) -> Self {
        let mut tree = AppTree::new();
        let action = tree
            .actions_mut()
            .register_local(move |_| count.set(count.get() + 1));
        let source = tree
            .push_button(
                tree.root(),
                "WGPU host action",
                ButtonVariant::Primary,
                "w-40 mt-4",
                Some(action),
            )
            .unwrap();
        let mut router = InputRouter::new();
        // This fixture owns one modal button; its real focus slot belongs to InputRouter.
        router.push_modal(
            tree.root(),
            UiRect::new(UiPoint::new(0.0, 0.0), UiSize::new(400.0, 240.0)),
            vec![source],
        );
        Self {
            tree,
            text: BitmapTextSystem,
            router,
            source,
            projection: NativeProjection::default(),
            walk: None,
            output: None,
            revision: None,
            routes: HostActions {
                focus: true,
                press: true,
            },
            shared: Arc::new(Mutex::new(Mailbox {
                session,
                ..Mailbox::default()
            })),
        }
    }
    fn publish(&mut self) -> NativeSnapshot {
        let registry = WgpuRendererRegistry::with_defaults();
        let offsets = Default::default();
        let options = WalkOptions {
            viewport: UiSize::new(400.0, 240.0),
            theme: WgpuTheme::default(),
            text_system: &self.text,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &offsets,
            hovered_node: None,
            armed_node: None,
            focused_node: self.router.trapped_focus_node(),
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };
        let (output, walk) = walk_app_tree_with_snapshot(&self.tree, &registry, &options).unwrap();
        let access = compute_accessibility_tree(&self.tree, &walk.layout);
        self.revision = self.tree.subtree_revision(self.tree.root());
        let snapshot = self
            .projection
            .update(
                &access,
                "WGPU native host proof",
                walk.focused_node,
                |access_node| {
                    let id = access_node.id;
                    let executable = self.tree.get(id).is_some_and(|node| match &node.kind {
                        NodeKind::Button(button) => button
                            .on_press
                            .is_some_and(|action| self.tree.actions().get(action).is_some()),
                        _ => false,
                    });
                    if id == self.source && executable {
                        self.routes
                    } else {
                        HostActions::default()
                    }
                },
            )
            .unwrap()
            .clone();
        if let Some(node) = access.get(self.source) {
            let hit = output
                .hit_tests
                .iter()
                .find(|hit| hit.node == self.source)
                .unwrap();
            assert_eq!(hit.rect.origin.x, node.bounds.origin.x);
            assert_eq!(hit.rect.origin.y, node.bounds.origin.y);
            assert_eq!(hit.rect.size.width, node.bounds.size.width);
            assert_eq!(hit.rect.size.height, node.bounds.size.height);
            assert_eq!(walk.layout.get(self.source), Some(node.bounds));
        }
        self.walk = Some(walk);
        self.output = Some(output);
        let mut mailbox = self.shared.lock().unwrap();
        mailbox.fence();
        assert!(!mailbox.closed);
        mailbox.snapshot = Some(snapshot.clone());
        snapshot
    }
    fn target(&self) -> NativeNodeId {
        self.shared
            .lock()
            .unwrap()
            .snapshot
            .as_ref()
            .unwrap()
            .iter()
            .find(|node| node.source == Some(self.source))
            .unwrap()
            .id
    }
    fn close(&mut self) {
        let mut mailbox = self.shared.lock().unwrap();
        mailbox.fence();
        mailbox.closed = true;
        self.router.route_focus_lost();
    }
}
// Drain never waits for a callback or locks the mailbox while entering the owner.
// Local action clones follow ActionRegistry's existing dispatch contract.
fn drain(owner: &Rc<RefCell<Owner>>, shared: &Shared) -> Option<Verdict> {
    assert_ne!(
        unsafe { pthread_main_np() },
        0,
        "only the native owner drains"
    );
    let request = {
        let Ok(mut mailbox) = shared.try_lock() else {
            return None;
        };
        if mailbox.running {
            return None;
        }
        let request = mailbox.pending.take()?;
        mailbox.running = true;
        request
    };
    let plan = (|| {
        let mut owner = owner.try_borrow_mut().ok()?;
        if !shared.try_lock().ok()?.current(request) {
            return None;
        }
        if owner.revision != owner.tree.subtree_revision(owner.tree.root()) {
            return None;
        }
        let fresh = compute_accessibility_tree(&owner.tree, &owner.walk.as_ref()?.layout);
        let source =
            owner
                .projection
                .resolve_request(request.target, request.action, &fresh, |_| owner.routes)?;
        if owner.tree.is_hidden_at_viewport(source, 400.0) {
            return None;
        }
        let NodeKind::Button(button) = &owner.tree.get(source)?.kind else {
            return None;
        };
        if button.disabled {
            return None;
        }
        let hit = owner
            .output
            .as_ref()?
            .hit_tests
            .iter()
            .find(|hit| hit.node == source && !hit.disabled)?;
        if hit.action != button.on_press {
            return None;
        }
        let handler = owner.tree.actions().get(hit.action?).cloned()?;
        match request.action {
            NativeAction::Focus => {
                owner.router.notify_focus_moved(Some(source));
                assert_eq!(owner.router.trapped_focus_node(), Some(source));
                Some(None)
            }
            NativeAction::Press => Some(Some(handler)),
        }
    })();
    // All mailbox locks AND owner/tree borrows are gone before user code.
    let applied = match plan {
        Some(Some(handler)) => {
            (handler.borrow_mut())(&mut RuntimeCtx::default());
            true
        }
        Some(None) => true,
        None => false,
    };
    let mut mailbox = shared.lock().unwrap();
    let verdict = if !applied {
        Verdict::Rejected
    } else if mailbox.current(request) {
        Verdict::Applied
    } else {
        Verdict::Superseded
    };
    mailbox.running = false;
    mailbox.ack = Some((request, verdict));
    Some(verdict)
}

struct Attachment<'a> {
    main: &'a Main,
    host: Host<'a>,
    element: Option<Owned<'a>>,
    target: Option<NativeNodeId>,
    shared: Shared,
}
impl<'a> Attachment<'a> {
    fn new(main: &'a Main, shared: Shared) -> Self {
        Self {
            main,
            host: Host::new(main),
            element: None,
            target: None,
            shared,
        }
    }
    fn retire(&mut self) {
        ENTRY.with(|entry| *entry.borrow_mut() = None);
        self.target = None;
        if let Some(element) = self.element.take() {
            // No callbacks can route through the registry from this point.
            unsafe {
                children(self.host.view.0, None);
                send1::<_, ()>(
                    element.0,
                    c"setAccessibilityParent:",
                    ptr::null_mut::<std::ffi::c_void>(),
                );
                send1::<_, ()>(
                    element.0,
                    c"setAccessibilityLabel:",
                    ptr::null_mut::<std::ffi::c_void>(),
                );
                send1::<_, ()>(
                    element.0,
                    c"setAccessibilityHelp:",
                    ptr::null_mut::<std::ffi::c_void>(),
                );
                send1::<_, ()>(element.0, c"setAccessibilityEnabled:", boolean(false));
                send1::<_, ()>(element.0, c"setAccessibilityElement:", boolean(false));
                send1::<_, ()>(element.0, c"setAccessibilityFrame:", Rect::default());
            }
        }
    }
    fn publish(&mut self, snapshot: &NativeSnapshot, source: NodeId) {
        let Some(node) = snapshot.iter().find(|node| node.source == Some(source)) else {
            self.retire();
            return;
        };
        if self.target != Some(node.id) {
            self.retire();
            let element = unsafe {
                let allocated: Id = send0(element_class(), c"alloc");
                Owned::take(send0(allocated, c"init"), self.main)
            };
            ENTRY.with(|entry| {
                *entry.borrow_mut() = Some((element.0, node.id, Arc::downgrade(&self.shared)))
            });
            self.element = Some(element);
            self.target = Some(node.id);
        }
        let object = self.element.as_ref().unwrap().0;
        let bounds = node.bounds.unwrap();
        let local = Rect {
            origin: Point {
                x: f64::from(bounds.origin.x),
                y: 240.0 - f64::from(bounds.origin.y + bounds.size.height),
            },
            size: Size {
                width: f64::from(bounds.size.width),
                height: f64::from(bounds.size.height),
            },
        };
        unsafe {
            send1::<_, ()>(object, c"setAccessibilityRole:", NSAccessibilityButtonRole);
            send1::<_, ()>(
                object,
                c"setAccessibilityLabel:",
                string(node.name.as_deref().unwrap()),
            );
            send1::<_, ()>(object, c"setAccessibilityElement:", boolean(true));
            send1::<_, ()>(object, c"setAccessibilityEnabled:", boolean(!node.disabled));
            send1::<_, ()>(object, c"setAccessibilityParent:", self.host.view.0);
            let screen = screen_rect(self.host.window.0, local);
            send1::<_, ()>(object, c"setAccessibilityFrame:", screen);
            children(self.host.view.0, Some(object));
            assert_eq!(frame(object), screen);
            assert_eq!(
                send0::<Id>(object, c"accessibilityParent"),
                self.host.view.0
            );
            assert_eq!(
                text(object, c"accessibilityRole").as_deref(),
                Some("AXButton")
            );
            assert_eq!(
                send0::<Bool>(object, c"isAccessibilityFocused"),
                boolean(snapshot.focus == node.id)
            );
            // Native notification is deliberately outside every owner borrow and lock.
            NSAccessibilityPostNotification(object, NSAccessibilityLayoutChangedNotification);
        }
    }
}
impl Drop for Attachment<'_> {
    fn drop(&mut self) {
        self.retire();
    }
}
fn publish(owner: &Rc<RefCell<Owner>>, attachment: &mut Attachment<'_>) {
    let (snapshot, source) = {
        let mut owner = owner.borrow_mut();
        (owner.publish(), owner.source)
    };
    attachment.publish(&snapshot, source);
}
unsafe fn perform(object: Id) -> bool {
    send0::<Bool>(object, c"accessibilityPerformPress") != boolean(false)
}
fn submit(shared: &Shared, target: NativeNodeId, action: NativeAction) -> Request {
    shared.lock().unwrap().submit(target, action).unwrap()
}

// Required by the focused validation recipe; ordinary feature-off tests still
// exercise ingress. This draws exactly output.scene from the captured walk.
#[cfg(feature = "offscreen")]
fn capture(owner: &Owner, session: u64, phase: &str) -> Vec<u8> {
    use mikui_wgpu::render::{capture::capture_scene_rgba, offscreen::OffscreenRenderer};
    let gpu = OffscreenRenderer::with_backends(wgpu::Backends::METAL, 400, 240).unwrap();
    assert_eq!(gpu.adapter_info().backend, wgpu::Backend::Metal);
    let pixels = capture_scene_rgba(
        &gpu,
        &owner.output.as_ref().unwrap().scene,
        &owner.text,
        None,
    )
    .unwrap();
    let bounds = owner
        .walk
        .as_ref()
        .unwrap()
        .layout
        .get(owner.source)
        .unwrap();
    let x = (bounds.origin.x + bounds.size.width / 2.0) as usize;
    let y = (bounds.origin.y + bounds.size.height - 5.0) as usize;
    let index = (y * 400 + x) * 4;
    assert_eq!(pixels.len(), 400 * 240 * 4);
    assert_eq!(pixels[index + 3], 255);
    assert_ne!(
        &pixels[index..index + 3],
        &pixels[pixels.len() - 4..pixels.len() - 1],
        "button fill must be painted at the snapshot bounds"
    );
    if let Some(directory) = std::env::var_os("MIKUI_A11Y_HOST_CAPTURE_DIR") {
        let directory = std::path::PathBuf::from(directory);
        std::fs::create_dir_all(&directory).unwrap();
        let file = std::fs::File::create(directory.join(format!("session-{session}-{phase}.png")))
            .unwrap();
        let mut encoder = png::Encoder::new(file, 400, 240);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&pixels)
            .unwrap();
    }
    println!("macos_a11y_host: Metal {:?}, session={session}, phase={phase}, same-layout bounds={bounds:?}, RGBA readback verified", gpu.adapter_info().name);
    pixels
}

fn set_disabled(tree: &mut AppTree, source: NodeId, disabled: bool) {
    let NodeKind::Button(button) = &mut tree.get_mut(source).unwrap().kind else {
        unreachable!()
    };
    button.disabled = disabled;
}

pub fn run() {
    let main = Main::acquire();
    let mut retired: Vec<(Owned<'_>, Request)> = Vec::new();
    for session in 1..=3 {
        let _pool = Pool::new(&main);
        let count = Rc::new(Cell::new(0));
        let owner = Rc::new(RefCell::new(Owner::new(session, count.clone())));
        let shared = owner.borrow().shared.clone();
        let mut attachment = Attachment::new(&main, shared.clone());
        publish(&owner, &mut attachment);
        #[cfg(feature = "offscreen")]
        let before_focus = std::env::var_os("MIKUI_A11Y_HOST_CAPTURE_DIR")
            .is_some()
            .then(|| capture(&owner.borrow(), session, "initial"));
        let retained = attachment.element.as_ref().unwrap().retained(&main);
        let object = retained.0;
        let target = owner.borrow().target();
        assert_eq!(
            shared.lock().unwrap().snapshot.as_ref().unwrap().focus,
            NativeNodeId::WINDOW
        );
        for (old, request) in &retired {
            unsafe {
                assert!(!perform(old.0));
            }
            assert!(!shared.lock().unwrap().current(*request));
            // Deliberately replay an old session envelope at the owner boundary.
            shared.lock().unwrap().pending = Some(*request);
            assert_eq!(drain(&owner, &shared), Some(Verdict::Rejected));
        }
        // Press is acceptance into one slot; success is acknowledged separately.
        unsafe {
            assert!(perform(object));
            assert!(!perform(object));
        }
        assert_eq!(count.get(), 0);
        assert_eq!(drain(&owner, &shared), Some(Verdict::Applied));
        assert_eq!(count.get(), 1);
        assert_eq!(drain(&owner, &shared), None);
        let ack = shared.lock().unwrap().ack.unwrap();
        assert_eq!(ack.0.action, NativeAction::Press);
        assert_eq!(ack.1, Verdict::Applied);
        // Real AppKit focus setter queues; router state changes only on owner drain.
        unsafe {
            send1::<_, ()>(object, c"setAccessibilityFocused:", boolean(true));
        }
        assert_eq!(owner.borrow().router.trapped_focus_node(), None);
        assert_eq!(drain(&owner, &shared), Some(Verdict::Applied));
        publish(&owner, &mut attachment);
        #[cfg(feature = "offscreen")]
        if let Some(before_focus) = before_focus {
            assert_ne!(before_focus, capture(&owner.borrow(), session, "focused"));
        }
        assert_eq!(attachment.element.as_ref().unwrap().0, object);
        assert_eq!(
            shared.lock().unwrap().snapshot.as_ref().unwrap().focus,
            target
        );
        assert_eq!(
            owner.borrow().walk.as_ref().unwrap().focused_node,
            Some(owner.borrow().source)
        );
        // Mutex contention and an outstanding owner borrow fail without waiting.
        {
            let _guard = shared.lock().unwrap();
            unsafe {
                assert!(!perform(object));
            }
        }
        submit(&shared, target, NativeAction::Press);
        {
            let _borrow = owner.borrow_mut();
            assert_eq!(drain(&owner, &shared), Some(Verdict::Rejected));
        }
        // Producer threads exchange only owned request/ack data; no native pointers.
        let worker = shared.clone();
        let request = std::thread::spawn(move || submit(&worker, target, NativeAction::Press))
            .join()
            .unwrap();
        assert_eq!(drain(&owner, &shared), Some(Verdict::Applied));
        let worker = shared.clone();
        let acknowledgement = std::thread::spawn(move || worker.lock().unwrap().ack)
            .join()
            .unwrap();
        assert_eq!(acknowledgement, Some((request, Verdict::Applied)));
        assert_eq!(count.get(), 2);
        // Generation publication invalidates a request accepted from the old frame.
        let old = submit(&shared, target, NativeAction::Press);
        publish(&owner, &mut attachment);
        assert_eq!(shared.lock().unwrap().ack, Some((old, Verdict::Rejected)));
        assert_eq!(drain(&owner, &shared), None);
        // Lost routes and live disabled state reject an already accepted request.
        submit(&shared, target, NativeAction::Press);
        owner.borrow_mut().routes.press = false;
        assert_eq!(drain(&owner, &shared), Some(Verdict::Rejected));
        owner.borrow_mut().routes.press = true;
        submit(&shared, target, NativeAction::Focus);
        owner.borrow_mut().routes.focus = false;
        assert_eq!(drain(&owner, &shared), Some(Verdict::Rejected));
        owner.borrow_mut().routes.focus = true;
        submit(&shared, target, NativeAction::Press);
        let source = owner.borrow().source;
        set_disabled(&mut owner.borrow_mut().tree, source, true);
        assert_eq!(drain(&owner, &shared), Some(Verdict::Rejected));
        publish(&owner, &mut attachment);
        unsafe {
            assert!(!perform(object));
            assert_eq!(
                send0::<Bool>(object, c"isAccessibilityFocused"),
                boolean(false)
            );
        }
        set_disabled(&mut owner.borrow_mut().tree, source, false);
        publish(&owner, &mut attachment);
        // A removed runtime action slot does not execute, even without a tree revision.
        submit(&shared, target, NativeAction::Press);
        let saved_handler = {
            let mut owner = owner.borrow_mut();
            let NodeKind::Button(button) = &owner.tree.get(source).unwrap().kind else {
                unreachable!()
            };
            let action = button.on_press.unwrap();
            owner.tree.actions_mut().remove(action).unwrap()
        };
        assert_eq!(drain(&owner, &shared), Some(Verdict::Rejected));
        publish(&owner, &mut attachment);
        unsafe {
            assert!(!perform(object));
        }
        {
            let mut owner = owner.borrow_mut();
            let action = owner
                .tree
                .actions_mut()
                .register_local_action(saved_handler);
            owner.tree.set_button_props(
                source,
                "WGPU host action",
                ButtonVariant::Primary,
                Some(action),
            );
        }
        publish(&owner, &mut attachment);
        // Reentrant runtime callback can query native state, mutate/re-publish the
        // same owner and attempt another drain. No borrow/lock spans user code.
        let weak_owner = Rc::downgrade(&owner);
        let mailbox = shared.clone();
        let calls = count.clone();
        let action = owner
            .borrow_mut()
            .tree
            .actions_mut()
            .register_local(move |_| {
                calls.set(calls.get() + 1);
                let owner = weak_owner.upgrade().unwrap();
                assert!(mailbox.try_lock().is_ok());
                assert!(owner.try_borrow_mut().is_ok());
                unsafe {
                    assert!(!perform(object));
                }
                assert_eq!(drain(&owner, &mailbox), None);
                {
                    let mut owner = owner.borrow_mut();
                    let source = owner.source;
                    owner
                        .tree
                        .set_button_label(source, "After reentrant callback");
                    owner.publish();
                }
                assert!(mailbox
                    .lock()
                    .unwrap()
                    .submit(target, NativeAction::Press)
                    .is_none());
            });
        owner.borrow_mut().tree.set_button_props(
            source,
            "Reentrant action",
            ButtonVariant::Primary,
            Some(action),
        );
        publish(&owner, &mut attachment);
        unsafe {
            assert!(perform(object));
        }
        assert_eq!(drain(&owner, &shared), Some(Verdict::Superseded));
        assert_eq!(count.get(), 3);
        // Removed node, reused arena slot and stale retained native callback.
        submit(&shared, target, NativeAction::Press);
        owner.borrow_mut().tree.remove_node(source);
        assert_eq!(drain(&owner, &shared), Some(Verdict::Rejected));
        publish(&owner, &mut attachment);
        unsafe {
            assert!(!perform(object));
        }
        let replacement = {
            let mut owner = owner.borrow_mut();
            let root = owner.tree.root();
            let calls = count.clone();
            let replacement_action = owner
                .tree
                .actions_mut()
                .register_local(move |_| calls.set(calls.get() + 1));
            let id = owner
                .tree
                .push_button(
                    root,
                    "Replacement",
                    ButtonVariant::Primary,
                    "",
                    Some(replacement_action),
                )
                .unwrap();
            owner.source = id;
            owner.router = InputRouter::new();
            owner.router.push_modal(
                root,
                UiRect::new(UiPoint::new(0.0, 0.0), UiSize::new(400.0, 240.0)),
                vec![id],
            );
            id
        };
        assert_eq!(replacement.index(), source.index());
        assert_ne!(replacement.generation(), source.generation());
        publish(&owner, &mut attachment);
        assert_ne!(owner.borrow().target(), target);
        unsafe {
            assert!(!perform(object));
        }
        // Unknown/window targets, close with pending work, retained post-close callbacks.
        assert!(shared
            .lock()
            .unwrap()
            .submit(NativeNodeId::WINDOW, NativeAction::Press)
            .is_none());
        assert!(shared
            .lock()
            .unwrap()
            .submit(NativeNodeId::from_raw(u64::MAX), NativeAction::Focus)
            .is_none());
        let closing = submit(&shared, owner.borrow().target(), NativeAction::Press);
        owner.borrow_mut().close();
        assert_eq!(
            shared.lock().unwrap().ack,
            Some((closing, Verdict::Rejected))
        );
        assert_eq!(drain(&owner, &shared), None);
        drop(attachment);
        drop(owner);
        unsafe {
            assert!(!perform(object));
            send1::<_, ()>(object, c"setAccessibilityFocused:", boolean(true));
        }
        assert_eq!(count.get(), 3);
        assert!(shared.lock().unwrap().closed);
        assert!(shared.lock().unwrap().pending.is_none());
        retired.push((retained, ack.0));
        println!("macos_a11y_host: session={session} same-walk bounds/focus, native Focus/Press, generation ack, worker ingress, stale/disabled/removed/close and reentrancy passed");
    }
}
