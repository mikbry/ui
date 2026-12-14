use super::{
    mapping::{empty, update},
    Inbox, NativeAction, NativeNodeId, Owner, Surface, WgpuApp,
};
use accesskit::{Action, ActionHandler, ActionRequest, ActivationHandler, TreeId, TreeUpdate};
use accesskit_windows::{SubclassingAdapter, HWND};
use mikui_runtime::NodeId as SourceId;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex, Weak};
use winit::event::{ElementState, WindowEvent};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

impl Surface {
    fn read(window: &Window) -> Self {
        let size = window.inner_size();
        Self {
            width: size.width,
            height: size.height,
            dpi_scale: window.scale_factor() as f32,
        }
    }
}

// WM_GETOBJECT runs on the window thread. Never walk or borrow the app from
// the subclass procedure, even on first activation during presentation.
#[derive(Clone)]
struct Activation(Rc<RefCell<TreeUpdate>>);

impl ActivationHandler for Activation {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        Some(self.0.borrow().clone())
    }
}

struct Actions {
    inbox: Arc<Mutex<Inbox>>,
    window: Weak<Window>,
}

impl ActionHandler for Actions {
    fn do_action(&mut self, request: ActionRequest) {
        if request.target_tree != TreeId::ROOT || request.data.is_some() {
            return;
        }
        let action = match request.action {
            Action::Focus => NativeAction::Focus,
            Action::Click => NativeAction::Press,
            _ => return,
        };
        let id = NativeNodeId::from_raw(request.target_node.0);
        let accepted = self.inbox.lock().unwrap().enqueue((id, action));
        if accepted {
            if let Some(window) = self.window.upgrade() {
                window.request_redraw();
            }
        }
    }
}

/// Opt-in UI Automation attachment for a retained, host-rendered WGPU app.
///
/// Attach once on the winit event thread before showing the window. Forward
/// resize, scale, focus and keyboard events to [Self::window_event]. Call
/// [Self::redraw] for each redraw request, including ones from UIA. Drop the
/// owner on close before releasing the HWND. This owner is not Send.
pub struct WindowsAccessibility {
    // Drop order matters. Fence the inbox, uninstall the subclass, then allow
    // destruction of the window. The adapter holds only a weak window handle.
    owner: Owner,
    adapter: SubclassingAdapter,
    activation: Activation,
    window: Arc<Window>,
    live: Option<(Weak<()>, SourceId)>,
}

impl WindowsAccessibility {
    /// Takes a newly created hidden window and a declarative app. Returns
    /// None for a visible window, wrong thread or scene-only app.
    pub fn attach(window: Window, app: WgpuApp) -> Option<Self> {
        let RawWindowHandle::Win32(handle) = window.window_handle().ok()?.as_raw() else {
            return None;
        };
        if window.is_visible() != Some(false) || app.state.is_some() {
            return None;
        }
        let owner = Owner::new(app)?;
        let window = Arc::new(window);
        let activation = Activation(Rc::new(RefCell::new(empty())));
        let actions = Actions {
            inbox: owner.inbox.clone(),
            window: Arc::downgrade(&window),
        };
        // Installs WM_GETOBJECT, native focus and WM_NCDESTROY handling.
        let adapter =
            SubclassingAdapter::new(HWND(handle.hwnd.get() as _), activation.clone(), actions);
        Some(Self {
            owner,
            adapter,
            activation,
            window,
            live: None,
        })
    }

    /// The same window must back the renderer's presentation surface.
    pub fn window(&self) -> &Arc<Window> {
        &self.window
    }

    /// Optionally announce changes to a retained status Text in this tree.
    pub fn with_live_region(mut self, text: SourceId) -> Self {
        self.live = Some((self.owner.identity.clone(), text));
        self
    }

    fn publish(&mut self, update: Option<TreeUpdate>) {
        let live = update.is_some();
        let tree = update.unwrap_or_else(empty);
        *self.activation.0.borrow_mut() = tree.clone();
        let events = self.adapter.update_if_active(|| tree);
        self.owner.inbox.lock().unwrap().live = live;
        if let Some(events) = events {
            events.raise();
        }
    }

    /// Fence pending work and clear exposed children before external mutation.
    /// The next successful redraw restores the tree.
    pub fn invalidate(&mut self) {
        self.owner.inbox.lock().unwrap().invalidate();
        self.publish(None);
        self.window.request_redraw();
    }

    /// Apply a host change before the next presentation. Queries still see
    /// the last presented frame, but its actions are fenced. For mutations
    /// through a shared core alias call [Self::invalidate] first.
    pub fn change(&mut self, change: impl FnOnce(&mut WgpuApp)) {
        // Publishing an empty root on every keystroke would cause UIA to
        // announce even unchanged live regions when their nodes reappear.
        self.owner.inbox.lock().unwrap().invalidate();
        change(&mut self.owner.app.borrow_mut());
        self.window.request_redraw();
    }

    /// Reconcile application state after native dispatch and before the walk.
    /// Return true from the presentation callback only after presenting this exact frame.
    /// A failed walk, skipped presentation or concurrent resize fences actions
    /// and preserves the last successful projection for the next attempt.
    pub fn redraw(
        &mut self,
        reconcile: impl FnOnce(&mut WgpuApp),
        present: impl FnOnce(&WgpuApp) -> bool,
    ) -> bool {
        let surface = Surface::read(&self.window);
        let live = &self.live;
        let result = self.owner.turn(
            surface,
            || self.window.focus_window(),
            reconcile,
            |app| present(app) && Surface::read(&self.window) == surface,
            |snapshot, walk, tree| {
                let text = live
                    .as_ref()
                    .filter(|(identity, _)| identity.ptr_eq(tree))
                    .map(|(_, id)| *id);
                update(snapshot, walk, surface, text)
            },
        );
        let published = result.is_some();
        self.publish(result);
        published
    }

    /// Route host geometry and retained button keyboard input. The subclass
    /// independently tracks whether the HWND has system keyboard focus.
    pub fn window_event(&mut self, event: &WindowEvent) {
        match event {
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => self.invalidate(),
            WindowEvent::Focused(false) => self.change(|app| {
                app.cancel_pending_activation_key();
            }),
            WindowEvent::ModifiersChanged(modifiers) => {
                self.owner.app.borrow_mut().shift_held = modifiers.state().shift_key();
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
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use accesskit::{ActionData, NodeId};

    #[test]
    fn native_ingress_accepts_only_payload_free_focus_and_click_while_live() {
        let inbox = Arc::new(Mutex::new(Inbox::default()));
        let mut actions = Actions {
            inbox: inbox.clone(),
            window: Weak::new(),
        };
        let request = |action| ActionRequest {
            action,
            target_tree: TreeId::ROOT,
            target_node: NodeId(42),
            data: None,
        };
        actions.do_action(request(Action::Click));
        assert!(inbox.lock().unwrap().pending.is_none());
        inbox.lock().unwrap().live = true;
        actions.do_action(request(Action::ScrollIntoView));
        actions.do_action(ActionRequest {
            data: Some(ActionData::NumericValue(1.0)),
            ..request(Action::Click)
        });
        actions.do_action(ActionRequest {
            target_node: NodeId(0),
            ..request(Action::Focus)
        });
        assert!(inbox.lock().unwrap().pending.is_none());
        for (action, expected) in [
            (Action::Focus, NativeAction::Focus),
            (Action::Click, NativeAction::Press),
        ] {
            inbox.lock().unwrap().live = true;
            actions.do_action(request(action));
            assert_eq!(
                inbox.lock().unwrap().invalidate(),
                Some((NativeNodeId::from_raw(42), expected))
            );
        }
    }
}
