//! Single-window AT-SPI attachment. Only the winit owner thread iterates
//! the private GLib context. GIO workers never see Rust or window pointers.

mod bridge;
#[cfg(test)]
mod tests;

use super::retained_accessibility::{Admissions, Owner, Providers, Surface};
use super::{WalkSnapshot, WgpuApp};
use mikui_a11y::native::{NativeAction, NativeSnapshot};
use mikui_runtime::{AccessRole, NodeId};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};
#[cfg(winit_shell)]
use winit::event::WindowEvent;
#[cfg(winit_shell)]
use winit::event_loop::{ActiveEventLoop, ControlFlow};
#[cfg(winit_shell)]
use winit::window::Window;

/// A retained WGPU window registered on the Linux accessibility bus.
///
/// Attach on the event thread, render to [Self::window], forward window
/// events and call [Self::poll] from `about_to_wait`. Drop before releasing
/// the window. Only successfully presented frames expose children.
pub struct LinuxAccessibility {
    owner: Owner,
    bus: bridge::Bus,
    window: Arc<Window>,
    generation: Option<Arc<Admissions>>,
    live: Option<(Weak<()>, NodeId)>,
}

struct Node {
    id: u64,
    parent: u64,
    name: String,
    description: String,
    role: Role,
    bounds: [i32; 4],
    disabled: bool,
    focusable: bool,
    press: bool,
    focused: bool,
    live: bool,
    /// Window activation, distinct from keyboard focus inside the window.
    active: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(u32)]
enum Role {
    Frame,
    Panel,
    Label,
    Button,
    ProgressBar,
}

fn nodes(
    snapshot: &NativeSnapshot,
    walk: &WalkSnapshot,
    providers: &Providers,
    surface: Surface,
    title: &str,
    active: bool,
    live: Option<NodeId>,
) -> Vec<Node> {
    snapshot
        .iter()
        .map(|node| {
            let role = match node.role {
                AccessRole::Window => Role::Frame,
                AccessRole::StaticText | AccessRole::Image | AccessRole::Heading(_) => Role::Label,
                // Fallbacks until these have their own AT-SPI roles here. The
                // other overlay elements are panels with their names.
                AccessRole::MenuItem
                | AccessRole::MenuItemCheckbox(_)
                | AccessRole::MenuItemRadio(_)
                | AccessRole::ListBoxOption(_)
                | AccessRole::Tooltip => Role::Label,
                AccessRole::Button
                | AccessRole::Link
                | AccessRole::ComboBox
                | AccessRole::ToggleButton(_)
                | AccessRole::Radio(_)
                | AccessRole::Checkbox(_) => Role::Button,
                AccessRole::ProgressBar => Role::ProgressBar,
                _ => Role::Panel,
            };
            let [left, top, right, bottom] = surface.node_bounds(walk, node);
            let x = left.floor() as i32;
            let y = top.floor() as i32;
            Node {
                id: providers.ids[&node.id],
                parent: node.parent.map_or(0, |id| providers.ids[&id]),
                name: if node.source.is_none() {
                    title.to_owned()
                } else {
                    node.name.clone().unwrap_or_default()
                },
                description: node.description.clone().unwrap_or_default(),
                role,
                bounds: [
                    x,
                    y,
                    (right.ceil() as i32).saturating_sub(x),
                    (bottom.ceil() as i32).saturating_sub(y),
                ],
                disabled: node.disabled,
                focusable: node.actions.contains(&NativeAction::Focus),
                press: node.actions.contains(&NativeAction::Press),
                focused: active && node.id == snapshot.focus,
                live: role == Role::Label
                    && node.source == live
                    && snapshot.part(node.id).is_none(),
                active: active && role == Role::Frame,
            }
        })
        .collect()
}

impl LinuxAccessibility {
    /// Returns None for a scene-only or already-running app, or if GIO
    /// cannot connect and register with the accessibility registry.
    pub fn attach(window: Window, app: WgpuApp) -> Option<Self> {
        if app.state.is_some() {
            return None;
        }
        let owner = Owner::new(app)?;
        let bus = bridge::Bus::connect(&window.title())?;
        Some(Self {
            owner,
            bus,
            window: Arc::new(window),
            generation: None,
            live: None,
        })
    }

    /// The same window must back the renderer's presentation surface.
    pub fn window(&self) -> &Arc<Window> {
        &self.window
    }

    /// Announce changes to one retained status Text in this tree.
    pub fn with_live_region(mut self, text: NodeId) -> Self {
        self.live = Some((self.owner.identity.clone(), text));
        self
    }

    #[cfg(winit_shell)]
    /// Run up to 32 nonblocking GLib iterations, admitting at most one action.
    /// Each iteration may dispatch multiple ready sources at the highest
    /// priority. Keep any earlier host deadline.
    pub fn poll(&mut self, events: &ActiveEventLoop) {
        let accept =
            self.generation.is_some() && self.owner.inbox.lock().unwrap().pending.is_none();
        if let (Some((id, action)), Some(generation)) = (self.bus.poll(accept), &self.generation) {
            if self
                .owner
                .inbox
                .lock()
                .unwrap()
                .enqueue(generation, id, action)
            {
                self.window.request_redraw();
            }
        }
        let now = Instant::now();
        let deadline = now + Duration::from_millis(16);
        match events.control_flow() {
            ControlFlow::Poll => {}
            ControlFlow::WaitUntil(earlier) if now < earlier && earlier <= deadline => {}
            _ => events.set_control_flow(ControlFlow::WaitUntil(deadline)),
        }
    }

    /// Clear the exported frame before mutating through a shared core alias.
    pub fn invalidate(&mut self) {
        self.owner.inbox.lock().unwrap().invalidate();
        self.generation = None;
        self.bus.publish(&[]);
        self.window.request_redraw();
    }

    /// Fence ingress until the changed state is presented.
    pub fn change(&mut self, change: impl FnOnce(&mut WgpuApp)) {
        self.generation = None;
        self.owner.change(change);
        self.window.request_redraw();
    }

    #[cfg(winit_shell)]
    /// Route resize, focus, modifier and retained button keyboard input.
    pub fn window_event(&mut self, event: &WindowEvent) {
        match event {
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => self.invalidate(),
            _ if self.owner.keyboard(event) || matches!(event, WindowEvent::Focused(true)) => {
                self.generation = None;
                self.window.request_redraw();
            }
            _ => {}
        }
    }

    /// Dispatch one validated action, reconcile and walk once. Return true
    /// from `present` only after presenting this exact frame on this window.
    pub fn redraw(
        &mut self,
        reconcile: impl FnOnce(&mut WgpuApp),
        present: impl FnOnce(&WgpuApp) -> bool,
    ) -> bool {
        self.generation = None;
        let surface = Surface::read(&self.window);
        let result = self.owner.turn(
            surface,
            || self.window.focus_window(),
            reconcile,
            |app| present(app) && Surface::read(&self.window) == surface,
            |snapshot, walk, tree, providers| {
                let live = self
                    .live
                    .as_ref()
                    .filter(|(id, _)| id.ptr_eq(tree))
                    .map(|(_, text)| *text);
                nodes(
                    snapshot,
                    walk,
                    providers,
                    surface,
                    &self.window.title(),
                    self.window.has_focus(),
                    live,
                )
            },
        );
        let Some(frame) = result else {
            self.bus.publish(&[]);
            return false;
        };
        let providers = &self.owner.published.as_ref().unwrap().providers;
        self.bus.publish(&frame);
        self.owner.inbox.lock().unwrap().publish(providers);
        self.generation = Some(providers.admissions.clone());
        true
    }
}
