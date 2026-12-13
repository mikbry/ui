#[cfg(not(target_arch = "wasm32"))]
mod catalogue;

#[cfg(not(target_arch = "wasm32"))]
mod desktop {
    use std::error::Error;
    use std::process::ExitCode;

    use mikui_wgpu::{Mikui, WgpuApp};
    use winit::{
        application::ApplicationHandler,
        event::WindowEvent,
        event_loop::{ActiveEventLoop, EventLoop},
        window::WindowId,
    };

    use crate::catalogue::{self, Catalogue, Entry};

    struct Desktop {
        app: WgpuApp,
        catalogue: Catalogue,
    }

    impl ApplicationHandler<&'static Entry> for Desktop {
        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            self.app.resumed(event_loop);
        }

        fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
            self.app.window_event(event_loop, id, event);
        }

        fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
            self.app.about_to_wait(event_loop);
        }

        fn user_event(&mut self, _event_loop: &ActiveEventLoop, entry: &'static Entry) {
            let Some(core) = self.app.core() else {
                return;
            };
            // Process changes on the owner after the original button action
            // releases its immutable tree borrow.
            let result = self.catalogue.select(&mut core.borrow_mut(), entry);
            match result {
                Ok(true) => self.app.request_redraw(),
                Ok(false) => {}
                Err(error) => eprintln!("Could not open {}: {error}", entry.id),
            }
        }
    }

    fn renderer(core: mikui_core::components::Mikui) -> Result<WgpuApp, Box<dyn Error>> {
        let app = Mikui::from_core(core)?.with_theme_toggle(true);
        #[cfg(feature = "slug")]
        let app = {
            use mikui_wgpu::CompositeTextSystem;
            use std::sync::Arc;

            let mut fonts = CompositeTextSystem::new();
            let regular = fonts.register_sfnt_face(
                Arc::from(
                    include_bytes!("../../../crates/text/tests/fixtures/lato/Lato-Regular.ttf")
                        .as_slice(),
                ),
                0,
            )?;
            let bold = fonts.register_sfnt_face(
                Arc::from(
                    include_bytes!("../../../crates/text/tests/fixtures/lato/Lato-Bold.ttf")
                        .as_slice(),
                ),
                0,
            )?;
            let medium = fonts.register_sfnt_face(
                Arc::from(
                    include_bytes!("../../../crates/text/tests/fixtures/lato/Lato-Medium.ttf")
                        .as_slice(),
                ),
                0,
            )?;
            app.with_slug_font_weights(fonts, regular, Some(bold), Some(medium))?
        };
        Ok(app.into_app().with_window_title("Mik/ui Components"))
    }

    fn open(entry: &'static Entry, check: bool) -> Result<(), Box<dyn Error>> {
        if check {
            let (core, _) = Catalogue::build(entry, |_| {})?;
            let mut app = renderer(core)?;
            if !app.update_frame() || app.scene().primitives.is_empty() {
                return Err("component scene could not be built".into());
            }
            println!("Component preview ready: {}", entry.id);
            return Ok(());
        }
        let event_loop = EventLoop::<&'static Entry>::with_user_event().build()?;
        let proxy = event_loop.create_proxy();
        let (core, catalogue) = Catalogue::build(entry, move |entry| {
            let _ = proxy.send_event(entry);
        })?;
        let app = renderer(core)?;
        event_loop.run_app(&mut Desktop { app, catalogue })?;
        Ok(())
    }

    pub fn main() -> ExitCode {
        let args: Vec<_> = std::env::args().skip(1).collect();
        let usage = "Usage: components [--list | --check <component> | <component>]";
        let (id, check) = match args.as_slice() {
            [] => ("button", false),
            [arg] if arg == "--help" || arg == "-h" => {
                println!("{usage}");
                return ExitCode::SUCCESS;
            }
            [arg] if arg == "--list" => {
                print!("{}", catalogue::listing());
                return ExitCode::SUCCESS;
            }
            [id] if !id.starts_with('-') => (id.as_str(), false),
            [flag, id] if flag == "--check" => (id.as_str(), true),
            _ => {
                eprintln!("{usage}");
                return ExitCode::from(2);
            }
        };

        let Some(entry) = catalogue::find(id) else {
            eprintln!("Unknown component '{id}'. Use --list to see available names.");
            return ExitCode::from(2);
        };

        match open(entry, check || std::env::var_os("HEADLESS").is_some()) {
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
