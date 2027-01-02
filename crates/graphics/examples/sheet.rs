//! Public native Sheet recipe using the same Scene/InputRouter APIs available
//! to WebGPU hosts. `cargo run -p mikui-graphics --example sheet --locked`.
//! With `--features offscreen -- --capture`, run deterministic input acceptance
//! and actual GPU readback instead of opening a window. No OS input injection.
#[cfg(target_arch = "wasm32")]
fn main() {}
#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    native::run()
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use mikui_core::{headless::Sheet, overlay::Side};
    use mikui_graphics::{
        components::{button, label},
        input_router::{router_key_from_dom_code, InputRouter},
        sheet::WgpuSheet,
        ButtonSize, ButtonState, ButtonVariant, CornerRadii, HitTestEntry, Point, Rect, Scene,
        Size, TextVariant, WgpuApp, WgpuTheme,
    };
    use mikui_runtime::NodeId;
    use winit::{
        application::ApplicationHandler,
        event::{ElementState, MouseButton, WindowEvent},
        event_loop::{ActiveEventLoop, EventLoop},
        keyboard::{Key, NamedKey},
        window::WindowId,
    };
    fn node(index: u32) -> NodeId {
        NodeId::from_raw(index, 0)
    }
    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::new(Point::new(x, y), Size::new(w, h))
    }

    struct Recipe {
        sheet: WgpuSheet,
        router: InputRouter,
        viewport: Size,
        hits: Vec<HitTestEntry>,
        focus: Option<NodeId>,
        actions: usize,
        disabled: bool,
        trigger: Option<NodeId>,
    }
    impl Recipe {
        fn new(side: Side) -> Self {
            Self {
                sheet: WgpuSheet::new(node(1), Sheet::new().side(side).extent(320.0)),
                router: InputRouter::new(),
                viewport: Size::new(800.0, 600.0),
                hits: Vec::new(),
                focus: Some(node(2)),
                actions: 0,
                disabled: false,
                trigger: None,
            }
        }
        fn open(&mut self, trigger: Option<NodeId>) {
            if !self.sheet.is_open() {
                self.trigger = trigger;
            }
            self.sheet.open(
                &mut self.router,
                Rect::new(Point::new(0.0, 0.0), self.viewport),
                self.trigger,
                vec![node(3), node(4)],
            );
            self.focus = self.router.trapped_focus_node();
        }
        fn close(&mut self) {
            if let Some(result) = self.sheet.close(&mut self.router) {
                self.focus = result.refocus.filter(|n| *n == node(2) && !self.disabled);
            }
        }
        fn sync(&mut self) {
            if let Some(result) = self.sheet.sync_after_route(&mut self.router) {
                self.focus = result.refocus.filter(|n| *n == node(2) && !self.disabled);
            } else if self.sheet.is_open() {
                self.focus = self.router.trapped_focus_node();
            }
        }
        fn activate(&mut self, id: NodeId) {
            if self.sheet.is_open() {
                if id == node(3) {
                    self.close();
                } else if id == node(4) {
                    self.actions += 1;
                }
            } else if id == node(2) && !self.sheet.trigger_disabled() {
                self.open(Some(id));
            }
        }
        fn key(&mut self, code: &str, pressed: bool, repeat: bool) {
            let was_open = self.sheet.is_open();
            self.router
                .route_keyboard(router_key_from_dom_code(code), pressed, repeat, &self.hits);
            self.sync();
            // Activation belongs to the host. A fresh press fires once;
            // repeats/releases never activate a newly exposed host control.
            if pressed && !repeat && matches!(code, "Enter" | "Space") {
                if let Some(focus) = self.focus.filter(|_| was_open == self.sheet.is_open()) {
                    self.activate(focus);
                }
            }
        }
        fn pointer(&mut self, point: Point, pressed: bool) {
            self.router
                .route_cursor_moved(point.x as f64, point.y as f64);
            let outcome = self.router.route_pointer_input(pressed, &self.hits, 1.0);
            self.sync();
            if let Some(click) = outcome.click {
                self.router.notify_focus_moved(Some(click.node));
                self.focus = Some(click.node);
                self.activate(click.node);
            }
        }
        fn paint_button(
            &mut self,
            scene: &mut Scene,
            bounds: Rect,
            id: NodeId,
            text: &str,
            disabled: bool,
            clip: Option<Rect>,
        ) {
            let theme = WgpuTheme::default();
            button(
                scene,
                bounds,
                text,
                ButtonVariant::Outline,
                ButtonSize::Default,
                ButtonState::Idle,
                disabled,
                self.focus == Some(id),
                &theme,
                false,
            );
            let visible = bounds.size.width > 0.0
                && bounds.size.height > 0.0
                && clip.is_none_or(|clip| {
                    bounds.origin.x >= clip.origin.x
                        && bounds.origin.y >= clip.origin.y
                        && bounds.origin.x + bounds.size.width <= clip.origin.x + clip.size.width
                        && bounds.origin.y + bounds.size.height <= clip.origin.y + clip.size.height
                });
            if !visible {
                return;
            }
            self.hits.push(HitTestEntry {
                node: id,
                rect: bounds,
                action: None,
                disabled,
                corner_radii: CornerRadii::all(0.0),
                clip_rect: clip,
                rounded_clip: None,
                value_rect: None,
                transform: None,
            });
        }
        fn paint(&mut self) -> Scene {
            self.hits.clear();
            let mut scene = Scene::new(self.viewport);
            let theme = WgpuTheme::default();
            label(&mut scene,rect(24.0,20.0,600.0,90.0),format!("Sheet settings | saved {} times\nEnter/Space: open; D: disable trigger; O: open without trigger",self.actions),theme.text_style(TextVariant::Body));
            self.paint_button(
                &mut scene,
                rect(24.0, 120.0, 180.0, 44.0),
                node(2),
                "Open settings",
                self.disabled,
                None,
            );
            if self.sheet.is_open() {
                // Refresh against resize without replacing retained focus.
                self.open(self.trigger);
                if let Some(body) = self.sheet.paint(&mut scene, "Settings", &theme) {
                    scene.push_clip(body);
                    self.paint_button(
                        &mut scene,
                        rect(
                            body.origin.x,
                            body.origin.y,
                            body.size.width.min(180.0),
                            40.0,
                        ),
                        node(3),
                        "Close",
                        false,
                        Some(body),
                    );
                    self.paint_button(
                        &mut scene,
                        rect(
                            body.origin.x,
                            body.origin.y + 52.0,
                            body.size.width.min(180.0),
                            40.0,
                        ),
                        node(4),
                        "Save (keep open)",
                        false,
                        Some(body),
                    );
                    scene.pop_clip();
                }
            }
            if self.sheet.is_open() {
                let owned = self
                    .hits
                    .iter()
                    .filter(|h| h.node == node(3) || h.node == node(4))
                    .map(|h| h.node)
                    .collect();
                self.sheet.open(
                    &mut self.router,
                    Rect::new(Point::new(0.0, 0.0), self.viewport),
                    self.trigger,
                    owned,
                );
                self.focus = self.router.trapped_focus_node();
            }
            scene
        }
    }
    impl Drop for Recipe {
        fn drop(&mut self) {
            self.sheet.close(&mut self.router);
        }
    }

    struct Host {
        app: WgpuApp,
        recipe: Recipe,
        cursor: Option<Point>,
    }
    impl ApplicationHandler for Host {
        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            mikui_graphics::winit_loop::WinitLoop::resumed(&mut self.app, event_loop);
        }
        fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
            match &event {
                WindowEvent::CursorMoved { position, .. } => {
                    let scale = self
                        .app
                        .renderer()
                        .map_or(1.0, |r| r.size().0 as f32 / self.app.scene().viewport.width);
                    self.cursor = Some(Point::new(
                        position.x as f32 / scale,
                        position.y as f32 / scale,
                    ));
                }
                WindowEvent::MouseInput {
                    state,
                    button: MouseButton::Left,
                    ..
                } => {
                    if let Some(point) = self.cursor {
                        self.recipe.pointer(point, *state == ElementState::Pressed);
                    }
                }
                WindowEvent::CursorLeft { .. } => {
                    self.cursor = None;
                    self.recipe.router.route_cursor_left();
                }
                WindowEvent::Focused(false) => {
                    self.cursor = None;
                    self.recipe.router.route_focus_lost();
                }
                WindowEvent::ModifiersChanged(mods) => {
                    self.recipe
                        .router
                        .route_modifiers_changed(mods.state().shift_key());
                }
                WindowEvent::KeyboardInput {
                    event,
                    is_synthetic: false,
                    ..
                } => {
                    let code = match &event.logical_key {
                        Key::Named(NamedKey::Tab) => Some("Tab"),
                        Key::Named(NamedKey::Escape) => Some("Escape"),
                        Key::Named(NamedKey::Enter) => Some("Enter"),
                        Key::Named(NamedKey::Space) => Some("Space"),
                        Key::Character(s) if s == " " => Some("Space"),
                        _ => None,
                    };
                    if let Some(code) = code {
                        self.recipe
                            .key(code, event.state == ElementState::Pressed, event.repeat);
                    } else if event.state == ElementState::Pressed
                        && !event.repeat
                        && !self.recipe.sheet.is_open()
                    {
                        if let Key::Character(s) = &event.logical_key {
                            if s.eq_ignore_ascii_case("d") {
                                self.recipe.disabled = !self.recipe.disabled;
                                self.recipe.sheet.set_trigger_disabled(self.recipe.disabled);
                            }
                            if s.eq_ignore_ascii_case("o") {
                                self.recipe.open(None);
                            }
                        }
                    }
                }
                WindowEvent::CloseRequested => self.recipe.close(),
                _ => {}
            }
            let redraw = !matches!(event, WindowEvent::RedrawRequested);
            mikui_graphics::winit_loop::WinitLoop::window_event(
                &mut self.app,
                event_loop,
                id,
                event,
            );
            self.recipe.viewport = self.app.scene().viewport;
            self.app.set_scene(self.recipe.paint());
            if redraw {
                self.app.request_redraw();
            }
        }
        fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
            mikui_graphics::winit_loop::WinitLoop::about_to_wait(&mut self.app, event_loop);
        }
    }

    pub fn run() -> Result<(), Box<dyn std::error::Error>> {
        #[cfg(feature = "offscreen")]
        if std::env::args().any(|arg| arg == "--capture") {
            return capture();
        }
        let mut recipe = Recipe::new(Side::Right);
        let app = WgpuApp::new(recipe.paint()).with_window_title("Sheet settings");
        EventLoop::new()?.run_app(&mut Host {
            app,
            recipe,
            cursor: None,
        })?;
        Ok(())
    }

    #[cfg(feature = "offscreen")]
    fn capture() -> Result<(), Box<dyn std::error::Error>> {
        use mikui_graphics::{capture_scene_rgba, OffscreenRenderer};
        use mikui_text::BitmapTextSystem;
        let backend = if cfg!(target_os = "macos") {
            wgpu::Backends::METAL
        } else {
            wgpu::Backends::VULKAN
        };
        let gpu = OffscreenRenderer::with_backends(backend, 800, 600)?;
        if cfg!(target_os = "macos") {
            assert_eq!(gpu.adapter_info().backend, wgpu::Backend::Metal);
        }
        let out = std::path::Path::new(if cfg!(feature = "slug") {
            "target/sheet-native/slug"
        } else {
            "target/sheet-native/bitmap"
        });
        std::fs::create_dir_all(out)?;
        println!("Actual adapter: {:?}", gpu.adapter_info());
        let mut cases = Vec::new();
        for (name, side) in [
            ("right", Side::Right),
            ("left", Side::Left),
            ("top", Side::Top),
            ("bottom", Side::Bottom),
        ] {
            let mut recipe = Recipe::new(side);
            recipe.paint();
            recipe.open(Some(node(2)));
            let scene = recipe.paint();
            assert_eq!(recipe.focus, Some(node(3)));
            let panel = recipe.sheet.panel_rect().unwrap();
            let expected = match side {
                Side::Right => rect(480.0, 0.0, 320.0, 600.0),
                Side::Left => rect(0.0, 0.0, 320.0, 600.0),
                Side::Top => rect(0.0, 0.0, 800.0, 320.0),
                Side::Bottom => rect(0.0, 280.0, 800.0, 320.0),
            };
            assert_eq!(panel, expected);
            let rgba = capture_scene_rgba(&gpu, &scene, &BitmapTextSystem, None)?;
            // Read back panel/background pixels away from text and borders.
            let pixel = |x: usize, y: usize| &rgba[(y * 800 + x) * 4..(y * 800 + x) * 4 + 3];
            let inside = pixel(
                (panel.origin.x + panel.size.width - 20.0) as usize,
                (panel.origin.y + panel.size.height - 20.0) as usize,
            );
            let outside = if panel.origin.x > 0.0 || panel.origin.y > 0.0 {
                pixel(10, 10)
            } else {
                pixel(790, 590)
            };
            assert_ne!(
                inside, outside,
                "panel and scrim must produce different pixels"
            );
            let mut png = png::Encoder::new(
                std::fs::File::create(out.join(format!("{name}.png")))?,
                800,
                600,
            );
            png.set_color(png::ColorType::Rgba);
            png.set_depth(png::BitDepth::Eight);
            png.write_header()?.write_image_data(&rgba)?;
            recipe.key("Tab", true, false);
            recipe.key("Tab", false, false);
            assert_eq!(recipe.focus, Some(node(4)));
            recipe.key("Enter", true, false);
            recipe.key("Enter", true, true);
            recipe.key("Enter", false, false);
            assert_eq!(recipe.actions, 1);
            assert!(recipe.sheet.is_open());
            recipe.key("Escape", true, false);
            assert!(!recipe.sheet.is_open());
            assert_eq!(recipe.focus, Some(node(2)));
            recipe.key("Escape", false, false);
            // No stale pointer action survives unmount/close.
            recipe.open(None);
            recipe.paint();
            let p = recipe
                .hits
                .iter()
                .find(|h| h.node == node(4))
                .unwrap()
                .rect
                .center();
            recipe.pointer(p, true);
            recipe.close();
            recipe.pointer(p, false);
            assert_eq!(recipe.actions, 1);
            recipe.open(Some(node(2)));
            recipe.paint();
            let outside = if panel.origin.x > 0.0 || panel.origin.y > 0.0 {
                Point::new(0.0, 0.0)
            } else {
                Point::new(799.0, 599.0)
            };
            recipe.pointer(outside, true);
            recipe.pointer(outside, false);
            assert!(!recipe.sheet.is_open());
            assert_eq!(recipe.actions, 1);
            cases.push(mikui_conformance::CaseResult::pass(format!(
                "sheet/{name}/geometry-pixels-focus-dismiss-cleanup"
            )));
        }
        let report = mikui_conformance::Report::new(mikui_conformance::Oracle {
            id: "shadcn-sheet-bounded-dialog",
            version: "shadcn-ui/ui@0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4",
            source: "apps/v4/registry/new-york-v4/ui/sheet.tsx (Dialog, four physical edges; fixture supplies fixed extent)",
        }, cases);
        assert!(report.failing_case_ids().is_empty());
        std::fs::write(
            out.join("report.txt"),
            format!(
                "Adapter: {:?}\n{}",
                gpu.adapter_info(),
                report.coverage_table()
            ),
        )?;
        Ok(())
    }
}
