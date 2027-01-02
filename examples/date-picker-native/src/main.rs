use date_picker_native::{Change, Recipe};
use mikui_graphics::{input_router::router_key_from_winit, Point, WgpuApp};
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
    fn dispatch(&mut self, action: Option<Change>) {
        if let Some(action) = action {
            // Router/picker borrows have ended; callbacks may now update mounts.
            self.actions += 1;
            println!("Date Picker action: {action:?}; count={}", self.actions);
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
        mikui_graphics::winit_loop::WinitLoop::resumed(&mut self.app, event_loop);
        self.rebuild();
    }
    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let mut action = None;
        match &event {
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::CloseRequested | WindowEvent::Destroyed => {
                self.recipe.set_visible(0, false);
                self.recipe.set_visible(1, false);
            }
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
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                self.recipe.cancel_pointer()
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
                    WinitKey::Named(NamedKey::ArrowLeft) => Some("ArrowLeft"),
                    WinitKey::Named(NamedKey::ArrowRight) => Some("ArrowRight"),
                    WinitKey::Named(NamedKey::Home) => Some("Home"),
                    WinitKey::Named(NamedKey::End) => Some("End"),
                    WinitKey::Named(NamedKey::PageUp) => Some("PageUp"),
                    WinitKey::Named(NamedKey::PageDown) => Some("PageDown"),
                    WinitKey::Named(NamedKey::ArrowDown) => Some("ArrowDown"),
                    WinitKey::Named(NamedKey::ArrowUp) => Some("ArrowUp"),
                    WinitKey::Named(NamedKey::Enter) => Some("Enter"),
                    WinitKey::Named(NamedKey::Space) => Some(" "),
                    WinitKey::Character(s) if s == " " => Some(" "),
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
        if redraw && self.smoke_frames.is_some() {
            // Startup can report focus loss. Stage the probe's Calendar
            // before each normal surface draw; ordinary input is unchanged.
            self.recipe.open(0);
            self.app
                .set_scene(self.recipe.scene(self.app.scene().viewport));
        }
        mikui_graphics::winit_loop::WinitLoop::window_event(&mut self.app, event_loop, id, event);
        if redraw {
            if let Some(frames) = &mut self.smoke_frames {
                *frames += 1;
                assert!(self.app.renderer().is_some());
                assert!(self.recipe.regions(0).is_some());
                if *frames >= 3 {
                    println!("Date Picker native: three normal surface redraws passed");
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
        mikui_graphics::winit_loop::WinitLoop::about_to_wait(&mut self.app, event_loop);
    }
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut recipe = Recipe::default();
    let smoke = std::env::args().any(|arg| arg == "--window-smoke");
    if smoke {
        recipe.open(0);
    }
    let app = date_picker_native::app(recipe.scene(date_picker_native::VIEWPORT));
    EventLoop::new()?.run_app(&mut Host {
        app,
        recipe,
        modifiers: ModifiersState::empty(),
        actions: 0,
        smoke_frames: smoke.then_some(0),
    })?;
    Ok(())
}
