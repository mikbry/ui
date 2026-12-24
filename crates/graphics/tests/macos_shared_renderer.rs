//! The shipped window owners keep the renderer state at application scope
//! (#1237): a second window of the application gets the first one's device and
//! builds no pipeline again. Real windows, so it runs on the process main thread.

#[cfg(target_os = "macos")]
mod windows {
    use std::sync::Arc;

    use mikui_graphics::render::{ApplicationRenderer, Renderer};
    use mikui_graphics::types::{Scene, Size};
    use mikui_graphics::WgpuApp;
    use winit::application::ApplicationHandler;
    use winit::event::WindowEvent;
    use winit::event_loop::{ActiveEventLoop, EventLoop};
    use winit::window::{WindowAttributes, WindowId};

    fn app() -> WgpuApp {
        WgpuApp::new(Scene::new(Size::new(320.0, 200.0)))
    }

    /// Pipelines alive on the device the application's first window opened.
    fn pipelines(application: &ApplicationRenderer) -> isize {
        let device = application
            .device()
            .expect("the first window did not fill the application's renderer state");
        let count = device.get_internal_counters().hal.render_pipelines.read();
        assert!(count > 0, "counters are not enabled");
        count
    }

    struct Handler {
        app: WgpuApp,
        ran: bool,
    }

    impl ApplicationHandler for Handler {
        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            if std::mem::replace(&mut self.ran, true) {
                return;
            }
            // The first window, through the application's own path.
            self.app.resumed(event_loop);
            let application = self.app.application_renderer();
            let built = pipelines(application);

            let window = event_loop
                .create_window(WindowAttributes::default().with_visible(false))
                .unwrap();
            let second =
                pollster::block_on(Renderer::new_in(application, Arc::new(window), false)).unwrap();
            assert_eq!(Some(second.device()), application.device());
            assert_eq!(
                pipelines(application),
                built,
                "winit: pipelines built again"
            );
            event_loop.exit();
        }

        fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
    }

    pub fn winit() {
        let mut handler = Handler {
            app: app(),
            ran: false,
        };
        EventLoop::new().unwrap().run_app(&mut handler).unwrap();
        assert!(handler.ran);
        println!("macos_shared_renderer: winit windows share one device, passed");
    }

    #[cfg(feature = "appkit-host")]
    pub fn appkit() {
        use mikui_graphics::appkit_host::{AppKitHost, NoHooks};
        use mikui_graphics::render::AppKitRenderer;
        use mikui_native::appkit::{AppKitEvent, AppKitWindow};

        let open = |title| {
            let window = AppKitWindow::new(title, [100.0, 100.0], [320.0, 200.0]);
            let own_class = unsafe { objc::report_visible(window.as_raw().as_ptr()) };
            assert!(!window.is_occluded());
            (window, own_class)
        };
        let (first, first_class) = open("First");
        let (second, second_class) = open("Second");
        {
            let app = app();
            let application = app.application_renderer().clone();
            let mut host = AppKitHost::new(&first, app).unwrap();
            first.request_redraw();
            host.handle(AppKitEvent::BeforeWaiting, &mut NoHooks)
                .unwrap();
            let built = pipelines(&application);

            let renderer = AppKitRenderer::for_appkit_in(&application, &second).unwrap();
            assert_eq!(Some(renderer.device()), application.device());
            assert_eq!(
                pipelines(&application),
                built,
                "AppKit: pipelines built again"
            );
            host.finish();
        }
        for (window, class) in [(&first, first_class), (&second, second_class)] {
            unsafe { objc::object_setClass(window.as_raw().as_ptr(), class) };
        }
        println!("macos_shared_renderer: AppKit windows share one device, passed");
    }

    #[cfg(feature = "appkit-host")]
    mod objc {
        use std::ffi::{c_char, c_void};
        use std::sync::OnceLock;

        type Id = *mut c_void;
        type Sel = *const c_void;

        #[link(name = "objc")]
        extern "C" {
            fn sel_registerName(name: *const c_char) -> Sel;
            fn object_getClass(object: Id) -> Id;
            pub fn object_setClass(object: Id, class: Id) -> Id;
            fn objc_allocateClassPair(superclass: Id, name: *const c_char, extra: usize) -> Id;
            fn objc_registerClassPair(class: Id);
            fn class_addMethod(
                class: Id,
                name: Sel,
                imp: *const c_void,
                types: *const c_char,
            ) -> i8;
        }

        /// NSWindowOcclusionStateVisible.
        unsafe extern "C" fn visible(_: Id, _: Sel) -> usize {
            1 << 1
        }

        /// The renderer refuses an occluded window, and these are never put on
        /// the screen. Returns the window's own class: AppKit observes the
        /// window by class, so give it back before the window closes.
        pub unsafe fn report_visible(window: Id) -> Id {
            static CLASS: OnceLock<usize> = OnceLock::new();
            let class = *CLASS.get_or_init(|| {
                let name = c"MikuiSharedRendererTestWindow".as_ptr();
                let class = objc_allocateClassPair(object_getClass(window), name, 0);
                assert!(!class.is_null());
                let selector = sel_registerName(c"occlusionState".as_ptr());
                class_addMethod(class, selector, visible as *const c_void, c"Q@:".as_ptr());
                objc_registerClassPair(class);
                class as usize
            });
            object_setClass(window, class as Id)
        }
    }
}

#[cfg(target_os = "macos")]
fn main() {
    let instance = wgpu::Instance::default();
    if let Err(error) = pollster::block_on(instance.request_adapter(&Default::default())) {
        println!("macos_shared_renderer: no GPU adapter ({error}); no checks ran");
        return;
    }
    // winit first: it needs to create the shared NSApplication itself.
    windows::winit();
    #[cfg(feature = "appkit-host")]
    windows::appkit();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("macos_shared_renderer: unsupported platform; no window checks ran");
}
