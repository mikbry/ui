#[path = "ax.rs"]
mod ax;
#[path = "native.rs"]
mod native;
#[path = "smoke.rs"]
mod smoke;

use mikui_graphics::app::AppKitAccessibility;
use mikui_graphics::{EmbeddedColorSpace, EmbeddedRenderer, WgpuApp, WgpuRendererRegistry};
use mikui_native::appkit::AppKitWindow;
use mikui_runtime::{AppTree, ButtonVariant, NodeId, TextVariant};
use raw_window_handle::{
    AppKitDisplayHandle, AppKitWindowHandle, RawDisplayHandle, RawWindowHandle,
};
use std::cell::Cell;
use std::rc::Rc;

struct Surface<'a> {
    window: &'a AppKitWindow,
    raw: wgpu::Surface<'a>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    renderer: EmbeddedRenderer,
    configured: Option<[u32; 2]>,
}

impl<'a> Surface<'a> {
    fn new(window: &'a AppKitWindow) -> Self {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::METAL,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        // SAFETY: Surface borrows the window's stable content view and stays on
        // main. It is dropped before AppKitWindow can release the view.
        let raw = unsafe {
            instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                raw_display_handle: Some(RawDisplayHandle::AppKit(AppKitDisplayHandle::new())),
                raw_window_handle: RawWindowHandle::AppKit(AppKitWindowHandle::new(
                    window.content_view().as_raw(),
                )),
            })
        }
        .expect("AppKit Metal surface");
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(&raw),
            ..Default::default()
        }))
        .expect("Metal adapter");
        let (device, queue) =
            pollster::block_on(adapter.request_device(&Default::default())).expect("Metal device");
        let config = raw
            .get_default_config(&adapter, 1, 1)
            .expect("surface configuration");
        let renderer = EmbeddedRenderer::new(&device, config.format, EmbeddedColorSpace::Linear);
        Self {
            window,
            raw,
            device,
            queue,
            config,
            renderer,
            configured: None,
        }
    }

    fn owner(&mut self, app: WgpuApp) -> AppKitAccessibility<'a> {
        #[cfg(feature = "slug")]
        let app = {
            use std::sync::Arc;
            let data =
                include_bytes!("../../../../crates/text/tests/fixtures/lato/Lato-Regular.ttf");
            let mut fonts = mikui_graphics::CompositeTextSystem::new();
            let font = fonts
                .register_sfnt_face(Arc::from(data.as_slice()), 0)
                .expect("Lato Regular");
            let mut app = app;
            app.set_text_system(Arc::new(fonts));
            app.set_slug_font_id(Some(font));
            self.renderer.set_slug_font(Some(font));
            app
        };
        AppKitAccessibility::new(self.window, app)
    }

    fn present(&mut self, app: &WgpuApp) -> bool {
        let extent = self
            .window
            .content_view()
            .metrics()
            .backing_size
            .map(|size| size.round() as u32);
        let [width, height] = extent;
        if width == 0 || height == 0 {
            return false;
        }
        if self.configured != Some(extent) {
            self.config.width = width;
            self.config.height = height;
            self.raw.configure(&self.device, &self.config);
            self.configured = Some(extent);
        }
        let frame = match self.raw.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => frame,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Suboptimal(_) => {
                self.configured = None;
                return false;
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                return false
            }
            status => panic!("could not acquire Metal drawable: {status:?}"),
        };
        let view = frame.texture.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let _clear = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
        }
        self.renderer.render_into(
            &self.device,
            &self.queue,
            &mut encoder,
            &view,
            (width, height),
            app.scene(),
            app.text_system().as_ref(),
        );
        self.queue.submit([encoder.finish()]);
        self.queue.present(frame);
        true
    }
}

fn tree(label: &str) -> (AppTree, NodeId) {
    let mut tree = AppTree::new();
    let group = tree.push_view(tree.root(), "w-80 h-40 p-6 gap-4").unwrap();
    tree.push_text(group, "Owned WGPU accessibility", TextVariant::Body, "h-8")
        .unwrap();
    let button = tree
        .push_button(group, label, ButtonVariant::Primary, "w-48 h-12", None)
        .unwrap();
    (tree, button)
}

pub(super) fn run() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg != "--enable" && arg != "--smoke") {
        eprintln!("usage: accessibility [--enable | --smoke]");
        std::process::exit(2);
    }
    let smoke = args.iter().any(|arg| arg == "--smoke");
    let _pool = native::Pool::new();
    let application = native::Application::launch(smoke);
    let window = AppKitWindow::new("Owned WGPU accessibility", [120.0, 120.0], [480.0, 300.0]);
    let mut surface = Surface::new(&window);
    let (tree, button) = tree("Count: 0");
    let app = WgpuApp::with_app_tree(
        mikui_core::components::Mikui::with_tree(tree),
        WgpuRendererRegistry::with_defaults(),
    );
    let core = app.core().unwrap().clone();
    let weak = Rc::downgrade(&core);
    let count = Rc::new(Cell::new(0));
    {
        let count = count.clone();
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        let action = tree.actions_mut().register_local(move |_| {
            let n = count.get() + 1;
            count.set(n);
            if let Some(core) = weak.upgrade() {
                core.borrow_mut()
                    .tree_mut()
                    .set_button_label(button, &format!("Count: {n}"));
            }
        });
        tree.set_button_props(button, "Count: 0", ButtonVariant::Primary, Some(action));
    }
    let mut owner = surface.owner(app);
    window.show();
    application.activate();

    if smoke {
        smoke::exercise(
            &application,
            &window,
            &mut owner,
            &mut surface,
            button,
            &count,
        );
        return;
    }
    if args.iter().any(|arg| arg == "--enable") {
        assert!(
            owner.set_enabled(true),
            "could not lease the AppKit content view"
        );
    }
    while !window.is_closed() {
        let _turn = native::Pool::new();
        application.pump_one();
        if !window.is_occluded() && window.take_redraw_request() {
            let frame = owner.redraw(|app| surface.present(app));
            if !frame.presented {
                window.request_redraw();
            }
        }
    }
}
