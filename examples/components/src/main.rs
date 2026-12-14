#[cfg(not(target_arch = "wasm32"))]
mod catalogue;
#[cfg(not(target_arch = "wasm32"))]
mod data_table;
#[cfg(not(target_arch = "wasm32"))]
#[path = "../../showcase-common/src/data_table.rs"]
pub mod payments;
#[cfg(not(target_arch = "wasm32"))]
mod resizable;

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

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Mode {
        Window,
        Check,
        WindowSmoke,
    }

    struct Desktop {
        app: WgpuApp,
        catalogue: Catalogue,
        smoke_redraws: Option<u8>,
    }

    impl ApplicationHandler<&'static Entry> for Desktop {
        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            self.app.resumed(event_loop);
        }

        fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
            let redraw = matches!(event, WindowEvent::RedrawRequested);
            self.app.window_event(event_loop, id, event);
            if let Err(error) = self.catalogue.sync(&mut self.app) {
                eprintln!("Could not update Data Table: {error}");
            }
            if redraw && self.app.renderer().is_some() && !self.app.scene().primitives.is_empty() {
                if let Some(remaining) = &mut self.smoke_redraws {
                    *remaining -= 1;
                    if *remaining == 0 {
                        event_loop.exit();
                    } else {
                        self.app.request_redraw();
                    }
                }
            }
        }

        fn suspended(&mut self, event_loop: &ActiveEventLoop) {
            self.app.suspended(event_loop);
        }

        fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
            self.app.about_to_wait(event_loop);
        }

        fn user_event(&mut self, _event_loop: &ActiveEventLoop, entry: &'static Entry) {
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

    fn open(entry: &'static Entry, mode: Mode) -> Result<(), Box<dyn Error>> {
        if mode == Mode::Check {
            let (core, mut catalogue) = Catalogue::build(|_| {})?;
            let mut app = renderer(core)?;
            catalogue.select(&mut app, entry)?;
            if !app.update_frame() || app.scene().primitives.is_empty() {
                return Err("component scene could not be built".into());
            }
            println!("Component preview ready: {}", entry.id);
            return Ok(());
        }
        let event_loop = EventLoop::<&'static Entry>::with_user_event().build()?;
        let proxy = event_loop.create_proxy();
        let (core, mut catalogue) = Catalogue::build(move |entry| {
            let _ = proxy.send_event(entry);
        })?;
        let mut app = renderer(core)?;
        catalogue.select(&mut app, entry)?;
        let mut desktop = Desktop {
            app,
            catalogue,
            smoke_redraws: (mode == Mode::WindowSmoke).then_some(3),
        };
        event_loop.run_app(&mut desktop)?;
        if let Some(remaining) = desktop.smoke_redraws {
            if remaining != 0 {
                return Err("component window did not finish its redraw smoke".into());
            }
            println!("Component window redrew three times: {}", entry.id);
        }
        Ok(())
    }

    pub fn main() -> ExitCode {
        let args: Vec<_> = std::env::args().skip(1).collect();
        let usage =
            "Usage: components [--list | --check <component> | --window-smoke <component> | <component>]";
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
