//! Opt-in WebGPU `<canvas>` render path for `mikui-web` (#277, ADR 0013).
//!
//! The production entry point stays [`crate::high_level::Mikui`]'s DOM
//! renderer — this module is the explicitly-selected alternative for
//! embedded HUDs, editors, and graphics-heavy surfaces that want
//! `mikui-wgpu`'s pipeline inside a browser `<canvas>` instead. It shares
//! the exact same `mikui-core` component contract as the DOM path: the
//! caller builds a [`mikui_core::components::Mikui`] tree the same way it
//! would for [`crate::high_level::Mikui`], and [`mount`] walks it through
//! `mikui-wgpu`'s [`mikui_wgpu::walk_app_tree`] + draws it with
//! [`mikui_wgpu::EmbeddedRenderer`] — the same host-owned-GPU pipeline
//! `examples/host-embed-wgpu` drives natively (ADR 0012).
//!
//! ## What this module owns vs. what the caller owns
//!
//! - **This module**: WebGPU instance/surface/device/queue negotiation
//!   (including the unsupported-adapter error contract), per-frame scene
//!   rebuild + draw, resize/device-pixel-ratio tracking, and pointer/wheel
//!   input — routed through the same backend-neutral state machines
//!   ([`mikui_wgpu::PointerState`], [`mikui_wgpu::ScrollState`]) the
//!   native `InputRouter` (#176) is itself built from. It does **not**
//!   reuse `InputRouter` directly: that type's modal-stack/Tab-focus-trap
//!   contract is winit-`WindowEvent`-shaped and this path has no
//!   dialog/modal surface to trap focus inside — see #372 for the
//!   follow-up that would extend it to a neutral event shape.
//! - **The caller** (e.g. `examples/shadcn-parity`'s canvas pane): the
//!   component tree's content, the `<canvas>` element, and whatever
//!   light/dark [`mikui_wgpu::WgpuTheme`] values its own UI toggles select
//!   — `mikui-wgpu` ships no built-in light theme, so a caller that wants
//!   one builds its own [`mikui_wgpu::theme::ThemeTokens`].
//!
//! ## Known gaps (Phase 1, mirrors [`mikui_wgpu::EmbeddedRenderer`]'s own)
//!
//! No `Primitive::Backdrop` blur and no `Primitive::Image` lane yet (both
//! are native-`Renderer`-only today, tracked by #250); no Slug/vector-path
//! glyph lane (the native adapter is a native-only GPU crate, so this path
//! depends on `mikui-wgpu` with `default-features = false` — bitmap text
//! only, same as any other `--no-default-features` consumer). Keyboard
//! text editing on a canvas `TextField` is not wired up — the control
//! renders and is hit-testable, but typing into it is a follow-up (#372,
//! alongside the `InputRouter` adapter question above).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use mikui_runtime::{NodeId, NodeKind};
use mikui_text::BitmapTextSystem;
use mikui_wgpu::{
    rect_contains, walk_app_tree, ClickHit, EmbeddedColorSpace, EmbeddedRenderer, HitTestEntry,
    PointerState, Rect, Scene, ScrollState, Size, WalkOptions, WgpuRendererRegistry, WgpuTheme,
    WheelDelta,
};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::HtmlCanvasElement;

/// Error surfaced by [`mount`] — the Rust-side half of the unsupported-
/// WebGPU contract (ADR 0013); the JS-side half is the caller checking
/// `navigator.gpu` before ever invoking the wasm module at all (see
/// `examples/shadcn-parity/webgpu.html`). A browser can expose
/// `navigator.gpu` while still failing here — e.g. a blocklisted GPU or a
/// headless/CI Chrome instance, where `requestAdapter()` legitimately
/// resolves to no adapter rather than throwing.
#[derive(Debug, Clone)]
pub struct CanvasError(pub String);

impl std::fmt::Display for CanvasError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CanvasError {}

impl From<CanvasError> for JsValue {
    fn from(err: CanvasError) -> JsValue {
        js_sys::Error::new(&err.0).into()
    }
}

/// Live canvas-backed mikui app: the GPU objects, the component tree, and
/// the per-frame input/scroll state [`CanvasHandle`]'s event listeners
/// mutate. Not exported to `wasm_bindgen` itself — callers hold it only
/// through a [`CanvasHandle`].
struct CanvasApp {
    canvas: HtmlCanvasElement,
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    renderer: EmbeddedRenderer,
    core: mikui_core::components::Mikui,
    registry: WgpuRendererRegistry,
    text_system: BitmapTextSystem,
    theme: WgpuTheme,
    pointer: PointerState,
    hit_tests: Vec<HitTestEntry>,
    scroll_offsets: HashMap<NodeId, f32>,
    scroll_areas: Vec<(NodeId, Rect)>,
    /// Logical (CSS) pixel size of the canvas's last known layout box.
    logical_size: (f32, f32),
    device_pixel_ratio: f64,
}

impl CanvasApp {
    /// Pixel line height for a wheel "notch" — same constant the native
    /// `WgpuApp` uses (`WHEEL_LINE_HEIGHT_PX`) for the conventional
    /// notch-to-pixel conversion; kept local since that constant is
    /// native-only (`#[cfg(not(target_arch = "wasm32"))]`).
    const WHEEL_LINE_HEIGHT_PX: f32 = 20.0;

    fn rebuild_and_render(&mut self) {
        if self.logical_size.0 <= 0.0 || self.logical_size.1 <= 0.0 {
            return;
        }
        let viewport = Size::new(self.logical_size.0, self.logical_size.1);
        let hovered_node = self
            .pointer
            .hovered(&self.hit_tests, self.device_pixel_ratio);
        let options = WalkOptions {
            viewport,
            theme: self.theme,
            text_system: &self.text_system,
            slug_font_id: None,
            caret_visible: true,
            scroll_offsets: &self.scroll_offsets,
            hovered_node,
        };
        let output = match walk_app_tree(self.core.tree(), &self.registry, &options) {
            Ok(output) => output,
            Err(err) => {
                web_sys::console::error_1(
                    &format!("mikui-web canvas: walk_app_tree: {err}").into(),
                );
                return;
            }
        };
        self.hit_tests = output.hit_tests;
        self.scroll_areas = output
            .layouts
            .iter()
            .filter(|l| {
                matches!(
                    self.core.tree().get(l.node).map(|n| &n.kind),
                    Some(NodeKind::ScrollArea(_))
                )
            })
            .map(|l| (l.node, l.rect))
            .collect();
        // #328: write back the *clamped* offsets this walk actually used —
        // same reasoning as the native `WgpuApp::try_rebuild_scene_from_tree`
        // (see that method's own comment): otherwise an over-scroll only
        // ever grows.
        self.scroll_offsets = output.scroll_offsets;
        self.draw(&output.scene);
    }

    fn draw(&mut self, scene: &Scene) {
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            other => {
                // `Timeout`/`Occluded` — skip this frame, the next input or
                // resize event retries. `Outdated`/`Lost`/`Validation` need
                // a fresh `configure` before the surface is usable again;
                // the next `resize` call (device-pixel-ratio/layout change)
                // does that, same contract as the native `Renderer`'s own
                // `RenderOutcome::NeedsReconfigure`.
                web_sys::console::warn_1(
                    &format!("mikui-web canvas: get_current_texture: {other:?}").into(),
                );
                return;
            }
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("mikui-web canvas encoder"),
            });

        // `EmbeddedRenderer::render_into` always `LoadOp::Load`s its target
        // (it composites after a host's own 3D scene) — this path has no
        // scene behind it, so it clears first in its own short-lived pass.
        // A plain `<canvas>` surface stores raw (non-sRGB) bytes directly
        // with no hardware OETF, so the clear value is the theme's authored
        // sRGB-space color as-is, not `Color::to_linear_rgba()` (that
        // conversion is for the *native* path's linear intermediate target,
        // which this embedded path does not have).
        let clear = self.theme.tokens.surface;
        {
            let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("mikui-web canvas clear"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: clear.r as f64,
                            g: clear.g as f64,
                            b: clear.b as f64,
                            a: clear.a as f64,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        }

        let physical = (self.config.width, self.config.height);
        self.renderer.render_into(
            &self.device,
            &self.queue,
            &mut encoder,
            &view,
            physical,
            scene,
            &self.text_system,
        );

        self.queue.submit(Some(encoder.finish()));
        self.queue.present(frame);
    }

    fn resize(&mut self, css_width: f64, css_height: f64, device_pixel_ratio: f64) {
        self.device_pixel_ratio = device_pixel_ratio.max(0.0001);
        self.logical_size = (css_width.max(0.0) as f32, css_height.max(0.0) as f32);
        let physical_width = (css_width * self.device_pixel_ratio).round().max(1.0) as u32;
        let physical_height = (css_height * self.device_pixel_ratio).round().max(1.0) as u32;
        self.canvas.set_width(physical_width);
        self.canvas.set_height(physical_height);
        self.config.width = physical_width;
        self.config.height = physical_height;
        self.surface.configure(&self.device, &self.config);
        self.rebuild_and_render();
    }

    fn on_pointer_move(&mut self, x: f64, y: f64) {
        self.pointer.update_cursor_raw(x, y);
        self.rebuild_and_render();
    }

    fn on_pointer_down(&mut self) {
        let Some(cursor) = self.pointer.cursor_logical(self.device_pixel_ratio) else {
            return;
        };
        self.pointer.on_press(&self.hit_tests, cursor);
        self.rebuild_and_render();
    }

    fn on_pointer_up(&mut self) {
        let Some(cursor) = self.pointer.cursor_logical(self.device_pixel_ratio) else {
            return;
        };
        if let Some(click) = self.pointer.on_release(&self.hit_tests, cursor) {
            self.fire_action(click);
        }
        self.rebuild_and_render();
    }

    fn on_pointer_leave(&mut self) {
        self.pointer.on_cursor_left();
        self.rebuild_and_render();
    }

    fn on_wheel(&mut self, cursor_x: f64, cursor_y: f64, delta_y: f64) {
        self.pointer.update_cursor_raw(cursor_x, cursor_y);
        let Some(cursor) = self.pointer.cursor_logical(self.device_pixel_ratio) else {
            return;
        };
        let Some((scroll_id, _)) = self
            .scroll_areas
            .iter()
            .copied()
            .filter(|(_, rect)| rect_contains(*rect, cursor))
            .min_by(|(_, a), (_, b)| {
                (a.size.width * a.size.height).total_cmp(&(b.size.width * b.size.height))
            })
        else {
            return;
        };
        let current = self.scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0);
        let mut state = ScrollState::new(f32::MAX / 4.0, 0.0);
        state.scroll_to(current);
        state.apply_wheel(
            WheelDelta::Pixels(delta_y as f32),
            Self::WHEEL_LINE_HEIGHT_PX,
        );
        self.scroll_offsets.insert(scroll_id, state.offset());
        self.rebuild_and_render();
    }

    fn fire_action(&mut self, click: ClickHit) {
        let Some(action_id) = click.action else {
            return;
        };
        let mut ctx = self.core.tree().actions().fire(action_id);
        let _ = ctx.drain_emitted();
    }

    fn set_theme(&mut self, theme: WgpuTheme) {
        self.theme = theme;
        self.rebuild_and_render();
    }
}

/// Live handle to a mounted canvas app (#277). Cheap to clone (an `Rc`
/// underneath) — a caller's own theme-toggle listener holds a clone and
/// calls [`CanvasHandle::set_theme`].
#[derive(Clone)]
pub struct CanvasHandle {
    inner: Rc<RefCell<CanvasApp>>,
}

impl CanvasHandle {
    /// Swap the active [`WgpuTheme`] and redraw. `mikui-wgpu` has no
    /// built-in light/dark pair — the caller supplies whichever
    /// [`WgpuTheme`] its own UI toggle selected.
    pub fn set_theme(&self, theme: WgpuTheme) {
        self.inner.borrow_mut().set_theme(theme);
    }
}

/// Mount a WebGPU canvas app (#277): negotiate a WebGPU adapter/device
/// against `canvas`, wire resize/device-pixel-ratio tracking and
/// pointer/wheel input, and render `core` through `mikui-wgpu`'s
/// `EmbeddedRenderer` pipeline. `registry` is the same
/// `WgpuRendererRegistry` a native `WgpuApp::with_app_tree` caller would
/// pass — custom components dispatch identically on both paths.
///
/// Returns [`CanvasError`] when no WebGPU adapter/device is available —
/// the Rust-side half of ADR 0013's unsupported-WebGPU contract. The
/// caller is expected to have already checked `navigator.gpu` in JS before
/// invoking this at all (see `examples/shadcn-parity/webgpu.html`); this
/// covers the case where `navigator.gpu` exists but no real adapter does
/// (a blocklisted GPU, a headless browser).
pub async fn mount(
    canvas: HtmlCanvasElement,
    core: mikui_core::components::Mikui,
    registry: WgpuRendererRegistry,
    theme: WgpuTheme,
) -> Result<CanvasHandle, CanvasError> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::BROWSER_WEBGPU,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let surface = instance
        .create_surface(wgpu::SurfaceTarget::Canvas(canvas.clone()))
        .map_err(|err| CanvasError(format!("creating the WebGPU surface failed: {err}")))?;
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(&surface),
            ..Default::default()
        })
        .await
        .map_err(|err| CanvasError(format!("no WebGPU adapter is available: {err}")))?;
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            label: Some("mikui-web canvas device"),
            ..Default::default()
        })
        .await
        .map_err(|err| CanvasError(format!("requesting a WebGPU device failed: {err}")))?;

    let rect = canvas.get_bounding_client_rect();
    let device_pixel_ratio = web_sys::window()
        .map(|w| w.device_pixel_ratio())
        .unwrap_or(1.0)
        .max(0.0001);
    let css_width = rect.width().max(1.0);
    let css_height = rect.height().max(1.0);
    let physical_width = (css_width * device_pixel_ratio).round().max(1.0) as u32;
    let physical_height = (css_height * device_pixel_ratio).round().max(1.0) as u32;

    let surface_format = *surface
        .get_capabilities(&adapter)
        .formats
        .first()
        .ok_or_else(|| CanvasError("the WebGPU surface advertised no texture formats".into()))?;
    // A plain (non-sRGB) UNORM canvas format needs the manual linear->sRGB
    // encode `EmbeddedColorSpace::EncodedUnorm` selects; an sRGB-view format
    // would auto-encode on write (`Linear`) — see `EmbeddedRenderer`'s own
    // "Color space" module docs for why this is decided by the specific
    // target format, not inferred generically.
    let color_space = if surface_format.is_srgb() {
        EmbeddedColorSpace::Linear
    } else {
        EmbeddedColorSpace::EncodedUnorm
    };
    let mut config = surface
        .get_default_config(&adapter, physical_width, physical_height)
        .ok_or_else(|| {
            CanvasError("the WebGPU surface rejected its default configuration".into())
        })?;
    config.format = surface_format;
    surface.configure(&device, &config);

    canvas.set_width(physical_width);
    canvas.set_height(physical_height);

    let renderer = EmbeddedRenderer::new(&device, surface_format, color_space);

    let app = CanvasApp {
        canvas: canvas.clone(),
        surface,
        device,
        queue,
        config,
        renderer,
        core,
        registry,
        text_system: BitmapTextSystem::new(),
        theme,
        pointer: PointerState::new(),
        hit_tests: Vec::new(),
        scroll_offsets: HashMap::new(),
        scroll_areas: Vec::new(),
        logical_size: (css_width as f32, css_height as f32),
        device_pixel_ratio,
    };
    let app = Rc::new(RefCell::new(app));
    app.borrow_mut().rebuild_and_render();

    wire_listeners(&canvas, &app);

    Ok(CanvasHandle { inner: app })
}

/// Current `(left, top, device_pixel_ratio)` of `app`'s canvas — pointer
/// events carry viewport-relative `clientX`/`clientY`, so every pointer
/// listener below re-derives the canvas's current on-screen origin rather
/// than caching a stale one from mount time (the canvas's own layout box
/// can move, e.g. page scroll, independent of a `resize` event firing).
fn canvas_origin(app: &Rc<RefCell<CanvasApp>>) -> (f64, f64, f64) {
    let app = app.borrow();
    let rect = app.canvas.get_bounding_client_rect();
    (rect.left(), rect.top(), app.device_pixel_ratio)
}

/// Register the DOM listeners `mount` needs: pointer move/down/up/leave,
/// wheel, and window resize (for device-pixel-ratio and layout-driven size
/// changes, e.g. the host page shrinking this canvas's `<iframe>`). Each
/// closure clones `app` and is intentionally leaked (`Closure::forget`) —
/// same convention as `crate::render`'s DOM component listeners — since
/// the app is meant to live for the page's lifetime.
fn wire_listeners(canvas: &HtmlCanvasElement, app: &Rc<RefCell<CanvasApp>>) {
    {
        let app = Rc::clone(app);
        let closure = Closure::wrap(Box::new(move |event: web_sys::PointerEvent| {
            let (left, top, dpr) = canvas_origin(&app);
            let x = (event.client_x() as f64 - left) * dpr;
            let y = (event.client_y() as f64 - top) * dpr;
            app.borrow_mut().on_pointer_move(x, y);
        }) as Box<dyn FnMut(web_sys::PointerEvent)>);
        let _ = canvas
            .add_event_listener_with_callback("pointermove", closure.as_ref().unchecked_ref());
        closure.forget();
    }

    {
        let app = Rc::clone(app);
        let closure = Closure::wrap(Box::new(move |_event: web_sys::PointerEvent| {
            app.borrow_mut().on_pointer_down();
        }) as Box<dyn FnMut(web_sys::PointerEvent)>);
        let _ = canvas
            .add_event_listener_with_callback("pointerdown", closure.as_ref().unchecked_ref());
        closure.forget();
    }

    {
        let app = Rc::clone(app);
        let closure = Closure::wrap(Box::new(move |_event: web_sys::PointerEvent| {
            app.borrow_mut().on_pointer_up();
        }) as Box<dyn FnMut(web_sys::PointerEvent)>);
        let _ =
            canvas.add_event_listener_with_callback("pointerup", closure.as_ref().unchecked_ref());
        closure.forget();
    }

    {
        let app = Rc::clone(app);
        let closure = Closure::wrap(Box::new(move |_event: web_sys::PointerEvent| {
            app.borrow_mut().on_pointer_leave();
        }) as Box<dyn FnMut(web_sys::PointerEvent)>);
        let _ = canvas
            .add_event_listener_with_callback("pointerleave", closure.as_ref().unchecked_ref());
        closure.forget();
    }

    {
        let app = Rc::clone(app);
        let closure = Closure::wrap(Box::new(move |event: web_sys::WheelEvent| {
            event.prevent_default();
            let (left, top, dpr) = canvas_origin(&app);
            let x = (event.client_x() as f64 - left) * dpr;
            let y = (event.client_y() as f64 - top) * dpr;
            app.borrow_mut().on_wheel(x, y, event.delta_y());
        }) as Box<dyn FnMut(web_sys::WheelEvent)>);
        let _ = canvas.add_event_listener_with_callback("wheel", closure.as_ref().unchecked_ref());
        closure.forget();
    }

    if let Some(window) = web_sys::window() {
        let app = Rc::clone(app);
        let closure = Closure::wrap(Box::new(move |_event: web_sys::Event| {
            let rect = app.borrow().canvas.get_bounding_client_rect();
            let dpr = web_sys::window()
                .map(|w| w.device_pixel_ratio())
                .unwrap_or(1.0)
                .max(0.0001);
            app.borrow_mut()
                .resize(rect.width().max(1.0), rect.height().max(1.0), dpr);
        }) as Box<dyn FnMut(web_sys::Event)>);
        let _ = window.add_event_listener_with_callback("resize", closure.as_ref().unchecked_ref());
        closure.forget();
    }
}
