use std::error::Error;

use mikui_core::headless::{
    NavigationItem, NavigationKey, NavigationLink, NavigationMenu, NavigationOutcome,
};
use mikui_wgpu::{
    components::{heading, text, WgpuNavigationMenu},
    Mikui, Point, Rect, Scene, Size, TextVariant, WgpuApp, WgpuTheme,
};
use winit::{
    application::ApplicationHandler,
    event::{ElementState, MouseButton, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop},
    keyboard::{Key, ModifiersState, NamedKey},
    window::WindowId,
};

struct Preview {
    app: WgpuApp,
    menu: WgpuNavigationMenu,
    cursor: Option<Point>,
    modifiers: ModifiersState,
    destination: String,
    smoke_frames: Option<u8>,
}

impl Preview {
    fn paint(&mut self) {
        let viewport = self.app.scene().viewport;
        let mut scene = Scene::new(viewport);
        let theme = WgpuTheme::default();
        let row = |y, height| {
            Rect::new(
                Point::new(16.0, y),
                Size::new((viewport.width - 32.0).max(0.0), height),
            )
        };
        heading(&mut scene, row(12.0, 32.0), "Navigation Menu", &theme);
        text(
            &mut scene,
            row(48.0, 24.0),
            &self.destination,
            TextVariant::Body,
            &theme,
        );
        self.menu.paint(
            &mut scene,
            row(80.0, (viewport.height - 96.0).max(0.0)),
            &theme,
        );
        self.app.set_scene(scene);
        self.app.request_redraw();
    }

    fn apply(&mut self, outcome: NavigationOutcome) {
        if let Some(link) = outcome
            .activate
            .and_then(|target| self.menu.model().link(target))
        {
            self.destination = format!("Selected {} ({})", link.label, link.href);
        }
    }

    fn key(&mut self, key: &Key, repeat: bool) {
        if *key == Key::Named(NamedKey::Tab)
            && (self.modifiers.is_empty() || self.modifiers == ModifiersState::SHIFT)
        {
            self.menu.tab(self.modifiers.shift_key());
        } else if self.modifiers.is_empty() {
            let navigation_key = match key {
                Key::Named(NamedKey::ArrowLeft) => NavigationKey::Left,
                Key::Named(NamedKey::ArrowRight) => NavigationKey::Right,
                Key::Named(NamedKey::ArrowUp) => NavigationKey::Up,
                Key::Named(NamedKey::ArrowDown) => NavigationKey::Down,
                Key::Named(NamedKey::Home) => NavigationKey::Home,
                Key::Named(NamedKey::End) => NavigationKey::End,
                Key::Named(NamedKey::Escape) => NavigationKey::Escape,
                Key::Named(NamedKey::Enter | NamedKey::Space) if !repeat => {
                    let outcome = self.menu.activate();
                    self.apply(outcome);
                    return;
                }
                _ => return,
            };
            let outcome = self.menu.key(navigation_key);
            self.apply(outcome);
        }
    }
}

impl ApplicationHandler for Preview {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.app.resumed(event_loop);
        self.paint();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let redraw = match &event {
            WindowEvent::CursorMoved { position, .. } => {
                let viewport = self.app.scene().viewport;
                let scale = self
                    .app
                    .renderer()
                    .map_or(1.0, |renderer| renderer.size().0 as f32 / viewport.width);
                self.cursor = (scale.is_finite() && scale > 0.0)
                    .then(|| Point::new(position.x as f32 / scale, position.y as f32 / scale));
                self.menu.pointer_move(self.cursor);
                true
            }
            WindowEvent::CursorLeft { .. }
            | WindowEvent::Resized(_)
            | WindowEvent::ScaleFactorChanged { .. } => {
                self.cursor = None;
                self.menu.cancel_pointer();
                true
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } => {
                if let Some(point) = self.cursor {
                    if *state == ElementState::Pressed {
                        self.menu.pointer_down(point);
                    } else {
                        let outcome = self.menu.pointer_up(point);
                        self.apply(outcome);
                    }
                }
                true
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers.state();
                false
            }
            WindowEvent::Focused(false) => {
                self.menu.set_focus(None);
                self.modifiers = ModifiersState::empty();
                true
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state == ElementState::Pressed => {
                self.key(&event.logical_key, event.repeat);
                true
            }
            _ => false,
        };
        let presented = matches!(event, WindowEvent::RedrawRequested);
        self.app.window_event(event_loop, id, event);
        if redraw {
            self.paint();
        }
        if presented && self.app.renderer().is_some() {
            if let Some(frames) = &mut self.smoke_frames {
                *frames += 1;
                if *frames == 3 {
                    println!("Navigation Menu presented through the native renderer");
                    event_loop.exit();
                } else {
                    self.app.request_redraw();
                }
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.app.about_to_wait(event_loop);
    }
}

pub(super) fn run() -> Result<(), Box<dyn Error>> {
    let app = Mikui::with_scene(Scene::new(Size::new(800.0, 500.0)));
    #[cfg(feature = "slug")]
    let app = {
        let mut fonts = mikui_wgpu::CompositeTextSystem::new();
        let font = fonts.register_sfnt_face(std::sync::Arc::from(super::LATO_TTF), 0)?;
        app.with_slug_font(fonts, font)?
    };
    let mut preview = Preview {
        app: app
            .into_app()
            .with_window_title("Mik/ui Showcase — Navigation Menu"),
        menu: WgpuNavigationMenu::new(
            NavigationMenu::new(vec![
                NavigationItem::Group {
                    label: "Learn".into(),
                    links: vec![
                        NavigationLink::new("Overview", "/overview").current(true),
                        NavigationLink::new("Getting started", "/start"),
                    ],
                },
                NavigationItem::Group {
                    label: "Components".into(),
                    links: vec![NavigationLink::new("Sidebar", "/sidebar")],
                },
                NavigationItem::Link(NavigationLink::new("Showcase", "/showcase")),
            ]),
            false,
        ),
        cursor: None,
        modifiers: ModifiersState::empty(),
        destination: String::new(),
        smoke_frames: std::env::args()
            .any(|arg| arg == "--window-smoke")
            .then_some(0),
    };
    preview.paint();
    if std::env::var_os("HEADLESS").is_some() {
        assert!(preview.menu.tab(false));
        preview.menu.key(NavigationKey::Down);
        let activation = preview.menu.activate();
        preview.apply(activation);
        assert!(preview.destination.contains("/overview"));
        return Ok(());
    }
    EventLoop::new()?.run_app(&mut preview)?;
    Ok(())
}
