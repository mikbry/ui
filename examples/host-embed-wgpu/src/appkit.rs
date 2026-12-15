//! Standalone AppKit entry for the same host-owned cube and immediate HUD.
use super::*;
use mikui_native::appkit::{
    AccessibilityAttachment, AppKitApplication, AppKitEvent, AppKitInput, AppKitInputSession,
    AppKitWindow, WindowMetrics,
};
use winit::dpi::PhysicalSize;

#[cfg(feature = "game")]
mod gamepad;
mod overlay;

fn theme(high_contrast: bool) -> WgpuTheme {
    let mut theme = WgpuTheme::default();
    if high_contrast {
        theme = theme.with_high_contrast();
        // This HUD uses solid glass, a material outside the semantic palette.
        theme.tokens.glass_solid_fill = theme.tokens.surface;
    }
    theme
}

fn ui_scale(value: Option<&str>) -> f64 {
    value
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|s| s.is_finite() && *s > 0.0)
        .unwrap_or(1.0)
        .clamp(0.5, 3.0)
}

pub(super) fn run(mut app: HostApp) -> Result<(), Box<dyn std::error::Error>> {
    let application = AppKitApplication::launch()?;
    let window = AppKitWindow::new(
        "host-embed-wgpu — host-owned 3D + mikui HUD (#175)",
        [96.0; 2],
        [960.0, 720.0],
    );
    app.theme = theme(std::env::var("MIKUI_HIGH_CONTRAST").as_deref() == Ok("1"));
    let mut host = Host {
        app,
        window: &window,
        input: window.input_session(),
        attachment: AccessibilityAttachment::attach(&window)
            .ok_or("HUD accessibility attachment unavailable")?,
        mount: overlay::Mount::default(),
        #[cfg(feature = "game")]
        gamepads: gamepad::Gamepads::default(),
        gpu: None,
        metrics: None,
        zoom: ui_scale(std::env::var("MIKUI_UI_SCALE").ok().as_deref()),
    };
    #[cfg(feature = "game")]
    let _source = host.gamepads.listen().or_else(|| {
        eprintln!("gamepad support unavailable (IOHID)");
        None
    });
    application.run(&window, |event| host.handle(event));
    if let Some(gpu) = &host.gpu {
        gpu.device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(Duration::from_secs(5)),
        })?;
    }
    Ok(())
}

// The attachment, input session and surface all borrow the same main-thread
// window. No surface or view can escape the application loop's owner.
struct Host<'w> {
    app: HostApp,
    window: &'w AppKitWindow,
    input: AppKitInputSession<'w>,
    attachment: AccessibilityAttachment<'w>,
    mount: overlay::Mount,
    #[cfg(feature = "game")]
    gamepads: gamepad::Gamepads,
    gpu: Option<Gpu<'w>>,
    metrics: Option<WindowMetrics>,
    zoom: f64,
}

impl Host<'_> {
    fn handle(&mut self, event: AppKitEvent<'_>) {
        if matches!(event, AppKitEvent::ResignedKey) || !self.window.is_key() {
            if self.input.focus_lost() {
                self.attachment.invalidate_between_frames();
                self.mount.retire();
                self.app.on_focus_lost();
            }
        } else if !self.input.is_active() {
            self.input.focus_gained();
            self.app.window_focused = true;
            self.window.request_redraw();
        }
        #[cfg(feature = "game")]
        self.gamepads
            .set_active(self.input.is_active() && !self.window.is_occluded());
        match event {
            AppKitEvent::BeforeDispatch(event) => {
                let Some(snapshot) = event.snapshot(&self.input) else {
                    return;
                };
                match snapshot.input() {
                    AppKitInput::Key {
                        pressed: true,
                        repeat: false,
                        code,
                    } if !snapshot.modifiers().command() => {
                        if let Some((logical, physical)) = key(code) {
                            self.input.claim_keyboard();
                            self.change(|app| {
                                app.handle_host_key(
                                    &logical,
                                    PhysicalKey::Code(physical),
                                    Instant::now(),
                                )
                            });
                        }
                    }
                    AppKitInput::PointerMoved { position }
                    | AppKitInput::PointerButton {
                        position,
                        button: 0,
                        pressed: true,
                    } => {
                        let [x, y] = position.logical.map(|v| (v / self.zoom) as f32);
                        self.app.on_cursor_moved(Point::new(x, y));
                        if matches!(snapshot.input(), AppKitInput::PointerButton { .. })
                            && self.app.hud.composed.is_open()
                        {
                            self.change(|app| {
                                app.on_primary_press();
                                false
                            });
                        }
                    }
                    _ => {}
                }
            }
            AppKitEvent::BeforeWaiting => {
                #[cfg(feature = "game")]
                if self.gamepads.turn(
                    &mut self.app,
                    |app| {
                        self.attachment.invalidate_between_frames();
                        self.mount.changed(app);
                        self.window.request_redraw();
                    },
                    || self.window.wake_for_retry(),
                ) {
                    self.window.close();
                    return;
                }
                self.draw();
            }
            _ => {}
        }
    }

    fn change(&mut self, apply: impl FnOnce(&mut HostApp) -> bool) {
        // Host input wins over a queued native request on the old frame.
        self.attachment.invalidate_between_frames();
        if apply(&mut self.app) {
            self.window.close();
        } else {
            self.mount.changed(&self.app);
            self.window.request_redraw();
        }
    }

    fn draw(&mut self) {
        if self.window.is_occluded() {
            self.mount.retire();
            self.attachment.invalidate_between_frames();
            self.metrics = None;
            return;
        }
        let metrics = self.window.content_view().metrics();
        let [w, h] = metrics.backing_size.map(|n| n.round() as u32);
        if w == 0 || h == 0 || !metrics.scale_factor.is_finite() || metrics.scale_factor <= 0.0 {
            self.mount.retire();
            self.attachment.invalidate_between_frames();
            self.metrics = None;
            return;
        }
        let resized = self.metrics != Some(metrics);
        let fresh = self.window.take_redraw_request() || resized;
        if resized {
            self.attachment.invalidate_between_frames();
            self.mount.retire();
            let size = PhysicalSize::new(w, h);
            self.app.resize_hud(size, metrics.scale_factor * self.zoom);
            if let Some(gpu) = self.gpu.as_mut() {
                if (gpu.config.width, gpu.config.height) != (w, h) {
                    gpu.resize(w, h);
                }
            } else {
                #[cfg_attr(not(feature = "slug"), allow(unused_mut))]
                let mut gpu = create_gpu(self.window, size);
                #[cfg(feature = "slug")]
                self.app.configure_font(&mut gpu);
                self.gpu = Some(gpu);
            }
            self.metrics = Some(metrics);
        }

        let input = fresh && self.app.window_focused;
        if input {
            let action = self.attachment.take_action();
            self.attachment.invalidate();
            if let Some((id, action)) = action {
                if self.mount.dispatch(&mut self.app, id, action) {
                    self.window.close();
                    return;
                }
            }
        }
        // A demo reply can change the painted draft or finish the request
        // without any input. Process queued Cancel first, just like Escape.
        let keyboard_changed = self.app.poll_keyboard(Instant::now());
        let ticket = if input || (keyboard_changed && self.app.window_focused) {
            if !input {
                self.attachment.invalidate();
            }
            self.attachment.generation()
        } else {
            None
        };
        let (mvp, scene, layout, update_ms) = self.app.frame();
        let gpu = self.gpu.as_mut().unwrap();
        let Some(stats) = gpu.render(mvp, &scene, &self.app.text_system) else {
            self.attachment.invalidate_between_frames();
            self.attachment.note_unpublished_frame();
            self.metrics = None;
            self.window.wake_for_retry();
            return;
        };
        log_frame_stats(update_ms, &stats, w, h);
        if let Some(ticket) = ticket {
            let current = self.window.is_key()
                && !self.window.is_occluded()
                && self.window.content_view().metrics() == metrics;
            if !current
                || !self
                    .mount
                    .project(&self.app, layout, metrics.logical_size)
                    .publish(&self.attachment, ticket)
            {
                self.attachment.note_unpublished_frame();
                self.window.request_redraw();
            }
        }
        // Keep the cube animating without turning every frame into an AX update.
        self.window.wake_for_retry();
    }
}

fn create_gpu(window: &AppKitWindow, size: PhysicalSize<u32>) -> Gpu<'_> {
    use wgpu::rwh::{AppKitDisplayHandle, AppKitWindowHandle, RawDisplayHandle, RawWindowHandle};
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::METAL,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    // SAFETY: AppKitWindow retains its content view through close. Gpu's
    // surface lifetime borrows that owner and Host drops it on process main.
    let surface = unsafe {
        instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
            raw_display_handle: Some(RawDisplayHandle::AppKit(AppKitDisplayHandle::new())),
            raw_window_handle: RawWindowHandle::AppKit(AppKitWindowHandle::new(
                window.content_view().as_raw(),
            )),
        })
    }
    .expect("host-embed-wgpu: AppKit surface");
    let mut gpu = pollster::block_on(Gpu::from_surface(instance, surface, size));
    gpu.bounded_drawables = true;
    bounded_drawables(&gpu.surface);
    gpu
}

pub(super) fn bounded_drawables(surface: &wgpu::Surface<'_>) {
    // SAFETY: Metal-only instance. Only change the layer timeout under the
    // HAL lock, as in AppKitRenderer, before acquiring the next drawable.
    let metal = unsafe { surface.as_hal::<wgpu::hal::api::Metal>() }.unwrap();
    metal
        .render_layer()
        .lock()
        .setAllowsNextDrawableTimeout(true);
}

fn key(code: u16) -> Option<(WinitKey, KeyCode)> {
    let (named, physical) = match code {
        53 => (NamedKey::Escape, KeyCode::Escape),
        126 => (NamedKey::ArrowUp, KeyCode::ArrowUp),
        125 => (NamedKey::ArrowDown, KeyCode::ArrowDown),
        36 | 76 => (NamedKey::Enter, KeyCode::Enter),
        49 => (NamedKey::Space, KeyCode::Space),
        48 => (NamedKey::Tab, KeyCode::Tab),
        51 => (NamedKey::Backspace, KeyCode::Backspace),
        46 => return Some((WinitKey::Character("m".into()), KeyCode::KeyM)),
        8 => return Some((WinitKey::Character("c".into()), KeyCode::KeyC)),
        _ => return None,
    };
    Some((WinitKey::Named(named), physical))
}
