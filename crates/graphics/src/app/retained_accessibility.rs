//! Shared retained owner for UIA and AT-SPI. The real walk, presentation
//! gate and action validation can run without a window or native bus.

use super::{overlay_accessibility, WalkSnapshot, WgpuApp};
use mikui_a11y::native::{
    HostActions, NativeAction, NativeNodeId, NativeProjection, NativeSnapshot,
};
use mikui_a11y::AccessTarget;
use mikui_runtime::{ActionId, AppTree, LocalAction, NodeId, NodeKind, RuntimeCtx};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, Mutex, Weak};

#[cfg(test)]
pub(super) mod tests;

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
}

impl Providers {
    fn stage(
        snapshot: &NativeSnapshot,
        buttons: &Buttons,
        previous: Option<&Published>,
    ) -> Option<Self> {
        let mut last = previous.map_or(0, |p| p.providers.last);
        let mut ids = HashMap::from([(NativeNodeId::WINDOW, 0)]);
        let mut admissions = Admissions::new();
        for node in snapshot.iter() {
            let Some(source) = node.source else { continue };
            let retained = previous.and_then(|p| {
                let id = *p.providers.ids.get(&node.id)?;
                let actions = p.providers.admissions.get(&id);
                let unchanged = match actions {
                    Some((_, old)) => {
                        *old == node.actions && p.buttons.get(&source) == buttons.get(&source)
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
        })
    }
}

// One slot per attachment. A terminal close cannot be undone by a redraw
// that was already presenting when the window was destroyed.
#[derive(Default)]
pub(super) struct Inbox {
    closed: bool,
    admissions: Option<Arc<Admissions>>,
    pub(super) pending: Option<Request>,
}

impl Inbox {
    pub(super) fn publish(&mut self, providers: &Providers) {
        if !self.closed {
            self.admissions = Some(providers.admissions.clone());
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
        true
    }

    pub(super) fn invalidate(&mut self) -> Option<Request> {
        self.admissions = None;
        self.pending.take()
    }

    pub(super) fn close(&mut self) {
        self.closed = true;
        self.invalidate();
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
    pub(super) fn bounds(self, walk: &WalkSnapshot, source: Option<NodeId>) -> [f64; 4] {
        let w = f64::from(self.width);
        let h = f64::from(self.height);
        let Some(id) = source else {
            return [0., 0., w, h];
        };
        let frame = walk.frames.get(id).expect("only visible nodes projected");
        let viewport = walk.frames.viewport();
        let sx = w / f64::from(viewport.width);
        let sy = h / f64::from(viewport.height);
        [
            f64::from(frame.origin.x) * sx,
            f64::from(frame.origin.y) * sy,
            f64::from(frame.width_end()) * sx,
            f64::from(frame.height_end()) * sy,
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
    buttons: Buttons,
    pub(super) providers: Providers,
}

enum Dispatch {
    Focus(NodeId),
    Invoke(NodeId, LocalAction),
}

// A registry can be replaced without touching the tree or even changing
// ActionId. Compare the actual allocation without keeping user code alive.
type WeakAction = std::rc::Weak<RefCell<dyn FnMut(&mut RuntimeCtx)>>;

struct ButtonRoute {
    action: ActionId,
    handler: WeakAction,
}

impl PartialEq for ButtonRoute {
    fn eq(&self, other: &Self) -> bool {
        self.action == other.action && self.handler.ptr_eq(&other.handler)
    }
}

type Buttons = HashMap<NodeId, ButtonRoute>;

fn button_actions(app: &WgpuApp, tree: &AppTree) -> Buttons {
    let order: HashSet<_> = app.focus_order().into_iter().collect();
    app.hit_test_entries()
        .iter()
        .filter_map(|hit| {
            let NodeKind::Button(button) = &tree.get(hit.node)?.kind else {
                return None;
            };
            let action = button.on_press?;
            let handler = Rc::downgrade(tree.actions().get(action)?);
            (!hit.disabled && hit.action == Some(action) && order.contains(&hit.node))
                .then_some((hit.node, ButtonRoute { action, handler }))
        })
        .collect()
}

impl Published {
    fn current(&self, tree: &AppTree) -> bool {
        self.identity.ptr_eq(&tree.identity())
            && !tree.is_dirty()
            && self.epoch == tree.epoch()
            && self.revision == tree.subtree_revision(tree.root())
    }

    fn resolve_route(
        &self,
        live: &mikui_a11y::AccessTree,
        buttons: &Buttons,
        (id, action): Request,
    ) -> Option<NodeId> {
        self.projection.resolve_request(id, action, live, |node| {
            let routed = buttons
                .get(&node.id)
                .is_some_and(|route| Some(route) == self.buttons.get(&node.id));
            HostActions {
                focus: routed,
                press: routed,
            }
        })
    }

    fn ready(&self, app: &WgpuApp, tree: &AppTree) -> bool {
        if !self.current(tree) {
            return false;
        }
        // Presentation can withdraw a local handler through a core alias
        // without changing dirty state, epoch or subtree revision.
        let live = overlay_accessibility::tree(app, tree, &self.walk);
        let buttons = button_actions(app, tree);
        self.providers.admissions.values().all(|(id, actions)| {
            actions.iter().all(|action| {
                self.resolve_route(&live, &buttons, (*id, *action))
                    .is_some()
            })
        })
    }

    fn resolve(&self, app: &WgpuApp, surface: Surface, request: Request) -> Option<Dispatch> {
        let core = app.core()?.try_borrow().ok()?;
        let tree = core.tree();
        if self.surface != surface || !self.current(tree) {
            return None;
        }
        let live = overlay_accessibility::tree(app, tree, &self.walk);
        let buttons = button_actions(app, tree);
        let target = self.resolve_route(&live, &buttons, request)?;
        match request.1 {
            NativeAction::Focus => Some(Dispatch::Focus(target)),
            NativeAction::Press => buttons[&target]
                .handler
                .upgrade()
                .map(|handler| Dispatch::Invoke(target, handler)),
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
        all(target_os = "windows", feature = "windows-accessibility"),
        all(target_os = "linux", feature = "linux-accessibility")
    ))]
    pub(super) fn change(&self, change: impl FnOnce(&mut WgpuApp)) {
        self.inbox.lock().unwrap().invalidate();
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

    fn dispatch(app: &RefCell<WgpuApp>, dispatch: Dispatch) {
        match dispatch {
            Dispatch::Focus(id) => {
                let mut app = app.borrow_mut();
                app.bind_interaction();
                app.blur_focused_text_field();
                if app.interaction.focused_node != Some(id) {
                    app.set_focused_node(Some(id));
                    app.invalidate_focus_paint();
                }
                app.scroll_into_view(id);
            }
            Dispatch::Invoke(id, handler) => {
                let Ok(mut handler) = handler.try_borrow_mut() else {
                    return;
                };
                let mut ctx = RuntimeCtx::default();
                let tree = app.borrow_mut().begin_native_press(id);
                // No app, tree, provider or inbox borrow across user code.
                handler(&mut ctx);
                drop(handler);
                let mut app = app.borrow_mut();
                app.finish_local_action(ctx);
                app.finish_native_press(id, tree);
            }
        }
    }

    pub(super) fn turn<T>(
        &mut self,
        surface: Surface,
        focus_window: impl FnOnce(),
        change: impl FnOnce(&mut WgpuApp),
        present: impl FnOnce(&WgpuApp) -> bool,
        map: impl FnOnce(&NativeSnapshot, &WalkSnapshot, &Weak<()>, &Providers) -> T,
    ) -> Option<T> {
        let pending = {
            let mut inbox = self.inbox.lock().unwrap();
            if inbox.closed {
                return None;
            }
            inbox.invalidate()
        };
        if surface.width == 0 || surface.height == 0 {
            return None;
        }
        let dispatch = pending.and_then(|request| {
            self.published
                .as_ref()?
                .resolve(&self.app.borrow(), surface, request)
        });
        let (_, walk) = WgpuApp::update_owner_frame(
            &self.app,
            || {},
            || {
                if let Some(dispatch) = dispatch {
                    let focus = matches!(dispatch, Dispatch::Focus(_));
                    Self::dispatch(&self.app, dispatch);
                    if focus {
                        focus_window();
                    }
                }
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
        let mut access = overlay_accessibility::tree(&app, tree, &walk);
        // These hosts move no menubar's Tab stop, so only that stop takes focus.
        let order = app.focus_order();
        let skipped: Vec<_> = access
            .targets()
            .map(|(target, _)| target)
            .filter(|&target| {
                overlay_accessibility::is_bar_trigger(&access, target)
                    && !order.contains(&target.owner())
            })
            .collect();
        for target in skipped {
            access.amend(target, |node| node.focusable = false);
        }
        // These hosts do not map painted parts yet.
        access.retain_targets(|target, node| {
            matches!(target, AccessTarget::Node(_)) && walk.frames.get(node.id).is_ok() && tree.get(node.id).is_some_and(|node| {
                matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == "progress")
                    || matches!(
                        node.kind,
                        NodeKind::View(_)
                            | NodeKind::Card(_)
                            | NodeKind::ScrollArea(_)
                            | NodeKind::Text(_)
                            | NodeKind::Image(_)
                            // A named icon only: `mikui-a11y` already omitted
                            // every decorative one from `access`.
                            | NodeKind::Icon(_)
                            | NodeKind::Button(_)
                    )
            })
        });
        let buttons = button_actions(&app, tree);
        let routed = |id: &NodeId| buttons.contains_key(id);
        let snapshot = projection
            .update(&access, "", walk.focused_node.filter(routed), |node| {
                let focus = routed(&node.id);
                HostActions {
                    focus,
                    press: focus,
                }
            })
            .ok()?;
        let providers = Providers::stage(snapshot, &buttons, self.published.as_ref())?;
        let update = map(snapshot, &walk, &self.identity, &providers);
        let candidate = Published {
            surface,
            identity: tree.identity(),
            revision: tree.subtree_revision(tree.root()),
            epoch: tree.epoch(),
            walk,
            projection,
            buttons,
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
