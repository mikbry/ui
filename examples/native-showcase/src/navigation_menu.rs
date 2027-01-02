use std::error::Error;

use mikui_core::components::Mikui as Core;
use mikui_core::headless::{NavigationItem, NavigationLink, NavigationMenu, TextVariant};
use mikui_graphics::{components::WgpuNavigationMenu, Mikui, WgpuApp};
use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop},
    window::WindowId,
};

struct Preview {
    app: WgpuApp,
    smoke_frames: Option<u8>,
}

impl ApplicationHandler for Preview {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        mikui_graphics::winit_loop::WinitLoop::resumed(&mut self.app, event_loop);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let redraw = matches!(event, WindowEvent::RedrawRequested);
        mikui_graphics::winit_loop::WinitLoop::window_event(&mut self.app, event_loop, id, event);
        if let Some(frames) = self
            .smoke_frames
            .as_mut()
            .filter(|_| redraw && self.app.renderer().is_some())
        {
            assert!(self.app.hit_test_entries().len() >= 3);
            *frames += 1;
            if *frames == 3 {
                println!("Retained Navigation Menu drew through the native showcase");
                event_loop.exit();
            } else {
                self.app.request_redraw();
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        mikui_graphics::winit_loop::WinitLoop::about_to_wait(&mut self.app, event_loop);
    }
}

/// The navigation-menu preview app, built but not yet shown in a window.
pub(super) fn preview_app() -> Result<WgpuApp, Box<dyn Error>> {
    let mut core = Core::new();
    let tree = core.tree_mut();
    let page = tree.push_view(tree.root(), "flex flex-col p-4 gap-3")?;
    tree.push_text(page, "Navigation Menu", TextVariant::Heading1, "")?;
    let status = tree.push_text(page, "Choose a destination", TextVariant::Body, "")?;
    let app = Mikui::from_core(core)?;
    #[cfg(feature = "slug")]
    let app = {
        let mut fonts = mikui_graphics::CompositeTextSystem::new();
        let font = fonts.register_sfnt_face(std::sync::Arc::from(super::LATO_TTF), 0)?;
        app.with_slug_font(fonts, font)?
    };
    let mut app = app
        .into_app()
        .with_window_title("Mik/ui Showcase — Navigation Menu");
    app.mount_navigation_menu(
        page,
        "Showcase navigation",
        "",
        WgpuNavigationMenu::new(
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
        move |app, _, link| {
            if let Some(core) = app.core() {
                core.borrow_mut()
                    .tree_mut()
                    .set_text(status, &format!("Selected {} ({})", link.label, link.href));
            }
        },
    )?;
    Ok(app)
}

pub(super) fn run() -> Result<(), Box<dyn Error>> {
    let mut app = preview_app()?;
    if std::env::var_os("HEADLESS").is_some() {
        assert!(app.update_frame());
        assert_eq!(app.hit_test_entries().len(), 3);
        return Ok(());
    }

    let mut preview = Preview {
        app,
        smoke_frames: std::env::args()
            .any(|arg| arg == "--window-smoke")
            .then_some(0),
    };
    EventLoop::new()?.run_app(&mut preview)?;
    Ok(())
}
