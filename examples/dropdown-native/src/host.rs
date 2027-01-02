use crate::{Action, Recipe};
use mikui_core::input::Key;
use mikui_graphics::{input_router::router_key_from_winit, Point, Scene, Size, WgpuApp};
use std::{
    io,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    event::{ElementState, MouseButton, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{Key as WinitKey, ModifiersState, NamedKey},
    window::WindowId,
};

const WINDOW_SMOKE_FRAMES: u64 = 3;
const WINDOW_SMOKE_TIMEOUT: Duration = Duration::from_secs(10);

struct Host {
    app: WgpuApp,
    recipe: Recipe,
    modifiers: ModifiersState,
    actions: usize,
    smoke_deadline: Option<Instant>,
}
impl Host {
    fn new(mut recipe: Recipe, smoke_deadline: Option<Instant>) -> Self {
        let app =
            create_app(recipe.scene(Size::new(640.0, 360.0))).with_window_title("Native Dropdown");
        Self {
            app,
            recipe,
            modifiers: ModifiersState::empty(),
            actions: 0,
            smoke_deadline,
        }
    }

    fn dispatch(&mut self, action: Option<Action>) {
        if let Some(action) = action {
            // Router/menu borrows have ended; callbacks may now update mounts.
            self.actions += 1;
            self.recipe.last_action = Some(action);
            println!("Dropdown action: {action:?}; count={}", self.actions);
        }
    }
    fn rebuild(&mut self) {
        self.app
            .set_scene(self.recipe.scene(self.app.scene().viewport));
        self.app.request_redraw();
    }

    fn finish_window_event(&mut self, redraw: bool, previous_viewport: Size) {
        // A redraw can discover a new window size before winit delivers Resized.
        // Rebuild hits and cancel the old press before the next input event.
        if !redraw || self.app.scene().viewport != previous_viewport {
            self.rebuild();
        }
    }

    fn check_window_smoke(&self) -> io::Result<()> {
        if self.smoke_deadline.is_some() {
            let frames = self.app.presented_frame_count();
            if frames < WINDOW_SMOKE_FRAMES {
                return Err(io::Error::other(format!(
                    "Dropdown window smoke exited after {frames} of {WINDOW_SMOKE_FRAMES} required presented frames"
                )));
            }
            println!("Dropdown native: {frames} surface frames presented");
        }
        Ok(())
    }
}
impl ApplicationHandler for Host {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        mikui_graphics::winit_loop::WinitLoop::resumed(&mut self.app, event_loop);
        if self.smoke_deadline.is_some() {
            if let Some((renderer, device)) = self
                .app
                .renderer()
                .and_then(|renderer| Some((renderer, renderer.device()?)))
            {
                let adapter = device.adapter_info();
                println!(
                    "Dropdown window adapter: {} ({:?}), MSAA {}x",
                    adapter.name,
                    adapter.backend,
                    renderer.sample_count()
                );
            }
        }
        self.rebuild();
    }
    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let mut action = None;
        match &event {
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::CursorMoved { position, .. } => {
                let scale = self
                    .app
                    .renderer()
                    .map_or(1.0, |r| r.size().0 as f32 / self.app.scene().viewport.width);
                self.recipe.pointer_move(Point::new(
                    position.x as f32 / scale,
                    position.y as f32 / scale,
                ));
            }
            WindowEvent::CursorLeft { .. } => self.recipe.cancel_pointer(),
            WindowEvent::Focused(false) => {
                self.recipe.focus_lost();
                self.modifiers = ModifiersState::empty();
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                action = self.recipe.pointer(*state == ElementState::Pressed).1;
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } => {
                let logical = match &event.logical_key {
                    WinitKey::Named(NamedKey::ArrowDown) => Some(Key::Down),
                    WinitKey::Named(NamedKey::ArrowUp) => Some(Key::Up),
                    WinitKey::Named(NamedKey::ArrowLeft) => Some(Key::Left),
                    WinitKey::Named(NamedKey::ArrowRight) => Some(Key::Right),
                    WinitKey::Named(NamedKey::Enter) => Some(Key::Enter),
                    WinitKey::Named(NamedKey::Space) => Some(Key::Space),
                    WinitKey::Character(s) if s == " " => Some(Key::Space),
                    _ => None,
                };
                action = self
                    .recipe
                    .key(
                        router_key_from_winit(mikui_native::winit_events::physical_key(
                            event.physical_key,
                        )),
                        if self.modifiers.control_key()
                            || self.modifiers.alt_key()
                            || self.modifiers.super_key()
                        {
                            None
                        } else {
                            logical
                        },
                        event.state == ElementState::Pressed,
                        event.repeat,
                        self.modifiers.shift_key(),
                    )
                    .1;
            }
            _ => {}
        }
        self.dispatch(action);
        let redraw = matches!(event, WindowEvent::RedrawRequested);
        let previous_viewport = self.app.scene().viewport;
        mikui_graphics::winit_loop::WinitLoop::window_event(&mut self.app, event_loop, id, event);
        self.finish_window_event(redraw, previous_viewport);
        if redraw && self.smoke_deadline.is_some() {
            if self.app.presented_frame_count() >= WINDOW_SMOKE_FRAMES {
                event_loop.exit();
            } else {
                self.app.request_redraw();
            }
        }
    }
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        mikui_graphics::winit_loop::WinitLoop::about_to_wait(&mut self.app, event_loop);
        if let Some(deadline) = self.smoke_deadline {
            if Instant::now() >= deadline {
                event_loop.exit();
            } else {
                event_loop.set_control_flow(ControlFlow::WaitUntil(deadline));
            }
        }
    }
}
/// Build the same font configuration for the surface and offscreen host.
pub fn create_app(scene: Scene) -> WgpuApp {
    #[cfg(feature = "slug")]
    {
        let font = include_bytes!("../../../crates/text/tests/fixtures/lato/Lato-Regular.ttf");
        let mut text = mikui_graphics::CompositeTextSystem::new();
        let font_id = text
            .register_sfnt_face(std::sync::Arc::from(font.as_slice()), 0)
            .expect("bundled Lato font registers");
        let mut app = WgpuApp::with_text_system(scene, std::sync::Arc::new(text));
        app.set_slug_font_id(Some(font_id));
        app
    }
    #[cfg(not(feature = "slug"))]
    WgpuApp::new(scene)
}

pub fn run(recipe: Recipe) -> Result<(), Box<dyn std::error::Error>> {
    let deadline = std::env::args()
        .any(|arg| arg == "--window-smoke")
        .then(|| Instant::now() + WINDOW_SMOKE_TIMEOUT);
    let mut host = Host::new(recipe, deadline);
    EventLoop::new()?.run_app(&mut host)?;
    host.check_window_smoke()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redraw_resize_cancels_child_press_before_release() {
        let mut host = Host::new(Recipe::nested(), None);
        let viewport = host.app.scene().viewport;
        let trigger = host.recipe.trigger_rect(0).unwrap().center();
        host.recipe.pointer_move(trigger);
        host.recipe.pointer(true);
        assert_eq!(host.recipe.pointer(false).1, None);
        host.rebuild();
        let branch = host.recipe.row_rect(0, 1).unwrap().center();
        host.recipe.pointer_move(branch);
        host.recipe.pointer(true);
        assert_eq!(host.recipe.pointer(false).1, None);
        host.rebuild();

        let child = host.recipe.submenu_row_rect(0, 0).unwrap().center();
        host.recipe.pointer_move(child);
        assert_eq!(host.recipe.pointer(true), (true, None));

        // WgpuApp discovers the new viewport during RedrawRequested, while
        // winit still has not delivered Resized to the dropdown host.
        let mut scene = host.app.scene().clone();
        scene.viewport = Size::new(560.0, 260.0);
        host.app.set_scene(scene);
        host.finish_window_event(true, viewport);

        assert_eq!(host.recipe.pointer(false), (true, None));
        assert_eq!(host.recipe.active_submenu(0), Some(1));
        let moved_child = host.recipe.submenu_row_rect(0, 0).unwrap().center();
        assert_ne!(moved_child, child);
        host.recipe.pointer_move(moved_child);
        assert_eq!(host.recipe.pointer(true), (true, None));
        host.finish_window_event(true, host.app.scene().viewport);
        assert_eq!(
            host.recipe.pointer(false),
            (
                true,
                Some(Action {
                    mount: 0,
                    owner: Some(1),
                    index: 0
                })
            )
        );
    }

    #[test]
    fn window_smoke_fails_on_exit_without_presenting() {
        let host = Host::new(Recipe::nested(), Some(Instant::now()));
        let error = host.check_window_smoke().unwrap_err();
        assert!(error
            .to_string()
            .contains("0 of 3 required presented frames"));
    }
}
