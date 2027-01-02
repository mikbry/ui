use std::{cell::RefCell, rc::Rc};

use carousel_native::Recipe;
use mikui_graphics::{Point, WgpuApp};
use winit::{
    application::ApplicationHandler,
    event::{ElementState, MouseButton, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop},
    keyboard::{Key, ModifiersState, NamedKey},
    window::WindowId,
};

struct Host {
    app: WgpuApp,
    recipe: Rc<RefCell<Recipe>>,
    modifiers: ModifiersState,
    cursor: Option<Point>,
    smoke_frames: Option<u32>,
}

impl ApplicationHandler for Host {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        mikui_graphics::winit_loop::WinitLoop::resumed(&mut self.app, event_loop);
        self.recipe.borrow_mut().sync_mount(&self.app);
    }
    fn window_event(&mut self, event_loop: &ActiveEventLoop, window: WindowId, event: WindowEvent) {
        self.recipe.borrow_mut().sync_mount(&self.app);
        match &event {
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::CursorMoved { position, .. } => {
                // Derive the effective OS/UI scale from the rendered surface.
                let scale = self.app.renderer().map_or(1.0, |renderer| {
                    renderer.size().0 as f32 / self.app.scene().viewport.width
                });
                self.cursor = Some(Point::new(
                    position.x as f32 / scale,
                    position.y as f32 / scale,
                ));
            }
            WindowEvent::CursorLeft { .. } => {
                self.cursor = None;
                self.recipe.borrow_mut().cancel_pointer();
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                self.cursor = None;
                self.recipe.borrow_mut().cancel_pointer();
            }
            WindowEvent::Focused(false) => {
                self.recipe.borrow_mut().cancel();
                self.modifiers = ModifiersState::empty();
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(point) = self.cursor {
                    if *state == ElementState::Pressed {
                        self.recipe.borrow_mut().pointer_down(point);
                    } else {
                        self.recipe.borrow_mut().pointer_up(point);
                    }
                }
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } => {
                let key = match &event.logical_key {
                    Key::Named(NamedKey::ArrowLeft) => Some("ArrowLeft"),
                    Key::Named(NamedKey::ArrowRight) => Some("ArrowRight"),
                    Key::Named(NamedKey::ArrowUp) => Some("ArrowUp"),
                    Key::Named(NamedKey::ArrowDown) => Some("ArrowDown"),
                    Key::Named(NamedKey::Home) => Some("Home"),
                    Key::Named(NamedKey::End) => Some("End"),
                    Key::Named(NamedKey::Tab) => Some("Tab"),
                    Key::Named(NamedKey::Enter) => Some("Enter"),
                    Key::Named(NamedKey::Space) => Some(" "),
                    Key::Character(s) if s == " " => Some(" "),
                    _ => None,
                };
                if let Some(key) = key {
                    let mut r = self.recipe.borrow_mut();
                    if event.state == ElementState::Pressed {
                        r.key_down(
                            key,
                            self.modifiers.shift_key(),
                            self.modifiers.control_key()
                                || self.modifiers.alt_key()
                                || self.modifiers.super_key(),
                            event.repeat,
                        );
                    } else {
                        r.key_up(key);
                    }
                }
            }
            _ => {}
        }
        let redraw = !matches!(event, WindowEvent::RedrawRequested);
        mikui_graphics::winit_loop::WinitLoop::window_event(
            &mut self.app,
            event_loop,
            window,
            event,
        );
        self.recipe.borrow_mut().sync_mount(&self.app);
        if !redraw {
            if let Some(frames) = &mut self.smoke_frames {
                *frames += 1;
                if *frames == 3 {
                    assert!(self.app.renderer().is_some());
                    assert!(self
                        .recipe
                        .borrow()
                        .target_rect(carousel_native::Target::After)
                        .is_some());
                    println!(
                        "Carousel native window smoke: three redraws through the normal renderer"
                    );
                    event_loop.exit();
                } else {
                    self.app.request_redraw();
                }
            }
        }
        if redraw {
            self.app.rebuild_scene_from_tree();
            self.recipe.borrow_mut().sync_mount(&self.app);
            self.app.request_redraw();
        }
    }
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        mikui_graphics::winit_loop::WinitLoop::about_to_wait(&mut self.app, event_loop);
        self.recipe.borrow_mut().sync_mount(&self.app);
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (app, recipe) = carousel_native::app();
    if std::env::var_os("HEADLESS").is_some() {
        assert!(recipe
            .borrow()
            .target_rect(carousel_native::Target::After)
            .is_some());
        println!("Carousel native recipe: registered scene ready");
        return Ok(());
    }
    EventLoop::new()?.run_app(&mut Host {
        app,
        recipe,
        modifiers: ModifiersState::empty(),
        cursor: None,
        smoke_frames: std::env::args()
            .any(|arg| arg == "--window-smoke")
            .then_some(0),
    })?;
    Ok(())
}
