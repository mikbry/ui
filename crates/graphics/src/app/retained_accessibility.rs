//! Shared retained owner for UIA and AT-SPI. The real walk, presentation
//! gate and action validation can run without a window or native bus.
//!
//! It publishes the shared tree's elements, painted parts included, keyed by
//! [`AccessTarget`], and runs their actions through the routes AppKit uses.

use super::native_routes::{dispatch_action, Dispatch};
use super::{WalkSnapshot, WgpuApp};
use mikui_a11y::native::{
    HostActions, NativeAction, NativeNode, NativeNodeId, NativeProjection, NativeSnapshot,
};
use mikui_a11y::AccessTarget;
use mikui_runtime::AppTree;
#[cfg(test)]
use mikui_runtime::{NodeId, NodeKind};
use publication::{offers, Identity, Offers};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex, Weak};

#[cfg(test)]
mod editor_tests;
#[cfg(any(
    test,
    all(target_os = "windows", feature = "windows-accessibility"),
    all(target_os = "linux", feature = "linux-accessibility")
))]
pub(in crate::app) mod elements;
mod publication;
#[cfg(test)]
mod tabs_tests;
#[cfg(test)]
pub(super) mod tests;
#[cfg_attr(
    not(any(test, all(target_os = "windows", feature = "windows-accessibility"))),
    allow(dead_code)
)] // AT-SPI only asks where its units start.
pub(in crate::app) mod text_ranges;
pub(in crate::app) mod writes;

#[cfg(test)]
impl Published {
    /// The action a press on the node `source` would run.
    fn action_of(&self, source: NodeId) -> mikui_runtime::ActionId {
        self.identities[&AccessTarget::Node(source)].action()
    }
}

type Request = (NativeNodeId, NativeAction);

pub(super) type Admissions = HashMap<u64, (NativeNodeId, Vec<NativeAction>)>;

// Every staged frame gets a fresh admissions allocation, even if a failed
// presentation and retry preserve all numeric IDs. Hold that allocation from
// provider resolution through admission so its address cannot be recycled.
#[derive(Default)]
pub(super) struct Providers {
    pub(super) last: u64,
    pub(super) ids: HashMap<NativeNodeId, u64>,
    pub(super) admissions: Arc<Admissions>,
    /// What the host mappings read of this frame beside its snapshot.
    #[cfg(any(
        test,
        all(target_os = "windows", feature = "windows-accessibility"),
        all(target_os = "linux", feature = "linux-accessibility")
    ))]
    pub(super) details: elements::Details,
    /// The editors a write can name.
    pub(super) editors: Arc<writes::Editors>,
}

impl Providers {
    fn stage(
        snapshot: &NativeSnapshot,
        identities: &Identities,
        previous: Option<&Published>,
    ) -> Option<Self> {
        let mut last = previous.map_or(0, |p| p.providers.last);
        let mut ids = HashMap::from([(NativeNodeId::WINDOW, 0)]);
        let mut admissions = Admissions::new();
        for node in snapshot.iter() {
            let Some(target) = target(snapshot, node.id) else {
                continue;
            };
            let retained = previous.and_then(|p| {
                let id = *p.providers.ids.get(&node.id)?;
                let actions = p.providers.admissions.get(&id);
                let unchanged = match actions {
                    Some((_, old)) => {
                        *old == node.actions && p.identities.get(&target) == identities.get(&target)
                    }
                    None => node.actions.is_empty(),
                };
                unchanged.then_some(id)
            });
            let id = match retained {
                Some(id) => id,
                None => {
                    last = last.checked_add(1)?;
                    last
                }
            };
            ids.insert(node.id, id);
            if !node.actions.is_empty() {
                admissions.insert(id, (node.id, node.actions.clone()));
            }
        }
        Some(Self {
            last,
            ids,
            admissions: Arc::new(admissions),
            #[cfg(any(
                test,
                all(target_os = "windows", feature = "windows-accessibility"),
                all(target_os = "linux", feature = "linux-accessibility")
            ))]
            details: Default::default(),
            editors: Default::default(),
        })
    }
}

/// The element behind a projected node. Parts of one owner share its source,
/// so the source alone does not say which one a node is.
fn target(snapshot: &NativeSnapshot, id: NativeNodeId) -> Option<AccessTarget> {
    snapshot
        .part(id)
        .map(AccessTarget::Part)
        .or_else(|| snapshot.get(id)?.source.map(AccessTarget::Node))
}

type Identities = HashMap<AccessTarget, Identity>;

// One slot per attachment. A terminal close cannot be undone by a redraw
// that was already presenting when the window was destroyed.
#[derive(Default)]
pub(super) struct Inbox {
    closed: bool,
    admissions: Option<Arc<Admissions>>,
    pub(super) pending: Option<Request>,
    writes: writes::Writes,
}

impl Inbox {
    pub(super) fn publish(&mut self, providers: &Providers) {
        if !self.closed {
            self.admissions = Some(providers.admissions.clone());
            let editors = providers.editors.clone();
            self.writes.editors = Some((providers.admissions.clone(), editors));
            self.writes.published();
        }
    }

    pub(super) fn enqueue(
        &mut self,
        generation: &Arc<Admissions>,
        id: u64,
        action: NativeAction,
    ) -> bool {
        let Some(current) = &self.admissions else {
            return false;
        };
        if !Arc::ptr_eq(current, generation) {
            return false;
        }
        let Some((target, actions)) = current.get(&id) else {
            return false;
        };
        if self.pending.is_some() || !actions.contains(&action) {
            return false;
        }
        self.pending = Some((*target, action));
        self.writes.before_action = self.writes.len();
        true
    }

    /// Take back what a client may run now. Writes are still admitted to the
    /// editors of the last frame: each is checked again when it runs.
    pub(super) fn fence(&mut self) -> Option<Request> {
        self.admissions = None;
        self.pending.take()
    }

    /// Fence, and admit no write either: no element is published.
    pub(super) fn invalidate(&mut self) -> Option<Request> {
        self.writes.editors = None;
        self.fence()
    }

    pub(super) fn close(&mut self) {
        self.closed = true;
        self.invalidate();
        self.writes.clear();
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Surface {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) dpi_scale: f32,
}

impl Surface {
    #[cfg(any(
        all(target_os = "windows", feature = "windows-accessibility"),
        all(target_os = "linux", feature = "linux-accessibility")
    ))]
    pub(super) fn read(window: &winit::window::Window) -> Self {
        let size = window.inner_size();
        Self {
            width: size.width,
            height: size.height,
            dpi_scale: window.scale_factor() as f32,
        }
    }

    // Match the actual viewport used to encode the frame, including UI zoom.
    // The platform adapter owns any conversion to screen coordinates.
    #[cfg(test)]
    pub(super) fn bounds(self, walk: &WalkSnapshot, source: Option<NodeId>) -> [f64; 4] {
        let Some(id) = source else {
            return self.window_bounds();
        };
        let frame = walk.frames.get(id).ok();
        self.scale(
            walk,
            frame.map_or([0.; 4], |frame| {
                [
                    frame.origin.x,
                    frame.origin.y,
                    frame.width_end(),
                    frame.height_end(),
                ]
            }),
        )
    }

    fn window_bounds(self) -> [f64; 4] {
        [0., 0., f64::from(self.width), f64::from(self.height)]
    }

    /// Where a projected element is, on the surface.
    #[cfg(any(
        test,
        all(target_os = "windows", feature = "windows-accessibility"),
        all(target_os = "linux", feature = "linux-accessibility")
    ))]
    pub(super) fn node_bounds(self, walk: &WalkSnapshot, node: &NativeNode) -> [f64; 4] {
        if node.source.is_none() {
            return self.window_bounds();
        }
        let edges = node.bounds.map_or([0.; 4], |rect| {
            [
                rect.origin.x,
                rect.origin.y,
                rect.origin.x + rect.size.width,
                rect.origin.y + rect.size.height,
            ]
        });
        self.scale(walk, edges)
    }

    fn scale(self, walk: &WalkSnapshot, [x0, y0, x1, y1]: [f32; 4]) -> [f64; 4] {
        let viewport = walk.frames.viewport();
        let sx = f64::from(self.width) / f64::from(viewport.width);
        let sy = f64::from(self.height) / f64::from(viewport.height);
        [
            f64::from(x0) * sx,
            f64::from(y0) * sy,
            f64::from(x1) * sx,
            f64::from(y1) * sy,
        ]
    }
}

pub(super) struct Published {
    surface: Surface,
    identity: Weak<()>,
    revision: Option<u64>,
    epoch: u64,
    walk: WalkSnapshot,
    projection: NativeProjection,
    identities: Identities,
    pub(super) providers: Providers,
}

impl Published {
    fn current(&self, tree: &AppTree) -> bool {
        self.identity.ptr_eq(&tree.identity())
            && !tree.is_dirty()
            && self.epoch == tree.epoch()
            && self.revision == tree.subtree_revision(tree.root())
    }

    fn resolve_route(&self, live: &Offers, (id, action): Request) -> Option<AccessTarget> {
        self.projection
            .resolve_target_request(id, action, &live.access, |target, _| {
                let offer = live
                    .by_target
                    .get(&target)
                    .filter(|offer| Some(&offer.identity) == self.identities.get(&target));
                HostActions {
                    focus: offer.is_some_and(|offer| offer.focus.is_some()),
                    press: offer.is_some_and(|offer| offer.press.is_some()),
                }
            })
    }

    fn ready(&self, app: &WgpuApp, tree: &AppTree) -> bool {
        if !self.current(tree) {
            return false;
        }
        // Presentation can withdraw a local handler through a core alias
        // without changing dirty state, epoch or subtree revision.
        let live = offers(app, tree, &self.walk);
        self.providers.admissions.values().all(|(id, actions)| {
            actions
                .iter()
                .all(|action| self.resolve_route(&live, (*id, *action)).is_some())
        })
    }

    fn resolve(&self, app: &WgpuApp, surface: Surface, request: Request) -> Option<Dispatch> {
        let core = app.core()?.try_borrow().ok()?;
        let tree = core.tree();
        if self.surface != surface || !self.current(tree) {
            return None;
        }
        self.offered(app, tree, request)
    }

    /// `request`, resolved before this turn's writes changed the tree, asked
    /// again: their handlers can have disabled the element, given it another
    /// action or put a modal above it.
    fn resolve_written(&self, app: &WgpuApp, request: Request) -> Option<Dispatch> {
        let core = app.core()?.try_borrow().ok()?;
        let tree = core.tree();
        if !self.identity.ptr_eq(&tree.identity()) {
            return None;
        }
        self.offered(app, tree, request)
    }

    fn offered(&self, app: &WgpuApp, tree: &AppTree, request: Request) -> Option<Dispatch> {
        let mut live = offers(app, tree, &self.walk);
        let target = self.resolve_route(&live, request)?;
        let offer = live.by_target.remove(&target)?;
        match request.1 {
            NativeAction::Focus => offer.focus,
            NativeAction::Press => offer.press,
        }
    }
}

pub(super) struct Owner {
    app: Rc<RefCell<WgpuApp>>,
    pub(super) inbox: Arc<Mutex<Inbox>>,
    pub(super) identity: Weak<()>,
    pub(super) published: Option<Published>,
}

impl Owner {
    pub(super) fn new(app: WgpuApp) -> Option<Self> {
        let identity = app.core()?.borrow().tree().identity();
        Some(Self {
            app: Rc::new(RefCell::new(app)),
            inbox: Arc::default(),
            identity,
            published: None,
        })
    }

    #[cfg(any(
        test,
        all(target_os = "windows", feature = "windows-accessibility"),
        all(target_os = "linux", feature = "linux-accessibility")
    ))]
    pub(super) fn change(&self, change: impl FnOnce(&mut WgpuApp)) {
        self.inbox.lock().unwrap().fence();
        // A key that `change` types must not overtake an earlier write.
        writes::apply(&self.app, &self.inbox, usize::MAX);
        change(&mut self.app.borrow_mut());
    }

    // Return true when the host needs a new frame.
    #[cfg(any(
        all(target_os = "windows", feature = "windows-accessibility"),
        all(target_os = "linux", feature = "linux-accessibility")
    ))]
    #[cfg(winit_shell)]
    pub(super) fn keyboard(&mut self, event: &winit::event::WindowEvent) -> bool {
        use crate::platform::ElementState;
        use crate::platform::{KeyCode, PhysicalKey};
        #[cfg(winit_shell)]
        use winit::event::WindowEvent;
        match event {
            WindowEvent::Focused(false) => self.change(|app| {
                app.cancel_pending_activation_key();
            }),
            WindowEvent::ModifiersChanged(modifiers) => {
                self.app.borrow_mut().shift_held = modifiers.state().shift_key();
                return false;
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } => {
                let pressed = event.state == ElementState::Pressed;
                match event.physical_key {
                    PhysicalKey::Code(KeyCode::Tab) if pressed => self.change(|app| {
                        app.apply_tab_press(app.shift_held);
                    }),
                    PhysicalKey::Code(KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space) => {
                        self.change(|app| {
                            app.route_activation_key(
                                event.physical_key,
                                pressed,
                                event.repeat,
                                false,
                            );
                        })
                    }
                    _ => return false,
                }
            }
            _ => return false,
        }
        true
    }

    pub(super) fn turn<T>(
        &mut self,
        surface: Surface,
        focus_window: impl FnOnce(),
        change: impl FnOnce(&mut WgpuApp),
        present: impl FnOnce(&WgpuApp) -> bool,
        map: impl FnOnce(&NativeSnapshot, &WalkSnapshot, &Weak<()>, &Providers) -> T,
    ) -> Option<T> {
        let (pending, before_action) = {
            let mut inbox = self.inbox.lock().unwrap();
            if inbox.closed {
                return None;
            }
            let before_action = inbox.writes.before_action;
            (inbox.fence(), before_action)
        };
        if surface.width == 0 || surface.height == 0 {
            // A minimised window still takes writes.
            writes::apply(&self.app, &self.inbox, usize::MAX);
            return None;
        }
        let dispatch = pending.and_then(|request| {
            let published = self.published.as_ref()?;
            let dispatch = published.resolve(&self.app.borrow(), surface, request)?;
            Some((dispatch, request))
        });
        let (_, walk) = WgpuApp::update_owner_frame(
            &self.app,
            || {},
            || {
                // The writes and the action run in the order they came in,
                // and all of them before the host's change.
                let dispatch = dispatch.and_then(|(dispatch, request)| {
                    if before_action == 0 {
                        return Some((dispatch, request));
                    }
                    writes::apply(&self.app, &self.inbox, before_action);
                    let published = self.published.as_ref()?;
                    let dispatch = published.resolve_written(&self.app.borrow(), request)?;
                    Some((dispatch, request))
                });
                // No app, tree, provider or inbox borrow spans the call.
                if let Some((dispatch, (_, action))) = dispatch {
                    dispatch_action(&self.app, Some(dispatch));
                    if action == NativeAction::Focus {
                        focus_window();
                    }
                }
                writes::apply(&self.app, &self.inbox, usize::MAX);
                let mut app = self.app.borrow_mut();
                change(&mut app);
                let Some(core) = app.core() else { return };
                let identity = core.borrow().tree().identity();
                if !self.identity.ptr_eq(&identity) {
                    self.identity = identity;
                    app.bind_interaction();
                }
                if app.last_surface_size
                    != Some((surface.width, surface.height, surface.dpi_scale.into()))
                {
                    app.set_surface_size(surface.width, surface.height, surface.dpi_scale);
                }
            },
        );
        let walk = walk?;
        let app = self.app.borrow();
        let core = app.core()?.borrow();
        let tree = core.tree();
        let mut projection = NativeProjection::default();
        if let Some(previous) = &self.published {
            projection = previous.projection.clone();
            if !previous.identity.ptr_eq(&tree.identity()) {
                projection.retire();
            }
        }
        let offers = offers(&app, tree, &walk);
        #[cfg(any(
            test,
            all(target_os = "windows", feature = "windows-accessibility"),
            all(target_os = "linux", feature = "linux-accessibility")
        ))]
        let order = offers.order;
        let snapshot = projection
            .update_targets(&offers.access, "", offers.focused, |target, _| {
                let offer = offers.by_target.get(&target);
                HostActions {
                    focus: offer.is_some_and(|offer| offer.focus.is_some()),
                    press: offer.is_some_and(|offer| offer.press.is_some()),
                }
            })
            .ok()?;
        // Keep what each action runs, not the handlers.
        let identities = offers
            .by_target
            .into_iter()
            .map(|(target, offer)| (target, offer.identity))
            .collect();
        #[allow(unused_mut)] // Only the host mappings read more of the frame.
        let mut providers = Providers::stage(snapshot, &identities, self.published.as_ref())?;
        #[cfg(any(
            test,
            all(target_os = "windows", feature = "windows-accessibility"),
            all(target_os = "linux", feature = "linux-accessibility")
        ))]
        {
            providers.details = elements::Details::of(&app, tree, snapshot, &order);
            let editors = writes::Editors::of(tree.identity(), snapshot, &providers);
            providers.editors = Arc::new(editors);
        }
        let update = map(snapshot, &walk, &self.identity, &providers);
        let candidate = Published {
            surface,
            identity: tree.identity(),
            revision: tree.subtree_revision(tree.root()),
            epoch: tree.epoch(),
            walk,
            projection,
            identities,
            providers,
        };
        drop(core);
        if self.inbox.lock().unwrap().closed
            || !present(&app)
            || self.inbox.lock().unwrap().closed
            || !candidate.ready(&app, app.core()?.try_borrow().ok()?.tree())
        {
            return None;
        }
        self.published = Some(candidate);
        Some(update)
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        self.inbox.lock().unwrap().close();
    }
}
