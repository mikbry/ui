//! Reusable, explicitly enabled owner pilot. Deliberately test support, not a
//! production shell API: the owner must invalidate BEFORE every mutation.
use super::*;
use mikui_a11y::native::NativeNode;
use mikui_graphics::walker::frames::FrameError;
use mikui_runtime::AccessRole;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};

// Pilot-only constant, included in the shared exact SDK C audit. Keeping it
// here avoids adding unused bindings to the earlier standalone node fixture.
#[link(name = "AppKit", kind = "framework")]
extern "C" {
    static NSAccessibilityStaticTextRole: Id;
}

#[path = "owner_adapter_cases.rs"]
mod cases;
#[path = "owner_notifications.rs"]
mod notifications;
#[path = "owner_observer.rs"]
mod observer;
#[path = "owner_frame_cases.rs"]
mod owner_frame;
#[path = "owner_reentry_cases.rs"]
mod reentry;
use notifications::{flush, post};

pub(super) fn exercise(main: &Main) {
    cases::exercise(main);
    reentry::exercise(main);
    owner_frame::exercise(main);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unsupported {
    Kind,
    Ancestor,
    Geometry(FrameError),
    InteriorNul,
}
#[derive(Clone, Debug, PartialEq)]
struct Item {
    node: NativeNode,
    rendered: UiRect,
    screen: Rect,
}
/// Staged entirely from the already completed walk; no native mutation here.
struct Plan {
    items: Vec<Item>,
    unsupported: Vec<(NodeId, Unsupported)>,
    focus: NativeNodeId,
}
impl Plan {
    fn build(owner: &Owner, snapshot: &NativeSnapshot) -> Self {
        let tree = owner.tree.borrow();
        let walk = owner.walk.as_ref().unwrap();
        Self::from_walk(&tree, walk, snapshot)
    }
    fn from_walk(tree: &AppTree, walk: &WalkSnapshot, snapshot: &NativeSnapshot) -> Self {
        let mut items: Vec<Item> = Vec::new();
        let mut unsupported = Vec::new();
        for node in snapshot.iter().filter(|n| n.source.is_some()) {
            let source = node.source.unwrap();
            let result = (|| {
                let kind = &tree.get(source).ok_or(Unsupported::Kind)?.kind;
                // Semantics remain authoritative. Kind additionally fences custom
                // renderers impersonating a reviewed role through semantic hints.
                match (kind, node.role) {
                    (NodeKind::View(_), AccessRole::Generic)
                    | (NodeKind::Card(_), AccessRole::Group)
                    | (NodeKind::Text(_), AccessRole::StaticText)
                    | (NodeKind::Button(_), AccessRole::Button) => {}
                    _ => return Err(Unsupported::Kind),
                }
                if node.parent != Some(NativeNodeId::WINDOW)
                    && !items.iter().any(|i| {
                        Some(i.node.id) == node.parent
                            && matches!(i.node.role, AccessRole::Generic | AccessRole::Group)
                    })
                {
                    return Err(Unsupported::Ancestor);
                }
                if node
                    .name
                    .iter()
                    .chain(node.description.iter())
                    .any(|s| s.contains('\0'))
                {
                    return Err(Unsupported::InteriorNul);
                }
                walk.frames.get(source).map_err(Unsupported::Geometry)
            })();
            match result {
                Ok(rendered) => items.push(Item {
                    node: node.clone(),
                    rendered,
                    screen: Rect::default(),
                }),
                Err(reason) => unsupported.push((source, reason)),
            }
        }
        let included: Vec<_> = items.iter().map(|i| i.node.id).collect();
        for item in &mut items {
            item.node.children.retain(|id| included.contains(id));
        }
        let focus = if included.contains(&snapshot.focus) {
            snapshot.focus
        } else {
            NativeNodeId::WINDOW
        };
        Self {
            items,
            unsupported,
            focus,
        }
    }
}

// No native callbacks own a tree, owner, or view pointer. Each registration is
// bound to the exact mailbox allocation AND attached publication generation.
type Registration = (NativeNodeId, Weak<Mutex<Mailbox>>, u64);
thread_local! {
    static REGISTRY: RefCell<HashMap<usize, Registration>> = RefCell::new(HashMap::new());
}
fn callback(object: Id, action: impl FnOnce(&mut Mailbox, NativeNodeId) -> bool) -> bool {
    if unsafe { pthread_main_np() } == 0 {
        return false;
    }
    REGISTRY
        .try_with(|registry| {
            let Ok(registry) = registry.try_borrow() else {
                return false;
            };
            let Some((id, weak, generation)) = registry.get(&(object as usize)).cloned() else {
                return false;
            };
            drop(registry);
            let Some(shared) = weak.upgrade() else {
                return false;
            };
            let Ok(mut mailbox) = shared.try_lock() else {
                return false;
            };
            !mailbox.closed && mailbox.generation == generation && action(&mut mailbox, id)
        })
        .unwrap_or(false)
}
unsafe extern "C" fn pilot_press(object: Id, _: Sel) -> Bool {
    boolean(callback(object, |m, id| {
        m.submit(id, NativeAction::Press).is_some()
    }))
}
unsafe extern "C" fn pilot_focus(object: Id, _: Sel, value: Bool) {
    if value != boolean(false) {
        callback(object, |m, id| m.submit(id, NativeAction::Focus).is_some());
    }
}
unsafe extern "C" fn pilot_focused(object: Id, _: Sel) -> Bool {
    boolean(callback(object, |m, id| {
        m.snapshot.as_ref().is_some_and(|s| s.focus == id)
    }))
}
unsafe extern "C" fn pilot_allowed(object: Id, _: Sel, selector: Sel) -> Bool {
    let action = if selector == sel_registerName(c"setAccessibilityFocused:".as_ptr()) {
        NativeAction::Focus
    } else if selector == sel_registerName(c"accessibilityPerformPress".as_ptr()) {
        NativeAction::Press
    } else {
        return boolean(true);
    };
    boolean(callback(object, |m, id| {
        m.snapshot
            .as_ref()
            .and_then(|s| s.get(id))
            .is_some_and(|n| !n.disabled && n.actions.contains(&action))
    }))
}
static CREATED: AtomicUsize = AtomicUsize::new(0);
static DESTROYED: AtomicUsize = AtomicUsize::new(0);
unsafe extern "C" fn pilot_dealloc(object: Id, _: Sel) {
    DESTROYED.fetch_add(1, Ordering::SeqCst);
    super_dealloc(object);
}
fn pilot_class() -> Id {
    static CLASS: OnceLock<usize> = OnceLock::new();
    *CLASS.get_or_init(|| unsafe {
        let class = objc_allocateClassPair(
            class(c"NSAccessibilityElement"),
            c"Mikui605OwnerPilot".as_ptr(),
            0,
        );
        assert!(!class.is_null());
        #[cfg(target_arch = "aarch64")]
        let (get, set, allow) = (c"B16@0:8", c"v20@0:8B16", c"B24@0:8:16");
        #[cfg(target_arch = "x86_64")]
        let (get, set, allow) = (c"c16@0:8", c"v20@0:8c16", c"c24@0:8:16");
        for (selector, imp, encoding) in [
            (c"accessibilityPerformPress", pilot_press as *const _, get),
            (c"setAccessibilityFocused:", pilot_focus as *const _, set),
            (c"isAccessibilityFocused", pilot_focused as *const _, get),
            (
                c"isAccessibilitySelectorAllowed:",
                pilot_allowed as *const _,
                allow,
            ),
            (c"dealloc", pilot_dealloc as *const _, c"v16@0:8"),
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
unsafe fn set_children(parent: Id, objects: impl Iterator<Item = Id>) {
    let array: Id = send1(class(c"NSMutableArray"), c"arrayWithCapacity:", 0usize);
    for object in objects {
        send1::<_, ()>(array, c"addObject:", object);
    }
    send1::<_, ()>(parent, c"setAccessibilityChildren:", array);
}
unsafe fn clear(object: Id) {
    set_children(object, std::iter::empty());
    for selector in [
        c"setAccessibilityParent:",
        c"setAccessibilityLabel:",
        c"setAccessibilityHelp:",
        c"setAccessibilityValue:",
    ] {
        send1::<_, ()>(object, selector, ptr::null_mut::<std::ffi::c_void>());
    }
    send1::<_, ()>(object, c"setAccessibilityElement:", boolean(false));
    send1::<_, ()>(object, c"setAccessibilityEnabled:", boolean(false));
    send1::<_, ()>(object, c"setAccessibilityFrame:", Rect::default());
}

#[derive(Clone, Debug)]
struct Notifications {
    mailbox: Weak<Mutex<Mailbox>>,
    generation: u64,
    layout: bool,
    focus: bool,
}

/// One exclusively leased NSView, one existing owner mailbox. Default off.
/// Native calls occur only with Main alive; its Rc marker prevents Send/Sync.
struct Pilot<'a> {
    main: &'a Main,
    host: Host<'a>,
    shared: Shared,
    enabled: bool,
    closed: bool,
    objects: HashMap<NativeNodeId, Owned<'a>>,
    stamp: Option<geometry::Stamp>,
    attached: Option<u64>,
    last: Vec<Item>,
    announced: Vec<Item>,
    announced_focus: NativeNodeId,
    focus: NativeNodeId,
    pending: Option<Notifications>,
    redraw: bool,
    posted: usize,
    posted_generation: Option<u64>,
    posting: bool,
}
impl<'a> Pilot<'a> {
    fn new(main: &'a Main, shared: Shared) -> Self {
        Self {
            main,
            host: Host::new(main),
            shared,
            enabled: false,
            closed: false,
            objects: HashMap::new(),
            stamp: None,
            attached: None,
            last: Vec::new(),
            announced: Vec::new(),
            announced_focus: NativeNodeId::WINDOW,
            focus: NativeNodeId::WINDOW,
            pending: None,
            redraw: false,
            posted: 0,
            posted_generation: None,
            posting: false,
        }
    }
    /// BEFORE mutation/geometry/scale/close: fence callbacks, clear the native
    /// graph and metadata, then permit the host to mutate. Retain identity only.
    fn invalidate(&mut self) {
        self.shared.lock().unwrap().fence();
        self.pending = None;
        self.attached = None;
        self.stamp = None;
        unsafe {
            children(self.host.view.0, None);
        }
        for object in self.objects.values() {
            REGISTRY.with(|r| {
                r.borrow_mut().remove(&(object.0 as usize));
            });
            unsafe {
                clear(object.0);
            }
        }
    }
    fn enable(&mut self, value: bool) {
        self.invalidate();
        self.enabled = value && !self.closed;
        if !self.enabled {
            self.objects.clear();
            self.last.clear();
            self.announced.clear();
            self.announced_focus = NativeNodeId::WINDOW;
        }
    }
    fn close(&mut self) {
        self.enable(false);
        self.closed = true;
        self.shared.lock().unwrap().closed = true;
    }
    fn take_redraw(&mut self) -> bool {
        std::mem::take(&mut self.redraw)
    }
    fn publish(&mut self, owner: &Rc<RefCell<Owner>>) -> Option<Plan> {
        if !self.enabled || self.closed {
            return None;
        }
        self.invalidate();
        let (plan, viewport) = {
            let mut owner = owner.try_borrow_mut().ok()?;
            assert!(Arc::ptr_eq(&self.shared, &owner.shared));
            let snapshot = owner.publish();
            (
                Plan::build(&owner, &snapshot),
                owner.walk.as_ref()?.frames.viewport(),
            )
        };
        self.attach_plan(plan, viewport)
    }
    /// Install a plan from an already completed owner flush. No second walk.
    /// Caller has invalidated before mutation and established the mailbox.
    fn attach_plan(&mut self, mut plan: Plan, viewport: UiSize) -> Option<Plan> {
        if !self.enabled || self.closed {
            return None;
        }
        // Even geometry getters stay outside owner/tree borrows: a future
        // host may subclass its native view and reenter from those selectors.
        let stamp = geometry::Stamp::read(&self.host).ok()?;
        for item in &mut plan.items {
            item.screen = stamp
                .screen(&self.host, item.rendered, viewport, 1.0)
                .ok()?;
        }
        let generation = self.shared.lock().unwrap().generation;
        self.objects
            .retain(|id, _| plan.items.iter().any(|i| i.node.id == *id));
        for item in &plan.items {
            self.objects.entry(item.node.id).or_insert_with(|| unsafe {
                let allocated: Id = send0(pilot_class(), c"alloc");
                let object = Owned::take(send0(allocated, c"init"), self.main);
                CREATED.fetch_add(1, Ordering::SeqCst);
                object
            });
        }
        // All owner/tree borrows are gone. Build complete reciprocal child
        // lists before making any callbacks or notifications executable.
        for item in &plan.items {
            let n = &item.node;
            let object = self.objects[&n.id].0;
            let parent = self
                .objects
                .get(&n.parent.unwrap())
                .map_or(self.host.view.0, |p| p.0);
            unsafe {
                let role = match n.role {
                    AccessRole::Button => NSAccessibilityButtonRole,
                    AccessRole::StaticText => NSAccessibilityStaticTextRole,
                    _ => NSAccessibilityGroupRole,
                };
                send1::<_, ()>(object, c"setAccessibilityRole:", role);
                if let Some(name) = &n.name {
                    let selector = if n.role == AccessRole::StaticText {
                        c"setAccessibilityValue:"
                    } else {
                        c"setAccessibilityLabel:"
                    };
                    send1::<_, ()>(object, selector, string(name));
                }
                if let Some(help) = &n.description {
                    send1::<_, ()>(object, c"setAccessibilityHelp:", string(help));
                }
                send1::<_, ()>(object, c"setAccessibilityParent:", parent);
                send1::<_, ()>(object, c"setAccessibilityFrame:", item.screen);
                send1::<_, ()>(object, c"setAccessibilityEnabled:", boolean(!n.disabled));
                send1::<_, ()>(object, c"setAccessibilityElement:", boolean(true));
                set_children(object, n.children.iter().map(|id| self.objects[id].0));
            }
        }
        unsafe {
            set_children(
                self.host.view.0,
                plan.items
                    .iter()
                    .filter(|i| i.node.parent == Some(NativeNodeId::WINDOW))
                    .map(|i| self.objects[&i.node.id].0),
            );
        }
        REGISTRY.with(|r| {
            let mut r = r.borrow_mut();
            for item in &plan.items {
                r.insert(
                    self.objects[&item.node.id].0 as usize,
                    (item.node.id, Arc::downgrade(&self.shared), generation),
                );
            }
        });
        self.stamp = Some(stamp);
        self.attached = Some(generation);
        self.pending = Some(Notifications {
            mailbox: Arc::downgrade(&self.shared),
            generation,
            layout: self.announced != plan.items,
            focus: self.announced_focus != plan.focus,
        });
        self.last = plan.items.clone();
        self.focus = plan.focus;
        Some(plan)
    }
    /// Defensive drain/notification review supplements, but cannot replace,
    /// the pre-mutation invalidation required for cached native query values.
    fn review(&mut self, owner: &Rc<RefCell<Owner>>) -> bool {
        let source_valid = self.enabled
            && !self.closed
            && (|| {
                let owner = owner.try_borrow().ok()?;
                let tree = owner.tree.try_borrow().ok()?;
                let generation = self.shared.try_lock().ok()?.generation;
                Some(
                    Arc::ptr_eq(&self.shared, &owner.shared)
                        && owner.published_tree.ptr_eq(&Rc::downgrade(&owner.tree))
                        && owner.revision == tree.subtree_revision(tree.root())
                        && self.attached == Some(generation),
                )
            })() == Some(true);
        let valid = source_valid && self.stamp.is_some_and(|s| s.validate(&self.host).is_ok());
        if !valid {
            self.invalidate();
        }
        valid
    }
}
impl Drop for Pilot<'_> {
    fn drop(&mut self) {
        self.close();
    }
}

/// Crucially, no Pilot/Owner borrow spans user action code. Reentrant actions
/// may invalidate, close or publish; the original ack then says Superseded.
fn dispatch(owner: &Rc<RefCell<Owner>>, pilot: &Rc<RefCell<Pilot<'_>>>) -> Option<Verdict> {
    if !pilot.borrow_mut().review(owner) {
        return None;
    }
    let shared = pilot.borrow().shared.clone();
    let result = drain_prepared(owner, &shared, |request| {
        let mut pilot = pilot.borrow_mut();
        pilot.invalidate();
        let mailbox = shared.lock().unwrap();
        // This is the one fence owned by dispatch, not a reentrant publication.
        (!mailbox.closed && request.generation.checked_add(1) == Some(mailbox.generation))
            .then_some(mailbox.generation)
    });
    if matches!(result, Some(Verdict::Applied | Verdict::Superseded)) {
        let mut pilot = pilot.borrow_mut();
        pilot.redraw = true;
        if result == Some(Verdict::Superseded) {
            pilot.review(owner);
        }
    }
    result
}

/// Controlled owner event seam: native queries are cleared and all borrows
/// released before a tree/focus/geometry/lifecycle mutation can call native code.
fn mutate<R>(pilot: &Rc<RefCell<Pilot<'_>>>, change: impl FnOnce() -> R) -> R {
    pilot.borrow_mut().invalidate();
    change()
}
