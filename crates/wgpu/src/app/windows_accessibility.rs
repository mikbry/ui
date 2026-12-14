//! Owner-thread half of the opt-in UIA attachment. Keep this independent of
//! the HWND so the real walk, presentation gate and ingress can run headless.

use super::{WalkSnapshot, WgpuApp};
use mikui_a11y::compute_accessibility_tree;
use mikui_a11y::native::{
    HostActions, NativeAction, NativeNodeId, NativeProjection, NativeSnapshot,
};
use mikui_runtime::{ActionId, AppTree, LocalAction, NodeId, NodeKind, RuntimeCtx};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, Mutex, Weak};

#[cfg(all(target_os = "windows", feature = "windows-accessibility"))]
mod mapping;
#[cfg(all(target_os = "windows", feature = "windows-accessibility"))]
mod uia;
#[cfg(all(target_os = "windows", feature = "windows-accessibility"))]
pub use uia::WindowsAccessibility;
#[cfg(test)]
mod tests;

type Request = (NativeNodeId, NativeAction);

// A separate mailbox per HWND attachment. No callback can obtain a handle to
// a later session, even if Windows reuses the HWND. As on AppKit, admit one
// request per publication and fence it before any owner mutation.
#[derive(Default)]
struct Inbox {
    live: bool,
    pending: Option<Request>,
}

impl Inbox {
    fn enqueue(&mut self, request: Request) -> bool {
        if !self.live || self.pending.is_some() || request.0 == NativeNodeId::WINDOW {
            return false;
        }
        self.pending = Some(request);
        true
    }

    fn invalidate(&mut self) -> Option<Request> {
        self.live = false;
        self.pending.take()
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Surface {
    width: u32,
    height: u32,
    dpi_scale: f32,
}

impl Surface {
    // Match the actual viewport used to encode the frame, including UI zoom.
    // AccessKit adds ClientToScreen(hwnd, {0, 0}) at query time.
    fn bounds(self, walk: &WalkSnapshot, source: Option<NodeId>) -> [f64; 4] {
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

struct Published {
    surface: Surface,
    identity: Weak<()>,
    revision: Option<u64>,
    epoch: u64,
    walk: WalkSnapshot,
    projection: NativeProjection,
    presses: HashMap<NodeId, ActionId>,
}

enum Dispatch {
    Focus(NodeId),
    Invoke(LocalAction),
}

fn button_actions(app: &WgpuApp, tree: &AppTree) -> HashMap<NodeId, ActionId> {
    app.hit_test_entries()
        .iter()
        .filter_map(|hit| {
            let NodeKind::Button(button) = &tree.get(hit.node)?.kind else {
                return None;
            };
            let action = button.on_press?;
            (!hit.disabled && hit.action == Some(action) && tree.actions().get(action).is_some())
                .then_some((hit.node, action))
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

    fn resolve(&self, app: &WgpuApp, surface: Surface, (id, action): Request) -> Option<Dispatch> {
        let core = app.core()?.try_borrow().ok()?;
        let tree = core.tree();
        if self.surface != surface || !self.current(tree) {
            return None;
        }
        let live = compute_accessibility_tree(tree, &self.walk.layout);
        let buttons = button_actions(app, tree);
        let target = self.projection.resolve_request(id, action, &live, |node| {
            let focus = app.focus_order().contains(&node.id) && buttons.contains_key(&node.id);
            HostActions {
                focus,
                press: focus && buttons.get(&node.id) == self.presses.get(&node.id),
            }
        })?;
        match action {
            NativeAction::Focus => Some(Dispatch::Focus(target)),
            NativeAction::Press => tree
                .actions()
                .get(buttons[&target])
                .cloned()
                .map(Dispatch::Invoke),
        }
    }
}

struct Owner {
    app: Rc<RefCell<WgpuApp>>,
    inbox: Arc<Mutex<Inbox>>,
    identity: Weak<()>,
    published: Option<Published>,
}

impl Owner {
    fn new(app: WgpuApp) -> Option<Self> {
        let identity = app.core()?.borrow().tree().identity();
        Some(Self {
            app: Rc::new(RefCell::new(app)),
            inbox: Arc::default(),
            identity,
            published: None,
        })
    }

    fn dispatch(app: &RefCell<WgpuApp>, dispatch: Dispatch) {
        match dispatch {
            Dispatch::Focus(id) => {
                let mut app = app.borrow_mut();
                app.blur_focused_text_field();
                if app.focused_node != Some(id) {
                    app.set_focused_node(Some(id));
                    app.invalidate_focus_paint();
                }
                app.scroll_into_view(id);
            }
            Dispatch::Invoke(handler) => {
                let Ok(mut handler) = handler.try_borrow_mut() else {
                    return;
                };
                let mut ctx = RuntimeCtx::default();
                // No app, tree, provider or inbox borrow across user code.
                handler(&mut ctx);
                drop(handler);
                app.borrow_mut().finish_local_action(ctx);
            }
        }
    }

    fn turn<T>(
        &mut self,
        surface: Surface,
        focus_window: impl FnOnce(),
        change: impl FnOnce(&mut WgpuApp),
        present: impl FnOnce(&WgpuApp) -> bool,
        map: impl FnOnce(&NativeSnapshot, &WalkSnapshot, &Weak<()>) -> T,
    ) -> Option<T> {
        let pending = self.inbox.lock().unwrap().invalidate();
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
                    app.walk_cache = crate::walker::WalkCache::new();
                    app.focused_node = None;
                    app.cancel_pending_activation_key();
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
        let mut access = compute_accessibility_tree(tree, &walk.layout);
        access.retain(|node| {
            walk.frames.get(node.id).is_ok()
                && tree.get(node.id).is_some_and(|node| {
                    matches!(
                        node.kind,
                        NodeKind::View(_)
                            | NodeKind::Card(_)
                            | NodeKind::ScrollArea(_)
                            | NodeKind::Text(_)
                            | NodeKind::Button(_)
                    )
                })
        });
        let presses = button_actions(&app, tree);
        let order: HashSet<_> = app.focus_order().into_iter().collect();
        let routed = |id: &NodeId| order.contains(id) && presses.contains_key(id);
        let snapshot = projection
            .update(&access, "", walk.focused_node.filter(routed), |node| {
                let focus = routed(&node.id);
                HostActions {
                    focus,
                    press: focus,
                }
            })
            .ok()?;
        let update = map(snapshot, &walk, &self.identity);
        let candidate = Published {
            surface,
            identity: tree.identity(),
            revision: tree.subtree_revision(tree.root()),
            epoch: tree.epoch(),
            walk,
            projection,
            presses,
        };
        drop(core);
        if !present(&app) || !candidate.current(app.core()?.borrow().tree()) {
            return None;
        }
        self.published = Some(candidate);
        Some(update)
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        self.inbox.lock().unwrap().invalidate();
    }
}
