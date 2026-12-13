//! Native retained Dialog recipe. Run with
//! `cargo run -p mikui-wgpu --example generic_dialog --locked`.
#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    native::run()
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use mikui_core::headless::{DialogCloseReason, DialogClosed, DialogOpenReason};
    use mikui_runtime::NodeId;
    use mikui_wgpu::{
        components::{button, label, titled_dialog},
        input_router::{InputRouter, WgpuDialogCloseRequest},
        ButtonSize, ButtonState, ButtonVariant, CornerRadii, HitTestEntry, Point, Rect, Scene,
        Size, WgpuApp, WgpuTheme,
    };
    use winit::{
        application::ApplicationHandler,
        event::{ElementState, WindowEvent},
        event_loop::{ActiveEventLoop, EventLoop},
        keyboard::{Key, ModifiersState, NamedKey},
        window::WindowId,
    };

    const PANEL: u32 = 1;
    const OPEN: u32 = 2;
    const BACKGROUND: u32 = 3;
    const PREVIEW: u32 = 4;
    const CANCEL: u32 = 5;
    const SAVE: u32 = 6;
    const PAGE: [u32; 2] = [OPEN, BACKGROUND];
    const CONTROLS: [u32; 3] = [PREVIEW, CANCEL, SAVE];

    fn node(index: u32) -> NodeId {
        NodeId::from_raw(index, 0)
    }

    struct Host {
        app: WgpuApp,
        router: InputRouter,
        hits: Vec<HitTestEntry>,
        page_focus: Option<NodeId>,
        modifiers: ModifiersState,
        previews: usize,
        saves: usize,
        page_actions: usize,
        last_close: Option<DialogCloseReason>,
        smoke_stage: Option<u8>,
    }

    fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
        Rect::new(Point::new(x, y), Size::new(width, height))
    }

    fn panel(viewport: Size) -> Rect {
        let width = 400.0_f32.min(viewport.width);
        let height = 190.0_f32.min(viewport.height);
        rect(
            (viewport.width - width) / 2.0,
            (viewport.height - height) / 2.0,
            width,
            height,
        )
    }

    fn hits(viewport: Size, open: bool) -> Vec<HitTestEntry> {
        let panel = panel(viewport);
        let x = panel.origin.x;
        let y = panel.origin.y;
        [
            (OPEN, rect(24.0, 68.0, 160.0, 38.0)),
            (BACKGROUND, rect(24.0, 118.0, 160.0, 38.0)),
            (PREVIEW, rect(x + 24.0, y + 116.0, 116.0, 38.0)),
            (CANCEL, rect(x + 152.0, y + 116.0, 96.0, 38.0)),
            (SAVE, rect(x + 260.0, y + 116.0, 96.0, 38.0)),
        ]
        .into_iter()
        .filter(|(id, bounds)| {
            if PAGE.contains(id) {
                bounds.origin.x + bounds.size.width <= viewport.width
                    && bounds.origin.y + bounds.size.height <= viewport.height
            } else {
                open && panel.size.width >= 380.0 && panel.size.height == 190.0
            }
        })
        .map(|(id, rect)| HitTestEntry {
            node: node(id),
            rect,
            action: None,
            disabled: false,
            corner_radii: CornerRadii::all(4.0),
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
        })
        .collect()
    }

    impl Host {
        fn open(&mut self) {
            let viewport = self.app.scene().viewport;
            let hits = hits(viewport, true);
            if self
                .router
                .open_dialog(
                    node(PANEL),
                    DialogOpenReason::Trigger(node(OPEN)),
                    panel(viewport),
                    CONTROLS.map(node).to_vec(),
                    &hits,
                )
                .is_some()
            {
                self.hits = hits;
                self.previews = 0;
            }
        }

        fn closed(&mut self, closed: DialogClosed) {
            self.page_focus = closed.refocus;
            self.last_close = Some(closed.reason);
            if closed.reason == DialogCloseReason::Confirm(node(SAVE)) {
                self.saves += 1;
            }
        }

        fn activate(&mut self, id: NodeId) {
            if let Some(life) = self.router.dialog_generation(node(PANEL)) {
                self.router.notify_focus_moved(Some(id));
                let request = match id.index() {
                    PREVIEW => {
                        self.previews += 1;
                        return;
                    }
                    CANCEL => WgpuDialogCloseRequest::Cancel(node(CANCEL)),
                    SAVE => WgpuDialogCloseRequest::Confirm(node(SAVE)),
                    _ => return,
                };
                if let Some(closed) = self.router.close_dialog(&life, request, &self.hits) {
                    self.closed(closed);
                }
            } else if PAGE.map(node).contains(&id) {
                self.page_focus = Some(id);
                match id.index() {
                    OPEN => self.open(),
                    BACKGROUND => self.page_actions += 1,
                    _ => {}
                }
            }
        }

        fn rebuild(&mut self) {
            let viewport = self.app.scene().viewport;
            let open = self.router.dialog_generation(node(PANEL)).is_some();
            self.hits = hits(viewport, open);
            self.router.refresh_dialog(
                node(PANEL),
                panel(viewport),
                CONTROLS.map(node).to_vec(),
                &self.hits,
            );
            let focus = if open {
                self.router.dialog_focus(&self.hits)
            } else {
                self.page_focus
            };
            let mut scene = Scene::new(viewport);
            let theme = WgpuTheme::default();
            label(
                &mut scene,
                rect(24.0, 24.0, 360.0, 26.0),
                format!(
                    "Saved {} times  |  Background clicks {}",
                    self.saves, self.page_actions
                ),
                theme.body_style(),
            );
            for hit in &self.hits {
                if hit.node == node(PREVIEW) {
                    let body = titled_dialog(
                        &mut scene,
                        panel(viewport),
                        "Settings",
                        theme.dialog(),
                        theme.title_style(),
                    );
                    label(
                        &mut scene,
                        body,
                        format!("Previews this session: {}", self.previews),
                        theme.body_style(),
                    );
                }
                let title = match hit.node.index() {
                    OPEN => "Open settings",
                    BACKGROUND => "Background action",
                    PREVIEW => "Preview",
                    CANCEL => "Cancel",
                    SAVE => "Save",
                    _ => unreachable!("fixture hit"),
                };
                button(
                    &mut scene,
                    hit.rect,
                    title,
                    ButtonVariant::Outline,
                    ButtonSize::Default,
                    ButtonState::Idle,
                    false,
                    focus == Some(hit.node),
                    &theme,
                    false,
                );
            }
            if open && self.router.dialog_focus(&self.hits) == Some(node(PANEL)) {
                titled_dialog(
                    &mut scene,
                    panel(viewport),
                    "Settings",
                    theme.dialog(),
                    theme.title_style(),
                );
            }
            self.app.set_scene(scene);
            self.app.request_redraw();
        }

        fn key(&mut self, key: &Key, modal_at_start: bool) {
            if self.modifiers.control_key()
                || self.modifiers.alt_key()
                || self.modifiers.super_key()
            {
                return;
            }
            if *key == Key::Named(NamedKey::Tab) && !modal_at_start {
                let mut visible = self
                    .hits
                    .iter()
                    .filter(|hit| PAGE.map(node).contains(&hit.node))
                    .map(|hit| hit.node);
                let first = visible.next();
                let last = visible.next().or(first);
                self.page_focus = if self.page_focus == first
                    || (self.page_focus.is_none() && self.modifiers.shift_key())
                {
                    last
                } else {
                    first
                };
            } else if matches!(key, Key::Named(NamedKey::Enter | NamedKey::Space)) {
                let focus = if modal_at_start {
                    self.router.dialog_focus(&self.hits)
                } else {
                    self.page_focus
                        .filter(|id| self.hits.iter().any(|hit| hit.node == *id))
                };
                if let Some(id) = focus {
                    self.activate(id);
                }
            }
        }

        fn smoke(&mut self, event_loop: &ActiveEventLoop) {
            let Some(stage) = self.smoke_stage else {
                return;
            };
            assert!(self.app.renderer().is_some(), "native renderer initialized");
            match stage {
                0 => {
                    self.activate(node(OPEN));
                    assert_eq!(self.router.dialog_focus(&self.hits), Some(node(PREVIEW)));
                }
                1 => {
                    self.activate(node(PREVIEW));
                    assert!(self.router.dialog_generation(node(PANEL)).is_some());
                    self.activate(node(SAVE));
                    assert_eq!(
                        self.last_close,
                        Some(DialogCloseReason::Confirm(node(SAVE)))
                    );
                    assert_eq!(self.page_focus, Some(node(OPEN)));
                }
                _ => {
                    println!(
                        "Generic Dialog: native redraws before, during and after modal passed"
                    );
                    event_loop.exit();
                    return;
                }
            }
            self.smoke_stage = Some(stage + 1);
            self.rebuild();
        }
    }

    impl ApplicationHandler for Host {
        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            self.app.resumed(event_loop);
            self.rebuild();
        }

        fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
            if matches!(
                event,
                WindowEvent::KeyboardInput {
                    is_synthetic: true,
                    ..
                }
            ) {
                return;
            }
            let modal = self.router.top_modal().is_some();
            let scale = self.app.renderer().map_or(1.0, |renderer| {
                f64::from(renderer.size().0) / f64::from(self.app.scene().viewport.width.max(1.0))
            });
            let routed = self.router.route(&event, &self.hits, scale);
            if let Some((_, closed)) = self.router.take_dialog_dismissed() {
                self.closed(closed);
            } else if let Some(click) = routed.click {
                self.activate(click.node);
            } else if let WindowEvent::KeyboardInput { event, .. } = &event {
                if event.state == ElementState::Pressed && !event.repeat {
                    self.key(&event.logical_key, modal);
                }
            }
            match &event {
                WindowEvent::ModifiersChanged(modifiers) => self.modifiers = modifiers.state(),
                WindowEvent::Focused(false) => self.modifiers = ModifiersState::empty(),
                _ => {}
            }
            let redraw = matches!(event, WindowEvent::RedrawRequested);
            let resize = matches!(
                event,
                WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. }
            );
            let repaint = resize
                || matches!(
                    event,
                    WindowEvent::KeyboardInput { .. } | WindowEvent::MouseInput { .. }
                );
            if !routed.routed.is_consumed() {
                self.app.window_event(event_loop, id, event);
            }
            if resize {
                self.router.route_cursor_left();
            }
            if redraw {
                self.smoke(event_loop);
            } else if repaint {
                self.rebuild();
            }
        }

        fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
            self.app.about_to_wait(event_loop);
        }
    }

    #[cfg(feature = "offscreen")]
    fn offscreen_smoke(mut host: Host) -> Result<(), Box<dyn std::error::Error>> {
        use mikui_wgpu::{capture_scene_rgba, input_router::RouterKey, OffscreenRenderer};

        let gpu = OffscreenRenderer::with_backends(wgpu::Backends::PRIMARY, 640, 360)?;
        let backdrop_pixel = |host: &Host| -> Result<[u8; 4], Box<dyn std::error::Error>> {
            let rgba = capture_scene_rgba(
                &gpu,
                host.app.scene(),
                host.app.text_system().as_ref(),
                None,
            )?;
            Ok(rgba[rgba.len() - 4..].try_into()?)
        };
        host.rebuild();
        let closed = backdrop_pixel(&host)?;
        host.activate(node(OPEN));
        host.rebuild();
        assert_eq!(host.router.dialog_focus(&host.hits), Some(node(PREVIEW)));
        assert_ne!(
            backdrop_pixel(&host)?,
            closed,
            "modal scrim changes background pixels"
        );

        host.router
            .route_keyboard(RouterKey::Escape, true, false, &host.hits);
        let (_, dismissed) = host.router.take_dialog_dismissed().expect("Escape closes");
        host.closed(dismissed);
        host.rebuild();
        assert_eq!(host.page_focus, Some(node(OPEN)));
        assert_eq!(backdrop_pixel(&host)?, closed);
        println!(
            "Generic Dialog: {:?} readback passed before, during and after modal",
            gpu.adapter_info().backend
        );
        Ok(())
    }

    pub fn run() -> Result<(), Box<dyn std::error::Error>> {
        let app =
            WgpuApp::new(Scene::new(Size::new(640.0, 360.0))).with_window_title("Generic Dialog");
        let mut host = Host {
            app,
            router: InputRouter::new(),
            hits: Vec::new(),
            page_focus: Some(node(OPEN)),
            modifiers: ModifiersState::empty(),
            previews: 0,
            saves: 0,
            page_actions: 0,
            last_close: None,
            smoke_stage: std::env::args()
                .any(|arg| arg == "--window-smoke")
                .then_some(0),
        };
        #[cfg(feature = "offscreen")]
        if std::env::args().any(|arg| arg == "--offscreen-smoke") {
            return offscreen_smoke(host);
        }
        EventLoop::new()?.run_app(&mut host)?;
        Ok(())
    }
}
