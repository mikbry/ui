#[cfg(target_os = "macos")]
mod appkit;
#[cfg(not(target_arch = "wasm32"))]
mod catalogue;
#[cfg(not(target_arch = "wasm32"))]
mod data_table;
#[cfg(not(target_arch = "wasm32"))]
mod item;
#[cfg(all(not(target_arch = "wasm32"), feature = "screenshot"))]
#[path = "../../performance-baseline/measure.rs"]
mod measure;
#[cfg(not(target_arch = "wasm32"))]
mod resizable;
#[cfg(not(target_arch = "wasm32"))]
mod spinner;
#[cfg(not(target_arch = "wasm32"))]
mod toast;

#[cfg(not(target_arch = "wasm32"))]
mod desktop {
    use std::error::Error;
    use std::process::ExitCode;

    use mikui_graphics::{Mikui, WgpuApp};
    use winit::{
        application::ApplicationHandler,
        event::WindowEvent,
        event_loop::{ActiveEventLoop, EventLoop},
        window::WindowId,
    };

    use crate::catalogue::{self, Catalogue, Entry, Event};

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Mode {
        Window,
        Check,
        WindowSmoke,
    }

    enum Smoke {
        Redraws(u8),
        Spinner(crate::spinner::WindowSmoke),
        PendingToast(&'static Entry),
        Toast(crate::toast::WindowSmoke),
    }

    struct Desktop {
        app: WgpuApp,
        catalogue: Catalogue,
        smoke: Option<Smoke>,
    }

    impl Desktop {
        fn smoke_redraw(&mut self) -> Result<bool, Box<dyn Error>> {
            match &mut self.smoke {
                Some(Smoke::Toast(smoke)) => {
                    let presented = self.app.presented_frame_count();
                    smoke.redraw(&mut self.app, &mut self.catalogue, presented)
                }
                Some(Smoke::Redraws(remaining))
                    if self.app.renderer().is_some() && !self.app.scene().primitives.is_empty() =>
                {
                    *remaining -= 1;
                    if *remaining != 0 {
                        self.app.request_redraw();
                    }
                    Ok(*remaining == 0)
                }
                _ => Ok(false),
            }
        }

        fn prepare_wait(&mut self, event_loop: &ActiveEventLoop) -> Result<(), Box<dyn Error>> {
            // Start the smoke deadline on the tick that can arm WaitUntil.
            // Cold window and GPU setup can outlast the notification itself.
            if let Some(Smoke::PendingToast(entry)) = self.smoke {
                self.catalogue.select(&mut self.app, entry)?;
            }
            mikui_graphics::winit_loop::WinitLoop::about_to_wait(&mut self.app, event_loop);
            let flow = event_loop.control_flow();
            match &mut self.smoke {
                Some(Smoke::Spinner(smoke)) => {
                    if smoke.check(&mut self.app, &mut self.catalogue, event_loop)? {
                        self.smoke = None;
                        event_loop.exit();
                    }
                }
                Some(Smoke::PendingToast(_)) => {
                    self.smoke = Some(Smoke::Toast(crate::toast::WindowSmoke::start(
                        &self.app,
                        &self.catalogue,
                        flow,
                    )?));
                }
                Some(Smoke::Toast(smoke)) => {
                    event_loop.set_control_flow(smoke.next_wake(flow, std::time::Instant::now())?);
                }
                _ => {}
            }
            Ok(())
        }
    }

    // Reuse Tab's scroll-into-view path against the new layout. Only do
    // this on resize so wheel scrolling can still move away from focus.
    pub(super) fn reveal_focus_after_resize(app: &mut WgpuApp) {
        if let Some(node) = app.focused_node() {
            if app.focus_node(node) {
                app.rebuild_scene_from_tree();
                app.request_redraw();
            }
        }
    }

    impl ApplicationHandler<Event> for Desktop {
        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            mikui_graphics::winit_loop::WinitLoop::resumed(&mut self.app, event_loop);
        }

        fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
            let redraw = matches!(event, WindowEvent::RedrawRequested);
            let viewport = self.app.scene().viewport;
            mikui_graphics::winit_loop::WinitLoop::window_event(
                &mut self.app,
                event_loop,
                id,
                event,
            );
            if self.app.scene().viewport != viewport {
                reveal_focus_after_resize(&mut self.app);
            }
            if let Err(error) = self.catalogue.sync(&mut self.app) {
                eprintln!("Could not update preview: {error}");
            }
            if !redraw {
                return;
            }
            match self.smoke_redraw() {
                Ok(false) => return,
                Ok(true) => self.smoke = None,
                Err(error) => eprintln!("{error}"),
            }
            event_loop.exit();
        }

        fn suspended(&mut self, event_loop: &ActiveEventLoop) {
            mikui_graphics::winit_loop::WinitLoop::suspended(&mut self.app, event_loop);
        }

        fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
            if let Err(error) = self.prepare_wait(event_loop) {
                eprintln!("{error}");
                event_loop.exit();
            }
        }

        fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: Event) {
            let entry = match event {
                Event::Select(entry) => entry,
                Event::ShowToast(mount) => return crate::toast::show(&mut self.app, mount),
            };
            // Process changes on the owner after the original button action
            // releases its immutable tree borrow.
            let result = self.catalogue.select(&mut self.app, entry);
            match result {
                Ok(true) => self.app.request_redraw(),
                Ok(false) => {}
                Err(error) => eprintln!("Could not open {}: {error}", entry.id),
            }
        }
    }

    pub(super) fn renderer(core: mikui_core::components::Mikui) -> Result<WgpuApp, Box<dyn Error>> {
        // #1197: no font registration here — a default app starts on the
        // library's embedded Lato Regular/Medium/Bold.
        let app = Mikui::from_core(core)?.with_theme_toggle(true);
        Ok(app.into_app().with_window_title("Mik/ui Components"))
    }

    #[cfg(feature = "slug")]
    #[test]
    fn renderer_starts_on_the_default_font_and_lays_out_text() {
        use mikui_graphics::Primitive;

        let (core, mut catalogue) = Catalogue::build(|_| {}).unwrap();
        let mut app = renderer(core).unwrap();
        let regular = app.slug_font_id().expect("default regular face");
        let bold = app.slug_font_id_bold().expect("default bold face");
        let medium = app.slug_font_id_medium().expect("default medium face");
        assert!(regular != mikui_graphics::FontId::BITMAP);
        assert!(regular != bold && regular != medium && bold != medium);
        for id in [regular, bold, medium] {
            assert!(app.text_system().sfnt_face(id).is_some(), "{id:?}");
        }
        catalogue
            .select(&mut app, catalogue::find("button").unwrap())
            .unwrap();
        app.set_surface_size(1280, 720, 1.0);
        assert!(app.update_frame());
        let widths: Vec<f32> = app
            .scene()
            .primitives
            .iter()
            .filter_map(|primitive| match primitive {
                Primitive::Text(text) if !text.content.is_empty() => Some(text.rect.size.width),
                _ => None,
            })
            .collect();
        assert!(!widths.is_empty(), "the catalogue lays out text");
        assert!(widths.iter().all(|width| *width > 0.0), "{widths:?}");
    }

    #[test]
    fn the_example_registers_no_font_of_its_own() {
        let source = include_str!("main.rs");
        for forbidden in [
            ["register", "_sfnt_face"].concat(),
            ["fixtures", "/lato"].concat(),
        ] {
            assert!(!source.contains(&forbidden), "{forbidden} found in main.rs");
        }
    }

    #[test]
    fn empty_preview_has_two_distinct_reachable_actions() {
        use mikui_graphics::{pointer::hit_test, rect_contains, Point, Rect, Size};
        use mikui_runtime::NodeKind;

        let (core, mut catalogue) = Catalogue::build(|_| {}).unwrap();
        let mut app = renderer(core).unwrap();
        catalogue
            .select(&mut app, catalogue::find("empty").unwrap())
            .unwrap();
        for (width, height) in [(1280, 720), (360, 720), (320, 720), (320, 480)] {
            app.set_surface_size(width, height, 1.0);
            assert!(app.update_frame());
            let viewport = Rect::new(Point::new(0.0, 0.0), app.scene().viewport);
            assert_eq!(viewport.size, Size::new(width as f32, height as f32));
            if height == 480 {
                // The menu and the preview scroll independently.
                let [_, preview] = app.scroll_area_ids()[..] else {
                    panic!("expected menu and preview");
                };
                assert!(app.scroll_area_by(preview, 720.0));
            }
            let core = app.core().unwrap().borrow();
            let hits = app.hit_test_entries();
            let actions = ["New project", "Import"].map(|label| {
                let target = hits
                    .iter()
                    .find(|hit| {
                        let node = core.tree().get(hit.node).unwrap();
                        matches!(&node.kind, NodeKind::Button(b) if b.label == label)
                    })
                    .expect("action must be rendered");
                let visible = viewport.intersect(target.clip_rect.expect("preview clip"));
                let rect = target.rect;
                assert!(
                    rect.size.width > 0.0
                        && rect.size.height > 0.0
                        && rect.origin.x >= visible.origin.x
                        && rect.origin.y >= visible.origin.y
                        && rect.width_end() <= visible.width_end()
                        && rect.height_end() <= visible.height_end(),
                    "{label} at {width}: {rect:?} outside {visible:?}"
                );
                let center = rect.center();
                assert!(rect_contains(visible, center));
                let hit = hit_test(hits, center).unwrap();
                assert_eq!(hit.node, target.node);
                let action = hit.action.unwrap();
                assert!(core.tree().actions().fire(action).is_dirty());
                action
            });
            assert_ne!(actions[0], actions[1]);
        }
    }

    fn open(entry: &'static Entry, mode: Mode) -> Result<(), Box<dyn Error>> {
        if mode == Mode::Check {
            let (core, mut catalogue) = Catalogue::build(|_| {})?;
            let mut app = renderer(core)?;
            catalogue.select(&mut app, entry)?;
            if !app.update_frame() {
                return Err("component scene could not be built".into());
            }
            catalogue.verify_preview(&mut app)?;
            println!("Component preview ready: {}", entry.id);
            return Ok(());
        }
        #[cfg(target_os = "macos")]
        if mode == Mode::Window {
            if let Some(smoke) =
                crate::appkit::selection(std::env::var("MIKUI_APPKIT").ok().as_deref())
            {
                return crate::appkit::run(entry, smoke);
            }
        }
        let event_loop = EventLoop::<Event>::with_user_event().build()?;
        let proxy = event_loop.create_proxy();
        let (core, mut catalogue) = Catalogue::build(move |entry| {
            let _ = proxy.send_event(entry);
        })?;
        let mut app = renderer(core)?;
        let smoke = if mode == Mode::WindowSmoke && entry.id == "toast" {
            Some(Smoke::PendingToast(entry))
        } else {
            catalogue.select(&mut app, entry)?;
            (mode == Mode::WindowSmoke).then(|| {
                if entry.id == "spinner" {
                    Smoke::Spinner(crate::spinner::WindowSmoke::new())
                } else {
                    Smoke::Redraws(3)
                }
            })
        };
        let mut desktop = Desktop {
            app,
            catalogue,
            smoke,
        };
        event_loop.run_app(&mut desktop)?;
        if desktop.smoke.is_some() {
            return Err("component window smoke did not finish".into());
        }
        if mode == Mode::WindowSmoke && !matches!(entry.id, "toast" | "spinner") {
            println!("Component window redrew three times: {}", entry.id);
        }
        Ok(())
    }

    /// Offscreen 1280x720 capture of one component preview on the default
    /// font (#1197). Build with `--features screenshot`; it needs a GPU adapter.
    #[cfg(feature = "screenshot")]
    fn screenshot(entry: &'static Entry, path: &str, dark: bool) -> Result<(), Box<dyn Error>> {
        use mikui_graphics::{capture_scene_rgba_with_slug_weights, OffscreenRenderer};

        const SIZE: (u32, u32) = (1280, 720);
        let (core, mut catalogue) = Catalogue::build(|_| {})?;
        let mut app = renderer(core)?;
        if dark {
            app.set_theme(mikui_graphics::WgpuTheme::dark());
        }
        catalogue.select(&mut app, entry)?;
        app.set_surface_size(SIZE.0, SIZE.1, 1.0);
        if !app.update_frame() {
            return Err("component scene could not be built".into());
        }
        catalogue.verify_preview(&mut app)?;
        // The window clears to the active theme's opaque surface.
        let clear = mikui_graphics::Color {
            a: 1.0,
            ..app.theme().tokens.surface
        };
        let backends = if cfg!(target_os = "macos") {
            wgpu::Backends::METAL
        } else {
            wgpu::Backends::PRIMARY
        };
        let gpu = OffscreenRenderer::with_backends(backends, SIZE.0, SIZE.1)?;
        #[cfg(feature = "slug")]
        let fonts = (
            app.slug_font_id(),
            app.slug_font_id_bold(),
            app.slug_font_id_medium(),
        );
        #[cfg(not(feature = "slug"))]
        let fonts = (None, None, None);
        let pixels = capture_scene_rgba_with_slug_weights(
            &gpu,
            app.scene(),
            app.text_system().as_ref(),
            fonts.0,
            fonts.1,
            fonts.2,
            Some(clear),
        )?;
        let mut encoder = png::Encoder::new(std::fs::File::create(path)?, SIZE.0, SIZE.1);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header()?.write_image_data(&pixels)?;
        println!("Wrote {path} ({}x{})", SIZE.0, SIZE.1);
        Ok(())
    }

    /// Frame time and memory of the default preview (#1213), offscreen.
    #[cfg(feature = "screenshot")]
    fn measure(path: &str) -> Result<(), Box<dyn Error>> {
        crate::measure::run(path, "components", || {
            let (core, mut catalogue) = Catalogue::build(|_| {})?;
            let mut app = renderer(core)?;
            let button = catalogue::find("button").ok_or("no button preview")?;
            catalogue.select(&mut app, button)?;
            Ok(app)
        })
    }

    pub fn main() -> ExitCode {
        let args: Vec<_> = std::env::args().skip(1).collect();
        let usage =
            "Usage: components [--list | --check <component> | --window-smoke <component> | --screenshot <component> <out.png> [--dark] | --measure <out.json> | <component>]";
        let dark = args.last().is_some_and(|arg| arg == "--dark");
        let shot_args = if dark {
            &args[..args.len() - 1]
        } else {
            &args[..]
        };
        if let [flag, id, path] = shot_args {
            if flag == "--screenshot" {
                let Some(entry) = catalogue::find(id) else {
                    eprintln!("Unknown component '{id}'. Use --list to see available names.");
                    return ExitCode::from(2);
                };
                #[cfg(feature = "screenshot")]
                return match screenshot(entry, path, dark) {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(error) => {
                        eprintln!("{error}");
                        ExitCode::FAILURE
                    }
                };
                #[cfg(not(feature = "screenshot"))]
                {
                    let _ = (entry, path, dark);
                    eprintln!("--screenshot needs `--features screenshot`");
                    return ExitCode::from(2);
                }
            }
        }
        if let [flag, path] = args.as_slice() {
            if flag == "--measure" {
                #[cfg(feature = "screenshot")]
                return match measure(path) {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(error) => {
                        eprintln!("{error}");
                        ExitCode::FAILURE
                    }
                };
                #[cfg(not(feature = "screenshot"))]
                {
                    let _ = path;
                    eprintln!("--measure needs `--features screenshot`");
                    return ExitCode::from(2);
                }
            }
        }
        let (id, mode) = match args.as_slice() {
            [] => ("button", Mode::Window),
            [arg] if arg == "--help" || arg == "-h" => {
                println!("{usage}");
                return ExitCode::SUCCESS;
            }
            [arg] if arg == "--list" => {
                print!("{}", catalogue::listing());
                return ExitCode::SUCCESS;
            }
            [id] if !id.starts_with('-') => (id.as_str(), Mode::Window),
            [flag, id] if flag == "--check" => (id.as_str(), Mode::Check),
            [flag, id] if flag == "--window-smoke" => (id.as_str(), Mode::WindowSmoke),
            _ => {
                eprintln!("{usage}");
                return ExitCode::from(2);
            }
        };

        let Some(entry) = catalogue::find(id) else {
            eprintln!("Unknown component '{id}'. Use --list to see available names.");
            return ExitCode::from(2);
        };

        let mode = if mode == Mode::Window && std::env::var_os("HEADLESS").is_some() {
            Mode::Check
        } else {
            mode
        };
        match open(entry, mode) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("{error}");
                ExitCode::FAILURE
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    desktop::main()
}

#[cfg(target_arch = "wasm32")]
fn main() {
    eprintln!("Use the web showcase for browser previews.");
}
