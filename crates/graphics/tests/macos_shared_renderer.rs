//! The shipped window owners keep the renderer state at application scope
//! (#1237): a second window of the application gets the first one's device and
//! builds no pipeline again, and every window goes on drawing after its device
//! is lost (#1422). Real windows, so it runs on the process main thread.

#[cfg(target_os = "macos")]
mod windows {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use mikui_graphics::render::{ApplicationRenderer, RenderOutcome, Renderer, SurfaceRenderer};
    use mikui_graphics::scene::{Scene, Text};
    use mikui_graphics::types::{Point, Rect, Size};
    use mikui_graphics::WgpuApp;
    use mikui_text::{BitmapTextSystem, TextSystem};
    use winit::application::ApplicationHandler;
    use winit::event::WindowEvent;
    use winit::event_loop::{ActiveEventLoop, EventLoop};
    use winit::window::{WindowAttributes, WindowId};

    fn scene() -> Scene {
        let mut scene = Scene::new(Size::new(320.0, 200.0));
        scene.text(Text {
            rect: Rect::new(Point::new(16.0, 16.0), Size::new(200.0, 24.0)),
            content: "Still here".into(),
            style: mikui_graphics::WgpuTheme::dark().body_style(),
        });
        scene
    }

    /// Loses the application's device in the middle of a frame.
    #[derive(Default)]
    struct FrameText {
        system: BitmapTextSystem,
        lose: AtomicBool,
        application: ApplicationRenderer,
    }

    impl TextSystem for FrameText {
        fn resolve_font(&self, query: &mikui_text::FontQuery) -> Option<mikui_text::FontId> {
            self.system.resolve_font(query)
        }

        fn register_font_bytes(
            &self,
            bytes: Arc<[u8]>,
            index: u32,
        ) -> Result<mikui_text::FontId, mikui_text::TextError> {
            self.system.register_font_bytes(bytes, index)
        }

        fn layout(
            &self,
            text: &str,
            spec: &mikui_text::LayoutSpec,
            max_width_px: Option<f32>,
        ) -> Vec<mikui_text::LayoutRun> {
            if self.lose.swap(false, Ordering::Relaxed) {
                self.application.__debug_lose_device();
            }
            self.system.layout(text, spec, max_width_px)
        }

        fn rasterize(
            &self,
            key: mikui_text::GlyphCacheKey,
        ) -> Result<mikui_text::GlyphImage, mikui_text::TextError> {
            self.system.rasterize(key)
        }

        fn glyph_outline(
            &self,
            key: &mikui_text::OutlineKey,
        ) -> Result<mikui_text::GlyphOutline, mikui_text::TextError> {
            self.system.glyph_outline(key)
        }

        fn sfnt_face(&self, font_id: mikui_text::FontId) -> Option<&mikui_text::SfntFace> {
            self.system.sfnt_face(font_id)
        }

        fn families(&self) -> Vec<String> {
            self.system.families()
        }
    }

    /// Draw until a frame is presented, when the renderer asks to be drawn.
    fn draw<W>(renderer: &mut SurfaceRenderer<'_, W>, text: &FrameText) {
        let end = Instant::now() + Duration::from_secs(20);
        while Instant::now() < end {
            match renderer.render(&scene(), text).unwrap() {
                RenderOutcome::Drawn => {
                    assert!(renderer.redraw_at().is_none());
                    return;
                }
                RenderOutcome::DeviceLost => {
                    let at = renderer.redraw_at().expect("no attempt is left");
                    std::thread::sleep(at.saturating_duration_since(Instant::now()));
                }
                _ => std::thread::sleep(Duration::from_millis(20)),
            }
        }
        panic!("the window does not draw");
    }

    /// The device is lost and nothing has drawn since.
    fn lose<W>(application: &ApplicationRenderer, renderer: &mut SurfaceRenderer<'_, W>) {
        application.__debug_lose_device();
        assert!(renderer.device().is_none() && renderer.queue().is_none());
        assert!(renderer.redraw_at().is_some_and(|at| at <= Instant::now()));
    }

    /// Three losses, each recovered from, on the same layers of the view.
    fn repeated_losses<W>(renderer: &mut SurfaceRenderer<'_, W>, text: &FrameText, view: objc::Id) {
        let application = &text.application;
        draw(renderer, text);
        // SAFETY: the view outlives the renderer drawing into it.
        let layers = unsafe { objc::sublayers(view) };
        assert!(layers > 0, "the surface added no layer to count");
        for _ in 0..3 {
            lose(application, renderer);
            let first = renderer.render(&scene(), text).unwrap();
            assert_eq!(first, RenderOutcome::DeviceLost);
            draw(renderer, text);
            assert_eq!(renderer.device(), application.device().as_ref());
        }
        // SAFETY: as above.
        assert_eq!(unsafe { objc::sublayers(view) }, layers);
    }

    /// A resize, a loss within a frame and a window that opens without a
    /// device.
    fn loss_cases<'w, W>(
        renderer: &mut SurfaceRenderer<'_, W>,
        text: &FrameText,
        open: impl FnOnce() -> SurfaceRenderer<'w, W>,
    ) {
        let application = &text.application;
        draw(renderer, text);

        lose(application, renderer);
        renderer.resize(400, 300);
        assert_eq!(renderer.size(), (400, 300));
        draw(renderer, text);

        text.lose.store(true, Ordering::Relaxed);
        let outcome = renderer.render(&scene(), text).unwrap();
        assert!(!text.lose.load(Ordering::Relaxed), "nothing was laid out");
        assert_eq!(outcome, RenderOutcome::DeviceLost, "lost within the frame");
        draw(renderer, text);

        application.__debug_refuse_devices(true);
        lose(application, renderer);
        assert_eq!(
            renderer.render(&scene(), text).unwrap(),
            RenderOutcome::DeviceLost
        );
        let mut second = open();
        assert!(second.device().is_none());
        assert_eq!(
            second.render(&scene(), text).unwrap(),
            RenderOutcome::DeviceLost
        );
        application.__debug_refuse_devices(false);
        draw(&mut second, text);
        draw(renderer, text);
        assert_eq!(second.device(), renderer.device());
        assert!(application.take_device_failure().is_none());
    }

    /// A new device that cannot serve a window leaves the window open.
    fn unserved_case<W>(renderer: &mut SurfaceRenderer<'_, W>, text: &FrameText) {
        let application = &text.application;
        draw(renderer, text);
        application.__debug_unserve_windows(true);
        lose(application, renderer);
        // The first frame lets the old device go, the next gets the new one.
        for attempted in [false, true, true] {
            let outcome = renderer.render(&scene(), text).unwrap();
            assert_eq!(outcome, RenderOutcome::DeviceLost);
            assert_eq!(
                renderer.redraw_at().is_none(),
                attempted,
                "frames asked for"
            );
        }
        assert!(application.device().is_some(), "the device is healthy");
        assert!(renderer.take_device_failure().is_some());
        assert!(renderer.take_device_failure().is_none());
        // The next device is tried again.
        application.__debug_unserve_windows(false);
        application.__debug_lose_device();
        draw(renderer, text);
    }

    /// A surface that a healthy device refuses to configure, here for its
    /// size, leaves the window open, also when it is refused twice. The size is
    /// not fitted to the device here, so that the surface gets it.
    fn refused_surface_case<W>(renderer: &mut SurfaceRenderer<'_, W>, text: &FrameText) {
        let application = &text.application;
        let told_once = |renderer: &mut SurfaceRenderer<'_, W>| {
            assert_eq!(
                renderer.render(&scene(), text).unwrap(),
                RenderOutcome::DeviceLost
            );
            assert!(renderer.redraw_at().is_none(), "frames are asked for");
            assert!(application.device().is_some(), "the device is healthy");
            let reason = renderer.take_device_failure().expect("not told");
            assert!(reason.contains("maximum supported texture size"));
            assert!(renderer.take_device_failure().is_none());
        };
        draw(renderer, text);
        application.__debug_fit_windows(false);
        let limits = renderer.device().unwrap().limits();
        let too_wide = limits.max_texture_dimension_2d + 1;

        // On the new device, as the window is built again.
        lose(application, renderer);
        renderer.resize(too_wide, 200);
        let first = renderer.render(&scene(), text).unwrap();
        assert_eq!(first, RenderOutcome::DeviceLost);
        told_once(renderer);
        renderer.resize(320, 200);
        application.__debug_lose_device();
        draw(renderer, text);

        // On the device the window draws with.
        renderer.resize(too_wide, 200);
        told_once(renderer);
        renderer.resize(320, 200);
        application.__debug_lose_device();
        draw(renderer, text);
        application.__debug_fit_windows(true);
    }

    /// A window one pixel wider than the largest texture is drawn, and keeps
    /// its own size.
    fn oversized_window_case<W>(renderer: &mut SurfaceRenderer<'_, W>, text: &FrameText) {
        let application = &text.application;
        draw(renderer, text);
        let limits = renderer.device().unwrap().limits();
        let too_wide = limits.max_texture_dimension_2d + 1;
        let drawn = |renderer: &mut SurfaceRenderer<'_, W>| {
            let outcome = renderer.render(&scene(), text).unwrap();
            assert_eq!(outcome, RenderOutcome::Drawn);
            assert_eq!(renderer.size(), (too_wide, 200));
            assert!(renderer.take_device_failure().is_none());
        };

        // On the device the window draws with.
        renderer.resize(too_wide, 200);
        drawn(renderer);
        // On the new device, as the window is built again.
        lose(application, renderer);
        draw(renderer, text);
        drawn(renderer);
        renderer.resize(320, 200);
        draw(renderer, text);
    }

    /// A renderer on another thread is resized while the main thread waits for
    /// it: nothing in it may ask the window, which only the main thread answers.
    fn worker_case(mut renderer: Renderer) -> Renderer {
        let limits = renderer.device().unwrap().limits();
        let too_wide = limits.max_texture_dimension_2d + 1;
        let (done, wait) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            renderer.resize(400, 300);
            assert_eq!(renderer.size(), (400, 300));
            renderer.resize(too_wide, 200);
            assert_eq!(renderer.size(), (too_wide, 200));
            renderer.resize(320, 200);
            done.send(renderer).unwrap();
        });
        // No join: a worker that waits for this thread would never end.
        wait.recv_timeout(Duration::from_secs(20))
            .expect("the renderer waits for the main thread")
    }

    /// A device that the host destroys is reported by nothing until it is
    /// polled, which a lost device never is.
    fn destroyed_cases<'w, W>(
        first: impl Fn(&ApplicationRenderer) -> SurfaceRenderer<'w, W>,
        second: impl Fn(&ApplicationRenderer) -> SurfaceRenderer<'w, W>,
    ) {
        let case = |act: &dyn Fn(&mut SurfaceRenderer<'w, W>, &FrameText)| {
            let text = FrameText::default();
            let mut renderer = first(&text.application);
            draw(&mut renderer, &text);
            renderer.device().unwrap().destroy();
            act(&mut renderer, &text);
            draw(&mut renderer, &text);
        };
        case(&|renderer, text| {
            let outcome = renderer.render(&scene(), text).unwrap();
            assert_eq!(outcome, RenderOutcome::DeviceLost);
        });
        case(&|renderer, _| {
            renderer.resize(400, 300);
            assert!(renderer.device().is_none());
        });
        case(&|_, text| draw(&mut second(&text.application), text));
    }

    /// A hidden winit window that says it is visible, and its view.
    struct Hidden {
        window: Arc<winit::window::Window>,
        view: objc::Id,
        native: objc::Id,
        class: objc::Id,
    }

    impl Hidden {
        fn open(event_loop: &ActiveEventLoop) -> Self {
            use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

            let window = event_loop
                .create_window(WindowAttributes::default().with_visible(false))
                .unwrap();
            let RawWindowHandle::AppKit(handle) = window.window_handle().unwrap().as_raw() else {
                panic!("not an AppKit window");
            };
            let view = handle.ns_view.as_ptr();
            // SAFETY: the view of a window that is open.
            let native = unsafe { objc::window_of(view) };
            // SAFETY: an NSWindow, whose class is given back on drop.
            let class = unsafe { objc::report_visible(native) };
            Self {
                window: Arc::new(window),
                view,
                native,
                class,
            }
        }

        fn renderer(&self, application: &ApplicationRenderer) -> Renderer {
            pollster::block_on(Renderer::new_in(application, self.window.clone(), false)).unwrap()
        }
    }

    impl Drop for Hidden {
        fn drop(&mut self) {
            // SAFETY: AppKit observes the window by class.
            unsafe { objc::object_setClass(self.native, self.class) };
        }
    }

    fn winit_losses(event_loop: &ActiveEventLoop) {
        let (first, second) = (Hidden::open(event_loop), Hidden::open(event_loop));
        let text = FrameText::default();
        let mut renderer = first.renderer(&text.application);
        repeated_losses(&mut renderer, &text, first.view);
        drop(renderer);

        // An application of its own, with all its attempts.
        let text = FrameText::default();
        let mut renderer = first.renderer(&text.application);
        loss_cases(&mut renderer, &text, || second.renderer(&text.application));
        drop(renderer);
        let text = FrameText::default();
        unserved_case(&mut first.renderer(&text.application), &text);
        let text = FrameText::default();
        refused_surface_case(&mut first.renderer(&text.application), &text);
        oversized_window_case(&mut first.renderer(&text.application), &text);
        let text = FrameText::default();
        let mut renderer = worker_case(first.renderer(&text.application));
        draw(&mut renderer, &text);
        drop(renderer);
        destroyed_cases(
            |application| first.renderer(application),
            |application| second.renderer(application),
        );
    }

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
            mikui_graphics::winit_loop::WinitLoop::resumed(&mut self.app, event_loop);
            let application = self.app.application_renderer();
            let built = pipelines(application);

            let window = event_loop
                .create_window(WindowAttributes::default().with_visible(false))
                .unwrap();
            let second =
                pollster::block_on(Renderer::new_in(application, Arc::new(window), false)).unwrap();
            assert_eq!(second.device(), application.device().as_ref());
            assert_eq!(
                pipelines(application),
                built,
                "winit: pipelines built again"
            );
            drop(second);
            // An occluded window's turn lets the lost device go.
            let application = application.clone();
            let id = WindowId::dummy();
            mikui_graphics::winit_loop::WinitLoop::window_event(
                &mut self.app,
                event_loop,
                id,
                WindowEvent::Occluded(true),
            );
            let held = application.__debug_held_device();
            application.__debug_lose_device();
            assert!(held.upgrade().is_some());
            mikui_graphics::winit_loop::WinitLoop::about_to_wait(&mut self.app, event_loop);
            assert!(held.upgrade().is_none(), "winit: the old device is held");
            assert!(application.device().is_none(), "an attempt was made");
            winit_losses(event_loop);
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
        println!("macos_shared_renderer: winit windows share and recover one device, passed");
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
            assert_eq!(renderer.device(), application.device().as_ref());
            assert_eq!(
                pipelines(&application),
                built,
                "AppKit: pipelines built again"
            );
            host.finish();
        }
        {
            let view = |window: &AppKitWindow| window.content_view().as_raw().as_ptr().cast();
            fn renderer_of<'w>(
                application: &ApplicationRenderer,
                window: &'w AppKitWindow,
            ) -> AppKitRenderer<'w> {
                AppKitRenderer::for_appkit_in(application, window).unwrap()
            }
            let text = FrameText::default();
            let mut renderer = renderer_of(&text.application, &first);
            repeated_losses(&mut renderer, &text, view(&first));
            drop(renderer);

            let text = FrameText::default();
            let mut renderer = renderer_of(&text.application, &first);
            loss_cases(&mut renderer, &text, || {
                renderer_of(&text.application, &second)
            });
            drop(renderer);
            let text = FrameText::default();
            unserved_case(&mut renderer_of(&text.application, &first), &text);
            let text = FrameText::default();
            refused_surface_case(&mut renderer_of(&text.application, &first), &text);
            oversized_window_case(&mut renderer_of(&text.application, &first), &text);
            destroyed_cases(
                |application| renderer_of(application, &first),
                |application| renderer_of(application, &second),
            );
        }
        appkit_host_losses(&first, first_class, &second);
        for (window, class) in [(&first, first_class), (&second, second_class)] {
            unsafe { objc::object_setClass(window.as_raw().as_ptr(), class) };
        }
        println!("macos_shared_renderer: AppKit windows share and recover one device, passed");
    }

    /// Counts the frames the host published.
    #[cfg(feature = "appkit-host")]
    #[derive(Default)]
    struct Published(usize);

    #[cfg(feature = "appkit-host")]
    impl mikui_graphics::appkit_host::AppKitHooks for Published {
        fn after_frame(&mut self, _: &mikui_native::appkit::AppKitWindow, published: bool) {
            self.0 += usize::from(published);
        }
    }

    /// Losses under the owned AppKit host, which sees only its loop's events.
    #[cfg(feature = "appkit-host")]
    fn appkit_host_losses(
        window: &mikui_native::appkit::AppKitWindow,
        own_class: objc::Id,
        second: &mikui_native::appkit::AppKitWindow,
    ) {
        use mikui_graphics::appkit_host::AppKitHost;
        use mikui_graphics::render::AppKitRenderer;
        use mikui_native::appkit::AppKitEvent;

        let told = std::rc::Rc::new(std::cell::Cell::new(0));
        let count = std::rc::Rc::clone(&told);
        let app = mikui_graphics::prelude::Mikui::new()
            .unwrap()
            .child(mikui_core::components::TextField::new("Still here"))
            .on_graphics_lost(move |_| count.set(count.get() + 1))
            .into_app();
        let application = app.application_renderer().clone();
        let mut host = AppKitHost::new(window, app).unwrap();
        let mut frames = Published::default();

        let mut turn = |frames: &mut Published| {
            host.handle(AppKitEvent::BeforeWaiting, frames).unwrap();
            std::thread::sleep(Duration::from_millis(5));
        };
        let until_published = |turn: &mut dyn FnMut(&mut Published), frames: &mut Published| {
            let before = frames.0;
            for _ in 0..2000 {
                turn(frames);
                if frames.0 > before {
                    return;
                }
            }
            panic!("the host does not draw");
        };
        window.request_redraw();
        until_published(&mut turn, &mut frames);

        // By itself: nothing here asks for a frame.
        application.__debug_lose_device();
        until_published(&mut turn, &mut frames);

        // Occluded, its turn only lets the lost device go.
        // SAFETY: the class the window had.
        unsafe { objc::object_setClass(window.as_raw().as_ptr(), own_class) };
        assert!(window.is_occluded());
        let held = application.__debug_held_device();
        application.__debug_lose_device();
        assert!(held.upgrade().is_some());
        turn(&mut frames);
        assert!(held.upgrade().is_none(), "AppKit: the old device is held");
        assert!(application.device().is_none(), "an attempt was made");
        // SAFETY: as when the window was opened.
        unsafe { objc::report_visible(window.as_raw().as_ptr()) };
        window.request_redraw();
        until_published(&mut turn, &mut frames);

        // A new device that cannot serve the window is told of once, and the
        // window stays open and idle.
        application.__debug_unserve_windows(true);
        application.__debug_lose_device();
        let end = Instant::now() + Duration::from_secs(20);
        while told.get() == 0 {
            assert!(Instant::now() < end, "the application is not told");
            turn(&mut frames);
        }
        window.take_redraw_request();
        for _ in 0..20 {
            turn(&mut frames);
            assert!(!window.take_redraw_request(), "frames are still asked for");
        }
        assert_eq!(told.get(), 1);
        application.__debug_unserve_windows(false);
        application.__debug_lose_device();
        until_published(&mut turn, &mut frames);

        // Told once, after which the window is idle.
        application.__debug_refuse_devices(true);
        application.__debug_lose_device();
        let end = Instant::now() + Duration::from_secs(20);
        while told.get() == 1 {
            assert!(Instant::now() < end, "the application is not told");
            turn(&mut frames);
        }
        window.take_redraw_request();
        for _ in 0..20 {
            turn(&mut frames);
            assert!(!window.take_redraw_request(), "frames are still asked for");
        }
        assert_eq!(told.get(), 2);

        // A window that opens tries again, and its device is one of its own.
        application.__debug_refuse_devices(false);
        drop(AppKitRenderer::for_appkit_in(&application, second).unwrap());
        application.__debug_refuse_devices(true);
        application.__debug_lose_device();
        assert!(application.take_device_failure().is_some(), "told again");

        // With every attempt used, a window that opens brings a device.
        application.__debug_refuse_devices(false);
        drop(AppKitRenderer::for_appkit_in(&application, second).unwrap());
        window.request_redraw();
        until_published(&mut turn, &mut frames);

        // Closed while lost, it stays closed and its device is let go.
        let held = application.__debug_held_device();
        application.__debug_lose_device();
        assert!(held.upgrade().is_some());
        window.close();
        for _ in 0..20 {
            turn(&mut frames);
        }
        assert!(
            held.upgrade().is_none(),
            "the closed window holds the device"
        );
        assert!(window.is_closed() && application.device().is_none());
        host.finish();
    }

    /// Losses under AppKit's own loop, which sleeps unless the window that
    /// lost its device asked to be woken. Nothing else brings a turn.
    #[cfg(feature = "appkit-host")]
    pub fn appkit_loop() {
        use mikui_graphics::appkit::AppKitTextWindow;
        use mikui_graphics::appkit_host::AppKitHost;
        use mikui_native::appkit::{AppKitApplication, AppKitEvent, AppKitWindow};

        fn kick(window: &AppKitWindow) {
            window.request_redraw();
            window.wake_for_retry();
        }

        /// Refuse the first attempt, so that only a timer brings the next.
        fn lose_and_refuse(application: &ApplicationRenderer, window: &AppKitWindow) {
            application.__debug_refuse_devices(true);
            application.__debug_lose_device();
            let application = application.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(200));
                application.__debug_refuse_devices(false);
            });
            kick(window);
        }

        let done = Arc::new(AtomicBool::new(false));
        let watched = done.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(30));
            if !watched.load(Ordering::Relaxed) {
                eprintln!("macos_shared_renderer: a lost window slept for ever");
                std::process::abort();
            }
        });

        let loop_ = AppKitApplication::launch().unwrap();
        let window = AppKitWindow::new("Loop", [100.0, 100.0], [320.0, 200.0]);
        // SAFETY: a window that is open, the only one of this process.
        unsafe { objc::report_class_visible(window.as_raw().as_ptr()) };
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("Still here"));
        let app = mikui_graphics::prelude::Mikui::from_core(core)
            .unwrap()
            .into_app();
        let host_application = app.application_renderer().clone();
        let mut host = Some(AppKitHost::new(&window, app).unwrap());
        let mut frames = Published::default();
        let mut tree = mikui_runtime::AppTree::new();
        tree.push_text_field(tree.root(), "Still here", "", "", false, false, None)
            .unwrap();
        let mut tree = Some(tree);
        let mut text: Option<AppKitTextWindow<'_>> = None;
        let mut step = 0;
        let mut before = 0;
        let mut drawn = 0;
        // AppKit may observe a window that is shown, which changes its class.
        // SAFETY: the window is open, and the observer is removed below.
        let observer = unsafe { objc::observe(window.as_raw().as_ptr()) };
        kick(&window);
        loop_.run(&window, |event| {
            // An owner is only driven when something asked for a redraw, so
            // that no stray event of the desktop stands in for its timer.
            if !matches!(event, AppKitEvent::BeforeWaiting) || !window.take_redraw_request() {
                return;
            }
            window.request_redraw();
            if let Some(owner) = host.as_mut() {
                owner.handle(event, &mut frames).unwrap();
                match step {
                    0 if frames.0 > 0 => {
                        before = frames.0;
                        lose_and_refuse(&host_application, &window);
                        step = 1;
                    }
                    1 if frames.0 > before => {
                        owner.finish();
                        host = None;
                        text = Some(AppKitTextWindow::new(&window, tree.take().unwrap(), 1.0));
                        kick(&window);
                        step = 2;
                    }
                    _ => {}
                }
                return;
            }
            let owner = text.as_mut().unwrap();
            if step == 3 {
                // Lost within a frame: nothing but the window asks again.
                let frame_text = FrameText {
                    application: owner.__debug_application_renderer().unwrap(),
                    ..FrameText::default()
                };
                frame_text.lose.store(true, Ordering::Relaxed);
                let presented = owner
                    .__debug_draw_with(|renderer, scene, _| {
                        let outcome = renderer.render(scene, &frame_text)?;
                        assert_eq!(outcome, RenderOutcome::DeviceLost);
                        Ok(outcome)
                    })
                    .unwrap();
                assert!(!presented && !frame_text.lose.load(Ordering::Relaxed));
                step = 4;
                return;
            }
            drawn += usize::from(owner.handle(event).unwrap());
            match step {
                2 if drawn > 0 => {
                    before = drawn;
                    kick(&window);
                    step = 3;
                }
                4 if drawn > before => {
                    before = drawn;
                    let application = owner.__debug_application_renderer().unwrap();
                    lose_and_refuse(&application, &window);
                    step = 5;
                }
                5 if drawn > before => {
                    done.store(true, Ordering::Relaxed);
                    window.close();
                }
                _ => {}
            }
        });
        assert!(done.load(Ordering::Relaxed), "closed at step {step}");
        // SAFETY: observed above, and its owner still holds the window.
        unsafe { objc::stop_observing(window.as_raw().as_ptr(), observer) };
        println!("macos_shared_renderer: lost windows wake AppKit's loop, passed");
    }

    mod objc {
        use std::ffi::{c_char, c_void, CStr, CString};

        pub type Id = *mut c_void;
        type Sel = *const c_void;

        #[link(name = "objc")]
        extern "C" {
            fn sel_registerName(name: *const c_char) -> Sel;
            fn object_getClass(object: Id) -> Id;
            pub fn object_setClass(object: Id, class: Id) -> Id;
            fn class_getName(class: Id) -> *const c_char;
            fn objc_getClass(name: *const c_char) -> Id;
            fn objc_allocateClassPair(superclass: Id, name: *const c_char, extra: usize) -> Id;
            fn objc_registerClassPair(class: Id);
            fn class_addMethod(
                class: Id,
                name: Sel,
                imp: *const c_void,
                types: *const c_char,
            ) -> i8;
            fn objc_msgSend();
        }

        /// A message without arguments, whose answer is a pointer or a count.
        unsafe fn send(object: Id, name: &CStr) -> Id {
            let send: unsafe extern "C" fn(Id, Sel) -> Id =
                std::mem::transmute(objc_msgSend as *const c_void);
            send(object, sel_registerName(name.as_ptr()))
        }

        pub unsafe fn window_of(view: Id) -> Id {
            send(view, c"window")
        }

        /// The layers a surface may have added to `view`.
        pub unsafe fn sublayers(view: Id) -> usize {
            send(send(send(view, c"layer"), c"sublayers"), c"count") as usize
        }

        #[cfg(feature = "appkit-host")]
        unsafe fn title_key() -> Id {
            let make: unsafe extern "C" fn(Id, Sel, *const c_char) -> Id =
                std::mem::transmute(objc_msgSend as *const c_void);
            make(
                objc_getClass(c"NSString".as_ptr()),
                sel_registerName(c"stringWithUTF8String:".as_ptr()),
                c"title".as_ptr(),
            )
        }

        /// Observe the window's title, which does not change here. Returns
        /// the observer.
        #[cfg(feature = "appkit-host")]
        pub unsafe fn observe(window: Id) -> Id {
            let observer = send(objc_getClass(c"NSObject".as_ptr()), c"new");
            let add: unsafe extern "C" fn(Id, Sel, Id, Id, usize, Id) =
                std::mem::transmute(objc_msgSend as *const c_void);
            add(
                window,
                sel_registerName(c"addObserver:forKeyPath:options:context:".as_ptr()),
                observer,
                title_key(),
                0,
                std::ptr::null_mut(),
            );
            observer
        }

        /// Raises when the window no longer has the class that observing it
        /// gave it.
        #[cfg(feature = "appkit-host")]
        pub unsafe fn stop_observing(window: Id, observer: Id) {
            let remove: unsafe extern "C" fn(Id, Sel, Id, Id) =
                std::mem::transmute(objc_msgSend as *const c_void);
            remove(
                window,
                sel_registerName(c"removeObserver:forKeyPath:".as_ptr()),
                observer,
                title_key(),
            );
            send(observer, c"release");
        }

        /// NSWindowOcclusionStateVisible.
        unsafe extern "C" fn visible(_: Id, _: Sel) -> usize {
            1 << 1
        }

        /// As [`report_visible`], for every window of the class and for good.
        /// A window that is shown needs this one: AppKit gives a window that
        /// it observes another class, which must stay until it is let go.
        #[cfg(feature = "appkit-host")]
        pub unsafe fn report_class_visible(window: Id) {
            // Not `object_getClass`, which gives the class of the observing.
            let class = send(window, c"class");
            let selector = sel_registerName(c"occlusionState".as_ptr());
            let added = class_addMethod(class, selector, visible as *const c_void, c"Q@:".as_ptr());
            assert!(added != 0, "the class has an occlusionState of its own");
        }

        /// The renderer refuses an occluded window, and these are never put on
        /// the screen. Returns the window's own class: AppKit observes the
        /// window by class, so give it back before the window closes.
        pub unsafe fn report_visible(window: Id) -> Id {
            let own = object_getClass(window);
            let own_name = CStr::from_ptr(class_getName(own)).to_string_lossy();
            let name = CString::new(format!("MikuiVisible{own_name}")).unwrap();
            let mut class = objc_getClass(name.as_ptr());
            if class.is_null() {
                class = objc_allocateClassPair(own, name.as_ptr(), 0);
                assert!(!class.is_null());
                let selector = sel_registerName(c"occlusionState".as_ptr());
                class_addMethod(class, selector, visible as *const c_void, c"Q@:".as_ptr());
                objc_registerClassPair(class);
            }
            object_setClass(window, class)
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
    // In a process of its own: AppKit's loop cannot run beside what winit
    // leaves in the application.
    #[cfg(feature = "appkit-host")]
    if std::env::var_os(LOOP).is_some() {
        windows::appkit_loop();
        return;
    }
    // winit first: it needs to create the shared NSApplication itself.
    windows::winit();
    #[cfg(feature = "appkit-host")]
    {
        windows::appkit();
        let status = std::process::Command::new(std::env::current_exe().expect("this binary"))
            .env(LOOP, "1")
            .status()
            .expect("a child process");
        assert!(status.success(), "the case on AppKit's loop: {status}");
    }
}

/// Names the process that runs AppKit's own loop.
#[cfg(all(target_os = "macos", feature = "appkit-host"))]
const LOOP: &str = "MIKUI_SHARED_RENDERER_LOOP";

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("macos_shared_renderer: unsupported platform; no window checks ran");
}
