//! Single-window AT-SPI attachment. Only the winit owner thread iterates
//! the private GLib context. GIO workers never see Rust or window pointers.

mod bridge;

use super::atspi_mapping::{admit, nodes, Told};
use super::retained_accessibility::{elements, Admissions, Owner, Surface};
use super::WgpuApp;
#[cfg(winit_shell)]
use crate::platform::WindowEvent;
use mikui_runtime::NodeId;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};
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
    /// The last published frame, which writes name. A change or an event
    /// leaves it: each write is checked again when it runs.
    published: Option<Arc<Admissions>>,
    live: Option<(Weak<()>, NodeId)>,
    told: Told,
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
            published: None,
            live: None,
            told: Told::default(),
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
    /// Run up to 32 nonblocking GLib iterations, admitting at most one action
    /// and the writes of text fields, in the order they came in. Each
    /// iteration may dispatch multiple ready sources at the highest priority.
    /// Keep any earlier host deadline.
    pub fn poll(&mut self, events: &ActiveEventLoop) {
        let accept =
            self.generation.is_some() && self.owner.inbox.lock().unwrap().pending.is_none();
        let inbox = &self.owner.inbox;
        let acting = self.generation.as_ref();
        let writing = self.published.as_ref();
        let mut queued = false;
        self.bus.poll(accept, |id, asked| {
            let admitted = admit(&mut inbox.lock().unwrap(), acting, writing, id, asked);
            queued |= admitted;
            admitted
        });
        if queued {
            self.window.request_redraw();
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
                let frame = nodes(
                    snapshot,
                    walk,
                    providers,
                    surface,
                    &self.window.title(),
                    self.window.has_focus(),
                    live,
                );
                (frame, elements::shown(snapshot, &providers.details))
            },
        );
        let Some((mut frame, shown)) = result else {
            self.bus.publish(&[]);
            return false;
        };
        // Only a presented frame is one the clients are told of.
        self.told.apply(&mut frame, shown);
        let providers = &self.owner.published.as_ref().unwrap().providers;
        self.bus.publish(&frame);
        self.owner.inbox.lock().unwrap().publish(providers);
        self.generation = Some(providers.admissions.clone());
        self.published = self.generation.clone();
        true
    }
}
