use crate::{Action, Recipe};
use mikui_core::input::Key;
use mikui_wgpu::{input_router::router_key_from_winit, Point, Scene, Size, WgpuApp};
use winit::{
    application::ApplicationHandler,
    event::{ElementState, MouseButton, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop},
    keyboard::{Key as WinitKey, ModifiersState, NamedKey},
    window::WindowId,
};

struct Host {
    app: WgpuApp,
    recipe: Recipe,
    modifiers: ModifiersState,
    actions: usize,
    smoke_frames: Option<u32>,
}
impl Host {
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
}
impl ApplicationHandler for Host {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.app.resumed(event_loop);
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
                        router_key_from_winit(event.physical_key),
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
        self.app.window_event(event_loop, id, event);
        if redraw {
            if let Some(frames) = &mut self.smoke_frames {
                *frames += 1;
                assert!(self.app.renderer().is_some());
                if *frames >= 3 {
                    println!("Dropdown native: three normal surface redraws passed");
                    event_loop.exit();
                } else {
                    self.app.request_redraw();
                }
            }
        } else {
            self.rebuild();
        }
    }
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.app.about_to_wait(event_loop);
    }
}
/// Build the same font configuration for the surface and offscreen host.
pub fn create_app(scene: Scene) -> WgpuApp {
    #[cfg(feature = "slug")]
    {
        let font = include_bytes!("../../../crates/text/tests/fixtures/lato/Lato-Regular.ttf");
        let mut text = mikui_wgpu::CompositeTextSystem::new();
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

pub fn run(mut recipe: Recipe) -> Result<(), Box<dyn std::error::Error>> {
    let app =
        create_app(recipe.scene(Size::new(640.0, 360.0))).with_window_title("Native Dropdown");
    EventLoop::new()?.run_app(&mut Host {
        app,
        recipe,
        modifiers: ModifiersState::empty(),
        actions: 0,
        smoke_frames: std::env::args()
            .any(|arg| arg == "--window-smoke")
            .then_some(0),
    })?;
    Ok(())
}
