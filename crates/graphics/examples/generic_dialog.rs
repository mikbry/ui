//! Native retained Dialog recipe. Run with
//! `cargo run -p mikui-graphics --example generic_dialog --locked`.
//! Click **Notify** for a timed toast, or **Save** for a persistent toast.
//! Pass `--toast-smoke` to exercise expiry while a modal owns focus.
//! Pass `--drawer` for the four-edge Drawer preview.

#[cfg(not(target_arch = "wasm32"))]
#[path = "generic_dialog/drawer_preview.rs"]
mod drawer_preview;

#[cfg(not(target_arch = "wasm32"))]
#[path = "generic_dialog/toast_preview.rs"]
mod toast_preview;
#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    native::run()
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::time::{Duration, Instant};

    use mikui_core::headless::toast::ToastTarget;
    use mikui_core::headless::{DialogCloseReason, DialogClosed, DialogOpenReason};
    use mikui_graphics::{
        components::{button, label, titled_dialog},
        input_router::{InputRouter, RouteOutcome, WgpuDialogCloseRequest},
        ButtonSize, ButtonState, ButtonVariant, CornerRadii, HitTestEntry, Point, Rect, Scene,
        Size, WgpuApp, WgpuTheme,
    };
    use mikui_native::winit_events::window_event as neutral;
    use mikui_runtime::NodeId;
    use winit::{
        application::ApplicationHandler,
        event::{DeviceEvent, DeviceId, ElementState, MouseButton, StartCause, WindowEvent},
        event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
        keyboard::{Key, ModifiersState, NamedKey},
        window::WindowId,
    };

    use super::{
        drawer_preview::{self, DrawerPreview},
        toast_preview::ToastPreview,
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
        toast: ToastPreview,
        toast_smoke: bool,
        deadline_wait_observed: bool,
        drawer: Option<DrawerPreview>,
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
            transform: None,
        })
        .collect()
    }

    impl Host {
        fn new(viewport: Size) -> Self {
            Self {
                app: WgpuApp::new(Scene::new(viewport)).with_window_title("Generic Dialog"),
                router: InputRouter::new(),
                hits: Vec::new(),
                page_focus: Some(node(OPEN)),
                modifiers: ModifiersState::empty(),
                previews: 0,
                saves: 0,
                page_actions: 0,
                last_close: None,
                smoke_stage: None,
                toast: ToastPreview::new(),
                toast_smoke: false,
                deadline_wait_observed: false,
                drawer: None,
            }
        }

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
                self.toast.notify(None);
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
                    BACKGROUND => {
                        self.page_actions += 1;
                        self.toast.notify(Some(Duration::from_secs(2)));
                    }
                    _ => {}
                }
            }
        }

        fn rebuild(&mut self) {
            if let Some(drawer) = &mut self.drawer {
                drawer.rebuild(&mut self.router, &mut self.app);
                return;
            }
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
                    self.toast.paint(&mut scene, &theme);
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
                    BACKGROUND => "Notify",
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
            if !self.hits.iter().any(|hit| hit.node == node(PREVIEW)) {
                self.toast.paint(&mut scene, &theme);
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
            let scale = self.input_scale();
            if let Some(drawer) = &mut self.drawer {
                if stage == 8 {
                    println!(
                        "Drawer: native redraws before, during and after all four edges passed"
                    );
                    event_loop.exit();
                    return;
                }
                let edge = usize::from(stage / 2);
                let viewport = drawer_preview::viewport(&self.app);
                if stage & 1 == 0 {
                    drawer.open_in_smoke(&mut self.router, viewport, scale, edge);
                } else {
                    drawer.close_in_smoke(&mut self.router, viewport, scale, edge);
                }
                self.smoke_stage = Some(stage + 1);
                self.rebuild();
                return;
            }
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
                2 if self.toast_smoke => {
                    self.open();
                    self.toast.notify(Some(Duration::from_millis(750)));
                }
                3 if self.toast_smoke => {
                    if self.toast.stack.next_deadline().is_some() {
                        return;
                    }
                    assert!(
                        self.deadline_wait_observed,
                        "winit waited with the Toast deadline armed"
                    );
                    assert_eq!(self.toast.stack.stack().active().len(), 1);
                    assert_eq!(self.toast.stack.stack().history().len(), 1);
                    assert_eq!(self.router.dialog_focus(&self.hits), Some(node(PREVIEW)));
                    self.activate(node(CANCEL));
                    self.rebuild();
                    self.dismiss_toast_in_smoke();
                    assert!(self.toast.stack.stack().active().is_empty());
                    assert_eq!(self.page_focus, Some(node(OPEN)));
                }
                4 if self.toast_smoke => {
                    assert!(self.toast.stack.layout().hit_regions.is_empty());
                    println!("Toast: scheduled expiry, modal focus, and typed dismissal passed");
                    event_loop.exit();
                    return;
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

        fn dismiss_toast_in_smoke(&mut self) {
            let hit = self
                .toast
                .stack
                .layout()
                .hit_regions
                .iter()
                .find(|hit| matches!(hit.target, ToastTarget::Dismiss(_)))
                .expect("persistent toast has a dismiss region");
            let scale = self.input_scale();
            self.router.route_cursor_moved(
                f64::from(hit.rect.origin.x + hit.rect.size.width / 2.0) * scale,
                f64::from(hit.rect.origin.y + hit.rect.size.height / 2.0) * scale,
            );
            for state in [ElementState::Pressed, ElementState::Released] {
                let event = WindowEvent::MouseInput {
                    device_id: DeviceId::dummy(),
                    button: MouseButton::Left,
                    state,
                };
                let (routed, target) = self.router.route_with_toast(
                    &neutral(&event),
                    &self.hits,
                    scale,
                    &self.toast.stack,
                );
                assert!(routed.routed.is_consumed());
                if let Some(target) = target {
                    assert!(self.toast.stack.apply(target));
                }
            }
        }

        fn input_scale(&self) -> f64 {
            self.app.renderer().map_or(1.0, |renderer| {
                f64::from(renderer.size().0) / f64::from(self.app.scene().viewport.width.max(1.0))
            })
        }

        fn expire_toasts(&mut self, now: Instant) {
            if self.toast.stack.expire(now) {
                self.rebuild();
            }
        }

        fn route_event(&mut self, event: &WindowEvent, now: Instant) -> RouteOutcome {
            let scale = self.input_scale();
            if let Some(drawer) = &mut self.drawer {
                return drawer.route(
                    event,
                    &mut self.router,
                    drawer_preview::viewport(&self.app),
                    scale,
                );
            }
            // A window event can reach us after a deadline but before about_to_wait.
            self.expire_toasts(now);
            let modal = self.router.top_modal().is_some();
            let (routed, toast_target) =
                self.router
                    .route_with_toast(&neutral(event), &self.hits, scale, &self.toast.stack);
            if let Some(target) = toast_target {
                self.toast.stack.apply(target);
            } else if let Some((_, closed)) = self.router.take_dialog_dismissed() {
                self.closed(closed);
            } else if let Some(click) = routed.click {
                self.activate(click.node);
            } else if let WindowEvent::KeyboardInput { event, .. } = event {
                if event.state == ElementState::Pressed && !event.repeat {
                    self.key(&event.logical_key, modal);
                }
            }
            routed
        }
    }

    impl ApplicationHandler for Host {
        fn new_events(&mut self, _event_loop: &ActiveEventLoop, cause: StartCause) {
            let requested = match cause {
                StartCause::ResumeTimeReached {
                    requested_resume, ..
                } => Some(requested_resume),
                StartCause::WaitCancelled {
                    requested_resume, ..
                } => requested_resume,
                _ => None,
            };
            // Another OS event may return just before the deadline, then
            // dispatch can cross it before about_to_wait processes expiry.
            self.deadline_wait_observed |=
                requested.is_some() && requested == self.toast.stack.next_deadline();
        }

        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            mikui_graphics::winit_loop::WinitLoop::resumed(&mut self.app, event_loop);
            self.rebuild();
        }

        fn device_event(
            &mut self,
            _event_loop: &ActiveEventLoop,
            device_id: DeviceId,
            event: DeviceEvent,
        ) {
            let device_id = mikui_native::winit_events::device_id(device_id);
            let event = mikui_native::winit_events::device_event(&event);
            if self.router.route_device_event(device_id, &event) {
                self.rebuild();
            }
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
            let routed = self.route_event(&event, Instant::now());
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
            let repaint = (self.drawer.as_ref().is_some_and(DrawerPreview::is_open)
                && matches!(
                    event,
                    WindowEvent::CursorMoved { .. }
                        | WindowEvent::CursorLeft { .. }
                        | WindowEvent::Focused(false)
                ))
                || resize
                || matches!(
                    event,
                    WindowEvent::KeyboardInput { .. } | WindowEvent::MouseInput { .. }
                );
            if !routed.routed.is_consumed() {
                mikui_graphics::winit_loop::WinitLoop::window_event(
                    &mut self.app,
                    event_loop,
                    id,
                    event,
                );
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

        fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
            if let Some(drawer) = &mut self.drawer {
                drawer.unmount(&mut self.router);
            }
        }

        fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
            self.expire_toasts(Instant::now());
            mikui_graphics::winit_loop::WinitLoop::about_to_wait(&mut self.app, event_loop);
            if let Some(deadline) = self.toast.stack.next_deadline() {
                let deadline = match event_loop.control_flow() {
                    ControlFlow::Wait => deadline,
                    ControlFlow::WaitUntil(current) => current.min(deadline),
                    ControlFlow::Poll => return,
                };
                event_loop.set_control_flow(ControlFlow::WaitUntil(deadline));
            }
        }
    }

    #[cfg(feature = "offscreen")]
    fn offscreen_smoke(mut host: Host) -> Result<(), Box<dyn std::error::Error>> {
        use mikui_graphics::{capture_scene_rgba, input_router::RouterKey, OffscreenRenderer};

        let gpu = OffscreenRenderer::with_backends(wgpu::Backends::PRIMARY, 640, 360)?;
        let capture = |app: &WgpuApp| {
            #[cfg(feature = "slug")]
            let font = app.slug_font_id();
            #[cfg(not(feature = "slug"))]
            let font = None;
            capture_scene_rgba(&gpu, app.scene(), app.text_system().as_ref(), font)
        };
        let backdrop_pixel = |app: &WgpuApp| -> Result<[u8; 4], Box<dyn std::error::Error>> {
            let rgba = capture(app)?;
            Ok(rgba[rgba.len() - 4..].try_into()?)
        };
        host.rebuild();
        if let Some(drawer) = &mut host.drawer {
            let viewport = drawer_preview::viewport(&host.app);
            let closed = capture(&host.app)?;
            for edge in 0..4 {
                let offset = 4 * DrawerPreview::backdrop_sample(edge, 640, 360);
                let pixel = offset..offset + 4;
                drawer.open_in_smoke(&mut host.router, viewport, 1.0, edge);
                drawer.rebuild(&mut host.router, &mut host.app);
                assert_ne!(
                    capture(&host.app)?[pixel.clone()],
                    closed[pixel.clone()],
                    "Drawer scrim changes background pixels"
                );
                drawer.close_in_smoke(&mut host.router, viewport, 1.0, edge);
                drawer.rebuild(&mut host.router, &mut host.app);
                assert_eq!(capture(&host.app)?[pixel.clone()], closed[pixel]);
            }
            println!(
                "Drawer: {:?} readback passed for all four edges",
                gpu.adapter_info().backend
            );
            return Ok(());
        }
        let closed = backdrop_pixel(&host.app)?;
        host.activate(node(OPEN));
        host.rebuild();
        assert_eq!(host.router.dialog_focus(&host.hits), Some(node(PREVIEW)));
        assert_ne!(
            backdrop_pixel(&host.app)?,
            closed,
            "modal scrim changes background pixels"
        );

        host.router
            .route_keyboard(RouterKey::Escape, true, false, &host.hits);
        let (_, dismissed) = host.router.take_dialog_dismissed().expect("Escape closes");
        host.closed(dismissed);
        host.rebuild();
        assert_eq!(host.page_focus, Some(node(OPEN)));
        assert_eq!(backdrop_pixel(&host.app)?, closed);
        println!(
            "Generic Dialog: {:?} readback passed before, during and after modal",
            gpu.adapter_info().backend
        );
        Ok(())
    }

    pub fn run() -> Result<(), Box<dyn std::error::Error>> {
        let mut host = Host::new(Size::new(640.0, 360.0));
        if std::env::args().any(|arg| arg == "--drawer") {
            host.drawer = Some(DrawerPreview::new());
            host.app = host.app.with_window_title("Drawer");
            #[cfg(feature = "slug")]
            {
                use mikui_graphics::CompositeTextSystem;
                use std::sync::Arc;

                let mut fonts = CompositeTextSystem::new();
                let regular = fonts.register_sfnt_face(
                    Arc::from(
                        include_bytes!("../../text/tests/fixtures/lato/Lato-Regular.ttf")
                            .as_slice(),
                    ),
                    0,
                )?;
                host.app.set_text_system(Arc::new(fonts));
                host.app.set_slug_font_id(Some(regular));
            }
        }
        host.toast_smoke =
            host.drawer.is_none() && std::env::args().any(|arg| arg == "--toast-smoke");
        host.smoke_stage =
            (host.toast_smoke || std::env::args().any(|arg| arg == "--window-smoke")).then_some(0);
        #[cfg(feature = "offscreen")]
        if std::env::args().any(|arg| arg == "--offscreen-smoke") {
            return offscreen_smoke(host);
        }
        EventLoop::new()?.run_app(&mut host)?;
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use mikui_core::headless::toast::ToastVariant;
        use winit::dpi::PhysicalPosition;

        #[test]
        fn deadline_passed_before_window_input_reaches_the_underlying_control() {
            let mut host = Host::new(Size::new(260.0, 188.0));
            let now = Instant::now();
            let deadline = now + Duration::from_secs(1);
            let persistent = host
                .toast
                .stack
                .push(ToastVariant::Info, "Persistent", None);
            assert!(host
                .toast
                .stack
                .apply(ToastTarget::ToggleMinimise(persistent)));
            let id = host
                .toast
                .stack
                .push(ToastVariant::Success, "Due toast", Some(deadline));
            host.rebuild();

            let point = Point::new(90.0, 140.0);
            let bottom = Point::new(90.0, 162.0);
            assert_eq!(
                host.toast.stack.layout().hit(point).unwrap().target,
                ToastTarget::MarkRead(id)
            );
            assert_eq!(
                host.toast.stack.layout().hit(bottom).unwrap().target,
                ToastTarget::MarkRead(id)
            );
            let device_id = DeviceId::dummy();
            host.route_event(
                &WindowEvent::CursorMoved {
                    device_id,
                    position: PhysicalPosition::new(f64::from(point.x), f64::from(point.y)),
                },
                now,
            );

            // Deliver the click at the deadline without running about_to_wait.
            for state in [ElementState::Pressed, ElementState::Released] {
                let routed = host.route_event(
                    &WindowEvent::MouseInput {
                        device_id,
                        button: MouseButton::Left,
                        state,
                    },
                    deadline,
                );
                assert!(routed.routed.is_consumed());
                assert!(host.toast.stack.layout().hit(point).is_none());
                assert_eq!(
                    host.toast.stack.layout().hit(bottom).unwrap().target,
                    ToastTarget::MarkRead(persistent)
                );
            }
            assert_eq!(host.page_actions, 1);
            assert_eq!(host.toast.stack.stack().history().len(), 1);
        }
    }
}
