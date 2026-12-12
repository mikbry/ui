//! One leaf only. This is an owned test host, not a production shell adapter.
use super::ffi::*;
use mikui_a11y::native::{HostActions, NativeAction, NativeNodeId, NativeProjection};
use mikui_a11y::{compute_accessibility_tree, AccessTree};
use mikui_layout::{compute_layout, LeafMeasure, Measured, Size as LayoutSize};
use mikui_runtime::{AppTree, ButtonVariant, NodeId, NodeKind, ResolvedStyle, TextVariant};
use std::cell::{Cell, RefCell};
use std::ptr;
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

struct Measure;
impl LeafMeasure for Measure {
    fn measure_text(&self, _: &str, _: TextVariant, _: &ResolvedStyle, _: Option<f32>) -> Measured {
        Measured::new(80.0, 36.0)
    }
    fn measure_button(
        &self,
        _: &str,
        _: ButtonVariant,
        _: &ResolvedStyle,
        _: Option<f32>,
    ) -> Measured {
        Measured::new(80.0, 36.0)
    }
    fn measure_text_field(&self, _: &str, _: &str, _: &ResolvedStyle, _: Option<f32>) -> Measured {
        Measured::new(80.0, 36.0)
    }
}
fn access(tree: &AppTree) -> AccessTree {
    compute_accessibility_tree(
        tree,
        &compute_layout(tree, LayoutSize::new(400.0, 240.0), &Measure),
    )
}
fn routes(press: bool) -> HostActions {
    HostActions {
        focus: false,
        press,
    }
}
#[derive(Clone, Copy)]
struct Token {
    session: u64,
    epoch: u64,
    target: NativeNodeId,
}
struct State {
    session: u64,
    epoch: u64,
    active: bool,
    closed: bool,
    target: Option<NativeNodeId>,
    source: Option<NodeId>,
    projection: NativeProjection,
    live: AccessTree,
    route: bool,
    pending: Option<Token>, // bounded queue: at most one accepted Press
}
impl State {
    fn valid(&self, token: Token) -> bool {
        self.active
            && !self.closed
            && self.session == token.session
            && self.epoch == token.epoch
            && self.target == Some(token.target)
            && self.source.is_some_and(|id| self.live.get(id).is_some())
    }
    fn resolve(&self, token: Token, live: &AccessTree, route: bool) -> Option<NodeId> {
        self.valid(token).then_some(())?;
        self.projection
            .resolve_request(token.target, NativeAction::Press, live, |_| routes(route))
    }
    fn fence(&mut self) {
        self.epoch = self.epoch.checked_add(1).unwrap();
        self.pending = None;
    }
}
// Registry never owns a Rust host. Removal erases it before releasing the +1.
// A retained stale native element can therefore never dereference freed Rust data.
type Entry = (Id, Weak<RefCell<State>>);
thread_local! {
    static ENTRY: RefCell<Option<Entry>> = const { RefCell::new(None) };
}
fn with_state(object: Id, action: impl FnOnce(&mut State) -> bool) -> bool {
    if unsafe { pthread_main_np() } == 0 {
        return false;
    }
    ENTRY
        .try_with(|entry| {
            let Ok(entry) = entry.try_borrow() else {
                return false;
            };
            let Some((pointer, weak)) = entry.as_ref() else {
                return false;
            };
            if *pointer != object {
                return false;
            }
            let Some(state) = weak.upgrade() else {
                return false;
            };
            drop(entry);
            let Ok(mut state) = state.try_borrow_mut() else {
                return false;
            };
            action(&mut state)
        })
        .unwrap_or(false)
}
// No unwind, allocation, runtime-tree borrow or AppKit message inside callbacks.
unsafe extern "C" fn press(object: Id, _: Sel) -> Bool {
    boolean(with_state(object, |state| {
        let Some(target) = state.target else {
            return false;
        };
        let token = Token {
            session: state.session,
            epoch: state.epoch,
            target,
        };
        if state.pending.is_some() || state.resolve(token, &state.live, state.route).is_none() {
            return false;
        }
        state.pending = Some(token);
        true // accepted into the owned queue, not yet executed
    }))
}
unsafe extern "C" fn allowed(object: Id, _: Sel, selector: Sel) -> Bool {
    // This proof implements Press only; focus is observed host state, no setter route.
    if selector == sel_registerName(c"setAccessibilityFocused:".as_ptr()) {
        return boolean(false);
    }
    if selector != sel_registerName(c"accessibilityPerformPress".as_ptr()) {
        return boolean(true);
    }
    boolean(with_state(object, |state| {
        state.target.is_some_and(|target| {
            state
                .resolve(
                    Token {
                        session: state.session,
                        epoch: state.epoch,
                        target,
                    },
                    &state.live,
                    state.route,
                )
                .is_some()
        })
    }))
}
static DEALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
unsafe extern "C" fn dealloc(object: Id, _: Sel) {
    DEALLOCATIONS.fetch_add(1, Ordering::Relaxed);
    super_dealloc(object);
}
fn element_class() -> Id {
    static CLASS: OnceLock<usize> = OnceLock::new();
    *CLASS.get_or_init(|| unsafe {
        let class = objc_allocateClassPair(
            class(c"NSAccessibilityElement"),
            c"Mikui605OwnedActionElement".as_ptr(),
            0,
        );
        assert!(!class.is_null());
        // Exact encodings independently checked against the selected local SDK.
        #[cfg(target_arch = "aarch64")]
        let (press_type, allowed_type) = (c"B16@0:8", c"B24@0:8:16");
        #[cfg(target_arch = "x86_64")]
        let (press_type, allowed_type) = (c"c16@0:8", c"c24@0:8:16");
        assert_ne!(
            class_addMethod(
                class,
                sel_registerName(c"accessibilityPerformPress".as_ptr()),
                press as *const _,
                press_type.as_ptr()
            ),
            boolean(false)
        );
        assert_ne!(
            class_addMethod(
                class,
                sel_registerName(c"isAccessibilitySelectorAllowed:".as_ptr()),
                allowed as *const _,
                allowed_type.as_ptr()
            ),
            boolean(false)
        );
        assert_ne!(
            class_addMethod(
                class,
                sel_registerName(c"dealloc".as_ptr()),
                dealloc as *const _,
                c"v16@0:8".as_ptr()
            ),
            boolean(false)
        );
        objc_registerClassPair(class);
        class as usize
    }) as Id
}

struct Attachment<'a> {
    main: &'a Main,
    host: Host<'a>,
    element: Option<Owned<'a>>,
    state: Rc<RefCell<State>>,
    signals: usize,
}
impl<'a> Attachment<'a> {
    fn new(main: &'a Main, session: u64, tree: &AppTree) -> Self {
        Self {
            main,
            host: Host::new(main),
            element: None,
            signals: 0,
            state: Rc::new(RefCell::new(State {
                session,
                epoch: 1,
                active: true,
                closed: false,
                target: None,
                source: None,
                projection: NativeProjection::default(),
                live: access(tree),
                route: true,
                pending: None,
            })),
        }
    }
    fn token(&self) -> Token {
        let state = self.state.borrow();
        Token {
            session: state.session,
            epoch: state.epoch,
            target: state.target.unwrap(),
        }
    }
    fn refresh_live(&self, tree: &AppTree, route: bool) {
        let mut state = self.state.borrow_mut();
        state.live = access(tree);
        state.route = route;
    }
    fn retire(&mut self) {
        {
            let mut state = self.state.borrow_mut();
            state.fence();
            state.target = None;
            state.source = None;
        }
        if let Some(element) = self.element.take() {
            ENTRY.with(|entry| *entry.borrow_mut() = None);
            unsafe {
                children(self.host.view.0, None);
                send1::<_, ()>(element.0, c"setAccessibilityFocused:", boolean(false));
                send1::<_, ()>(element.0, c"setAccessibilityEnabled:", boolean(false));
                send1::<_, ()>(element.0, c"setAccessibilityElement:", boolean(false));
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
                send1::<_, ()>(
                    element.0,
                    c"setAccessibilityParent:",
                    ptr::null_mut::<std::ffi::c_void>(),
                );
                send1::<_, ()>(element.0, c"setAccessibilityFrame:", Rect::default());
            }
        }
    }
    fn publish(&mut self, tree: &AppTree, focus: Option<NodeId>, route: bool) {
        assert!(!self.state.borrow().closed);
        self.refresh_live(tree, route);
        let snapshot = {
            let mut state = self.state.borrow_mut();
            let State {
                projection, live, ..
            } = &mut *state;
            projection
                .update(live, "Owned AX proof", focus, |_| routes(route))
                .unwrap()
                .clone()
        };
        let nodes: Vec<_> = snapshot.iter().filter(|n| n.source.is_some()).collect();
        assert!(nodes.len() <= 1, "bounded proof accepts zero or one leaf");
        unsafe {
            send1::<_, ()>(
                self.host.view.0,
                c"setAccessibilityLabel:",
                string(
                    snapshot
                        .get(NativeNodeId::WINDOW)
                        .unwrap()
                        .name
                        .as_deref()
                        .unwrap(),
                ),
            );
        }
        let Some(node) = nodes.first() else {
            self.retire();
            return;
        };
        assert_eq!(node.role, mikui_runtime::AccessRole::Button);
        assert!(node.children.is_empty());
        if self.state.borrow().target != Some(node.id) {
            self.retire();
            let element = unsafe {
                let allocated: Id = send0(element_class(), c"alloc");
                Owned::take(send0(allocated, c"init"), self.main)
            };
            self.state.borrow_mut().target = Some(node.id);
            self.state.borrow_mut().source = node.source;
            ENTRY.with(|entry| {
                assert!(entry.borrow().is_none());
                *entry.borrow_mut() = Some((element.0, Rc::downgrade(&self.state)));
            });
            self.element = Some(element);
        }
        let object = self.element.as_ref().unwrap().0;
        let bounds = node.bounds.unwrap();
        // Fixture's view is unflipped, untransformed and fills the content area.
        // Only this host can establish the top-left layout -> screen conversion.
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
            send1::<_, ()>(object, c"setAccessibilityElement:", boolean(true));
            send1::<_, ()>(object, c"setAccessibilityRole:", NSAccessibilityButtonRole);
            send1::<_, ()>(
                object,
                c"setAccessibilityLabel:",
                string(node.name.as_deref().unwrap()),
            );
            send1::<_, ()>(
                object,
                c"setAccessibilityHelp:",
                node.description
                    .as_deref()
                    .map_or(ptr::null_mut(), |s| string(s)),
            );
            send1::<_, ()>(object, c"setAccessibilityEnabled:", boolean(!node.disabled));
            send1::<_, ()>(
                object,
                c"setAccessibilityFocused:",
                boolean(snapshot.focus == node.id),
            );
            send1::<_, ()>(object, c"setAccessibilityParent:", self.host.view.0);
            send1::<_, ()>(
                object,
                c"setAccessibilityFrame:",
                screen_rect(self.host.window.0, view_rect(self.host.view.0, local)),
            );
            children(self.host.view.0, Some(object));
            assert_eq!(frame(object), screen_rect(self.host.window.0, local));
        }
    }
    fn signal(&mut self, token: Token, focus: bool) -> bool {
        if !self.state.borrow().valid(token) {
            return false;
        }
        let Some(object) = self.element.as_ref().map(|e| e.0) else {
            return false;
        };
        // No Rust borrow survives an AppKit call: queries may reenter here.
        unsafe {
            NSAccessibilityPostNotification(
                object,
                if focus {
                    NSAccessibilityFocusedUIElementChangedNotification
                } else {
                    NSAccessibilityLayoutChangedNotification
                },
            );
        }
        self.signals += 1;
        true
    }
    fn drain(&mut self, tree: &mut AppTree, route: bool) -> bool {
        let token = self.state.borrow_mut().pending.take();
        let Some(token) = token else { return false };
        let live = access(tree);
        let resolved = self.state.borrow().resolve(token, &live, route);
        let Some(source) = resolved else { return false };
        // The owner revalidates fresh same-tree semantics, drops all borrows,
        // then executes its installed runtime route. No production focus route.
        let Some(NodeKind::Button(button)) = tree.get(source).map(|n| &n.kind) else {
            return false;
        };
        let Some(action) = button.on_press else {
            return false;
        };
        tree.fire_action(action);
        true
    }
    fn deactivate(&mut self) {
        {
            let mut state = self.state.borrow_mut();
            state.fence();
            state.active = false;
        }
        if let Some(element) = &self.element {
            unsafe {
                send1::<_, ()>(element.0, c"setAccessibilityFocused:", boolean(false));
            }
        }
    }
    fn close(&mut self) {
        {
            let mut state = self.state.borrow_mut();
            state.closed = true;
            state.active = false;
        }
        self.retire();
    }
}
impl Drop for Attachment<'_> {
    fn drop(&mut self) {
        self.close();
    }
}
unsafe fn perform(object: Id) -> bool {
    send0::<Bool>(object, c"accessibilityPerformPress") != boolean(false)
}
unsafe fn check(object: Id, label: &str, enabled: bool, focused: bool) {
    assert_eq!(
        text(object, c"accessibilityRole").as_deref(),
        Some("AXButton")
    );
    assert_eq!(text(object, c"accessibilityLabel").as_deref(), Some(label));
    assert_eq!(
        send0::<Bool>(object, c"isAccessibilityEnabled"),
        boolean(enabled)
    );
    assert_eq!(
        send0::<Bool>(object, c"isAccessibilityFocused"),
        boolean(focused)
    );
    assert_eq!(
        send1::<_, Bool>(
            object,
            c"isAccessibilitySelectorAllowed:",
            sel_registerName(c"setAccessibilityFocused:".as_ptr())
        ),
        boolean(false)
    );
    assert_eq!(
        send1::<_, Bool>(
            object,
            c"isAccessibilitySelectorAllowed:",
            sel_registerName(c"accessibilityPerformPress".as_ptr())
        ),
        boolean(enabled)
    );
}
unsafe fn tombstone(object: Id) {
    assert!(!perform(object));
    assert!(send0::<Id>(object, c"accessibilityParent").is_null());
    assert_eq!(text(object, c"accessibilityLabel"), None);
    assert_eq!(text(object, c"accessibilityHelp"), None);
    assert_eq!(
        send0::<Bool>(object, c"isAccessibilityElement"),
        boolean(false)
    );
    assert_eq!(
        send0::<Bool>(object, c"isAccessibilityEnabled"),
        boolean(false)
    );
    assert_eq!(
        send0::<Bool>(object, c"isAccessibilityFocused"),
        boolean(false)
    );
    assert_eq!(frame(object), Rect::default());
}
fn button(tree: &mut AppTree, count: Rc<Cell<usize>>) -> NodeId {
    let action = tree
        .actions_mut()
        .register_local(move |_| count.set(count.get() + 1));
    tree.push_button(
        tree.root(),
        "Run owned action",
        ButtonVariant::Primary,
        "",
        Some(action),
    )
    .unwrap()
}

pub fn run() {
    let main = Main::acquire();
    for session in 1..=3 {
        let _pool = Pool::new(&main);
        let count = Rc::new(Cell::new(0));
        let mut tree = AppTree::new();
        let source = button(&mut tree, count.clone());
        let mut owner = Attachment::new(&main, session, &tree);
        owner.publish(&tree, None, true);
        let retained = owner.element.as_ref().unwrap().retained(&main);
        let object = retained.0;
        let token = owner.token();
        unsafe {
            check(object, "Run owned action", true, false);
            assert_eq!(
                send0::<Id>(object, c"accessibilityParent"),
                owner.host.view.0
            );
            let array: Id = send0(owner.host.view.0, c"accessibilityChildren");
            assert_eq!(send0::<usize>(array, c"count"), 1);
            assert_eq!(send1::<_, Id>(array, c"objectAtIndex:", 0_usize), object);
            assert!(perform(object));
            assert!(!perform(object)); // one-slot backpressure
        }
        assert_eq!(count.get(), 0); // acceptance is not execution
        assert!(owner.drain(&mut tree, true));
        assert_eq!(count.get(), 1);
        tree.set_button_label(source, "Updated action");
        owner.publish(&tree, Some(source), true);
        assert_eq!(owner.element.as_ref().unwrap().0, object);
        assert_eq!(owner.token().target, token.target);
        unsafe {
            check(object, "Updated action", true, true);
        }
        assert!(owner.signal(token, true));
        assert!(owner.signal(token, false));
        // Reentrant attempts are bounded rejections, never RefCell panics.
        {
            let _busy = owner.state.borrow_mut();
            unsafe {
                assert!(!perform(object));
            }
        }
        // Lost host route, both before publication and after queue acceptance.
        unsafe {
            assert!(perform(object));
        }
        assert!(!owner.drain(&mut tree, false));
        owner.refresh_live(&tree, false);
        unsafe {
            assert!(!perform(object));
        }
        owner.publish(&tree, Some(source), true);
        // Live disabled semantics fence requests even before next publication.
        unsafe {
            assert!(perform(object));
        }
        if let NodeKind::Button(button) = &mut tree.get_mut(source).unwrap().kind {
            button.disabled = true;
        }
        assert!(!owner.drain(&mut tree, true));
        owner.refresh_live(&tree, true);
        unsafe {
            assert!(!perform(object));
        }
        owner.publish(&tree, Some(source), true);
        unsafe {
            check(object, "Updated action", false, false);
        }
        if let NodeKind::Button(button) = &mut tree.get_mut(source).unwrap().kind {
            button.disabled = false;
        }
        owner.publish(&tree, None, true);
        unsafe {
            check(object, "Updated action", true, false);
            assert!(perform(object));
        }
        owner.deactivate();
        assert!(!owner.drain(&mut tree, true));
        assert!(!owner.signal(token, false));
        unsafe {
            assert!(!perform(object));
        }
        owner.state.borrow_mut().active = true;
        owner.publish(&tree, Some(source), true);
        assert_eq!(owner.element.as_ref().unwrap().0, object);
        let current = owner.token();
        unsafe {
            assert!(perform(object));
        }
        tree.remove_node(source).unwrap();
        assert!(!owner.drain(&mut tree, true));
        owner.refresh_live(&tree, true);
        unsafe {
            assert!(!perform(object));
        }
        assert!(!owner.signal(current, false));
        owner.publish(&tree, Some(source), true);
        assert!(!owner.signal(current, false));
        unsafe {
            tombstone(object);
            let array: Id = send0(owner.host.view.0, c"accessibilityChildren");
            assert_eq!(send0::<usize>(array, c"count"), 0);
        }
        // Arena slot reuse and restored native objects cannot revive old tokens.
        let replacement = button(&mut tree, count.clone());
        assert_ne!(replacement, source);
        assert_eq!(replacement.index(), source.index());
        assert_ne!(replacement.generation(), source.generation());
        owner.publish(&tree, Some(replacement), true);
        assert_ne!(owner.token().target, token.target);
        assert_ne!(owner.element.as_ref().unwrap().0, object); // old object still retained
        assert!(!owner.signal(token, false));
        assert!(!owner.signal(
            Token {
                session: session + 1,
                ..owner.token()
            },
            false
        ));
        unsafe {
            assert!(!perform(object));
        }
        let survivor = owner.element.as_ref().unwrap().retained(&main);
        let closing = owner.token();
        unsafe {
            assert!(perform(survivor.0));
        }
        owner.close();
        assert!(!owner.signal(closing, false));
        assert!(!owner.drain(&mut tree, true));
        assert_eq!(owner.signals, 2);
        let weak = Rc::downgrade(&owner.state);
        drop(owner); // view/window destroyed while native elements remain retained
        assert!(weak.upgrade().is_none());
        unsafe {
            tombstone(object);
            tombstone(survivor.0);
        }
        assert_eq!(count.get(), 1);
        ENTRY.with(|entry| assert!(entry.borrow().is_none()));
        // A new attachment starts native IDs again at 1. Session identity must
        // still reject old signals and direct callbacks on both retained nodes.
        let mut reopened = Attachment::new(&main, session + 100, &tree);
        reopened.publish(&tree, Some(replacement), true);
        assert_eq!(reopened.token().target, token.target);
        assert!(!reopened.signal(token, false));
        assert!(!reopened.signal(
            Token {
                target: NativeNodeId::from_raw(u64::MAX),
                ..reopened.token()
            },
            false
        ));
        unsafe {
            assert!(!perform(object));
            assert!(!perform(survivor.0));
        }
        drop(reopened);
        drop(survivor);
        drop(retained);
        drop(_pool); // release autoreleased child arrays as well
        assert_eq!(DEALLOCATIONS.load(Ordering::Relaxed), session as usize * 3);
        println!("AppKit node session {session}: attachment, identity, queries, queue, fences and teardown passed; {} native deallocations", session * 3);
    }
    println!(
        "macos_appkit_node: actual AppKit proof passed on {}; no hardware AT acceptance claimed",
        std::env::consts::ARCH
    );
}
