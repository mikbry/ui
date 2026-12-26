//! Host-owned GPU and frame example (#175).
//!
//! This binary plays the role of a third-party `wgpu`-based game/engine host
//! embedding mikui as its UI layer — the scenario ADR 0012
//! (`docs/architecture/0012-host-owned-gpu-embedding.md`) and
//! [`mikui_graphics::EmbeddedRenderer`] exist for. The host (this file) owns
//! everything a real engine would: the `wgpu::Instance`, the adapter, the
//! device, the queue, the window's `Surface`, and a lit 3D pass (a rotating,
//! per-face Lambertian-shaded cube). `mikui-graphics` owns none of that — it only
//! borrows the host's device and the host's surface format once, at startup
//! (`EmbeddedRenderer::new`), and records its one UI pass into the host's
//! own command encoder and the host's own swapchain view every frame
//! (`EmbeddedRenderer::render_into`).
//!
//! Per frame: ONE `wgpu::CommandEncoder`, carrying the host's 3D pass
//! followed by mikui's UI pass into the *same* swapchain `TextureView`, then
//! ONE `queue.submit`, then present — satisfying #175's acceptance bar: one
//! frame, one queue submission, no extra texture copy.
//!
//! The UI pass itself is a believable HUD/pause-menu scene (#255), built
//! from the components `#173`'s batch 15 shipped: an always-on health
//! `progress_bar` + score `counter_chip` + a "LIVE" `badge`/status pip,
//! plus a toast/banner `toast_stack` firing on a timer — and, behind
//! `Escape`, a pause overlay (`glass_panel` chrome, a keyboard-navigable
//! `MenuList`, a `toggle`/labeled `slider`/`segmented_select` settings
//! row, a `tooltip`, and a `titled_dialog` quit confirmation stacked on
//! top). #230 profiles CPU/GPU frame cost and memory against this scene,
//! not the two-quad placeholder #175 shipped it with; this issue only
//! assembles the scene, it does not measure anything itself.
//!
//! `cargo run -p host-embed-wgpu --release` opens the window: HUD text
//! renders through the Lato Medium TTF face via the Slug lane (#259's
//! anti-aliased-text fix — this crate's default-on `slug` feature, see its
//! `Cargo.toml`). `cargo run -p host-embed-wgpu --release
//! --no-default-features` instead keeps every component on
//! `mikui_text::CompositeTextSystem`'s built-in bitmap face (the 5x7 cell,
//! scaled up — same as the pre-#259 standalone `BitmapTextSystem`).
//! `HEADLESS=1 cargo run -p host-embed-wgpu` exits before opening a window,
//! the same CI-smoke convention `native-window`/`native-showcase` use.
//! On macOS, `MIKUI_APPKIT=1` with `--features appkit-accessibility` attaches
//! native controls to the embedded HUD. See NAVIGATION.md for the AX tour.
//! `cargo run -p host-embed-wgpu --release --features game` enables host-side
//! controller input. Press Start to open or close the pause menu and use
//! D-pad Up/Down or the left stick to move focus. South confirms; East backs
//! out. The quit dialog starts on Cancel. Focusing Quit shows its tooltip.
//! Select Settings for audio, volume and quality. Confirm toggles audio or
//! cycles a value; muted audio disables volume. Back returns to the pause menu.
//! Select Field guide for a scrollable collection. South opens an entry;
//! East returns to its row, then to pause, preserving selection and scroll.
//! See `NAVIGATION.md` for the bounded #203 scope and pending hardware checks.
//!
//! `cargo run -p host-embed-wgpu --example resolve-compat --locked` runs
//! the displayless host MSAA resolve/color/target-recreation probe. See
//! `docs/design/host-embedding-173-audit.md` for its scope and tracker evidence.
//!
//! ## Manual profiling
//!
//! See [HUD profiling](../PROFILING.md) for the offscreen baseline and reproduction steps.
//!
//! This binary is #230's profiling target, not a profiler itself — run it
//! under the host platform's own GPU/CPU capture tool while it's open:
//!
//! - **macOS** — Instruments' Metal System Trace, or Xcode's GPU frame
//!   capture, attached to the running `host-embed-wgpu` process.
//! - **Windows** — PIX or RenderDoc, launching/attaching to the built
//!   `host-embed-wgpu.exe`.
//!
//! Press `Escape` to open the pause overlay (exercising the glass panel +
//! menu + settings + dialog lanes) and use the arrow keys to navigate.
//! Focus or hover the Quit row to include the tooltip in the capture.
//!
//! ## Reading the profiling output (#263)
//!
//! Every frame prints one `frame_stats` line to stdout — no extra tooling
//! needed beyond a terminal capture — `grep frame_stats` it out of a log, or
//! parse the trailing `key=value` pairs directly:
//!
//! ```text
//! frame_stats cpu_update_ms=0.015 cpu_acquire_ms=0.003 cpu_render_ms=0.412 cpu_ui_ms=0.183 gpu_cube_ms=0.020 gpu_hud_ms=0.061 gpu_frame_ms=0.081 ui_gpu_mem_bytes=61440 host_gpu_mem_bytes=2764864
//! ```
//!
//! **GPU fields lag CPU/memory fields on the same line by one frame** (see
//! below) — a `frame_stats` line's `gpu_*` fields describe the *previous*
//! frame's GPU cost, not the frame whose `cpu_*`/`*_gpu_mem_bytes` fields
//! share that line. Close enough for a steady-state average; don't line up
//! one line's GPU number against that same line's CPU number expecting them
//! to be the same frame.
//!
//! **CPU fields — three different windows, not three parts of one sum:**
//!
//! - `cpu_update_ms` — building this frame's `Scene` (toast/tooltip state +
//!   `build_hud_scene`), no GPU work. Together with `cpu_ui_ms` below, this
//!   is the pair #230's "UI update + draw ≤1ms" budget is actually about.
//! - `cpu_acquire_ms` — `Gpu::render`'s `surface.get_current_texture()` call.
//!   Under `PresentMode::Fifo` this blocks until a drawable frees up, i.e.
//!   it mostly measures vsync wait (commonly ~16.7ms @ 60Hz), not this
//!   binary's own cost — logged separately so it never gets mistaken for
//!   CPU render work. An early version of this harness folded it into
//!   `cpu_render_ms` and every frame read close to one refresh interval
//!   regardless of actual cost; keep this field separate for exactly that
//!   reason.
//! - `cpu_render_ms` — CPU-side cost of recording and submitting this
//!   frame's commands (both render passes, the optional marker pass +
//!   query resolve/copy below) and the `queue.submit` call itself. Starts
//!   *after* `cpu_acquire_ms`'s wait and stops *before* `present` (which can
//!   itself block, e.g. on DXGI) and before the GPU-timestamp readback
//!   further down — none of those three are this binary's own CPU cost.
//! - `cpu_ui_ms` — the CPU-side subset of `cpu_render_ms` spent inside
//!   `EmbeddedRenderer::render_into` alone: tessellation, buffer uploads,
//!   command recording for mikui's HUD pass specifically. This *is* where
//!   `render_into`'s own re-tessellate/re-allocate-every-call cost (the
//!   embedded-path sibling of `Renderer::render`'s #230-flagged hotspot)
//!   shows up — this field is that hotspot made visible, not a stand-in
//!   for it.
//!
//! **GPU fields:**
//!
//! - `gpu_cube_ms` / `gpu_hud_ms` / `gpu_frame_ms` — GPU time for the host's
//!   3D pass, mikui's HUD pass, and `t0..t3` (first pass's start to second
//!   pass's end — not `gpu_cube_ms + gpu_hud_ms` summed, since the two
//!   passes aren't guaranteed back-to-back with zero gap between them),
//!   from `wgpu` timestamp queries (`wgpu::Features::TIMESTAMP_QUERY`).
//!   `gpu_cube_ms` brackets the cube pass this binary owns outright;
//!   `gpu_hud_ms` brackets mikui's HUD pass directly, via
//!   `EmbeddedRenderer::render_into_timed` (#264) — not an approximation.
//!   An earlier version of this harness used `render_into` plus a trailing
//!   no-op "marker" pass to approximate `gpu_hud_ms` indirectly; on real
//!   hardware that approximation's floor value shifted depending on which
//!   marker-pass timestamp index was used (a tell that it wasn't actually
//!   bracketing the HUD pass's own retirement), so `render_into_timed`
//!   replaced it with a real pass-level hook instead.
//!
//!   The query set is double-buffered (`GpuTiming`): one frame's timestamp
//!   writes land in one of two slots, and that slot is resolved + read back
//!   only on the *next* frame, never the same submission that wrote it —
//!   this is the one-frame lag mentioned above. Resolving a slot in the
//!   same submission that wrote it occasionally returned the *previous*
//!   frame's stale values on real Apple Silicon hardware, even after this
//!   binary's own blocking `wgpu::Device::poll` on that submission —
//!   visible as two or more consecutive lines printing byte-identical GPU
//!   fields. Deferring the resolve by a full frame fixed that empirically.
//!
//!   On an adapter that doesn't support `TIMESTAMP_QUERY`, all three print
//!   `gpu_frame_ms=unsupported` instead (no `gpu_cube_ms`/`gpu_hud_ms`
//!   fields at all) — permanent for the run, never a panic. They print
//!   `gpu_frame_ms=pending` the same way, but only transiently: the first
//!   frame (before double-buffering has anything to resolve yet) or a
//!   one-off poll/map failure. Any of the three can
//!   instead print `unreliable` — a defensive residual check
//!   (`u64::checked_sub`) for a stale/out-of-order pair slipping through
//!   despite the double-buffered resolve above; treat it as a dropped
//!   sample for that one frame, not a real negative-duration pass.
//! - `ui_gpu_mem_bytes` sums fresh draw and clip-mask buffers, reused triangle
//!   buffers and each referenced decoded image, shared empty mask and Slug arena
//!   once. `triangle_cache_bytes` overlaps fresh or reused triangle bytes.
//!   `image_texture_allocated_bytes` records cache misses that uploaded a
//!   texture. `image_cache_bytes` and `noop_clip_mask_bytes` report retained
//!   capacity even on idle frames. These fields overlap the frame total.
//!   See PROFILING.md for exclusions and the full breakdown.
//! - `slug_prepare_ms` — CPU time inside the Slug adapter, including
//!   path cache lookups, encoding on misses, uploads, and bind-group creation.
//! - `slug_geometry_upload_bytes` — actual curve, band, and index payload
//!   written this frame. Instances, viewport, and gradient paint are separate.
//! - `slug_geometry_resident_bytes` — allocations of the arenas referenced by
//!   this frame, including spare capacity and already included in `ui_gpu_mem_bytes`.
//! - `host_gpu_mem_bytes` — this *host's* own static GPU allocations (cube
//!   vertex buffer, uniform buffer, depth texture) — logged separately so it
//!   never gets mistaken for UI cost; at 1080p the depth texture alone
//!   dwarfs a typical HUD's `ui_gpu_mem_bytes`. **Known gaps in both
//!   fields**: neither captures the swapchain/surface textures or any
//!   driver-level allocator overhead — measuring those precisely is out of
//!   #263's own scope.
//!
//! **Known limitation**: reading the GPU timestamps back blocks the CPU once
//! per frame (`wgpu::Device::poll` with `PollType::wait_indefinitely`), so
//! this binary's actual frame rate is lower than an uninstrumented build.
//! That's expected for a measurement harness, not a regression in the HUD's
//! rendered behavior — the cube/HUD animation is driven by wall-clock time,
//! not frame count, so it just runs at a lower FPS, never out of sync.
//! `HEADLESS=1` never reaches any of this code (see `main` below), so the
//! CI-smoke path pays none of it.

#[cfg(all(target_os = "macos", feature = "appkit-accessibility"))]
mod appkit;
#[cfg(any(feature = "game", test))]
mod controller;
mod field_guide;
#[cfg(test)]
mod field_guide_acceptance;
mod host_keyboard;
#[cfg(test)]
mod host_keyboard_acceptance;
mod mat4;
mod world_labels;

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;
use winit::{
    application::ApplicationHandler,
    event::{ElementState, KeyEvent, MouseButton, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop},
    keyboard::{Key as WinitKey, KeyCode, NamedKey, PhysicalKey},
    window::{Window, WindowId},
};

use mikui_core::headless::{Combobox, Dropdown, MenuList, Select};
use mikui_core::input::{Key, NavigationDelegate, NavigationIntent, Routed};
use mikui_core::overlay::{place_anchored, Anchor, OverlayBinding, OverlayStack, Side};
use mikui_core::world_anchor::WorldAnchorLayout;
use mikui_graphics::components::{
    badge, counter_chip, glass_panel, label, menu_rows, progress_bar, segmented_select, slider,
    titled_dialog, toast_stack, toggle, tooltip, tooltip_rect, MenuRow, TOOLTIP_GAP_PX,
};
use mikui_graphics::{
    BadgeSize, BadgeVariant, Color, CornerRadii, EmbeddedColorSpace, EmbeddedFrameMemory,
    EmbeddedRenderer, GlassMode, IconId, PanelLayout, Point, Quad, Rect, Scene, Size, TextVariant,
    ToastStack, ToastVariant, TooltipPlacement, TooltipState, WgpuTheme,
};
use mikui_runtime::NodeId;
use mikui_text::CompositeTextSystem;

/// Lato Medium (SIL Open Font License 1.1), embedded in this example's
/// `slug` builds. See `fonts/lato/PROVENANCE.md`.
#[cfg(feature = "slug")]
const LATO_MEDIUM_TTF: &[u8] =
    include_bytes!("../../../crates/text/tests/fixtures/lato/Lato-Medium.ttf");
const COMPOSED_MENU_HINT: &str = "C: composed menu demo (Dropdown/Select/Combobox) — Tab cycles";

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CubeVertex {
    position: [f32; 3],
    color: [f32; 3],
}

impl CubeVertex {
    const ATTRIBUTES: [wgpu::VertexAttribute; 2] =
        wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3];

    fn layout() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Self>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &Self::ATTRIBUTES,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniforms {
    mvp: [[f32; 4]; 4],
}

/// Fixed light direction for the host's per-face Lambertian shading
/// (`normalize([0.4, 0.8, 0.5])`, baked here to avoid a sqrt at startup).
const LIGHT_DIR: [f32; 3] = [0.379_008_25, 0.758_016_5, 0.473_760_3];

/// GPU timestamp query slots the frame-timing harness uses (#263): index 0/1
/// = start/end of the host's 3D pass; index 2/3 = start/end of mikui's HUD
/// pass, via `EmbeddedRenderer::render_into_timed` (#264) — no marker-pass
/// workaround needed, since that method brackets its own pass directly.
const TIMESTAMP_QUERY_COUNT: u32 = 4;

/// `(normal, base_color, 4 corners)` for one cube face.
type Face = ([f32; 3], [f32; 3], [[f32; 3]; 4]);

/// One entry per face of the cube. Each face is flat-shaded (one normal,
/// baked into the vertex color below) — a cube has no use for interpolated
/// per-vertex normals.
const FACES: [Face; 6] = [
    (
        [1.0, 0.0, 0.0],
        [0.85, 0.25, 0.25],
        [
            [0.5, -0.5, -0.5],
            [0.5, 0.5, -0.5],
            [0.5, 0.5, 0.5],
            [0.5, -0.5, 0.5],
        ],
    ),
    (
        [-1.0, 0.0, 0.0],
        [0.25, 0.85, 0.25],
        [
            [-0.5, -0.5, 0.5],
            [-0.5, 0.5, 0.5],
            [-0.5, 0.5, -0.5],
            [-0.5, -0.5, -0.5],
        ],
    ),
    (
        [0.0, 1.0, 0.0],
        [0.25, 0.25, 0.85],
        [
            [-0.5, 0.5, -0.5],
            [-0.5, 0.5, 0.5],
            [0.5, 0.5, 0.5],
            [0.5, 0.5, -0.5],
        ],
    ),
    (
        [0.0, -1.0, 0.0],
        [0.85, 0.85, 0.25],
        [
            [-0.5, -0.5, 0.5],
            [-0.5, -0.5, -0.5],
            [0.5, -0.5, -0.5],
            [0.5, -0.5, 0.5],
        ],
    ),
    (
        [0.0, 0.0, 1.0],
        [0.85, 0.25, 0.85],
        [
            [-0.5, -0.5, 0.5],
            [0.5, -0.5, 0.5],
            [0.5, 0.5, 0.5],
            [-0.5, 0.5, 0.5],
        ],
    ),
    (
        [0.0, 0.0, -1.0],
        [0.25, 0.85, 0.85],
        [
            [0.5, -0.5, -0.5],
            [-0.5, -0.5, -0.5],
            [-0.5, 0.5, -0.5],
            [0.5, 0.5, -0.5],
        ],
    ),
];

/// Build the host's demo mesh: a unit cube, one baked Lambertian color per
/// face. Pure, no GPU — covered by the plain unit tests below.
fn build_cube_vertices() -> Vec<CubeVertex> {
    let mut vertices = Vec::with_capacity(FACES.len() * 6);
    for (normal, base_color, corners) in FACES {
        let diffuse =
            (normal[0] * LIGHT_DIR[0] + normal[1] * LIGHT_DIR[1] + normal[2] * LIGHT_DIR[2])
                .max(0.0);
        let factor = 0.3 + 0.7 * diffuse;
        let color = [
            base_color[0] * factor,
            base_color[1] * factor,
            base_color[2] * factor,
        ];
        for [a, b, c] in [[0usize, 1, 2], [0, 2, 3]] {
            for idx in [a, b, c] {
                vertices.push(CubeVertex {
                    position: corners[idx],
                    color,
                });
            }
        }
    }
    vertices
}

fn create_depth_view(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("host-embed-wgpu Depth"),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

/// `Depth32Float` is 4 bytes/texel, single sample, single mip, single layer
/// — the one per-resize host allocation the `gpu_mem_bytes` estimate (#263)
/// needs to recompute; the cube vertex buffer and uniform buffer are a fixed
/// size for the binary's lifetime.
fn depth_texture_bytes(width: u32, height: u32) -> u64 {
    u64::from(width.max(1)) * u64::from(height.max(1)) * 4
}

/// Convert a physical-pixel window size into the logical-pixel viewport the
/// HUD `Scene` carries — mirrors `mikui_graphics::app`'s own
/// `logical_viewport_from_physical_size` (the host, not mikui, owns resize
/// here, but the unit convention is the same).
fn logical_viewport(size: winit::dpi::PhysicalSize<u32>, scale_factor: f64) -> Size {
    let scale = (scale_factor as f32).max(f32::EPSILON);
    Size::new(size.width as f32 / scale, size.height as f32 / scale)
}

/// GPU timestamp-query resources (#263), created only when the adapter
/// reports `wgpu::Features::TIMESTAMP_QUERY` support — absent (and GPU
/// timing degrades to logging `gpu_frame_ms=unsupported`) otherwise, per the
/// issue's "degrade gracefully... instead of panicking" scope bullet.
///
/// Double-buffered (two of everything, indexed by slot 0/1): a frame's
/// timestamp writes land in one slot, and that slot's resolve + readback is
/// deferred to the *next* frame's encoder/submission — deliberately never
/// the same submission that wrote it. On real Apple Silicon hardware,
/// resolving a slot in the same submission that wrote it occasionally
/// returned the *previous* frame's stale values even after this binary's
/// own blocking `Device::poll` on that submission (observed while building
/// this harness: two or more consecutive frames printing byte-identical GPU
/// fields). Giving the driver a full extra frame before resolving fixed it
/// empirically — see the module doc's "Reading the profiling output"
/// section for the user-visible effect (a one-frame lag).
struct GpuTiming {
    query_sets: [wgpu::QuerySet; 2],
    resolve_buffers: [wgpu::Buffer; 2],
    readback_buffers: [wgpu::Buffer; 2],
    /// The slot state machine itself — pulled out as [`SlotRing`] so its
    /// sequence is unit-testable without a GPU (#263 review).
    slots: SlotRing,
}

/// The double-buffered slot state machine `GpuTiming` needs (#263 review) —
/// its own type purely so [`advance`](Self::advance)'s sequence is
/// unit-testable without a GPU. See `GpuTiming`'s doc for why
/// double-buffering exists at all.
struct SlotRing {
    /// Slot the *next* [`advance`](Self::advance) call writes into.
    next_write: usize,
    /// Slot a prior call wrote, now ready to resolve + read — `None` only
    /// before the first [`advance`](Self::advance) call (nothing written
    /// yet). A surface-acquire failure in `Gpu::render` returns before
    /// `advance` is ever called for that frame, so a skipped frame leaves
    /// this exactly as it was.
    pending: Option<usize>,
}

impl SlotRing {
    fn new() -> Self {
        Self {
            next_write: 0,
            pending: None,
        }
    }

    /// Advance one frame: returns `(write_slot, resolve_slot)` — the slot
    /// this frame should write its timestamps into, and the slot (if any)
    /// a PRIOR call wrote that's now ready to resolve + read. Call exactly
    /// once per frame that actually submits (never for a skipped frame).
    fn advance(&mut self) -> (usize, Option<usize>) {
        let write_slot = self.next_write;
        let resolve_slot = self.pending;
        self.next_write = 1 - write_slot;
        self.pending = Some(write_slot);
        (write_slot, resolve_slot)
    }
}

/// Build one `GpuTiming` slot's three GPU resources — called twice (once
/// per slot) by `Gpu::new`, never per-frame.
fn make_gpu_timing_slot(device: &wgpu::Device) -> (wgpu::QuerySet, wgpu::Buffer, wgpu::Buffer) {
    let query_set = device.create_query_set(&wgpu::QuerySetDescriptor {
        label: Some("host-embed-wgpu GPU Timing Queries"),
        ty: wgpu::QueryType::Timestamp,
        count: TIMESTAMP_QUERY_COUNT,
    });
    let resolve_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("host-embed-wgpu GPU Timing Resolve"),
        size: u64::from(TIMESTAMP_QUERY_COUNT) * 8,
        usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let readback_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("host-embed-wgpu GPU Timing Readback"),
        size: u64::from(TIMESTAMP_QUERY_COUNT) * 8,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    (query_set, resolve_buffer, readback_buffer)
}

/// GPU-side timestamp deltas for one (prior, one-frame-lagged — see
/// `GpuTiming`'s doc) frame, converted to milliseconds via
/// `Queue::get_timestamp_period`. See the module doc's "Reading the
/// profiling output" section for what `hud_ms` approximates and why, and
/// for why each delta is `Option`, not a raw `f64` — `checked_sub` rather
/// than a plain subtraction is kept as a defensive residual safety net
/// against a stale/out-of-order pair slipping through despite the
/// double-buffered resolve `GpuTiming` now does; a plain subtraction would
/// silently wrap a negative delta into a bogus multi-trillion-millisecond
/// value instead of `None`.
struct GpuFrameTimings {
    cube_ms: Option<f64>,
    hud_ms: Option<f64>,
    total_ms: Option<f64>,
}

/// GPU timing status for one frame (#263) — three states, not just
/// "supported or not". See the module doc's "Reading the profiling output"
/// section for when each applies and how each prints.
enum GpuTimingStatus {
    /// The adapter doesn't support `wgpu::Features::TIMESTAMP_QUERY` — no
    /// `GpuTiming` was ever created; permanent for the run.
    Unsupported,
    /// `GpuTiming` exists, but no resolved sample is available for this
    /// frame yet — the first frame only (double-buffering lags GPU timing
    /// by one frame, so frame 0 has nothing to resolve), or a one-off
    /// poll/map failure.
    Pending,
    /// A resolved `GpuFrameTimings` triple for some prior frame.
    Timings(GpuFrameTimings),
    /// The offscreen test measures only the HUD pass.
    #[cfg(test)]
    HudOnly(f64),
}

/// One frame's CPU/GPU timing + GPU-memory estimate (#263), returned by
/// `Gpu::render` for `HostApp` to log. `cpu_acquire_ms`, `cpu_render_ms`,
/// and `cpu_ui_ms` are three different windows, not three parts of one sum
/// — see the module doc's "Reading the profiling output" section for
/// exactly what each brackets.
struct FrameStats {
    #[cfg(feature = "slug")]
    slug_prepare_ms: f64,
    cpu_acquire_ms: f64,
    cpu_render_ms: f64,
    cpu_ui_ms: f64,
    gpu: GpuTimingStatus,
    memory: EmbeddedFrameMemory,
    host_gpu_mem_bytes: u64,
}

impl FrameStats {
    fn new(
        embedded: &EmbeddedRenderer,
        cpu_acquire_ms: f64,
        cpu_render_ms: f64,
        cpu_ui_ms: f64,
        gpu: GpuTimingStatus,
        host_gpu_mem_bytes: u64,
    ) -> Self {
        Self {
            #[cfg(feature = "slug")]
            slug_prepare_ms: embedded.last_frame_slug_prepare_time().as_secs_f64() * 1000.0,
            memory: embedded.last_frame_memory(),
            cpu_acquire_ms,
            cpu_render_ms,
            cpu_ui_ms,
            gpu,
            host_gpu_mem_bytes,
        }
    }
}

/// Everything the host owns: its own instance-derived device/queue/surface,
/// its own lit 3D pipeline, and the one `EmbeddedRenderer` borrowing that
/// device + the surface's format for mikui's HUD pass.
struct Gpu<'window> {
    surface: wgpu::Surface<'window>,
    #[cfg(all(target_os = "macos", feature = "appkit-accessibility"))]
    bounded_drawables: bool,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    depth_view: wgpu::TextureView,
    cube_pipeline: wgpu::RenderPipeline,
    cube_vertex_buffer: wgpu::Buffer,
    cube_vertex_count: u32,
    uniform_buffer: wgpu::Buffer,
    uniform_bind_group: wgpu::BindGroup,
    embedded: EmbeddedRenderer,
    /// `None` on an adapter without `wgpu::Features::TIMESTAMP_QUERY`.
    gpu_timing: Option<GpuTiming>,
    timestamp_period_ns: f32,
    /// Sum of this host's own *static* GPU allocations (cube vertex buffer +
    /// uniform buffer + depth texture) — recomputed on resize, since the
    /// depth texture is the only one of the three whose size depends on the
    /// window. Reported separately from the UI resources in `FrameStats`.
    static_gpu_memory_bytes: u64,
}

impl Gpu<'static> {
    async fn new(window: Arc<Window>) -> Self {
        let size = window.inner_size();
        let instance = wgpu::Instance::default();
        let surface = instance
            .create_surface(window)
            .expect("host-embed-wgpu: create_surface failed");
        Self::from_surface(instance, surface, size).await
    }
}

impl<'window> Gpu<'window> {
    async fn from_surface(
        instance: wgpu::Instance,
        surface: wgpu::Surface<'window>,
        size: winit::dpi::PhysicalSize<u32>,
    ) -> Self {
        let width = size.width.max(1);
        let height = size.height.max(1);
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            })
            .await
            .expect("host-embed-wgpu: request_adapter failed");

        // #263: only request `TIMESTAMP_QUERY` when the adapter actually
        // advertises it — requesting an unsupported feature would fail
        // `request_device` outright, and the issue's own scope requires
        // degrading gracefully (a logged "unsupported" marker) rather than
        // panicking on an adapter that lacks it.
        let gpu_timing_supported = adapter.features().contains(wgpu::Features::TIMESTAMP_QUERY);
        let required_features = if gpu_timing_supported {
            wgpu::Features::TIMESTAMP_QUERY
        } else {
            wgpu::Features::empty()
        };
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("host-embed-wgpu Device"),
                required_features,
                required_limits: wgpu::Limits::default(),
                experimental_features: wgpu::ExperimentalFeatures::disabled(),
                memory_hints: wgpu::MemoryHints::Performance,
                trace: wgpu::Trace::Off,
            })
            .await
            .expect("host-embed-wgpu: request_device failed");
        let timestamp_period_ns = queue.get_timestamp_period();
        let gpu_timing = gpu_timing_supported.then(|| {
            let (query_set_0, resolve_buffer_0, readback_buffer_0) = make_gpu_timing_slot(&device);
            let (query_set_1, resolve_buffer_1, readback_buffer_1) = make_gpu_timing_slot(&device);
            GpuTiming {
                query_sets: [query_set_0, query_set_1],
                resolve_buffers: [resolve_buffer_0, resolve_buffer_1],
                readback_buffers: [readback_buffer_0, readback_buffer_1],
                slots: SlotRing::new(),
            }
        });

        let capabilities = surface.get_capabilities(&adapter);
        let default_format = capabilities
            .formats
            .first()
            .copied()
            .expect("host-embed-wgpu: surface advertised no supported formats");
        // Prefer an sRGB surface format — the common host configuration, and
        // the one `EmbeddedRenderer` draws through its physically-linear
        // fragment entry point for (see ADR 0012 §"Color space").
        let format = capabilities
            .formats
            .iter()
            .copied()
            .find(wgpu::TextureFormat::is_srgb)
            .unwrap_or(default_format);
        let present_mode = capabilities
            .present_modes
            .iter()
            .copied()
            .find(|mode| *mode == wgpu::PresentMode::Fifo)
            .or_else(|| capabilities.present_modes.first().copied())
            .expect("host-embed-wgpu: surface advertised no present modes");
        let alpha_mode = capabilities
            .alpha_modes
            .first()
            .copied()
            .expect("host-embed-wgpu: surface advertised no alpha modes");

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width,
            height,
            present_mode,
            alpha_mode,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);

        let depth_view = create_depth_view(&device, width, height);

        let cube_vertices = build_cube_vertices();
        let cube_vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("host-embed-wgpu Cube Vertices"),
            contents: bytemuck::cast_slice(&cube_vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });

        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("host-embed-wgpu Cube Uniforms"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("host-embed-wgpu Cube Bind Group Layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let uniform_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("host-embed-wgpu Cube Bind Group"),
            layout: &bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("host-embed-wgpu Cube Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("cube.wgsl").into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("host-embed-wgpu Cube Pipeline Layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        let cube_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("host-embed-wgpu Cube Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_cube"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(CubeVertex::layout())],
            },
            primitive: wgpu::PrimitiveState {
                cull_mode: None,
                ..wgpu::PrimitiveState::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_cube"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        // The one borrow: mikui never sees the instance, the adapter, or the
        // surface above — only the device it already negotiated and the
        // format it already picked for its own frame target (#175). `format`
        // was chosen above to prefer an sRGB surface format, so this host
        // declares `Linear` explicitly — never infer this from `format`
        // alone; see `EmbeddedColorSpace`'s docs for why a format-based
        // heuristic is unsound for e.g. a linear HDR intermediate.
        let embedded = EmbeddedRenderer::new(&device, format, EmbeddedColorSpace::Linear);

        let static_gpu_memory_bytes = (cube_vertices.len() * std::mem::size_of::<CubeVertex>())
            as u64
            + std::mem::size_of::<Uniforms>() as u64
            + depth_texture_bytes(width, height);

        Self {
            surface,
            #[cfg(all(target_os = "macos", feature = "appkit-accessibility"))]
            bounded_drawables: false,
            device,
            queue,
            config,
            depth_view,
            cube_pipeline,
            cube_vertex_buffer,
            cube_vertex_count: cube_vertices.len() as u32,
            uniform_buffer,
            uniform_bind_group,
            embedded,
            gpu_timing,
            timestamp_period_ns,
            static_gpu_memory_bytes,
        }
    }

    fn reconfigure(&self) {
        self.surface.configure(&self.device, &self.config);
        #[cfg(all(target_os = "macos", feature = "appkit-accessibility"))]
        if self.bounded_drawables {
            appkit::bounded_drawables(&self.surface);
        }
    }

    fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.reconfigure();
        self.depth_view = create_depth_view(&self.device, width, height);
        self.static_gpu_memory_bytes = u64::from(self.cube_vertex_count)
            * std::mem::size_of::<CubeVertex>() as u64
            + std::mem::size_of::<Uniforms>() as u64
            + depth_texture_bytes(width, height);
    }

    /// Record and submit exactly one frame: the host's lit 3D pass, then
    /// mikui's HUD pass into the same encoder and the same swapchain view,
    /// then one `queue.submit` and present (#175's acceptance bar). Returns
    /// `None` when no frame was actually drawn this call (surface
    /// timeout/occlusion, or an outdated/lost surface being reconfigured) —
    /// `HostApp` skips logging in that case, same as it always skipped
    /// drawing. See the module doc's "Reading the profiling output" section
    /// (#263) for `FrameStats`' field semantics.
    fn render(
        &mut self,
        mvp: mat4::Mat4,
        hud_scene: &Scene,
        text_system: &CompositeTextSystem,
    ) -> Option<FrameStats> {
        // #263: timed separately from `cpu_render_ms` below — under
        // `PresentMode::Fifo` this acquire blocks until a drawable frees up,
        // i.e. it mostly measures vsync wait, not this binary's own CPU
        // cost. Folding it into `cpu_render_ms` would make every frame read
        // close to one refresh interval (~16.7 ms @ 60 Hz) regardless of how
        // cheap the actual frame was — exactly the mismeasurement an early
        // version of this harness shipped with.
        let acquire_start = Instant::now();
        let (frame, reconfigure_after_present) = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => (frame, false),
            wgpu::CurrentSurfaceTexture::Suboptimal(frame) => (frame, true),
            wgpu::CurrentSurfaceTexture::Timeout
            | wgpu::CurrentSurfaceTexture::Occluded
            | wgpu::CurrentSurfaceTexture::Validation => return None,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.reconfigure();
                return None;
            }
        };
        let cpu_acquire_ms = acquire_start.elapsed().as_secs_f64() * 1000.0;
        let render_start = Instant::now();
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        self.queue.write_buffer(
            &self.uniform_buffer,
            0,
            bytemuck::cast_slice(&[Uniforms { mvp }]),
        );

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("host-embed-wgpu Frame Encoder"),
            });

        // #263: double-buffered query-set slot selection — see `GpuTiming`'s
        // doc for why. This frame's timestamp writes land in `write_slot`;
        // `resolve_slot`, if present, is the slot a PRIOR frame wrote,
        // resolved+read below in THIS frame's submission — deliberately a
        // different one from the submission that wrote it. Placed after the
        // surface-acquire early-return points above, so a skipped frame
        // never advances the slot toggle or marks an unwritten slot pending.
        let (write_slot, resolve_slot) = match &mut self.gpu_timing {
            Some(timing) => {
                let (write_slot, resolve_slot) = timing.slots.advance();
                (Some(write_slot), resolve_slot)
            }
            None => (None, None),
        };

        // Pass 1: the host's own lit 3D scene, writing into the swapchain
        // view. Timestamp indices 0/1 (#263) bracket just this pass, into
        // `write_slot`'s query set, when the adapter supports
        // `TIMESTAMP_QUERY`.
        {
            let cube_timestamp_writes = write_slot.map(|slot| wgpu::RenderPassTimestampWrites {
                query_set: &self.gpu_timing.as_ref().unwrap().query_sets[slot],
                beginning_of_pass_write_index: Some(0),
                end_of_pass_write_index: Some(1),
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("host-embed-wgpu 3D Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.05,
                            g: 0.06,
                            b: 0.09,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: cube_timestamp_writes,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.cube_pipeline);
            pass.set_bind_group(0, &self.uniform_bind_group, &[]);
            pass.set_vertex_buffer(0, self.cube_vertex_buffer.slice(..));
            pass.draw(0..self.cube_vertex_count, 0..1);
        }

        // Pass 2: mikui's HUD, recorded into the SAME encoder and the SAME
        // view, after the host's 3D scene and before present — the
        // embedding contract #175 exists for. `render_into_timed` never
        // clears (`wgpu::LoadOp::Load`), never submits, and never presents.
        // Timestamp indices 2/3 (#264) bracket this pass directly — no
        // marker-pass workaround needed, unlike the cube pass's own
        // indices 0/1 bracketing a pass this binary owns outright.
        // `cpu_ui_ms` (#263) is the CPU-side cost of exactly this call —
        // tessellation, buffer uploads, command recording — the number
        // #230's "UI update + draw ≤1ms" budget is actually about (combined
        // with `cpu_update_ms`'s scene-build cost from the caller).
        let hud_timestamp_writes = write_slot.map(|slot| wgpu::RenderPassTimestampWrites {
            query_set: &self.gpu_timing.as_ref().unwrap().query_sets[slot],
            beginning_of_pass_write_index: Some(2),
            end_of_pass_write_index: Some(3),
        });
        let ui_start = Instant::now();
        self.embedded.render_into_timed(
            &self.device,
            &self.queue,
            &mut encoder,
            &view,
            (self.config.width, self.config.height),
            hud_scene,
            text_system,
            hud_timestamp_writes,
        );
        let cpu_ui_ms = ui_start.elapsed().as_secs_f64() * 1000.0;

        // Resolve + read back `resolve_slot` — the slot a PRIOR frame
        // wrote, not this frame's `write_slot` — into THIS frame's
        // submission. See `GpuTiming`'s doc for why that deliberate
        // one-frame separation between writing a slot and resolving it
        // matters on real hardware.
        if let (Some(timing), Some(slot)) = (&self.gpu_timing, resolve_slot) {
            encoder.resolve_query_set(
                &timing.query_sets[slot],
                0..TIMESTAMP_QUERY_COUNT,
                &timing.resolve_buffers[slot],
                0,
            );
            encoder.copy_buffer_to_buffer(
                &timing.resolve_buffers[slot],
                0,
                &timing.readback_buffers[slot],
                0,
                u64::from(TIMESTAMP_QUERY_COUNT) * 8,
            );
        }

        // ONE submission, carrying both render passes (plus the optional
        // timing marker pass + query resolve above). `cpu_render_ms` stops
        // here, *before* `present` — present can itself block (e.g. on
        // DXGI) the same way the surface acquire above can, and that's not
        // this binary's own CPU cost either.
        self.queue.submit(Some(encoder.finish()));
        let cpu_render_ms = render_start.elapsed().as_secs_f64() * 1000.0;
        drop(view);
        self.queue.present(frame);
        if reconfigure_after_present {
            self.reconfigure();
        }

        let gpu = match (&self.gpu_timing, resolve_slot) {
            (None, _) => GpuTimingStatus::Unsupported,
            (Some(_), None) => GpuTimingStatus::Pending,
            (Some(_), Some(slot)) => self
                .read_gpu_timestamps(slot)
                .map_or(GpuTimingStatus::Pending, GpuTimingStatus::Timings),
        };

        Some(FrameStats::new(
            &self.embedded,
            cpu_acquire_ms,
            cpu_render_ms,
            cpu_ui_ms,
            gpu,
            self.static_gpu_memory_bytes,
        ))
    }

    /// Block until the GPU finishes the frame carrying `slot`'s resolve +
    /// copy (submitted by this same `render` call, for a slot a PRIOR frame
    /// wrote — see `GpuTiming`'s doc), then read back its three
    /// timestamp-query results and convert them to millisecond deltas.
    /// `None` when `self.gpu_timing` is `None` (defensive — every call site
    /// already checks this) or on a one-off poll/map failure; either way
    /// the caller logs `GpuTimingStatus::Pending` for this frame, not a
    /// panic. See the module doc's "Reading the profiling output" section
    /// for the known limitation this blocking sync introduces: every CPU
    /// timing field above is already captured before this call runs, so
    /// none of them are affected by it.
    fn read_gpu_timestamps(&self, slot: usize) -> Option<GpuFrameTimings> {
        let timing = self.gpu_timing.as_ref()?;
        let slice = timing.readback_buffers[slot].slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        self.device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        let mapped = slice.get_mapped_range().ok()?;
        let timestamps: &[u64] = bytemuck::cast_slice(&mapped);
        let (t0, t1, t2, t3) = (timestamps[0], timestamps[1], timestamps[2], timestamps[3]);
        drop(mapped);
        timing.readback_buffers[slot].unmap();
        Some(gpu_frame_timings(t0, t1, t2, t3, self.timestamp_period_ns))
    }
}

/// Pure core of [`Gpu::read_gpu_timestamps`]: converts four raw GPU tick
/// values — cube-pass begin/end (`t0`/`t1`), HUD-pass begin/end
/// (`t2`/`t3`), each pass bracketed directly (#264) — into millisecond
/// deltas. Split out from the GPU-buffer-mapping code above so it's
/// testable without a GPU. `total_ms` is `t0..t3` (first begin to last
/// end), not `cube_ms + hud_ms` summed — the two passes aren't guaranteed
/// back-to-back with no gap, so don't expect them to sum exactly. See
/// `GpuFrameTimings`' doc for why an out-of-order pair becomes `None`
/// rather than a wrapped value.
fn gpu_frame_timings(t0: u64, t1: u64, t2: u64, t3: u64, period_ns: f32) -> GpuFrameTimings {
    let period_ns = f64::from(period_ns);
    let delta_ms = |from: u64, to: u64| {
        to.checked_sub(from)
            .map(|ticks| ticks as f64 * period_ns / 1_000_000.0)
    };
    GpuFrameTimings {
        cube_ms: delta_ms(t0, t1),
        hud_ms: delta_ms(t2, t3),
        total_ms: delta_ms(t0, t3),
    }
}

/// Render one GPU timing field as `{value:.3}`, or `unreliable` for the
/// out-of-order-timestamp-pair case `GpuFrameTimings`' doc describes.
fn fmt_gpu_ms(value: Option<f64>) -> String {
    match value {
        Some(ms) => format!("{ms:.3}"),
        None => "unreliable".to_string(),
    }
}

/// Keep the live host and both offscreen fixtures on the same accounting.
fn format_memory(stats: &FrameStats) -> String {
    let m = stats.memory;
    format!(
        "ui_gpu_mem_bytes={} host_gpu_mem_bytes={} transient_buffer_allocation_bytes={} triangle_reused_bytes={} triangle_cache_bytes={} image_vertex_bytes={} image_texture_allocated_bytes={} image_texture_referenced_bytes={} image_cache_bytes={} clip_mask_bytes={} noop_clip_mask_bytes={} used_noop_clip_mask={}",
        m.ui_gpu_mem_bytes(),
        stats.host_gpu_mem_bytes,
        m.transient_buffer_bytes(),
        m.triangle_reused_bytes,
        m.triangle_cache_bytes,
        m.image_vertex_bytes,
        m.image_texture_allocated_bytes,
        m.image_texture_referenced_bytes,
        m.image_cache_bytes,
        m.clip_mask_bytes,
        m.noop_clip_mask_bytes,
        m.used_noop_clip_mask,
    )
}

/// Build one `frame_stats` line (#263) — see the module doc's "Reading the
/// profiling output" section for the format and what each field means. Pure
/// (no I/O), so the `key=value` contract is testable without a GPU or a
/// captured stdout; [`log_frame_stats`] just prints what this returns.
fn format_frame_stats(cpu_update_ms: f64, stats: &FrameStats) -> String {
    let gpu = match &stats.gpu {
        GpuTimingStatus::Timings(gpu) => format!(
            "gpu_cube_ms={} gpu_hud_ms={} gpu_frame_ms={}",
            fmt_gpu_ms(gpu.cube_ms),
            fmt_gpu_ms(gpu.hud_ms),
            fmt_gpu_ms(gpu.total_ms),
        ),
        GpuTimingStatus::Pending => "gpu_frame_ms=pending".into(),
        GpuTimingStatus::Unsupported => "gpu_frame_ms=unsupported".into(),
        #[cfg(test)]
        GpuTimingStatus::HudOnly(ms) => format!("gpu_hud_ms={ms:.3}"),
    };
    let line = format!(
        "frame_stats cpu_update_ms={cpu_update_ms:.3} cpu_acquire_ms={:.3} cpu_render_ms={:.3} cpu_ui_ms={:.3} {gpu} {}",
        stats.cpu_acquire_ms,
        stats.cpu_render_ms,
        stats.cpu_ui_ms,
        format_memory(stats),
    );
    #[cfg(feature = "slug")]
    let line = format!(
        "{line} slug_prepare_ms={:.3} slug_geometry_upload_bytes={} slug_geometry_resident_bytes={}",
        stats.slug_prepare_ms, stats.memory.slug_geometry_uploaded_bytes, stats.memory.slug_geometry_resident_bytes,
    );
    line
}

/// Print one `frame_stats` line (#263) — see [`format_frame_stats`].
fn log_frame_stats(cpu_update_ms: f64, stats: &FrameStats, width: u32, height: u32) {
    println!(
        "{} target_px={width}x{height}",
        format_frame_stats(cpu_update_ms, stats)
    );
}

/// Whether the overlay is hidden, in the pause menu, editing settings, browsing
/// the field guide, requesting Call sign text, or
/// showing its nested "quit to desktop?" confirmation. `QuitConfirm` stacks a second
/// [`titled_dialog`] *on top of* the already-drawn overlay — stacking falls
/// out of call order, same as [`mikui_graphics::components::dialog`]'s own doc
/// comment describes — rather than replacing it, so Escape from
/// `QuitConfirm` can cleanly fall back to `Open`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OverlayState {
    Closed,
    Open,
    Settings,
    Collection,
    CallSign,
    QuitConfirm,
}

/// Fresh pause menu, pre-selecting "Resume" (`MenuList::builder`'s default
/// first-item selection) — rebuilt every time the overlay transitions from
/// `Closed` to `Open` so a reopened pause menu never remembers a stale
/// selection from the last time it was open.
fn build_pause_menu() -> MenuList {
    MenuList::builder()
        .items(["Resume", "Settings", "Field guide", "Call sign", "Quit"])
        .build()
}

const SETTINGS_ROW: usize = 1;
const COLLECTION_ROW: usize = 2;
const CALL_SIGN_ROW: usize = 3;
const AUDIO_SETTING: usize = 0;
const VOLUME_SETTING: usize = 1;
const QUALITY_LABELS: [&str; 3] = ["Low", "Medium", "High"];
const QUALITY_SETTING: usize = 2;
const BACK_SETTING: usize = 3;

fn build_settings_menu(mute: bool) -> MenuList {
    let menu = MenuList::builder().item("Audio (M)");
    let menu = if mute {
        menu.item_disabled("Volume (muted)")
    } else {
        menu.item("Volume")
    };
    menu.item("Quality").item("Back").build()
}

/// Which of the three #271 composed menus [`ComposedDemo`] is currently
/// showing — cycled with `Tab` while open, same as a real multi-trigger
/// toolbar would let a user Tab between several popover triggers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ComposedMenuKind {
    Dropdown,
    Select,
    Combobox,
}

impl ComposedMenuKind {
    fn label(self) -> &'static str {
        match self {
            Self::Dropdown => "Dropdown",
            Self::Select => "Select",
            Self::Combobox => "Combobox",
        }
    }

    fn next(self) -> Self {
        match self {
            Self::Dropdown => Self::Select,
            Self::Select => Self::Combobox,
            Self::Combobox => Self::Dropdown,
        }
    }
}

/// Fresh instance of each composed menu's headless state, freshly built
/// every time [`ComposedDemo::cycle`]/`open` switches to it — same
/// never-remember-a-stale-selection reasoning as [`build_pause_menu`]
/// above, just for three component types instead of one.
enum ComposedMenuState {
    Dropdown(Dropdown),
    Select(Select),
    Combobox(Combobox),
}

impl ComposedMenuState {
    fn fresh(kind: ComposedMenuKind) -> Self {
        match kind {
            ComposedMenuKind::Dropdown => Self::Dropdown(
                Dropdown::builder()
                    .item("Profile")
                    .item("Settings")
                    .item_disabled("Billing (unavailable)")
                    .item("Sign out")
                    .build(),
            ),
            ComposedMenuKind::Select => Self::Select(
                Select::builder()
                    .item("Small")
                    .item("Medium")
                    .item("Large")
                    .value(1)
                    .build(),
            ),
            ComposedMenuKind::Combobox => Self::Combobox(
                Combobox::builder()
                    .item("Alpha")
                    .item("Bravo")
                    .item("Charlie")
                    .build(),
            ),
        }
    }

    fn is_open(&self) -> bool {
        match self {
            Self::Dropdown(d) => d.is_open(),
            Self::Select(s) => s.is_open(),
            Self::Combobox(c) => c.is_open(),
        }
    }

    /// Builds this menu's current rows and paints them via
    /// [`mikui_graphics::components::menu_rows`] — the shared paint atom
    /// (#271), not bespoke per-menu drawing the way the pause menu's own
    /// [`render_menu`] still is. Only `Combobox` filters down to its
    /// visible rows and shows a query line; `Dropdown` never reports a
    /// committed value (it has none of its own), unlike `Select`/
    /// `Combobox`.
    fn paint_rows(&self, scene: &mut Scene, rect: Rect, theme: &WgpuTheme) -> Rect {
        match self {
            Self::Dropdown(d) => {
                let rows: Vec<MenuRow> = d
                    .items()
                    .iter()
                    .enumerate()
                    .map(|(i, item)| MenuRow {
                        label: item.label(),
                        disabled: item.is_disabled(),
                        highlighted: d.is_selected(i),
                        committed: false,
                    })
                    .collect();
                menu_rows(scene, rect, None, &rows, theme)
            }
            Self::Select(s) => {
                let rows: Vec<MenuRow> = s
                    .items()
                    .iter()
                    .enumerate()
                    .map(|(i, item)| MenuRow {
                        label: item.label(),
                        disabled: item.is_disabled(),
                        highlighted: s.is_selected(i),
                        committed: s.is_value(i),
                    })
                    .collect();
                menu_rows(scene, rect, None, &rows, theme)
            }
            Self::Combobox(c) => {
                let rows: Vec<MenuRow> = c
                    .items()
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| c.is_item_visible(*i))
                    .map(|(i, item)| MenuRow {
                        label: item.label(),
                        disabled: item.is_disabled(),
                        highlighted: c.is_selected(i),
                        committed: c.is_value(i),
                    })
                    .collect();
                menu_rows(scene, rect, Some(c.query()), &rows, theme)
            }
        }
    }

    /// How many rows `paint_rows` will actually paint — for `Combobox`
    /// this is the *visible* count (its query can filter rows out), not
    /// `Combobox::len`'s total item count, so the caller's placement-size
    /// estimate (see [`render_composed_menu_demo`]) always matches what
    /// gets painted.
    fn row_count(&self) -> usize {
        match self {
            Self::Dropdown(d) => d.len(),
            Self::Select(s) => s.len(),
            Self::Combobox(c) => (0..c.len()).filter(|&i| c.is_item_visible(i)).count(),
        }
    }

    fn has_query_line(&self) -> bool {
        matches!(self, Self::Combobox(_))
    }
}

/// A real, interactive Dropdown/Select/Combobox demo (#271), built
/// entirely from the shared `mikui_core::overlay` contract —
/// [`OverlayStack`]/[`OverlayBinding`] — rather than this file's own
/// hand-matched key logic the way the pause menu's [`OverlayState`] still
/// is. `host-embed-wgpu` has no `AppTree`/`InputRouter` of its own (ADR
/// 0012: the host owns input here), so this talks to `OverlayBinding`
/// directly against a plain `OverlayStack`, the same shape
/// `mikui-console`'s/`mikui-web`'s own `overlay.rs` modules use for the
/// identical reason. Toggled by `C` (closed) and `Tab` (cycles while
/// open) — see [`HostApp::handle_key`].
struct ComposedDemo {
    stack: OverlayStack,
    binding: OverlayBinding,
    kind: ComposedMenuKind,
    menu: ComposedMenuState,
}

impl ComposedDemo {
    /// Fixed, synthetic identity tokens — this example has no real tree
    /// node to point at (see the struct doc's ADR 0012 note), so these
    /// exist only so the stack has something stable to key its one entry
    /// on, the same role `mikui-console`'s/`mikui-web`'s own test
    /// harnesses give them. Plain functions, not `const`s —
    /// `NodeId::from_raw` isn't a `const fn`.
    fn node() -> NodeId {
        NodeId::from_raw(900, 0)
    }

    fn trigger() -> NodeId {
        NodeId::from_raw(899, 0)
    }

    fn new() -> Self {
        let kind = ComposedMenuKind::Dropdown;
        Self {
            stack: OverlayStack::new(),
            binding: OverlayBinding::new(Self::node(), Self::trigger()),
            kind,
            menu: ComposedMenuState::fresh(kind),
        }
    }

    fn is_open(&self) -> bool {
        self.menu.is_open()
    }

    /// `OverlayBinding::open`/`handle_key` take `&mut impl OverlayMenu`
    /// (an implicit `Sized` type parameter) — a `&mut dyn OverlayMenu`
    /// trait object can't stand in for that, so each call below matches
    /// on the concrete `Dropdown`/`Select`/`Combobox` instead of going
    /// through a single trait-object-typed accessor.
    fn open(&mut self) {
        self.menu = ComposedMenuState::fresh(self.kind);
        let rect = mikui_core::geometry::Rect::new(
            mikui_core::geometry::Point::new(0.0, 0.0),
            mikui_core::geometry::Size::new(0.0, 0.0),
        );
        match &mut self.menu {
            ComposedMenuState::Dropdown(m) => self.binding.open(&mut self.stack, m, rect, vec![]),
            ComposedMenuState::Select(m) => self.binding.open(&mut self.stack, m, rect, vec![]),
            ComposedMenuState::Combobox(m) => self.binding.open(&mut self.stack, m, rect, vec![]),
        }
    }

    /// Forwards `key` to the open menu through the shared contract. A
    /// `mikui_core::input::Key` the open menu's own `handle_key_down`
    /// doesn't consume as a confirm (e.g. the arrow keys, or an
    /// unconsumed Escape per a different top entry — not reachable here
    /// since this is the only entry this demo ever pushes) just updates
    /// the highlight in place; a confirming key closes the menu and pops
    /// its entry, same as every backend's own conformance harness proves.
    fn handle_key(&mut self, key: mikui_core::input::Key) {
        match &mut self.menu {
            ComposedMenuState::Dropdown(m) => {
                self.binding.handle_key(&mut self.stack, m, key);
            }
            ComposedMenuState::Select(m) => {
                self.binding.handle_key(&mut self.stack, m, key);
            }
            ComposedMenuState::Combobox(m) => {
                self.binding.handle_key(&mut self.stack, m, key);
            }
        }
    }

    /// Switches to the next composed menu kind while open — pops this
    /// demo's one stack entry and re-opens fresh with the new kind,
    /// through the exact same `OverlayBinding::open` call `open()` above
    /// uses, rather than a special-cased "switch" path.
    fn cycle(&mut self) {
        if !self.is_open() {
            return;
        }
        self.stack.pop();
        self.kind = self.kind.next();
        self.open();
    }

    /// Replaces the stack entry's placeholder zero-size `rect` from
    /// [`Self::open`] with the panel's real, painted bounds — the same
    /// "a host recentering an overlay's panel updates its stack entry in
    /// place" mechanic
    /// [`mikui_core::overlay::OverlayStack::set_top_rect`]'s own doc
    /// describes for `InputRouter::update_top_modal_panel_rect`. Without
    /// this, [`Self::dismiss_on_outside_press`] always sees a rect with
    /// zero area, so *every* press reads as "outside" — including one
    /// squarely inside the visible panel. The caller (`HostApp`) computes
    /// the real rect with the exact same [`render_composed_menu_demo`]
    /// layout math that paints it, so the two can never drift apart.
    fn sync_rect(&mut self, rect: mikui_core::geometry::Rect) {
        self.stack.set_top_rect(rect);
    }

    /// Pops and closes this demo's one entry if `point` (logical window
    /// coordinates) lands outside its panel — [`OverlayStack::
    /// outside_press_dismisses`], called directly rather than through
    /// `InputRouter` (ADR 0012: this host owns input, it has no router),
    /// the same way [`OverlayBinding::handle_key`]'s own Escape branch
    /// pops `stack` and closes `menu` directly on a dismissal decision.
    /// `hit: None` — this demo never registers any `owned` controls (see
    /// [`Self::open`]'s `vec![]`), so there's nothing a press could land
    /// on that `outside_press_dismisses` would need to exempt. No-op,
    /// returns `false`, while nothing is open.
    fn dismiss_on_outside_press(&mut self, point: mikui_core::geometry::Point) -> bool {
        if !self.is_open() || !self.stack.outside_press_dismisses(point, None) {
            return false;
        }
        self.stack.pop();
        self.close_menu();
        true
    }

    /// Pops and closes this demo's one entry on the whole window losing
    /// focus — the same `focus_loss` dismissal leg `mikui-graphics`'s
    /// `InputRouter::route_focus_lost` wires for its own backend, called
    /// directly for the same ADR-0012 reason
    /// [`Self::dismiss_on_outside_press`] is. `None`: the
    /// window itself lost focus, not a shift to some other *known*
    /// control — the one meaning available to a host with no tree of its
    /// own to report a more specific target. No-op, returns `false`,
    /// while nothing is open.
    fn dismiss_on_focus_lost(&mut self) -> bool {
        if !self.is_open() || !self.stack.focus_loss_dismisses(None) {
            return false;
        }
        self.stack.pop();
        self.close_menu();
        true
    }

    fn close_menu(&mut self) {
        match &mut self.menu {
            ComposedMenuState::Dropdown(m) => m.close(),
            ComposedMenuState::Select(m) => m.close(),
            ComposedMenuState::Combobox(m) => m.close(),
        }
    }
}

/// Every piece of per-frame HUD state the host owns across frames — the
/// renderer is immediate-mode and retains no component tree of its own
/// (see `counter_chip`'s module doc), so whatever the scene should show
/// next frame has to live here, not in the `Scene` built from it.
struct HudState {
    overlay: OverlayState,
    menu: MenuList,
    quit_menu: MenuList,
    settings_menu: MenuList,
    field_guide: field_guide::FieldGuide,
    call_sign: host_keyboard::CallSign,
    /// Settings are host-owned demo values, retained when leaving the panel.
    mute: bool,
    volume: f32,
    quality: usize,
    tooltip: TooltipState,
    toasts: ToastStack,
    /// Real, interactive Dropdown/Select/Combobox demo (#271) — `C` opens
    /// it, `Tab` cycles the kind, independent of `overlay` above (the
    /// pause menu's own, hand-matched state machine).
    composed: ComposedDemo,
}

impl HudState {
    fn new() -> Self {
        Self {
            overlay: OverlayState::Closed,
            menu: build_pause_menu(),
            quit_menu: MenuList::builder().item("Cancel").item("Quit").build(),
            settings_menu: build_settings_menu(false),
            field_guide: field_guide::FieldGuide::new(),
            call_sign: host_keyboard::CallSign::new(),
            mute: false,
            volume: 0.65,
            quality: 1,
            tooltip: TooltipState::with_delays(TOOLTIP_SHOW_DELAY, TOOLTIP_HIDE_DELAY),
            toasts: ToastStack::new(),
            composed: ComposedDemo::new(),
        }
    }

    fn panel_title(&self) -> &'static str {
        match self.overlay {
            OverlayState::Collection => "Field guide",
            OverlayState::CallSign => "Call sign",
            OverlayState::Settings => "Settings",
            _ => "Paused",
        }
    }

    fn volume_label(&self) -> String {
        format!("{:.0}%", self.volume * 100.0)
    }

    fn toggle_mute(&mut self) {
        self.mute = !self.mute;
        let selected = self.settings_menu.selected_index();
        self.settings_menu = build_settings_menu(self.mute);
        if let Some(index) = selected.filter(|&i| !self.settings_menu.is_item_disabled(i)) {
            self.settings_menu.select_index(index);
        }
    }

    fn navigate_settings(&mut self, intent: NavigationIntent) {
        if intent == NavigationIntent::Back {
            self.menu.select_index(SETTINGS_ROW);
            self.overlay = OverlayState::Open;
            return;
        }
        if self.settings_menu.navigate(intent) != Routed::Consumed
            || intent != NavigationIntent::Activate
        {
            return;
        }
        match self.settings_menu.selected_index() {
            Some(AUDIO_SETTING) => self.toggle_mute(),
            Some(VOLUME_SETTING) => {
                // Confirm cycles 10% steps, including both endpoints.
                let percent = (self.volume * 100.0).round() as u32;
                self.volume = if percent >= 100 {
                    0.0
                } else {
                    (percent + 10).min(100) as f32 / 100.0
                };
            }
            Some(QUALITY_SETTING) => self.quality = (self.quality + 1) % 3,
            Some(BACK_SETTING) => {
                self.menu.select_index(SETTINGS_ROW);
                self.overlay = OverlayState::Open;
            }
            _ => {}
        }
    }

    /// The host maps keyboard arrows and controller directions to the same keys.
    fn navigate_pause_menu(&mut self, key: Key) {
        match key {
            Key::Up => {
                self.menu.navigate(NavigationIntent::Previous);
            }
            Key::Down => {
                self.menu.navigate(NavigationIntent::Next);
            }
            _ => {}
        }
    }

    fn update_pause_tooltip(&mut self, elapsed: Duration, active: bool, hovered: bool) {
        self.tooltip.advance(elapsed);
        self.tooltip.set_disabled(!active);
        if hovered {
            self.tooltip.pointer_enter();
        } else {
            self.tooltip.pointer_leave();
        }
        self.tooltip
            .set_focused(active && self.menu.is_selected(QUIT_ROW));
    }
}

/// Toast/banner firing cadence (#255's "firing periodically" acceptance
/// bullet) and the small rotation of messages it cycles through.
const TOAST_INTERVAL_SECS: f32 = 4.0;
const TOAST_MESSAGES: [(ToastVariant, &str); 3] = [
    (ToastVariant::Info, "Checkpoint saved"),
    (ToastVariant::Success, "Objective complete"),
    (ToastVariant::Warning, "Low ammo"),
];

/// Push the next toast once `elapsed_secs` has advanced `TOAST_INTERVAL_SECS`
/// past `*last_toast_at`, cycling through `TOAST_MESSAGES`. Pure state
/// mutation, no `Scene` — kept separate from rendering so the firing
/// cadence is testable without a GPU.
fn maybe_fire_toast(
    toasts: &mut ToastStack,
    last_toast_at: &mut f32,
    cycle: &mut usize,
    elapsed_secs: f32,
) {
    if elapsed_secs - *last_toast_at < TOAST_INTERVAL_SECS {
        return;
    }
    *last_toast_at = elapsed_secs;
    let (variant, message) = TOAST_MESSAGES[*cycle % TOAST_MESSAGES.len()];
    *cycle += 1;
    toasts.push(variant, message);
}

/// The always-on-screen base HUD: health `progress_bar`, score
/// `counter_chip`, a "LIVE" `badge` + status pip, and the periodically
/// firing `toast_stack` — present every frame regardless of the pause
/// overlay, so #230 always has a believable minimum scene to profile.
fn draw_base_hud(
    scene: &mut Scene,
    viewport: Size,
    elapsed_secs: f32,
    hud: &HudState,
    theme: &WgpuTheme,
) {
    // Health bar — a slow bob so the base HUD isn't perfectly static under
    // profiling, same spirit as the host's own rotating cube.
    let health_fraction = 0.55 + 0.1 * (elapsed_secs * 0.5).sin();
    let bar_rect = Rect::new(Point::new(24.0, 24.0), Size::new(220.0, 18.0));
    progress_bar(scene, bar_rect, health_fraction, &theme.progress_bar());

    let chip_rect = Rect::new(
        Point::new(bar_rect.width_end() + 12.0, 20.0),
        Size::new(96.0, 26.0),
    );
    counter_chip(
        scene,
        chip_rect,
        IconId(1),
        2480,
        "Score",
        false,
        false,
        &theme.counter_chip(),
    );

    let pip_point = Point::new(viewport.width - 96.0, 36.0);
    status_pip(scene, pip_point, 3.0, theme.tokens.success, true);
    let status_badge_rect = Rect::new(
        Point::new(viewport.width - 80.0, 24.0),
        Size::new(56.0, 24.0),
    );
    badge(
        scene,
        status_badge_rect,
        "LIVE",
        BadgeVariant::Secondary,
        BadgeSize::Sm,
        theme,
    );

    let toast_region = Rect::new(
        Point::new(
            (viewport.width - 260.0).max(0.0),
            (viewport.height - 200.0).max(0.0),
        ),
        Size::new(240.0, 180.0),
    );
    let mut layout = PanelLayout::<()>::default();
    toast_stack(scene, &mut layout, toast_region, &hud.toasts, theme, |_| ());

    if !hud.composed.is_open() {
        let hint_rect = Rect::new(
            Point::new(24.0, (viewport.height - 32.0).max(0.0)),
            Size::new((viewport.width - 48.0).max(0.0), 20.0),
        );
        label(
            scene,
            hint_rect,
            COMPOSED_MENU_HINT,
            theme.text_style(TextVariant::Muted),
        );
    }
}

/// The composed-menu panel's own real bounds — anchored above the base
/// HUD's own hint label via [`place_anchored`] — a host-supplied screen
/// point, the other of `place_anchored`'s two anchor kinds from the
/// trigger-element rect `mikui-graphics`'s own popover/tooltip callers use
/// (ported from `tooltip_rect`, see the `overlay` module doc). Content
/// size is estimated from `menu_rows`' own row-height formula so the
/// placement decision (which side actually fits) matches what gets
/// painted. Shared between [`render_composed_menu_demo`] (so painting
/// never computes a different rect than the one registered below) and
/// `HostApp`'s own sync points, which feed it straight into
/// [`ComposedDemo::sync_rect`] — the fix for the #271 PR review's
/// "registers a zero-sized rectangle, never updated" finding (round 2):
/// a pointer press can only tell an "outside" click from an interior one
/// against the panel's *actual* painted area, not the placeholder
/// `open()` pushes before this is ever computed.
fn composed_menu_rect(viewport: Size, hud: &HudState, theme: &WgpuTheme) -> Rect {
    const PANEL_WIDTH: f32 = 220.0;

    let row_height = theme.body_style().line_height_px + 8.0;
    let query_height = if hud.composed.menu.has_query_line() {
        row_height
    } else {
        0.0
    };
    let padding = theme.tokens.spacing.padding_panel;
    let content_size = Size::new(
        PANEL_WIDTH,
        padding * 2.0 + query_height + row_height * hud.composed.menu.row_count() as f32,
    );

    // `Anchor::Point` is a zero-width anchor, and `place_anchored`'s
    // `Side::Top`/`Side::Bottom` center the placed rect on the anchor's
    // own width — so anchoring at the hint label's left edge (x=24) would
    // center a 220px-wide panel on that single point and push its left
    // edge to `24.0 - PANEL_WIDTH / 2.0`, clamped to 0 (flush against the
    // window edge, not aligned with the hint). Anchoring at the hint's
    // visual center instead makes the centered placement land back at
    // x=24, matching the hint's own left edge.
    let anchor = Anchor::Point(to_core_point(Point::new(
        24.0 + PANEL_WIDTH / 2.0,
        (viewport.height - 40.0).max(0.0),
    )));
    from_core_rect(place_anchored(
        anchor,
        to_core_size(content_size),
        Side::Top,
        8.0,
        to_core_size(viewport),
    ))
}

/// Paints whichever of the three #271 composed menus [`ComposedDemo`]
/// currently holds, at the exact rect [`composed_menu_rect`] computes.
fn render_composed_menu_demo(scene: &mut Scene, viewport: Size, hud: &HudState, theme: &WgpuTheme) {
    let rect = composed_menu_rect(viewport, hud, theme);

    let title_style = theme.text_style(TextVariant::Muted);
    let title_rect = Rect::new(
        Point::new(
            rect.origin.x,
            rect.origin.y - title_style.line_height_px - 4.0,
        ),
        Size::new(rect.size.width, title_style.line_height_px),
    );
    label(scene, title_rect, hud.composed.kind.label(), title_style);

    hud.composed.menu.paint_rows(scene, rect, theme);
}

// `mikui_graphics::{Point, Size, Rect}` and `mikui_core::geometry::{..}` are
// distinct types (the crate-boundary split predates #271) — every
// internal `mikui-graphics` caller of `overlay::place_anchored`
// (`tooltip.rs`, `popover.rs`, `input_router.rs`) carries its own private
// copy of these converters rather than one shared exported helper; this
// example, consuming `place_anchored` from outside the crate, needs its
// own copy for the same reason.
fn to_core_point(point: Point) -> mikui_core::geometry::Point {
    mikui_core::geometry::Point::new(point.x, point.y)
}

fn to_core_size(size: Size) -> mikui_core::geometry::Size {
    mikui_core::geometry::Size::new(size.width, size.height)
}

fn from_core_rect(rect: mikui_core::geometry::Rect) -> Rect {
    Rect::new(
        Point::new(rect.origin.x, rect.origin.y),
        Size::new(rect.size.width, rect.size.height),
    )
}

fn to_core_rect(rect: Rect) -> mikui_core::geometry::Rect {
    mikui_core::geometry::Rect::new(to_core_point(rect.origin), to_core_size(rect.size))
}

fn pause_menu_row_rect(rect: Rect, index: usize) -> Rect {
    const ROW_HEIGHT: f32 = 36.0;
    const ROW_GAP: f32 = 8.0;
    Rect::new(
        Point::new(
            rect.origin.x,
            rect.origin.y + index as f32 * (ROW_HEIGHT + ROW_GAP),
        ),
        Size::new(rect.size.width, ROW_HEIGHT),
    )
}

const QUIT_ROW: usize = 4;
const QUIT_TITLE: &str = "Quit to desktop?";
const QUIT_TOOLTIP: &str = "Exit to desktop.";
const TOOLTIP_SHOW_DELAY: Duration = Duration::from_millis(400);
const TOOLTIP_HIDE_DELAY: Duration = Duration::from_millis(120);

/// Paints the pause menu with a highlight on its current selection.
fn render_menu(scene: &mut Scene, rect: Rect, menu: &MenuList, theme: &WgpuTheme, active: bool) {
    for (index, item) in menu.items().iter().enumerate() {
        let row_rect = pause_menu_row_rect(rect, index);
        if active && menu.is_selected(index) && !item.is_disabled() {
            scene.quad(Quad {
                rect: row_rect,
                fill: Color::rgba(0.4, 0.6, 0.9, 0.35),
                corner_radii: CornerRadii::all(8.0),
                stroke: None,
            });
        }
        let mut label_style = theme.body_style();
        if item.is_disabled() {
            label_style.color.a *= 0.5;
        }
        let label_rect = Rect::new(
            Point::new(
                row_rect.origin.x + 12.0,
                row_rect.origin.y + (row_rect.size.height - label_style.line_height_px) * 0.5,
            ),
            Size::new(
                (row_rect.size.width - 24.0).max(0.0),
                label_style.line_height_px,
            ),
        );
        label(scene, label_rect, item.label(), label_style);
    }
}

/// Focus bounds around the existing settings controls, in logical pixels.
fn settings_focus_rect(rect: Rect, index: usize) -> Rect {
    let (offset, height) = match index {
        AUDIO_SETTING => (-8.0, 36.0),
        VOLUME_SETTING => (32.0, 48.0),
        QUALITY_SETTING => (104.0, 56.0),
        _ => (176.0, 36.0),
    };
    Rect::new(
        Point::new(rect.origin.x - 12.0, rect.origin.y + offset),
        Size::new(rect.size.width + 24.0, height),
    )
}

/// The settings column: audio, volume and quality, plus Back when editing.
fn render_settings(scene: &mut Scene, rect: Rect, hud: &HudState, theme: &WgpuTheme) {
    const VALUE_WIDTH: f32 = 48.0;
    if hud.overlay == OverlayState::Settings && !hud.composed.is_open() {
        if let Some(index) = hud.settings_menu.selected_index() {
            if !hud.settings_menu.is_item_disabled(index) {
                scene.quad(Quad {
                    rect: settings_focus_rect(rect, index),
                    fill: Color::rgba(0.4, 0.6, 0.9, 0.35),
                    corner_radii: CornerRadii::all(8.0),
                    stroke: None,
                });
            }
        }
    }
    let mut y = rect.origin.y;

    let pip_point = Point::new(rect.origin.x + 6.0, y + 10.0);
    status_pip(
        scene,
        pip_point,
        4.0,
        if hud.mute {
            theme.tokens.warning
        } else {
            theme.tokens.success
        },
        false,
    );
    label(
        scene,
        Rect::new(Point::new(rect.origin.x + 20.0, y), Size::new(80.0, 20.0)),
        "Audio (M)",
        theme.body_style(),
    );
    let switch = theme.toggle();
    let toggle_rect = Rect::new(
        Point::new(rect.width_end() - switch.width, y),
        Size::new(switch.width, switch.height),
    );
    toggle(scene, toggle_rect, !hud.mute, &switch);
    y += 20.0 + 16.0;

    label(
        scene,
        Rect::new(
            Point::new(rect.origin.x, y),
            Size::new((rect.size.width - VALUE_WIDTH - 8.0).max(0.0), 18.0),
        ),
        hud.settings_menu.items()[VOLUME_SETTING].label(),
        theme.text_style(TextVariant::Muted),
    );
    y += 20.0;
    let slider_rect = Rect::new(
        Point::new(rect.origin.x, y),
        Size::new(rect.size.width, 8.0),
    );
    let mut slider_style = theme.slider();
    if hud.mute {
        slider_style.filled_fill.a *= 0.5;
        slider_style.thumb_fill.a *= 0.5;
        slider_style.value_label_style.color.a *= 0.5;
    }
    slider(scene, slider_rect, hud.volume, &slider_style);
    let value_style = slider_style.value_label_style;
    // Keep the value beside the label so 0%/100% neither overlap "Volume"
    // nor extend beyond the settings column as the thumb reaches an endpoint.
    let value_rect = Rect::new(
        Point::new(rect.width_end() - VALUE_WIDTH, slider_rect.origin.y - 20.0),
        Size::new(VALUE_WIDTH, value_style.line_height_px),
    );
    label(scene, value_rect, hud.volume_label(), value_style);
    y += 36.0 + 16.0;

    label(
        scene,
        Rect::new(
            Point::new(rect.origin.x, y),
            Size::new(rect.size.width, 18.0),
        ),
        "Quality",
        theme.text_style(TextVariant::Muted),
    );
    y += 20.0;
    let select_rect = Rect::new(
        Point::new(rect.origin.x, y),
        Size::new((rect.size.width - 64.0).max(0.0), 28.0),
    );
    let mut layout = PanelLayout::<()>::default();
    segmented_select(
        scene,
        &mut layout,
        select_rect,
        &QUALITY_LABELS,
        hud.quality,
        &theme.segmented_select(),
        |_| (),
    );
    let quality_badge_rect = Rect::new(
        Point::new(select_rect.width_end() + 8.0, y + 2.0),
        Size::new(56.0, 24.0),
    );
    badge(
        scene,
        quality_badge_rect,
        QUALITY_LABELS[hud.quality].to_uppercase(),
        BadgeVariant::Secondary,
        BadgeSize::Sm,
        theme,
    );
    if hud.overlay == OverlayState::Settings {
        label(
            scene,
            settings_focus_rect(rect, BACK_SETTING).inset(mikui_graphics::Insets::all(8.0)),
            "Back",
            theme.body_style(),
        );
        label(
            scene,
            Rect::new(
                Point::new(rect.origin.x, rect.origin.y + 224.0),
                Size::new(rect.size.width, 48.0),
            ),
            "Up/Down: focus. Enter/South: cycle.\nEsc/East: back.",
            theme.text_style(TextVariant::Muted),
        );
    }
}

const MIN_HOST_SIZE: Size = Size::new(560.0, 420.0);

/// Window constraints are advisory on some platforms. Fit only the pause
/// overlay into the actual render viewport if the host is smaller; never
/// inflate the surface size or change the gameplay camera/base HUD.
fn pause_overlay_scale(viewport: Size) -> f32 {
    (viewport.width / MIN_HOST_SIZE.width)
        .min(viewport.height / MIN_HOST_SIZE.height)
        .clamp(f32::MIN_POSITIVE, 1.0)
}

fn pause_overlay_viewport(viewport: Size) -> Size {
    let scale = pause_overlay_scale(viewport);
    // Keep roundoff from putting the virtual viewport just below the minimum
    // and applying a second fit when collection layout asks for its bounds.
    Size::new(
        (viewport.width / scale).max(MIN_HOST_SIZE.width),
        (viewport.height / scale).max(MIN_HOST_SIZE.height),
    )
}

fn pause_panel_rect(viewport: Size) -> Rect {
    Rect::new(
        Point::new(
            (viewport.width - 560.0).max(0.0) * 0.5,
            (viewport.height - 420.0).max(0.0) * 0.5,
        ),
        Size::new(
            560.0_f32.min(viewport.width),
            420.0_f32.min(viewport.height),
        ),
    )
}

fn pause_menu_rect(content: Rect, title_height: f32) -> Rect {
    let advance = title_height + 12.0;
    Rect::new(
        Point::new(content.origin.x, content.origin.y + advance),
        Size::new(160.0, (content.size.height - advance).max(0.0)),
    )
}

fn field_guide_rect(viewport: Size, theme: &WgpuTheme) -> Rect {
    let viewport = pause_overlay_viewport(viewport);
    let content = pause_panel_rect(viewport).inset(theme.glass_panel_style().padding);
    let menu = pause_menu_rect(content, theme.title_style().line_height_px);
    Rect::new(menu.origin, Size::new(content.size.width, menu.size.height))
}

/// Panel and active column in the fitted coordinate space used by paint.
/// Keep the actual body returned by titled_dialog, including its title inset.
type OverlayLayout = (Rect, Rect);

/// The pause/settings overlay's outer chrome (a `glass_panel`) plus its
/// menu + settings columns, and — only in [`OverlayState::QuitConfirm`] —
/// a second `titled_dialog` stacked on top asking to confirm quitting.
///
/// `GlassMode::Solid`, not `Blur`: [`EmbeddedRenderer::render_into`]
/// doesn't wire up the `Primitive::Backdrop` blur lane yet (#175's
/// `render/embedded.rs` module doc — tracked as its own #187 follow-up), so
/// `Blur` would paint a `Color::TRANSPARENT`-filled panel here, i.e. an
/// outline with no visible chrome at all. `Solid` is the documented
/// fallback for exactly this case — "no blur cost," by construction.
fn draw_pause_overlay(
    scene: &mut Scene,
    viewport: Size,
    hud: &HudState,
    theme: &WgpuTheme,
) -> Option<OverlayLayout> {
    if viewport.width <= 0.0 || viewport.height <= 0.0 {
        return None; // A minimized/zero-sized surface cannot paint visible focus.
    }
    let scale = pause_overlay_scale(viewport);
    if scale < 1.0 {
        scene.push_transform(mikui_graphics::types::NodeTransform {
            pivot: Point::new(0.0, 0.0),
            rotation: 0.0,
            scale,
            opacity: 1.0,
        });
    }
    let layout = draw_pause_overlay_content(scene, pause_overlay_viewport(viewport), hud, theme);
    if scale < 1.0 {
        scene.pop_transform();
    }
    layout
}

fn draw_pause_overlay_content(
    scene: &mut Scene,
    viewport: Size,
    hud: &HudState,
    theme: &WgpuTheme,
) -> Option<OverlayLayout> {
    let panel = pause_panel_rect(viewport);
    let content = glass_panel(scene, panel, theme.glass_panel_style(), GlassMode::Solid);

    let title_style = theme.title_style();
    label(
        scene,
        Rect::new(
            content.origin,
            Size::new(content.size.width, title_style.line_height_px),
        ),
        hud.panel_title(),
        title_style,
    );
    let menu_rect = pause_menu_rect(content, title_style.line_height_px);
    if hud.overlay == OverlayState::CallSign {
        host_keyboard::render(scene, content, hud, theme);
        return Some((panel, content));
    }
    if hud.overlay == OverlayState::Collection {
        let guide = field_guide_rect(viewport, theme);
        hud.field_guide
            .render(scene, guide, theme, !hud.composed.is_open());
        return Some((panel, guide));
    }
    const COLUMN_GAP: f32 = 24.0;
    let settings_rect = Rect::new(
        Point::new(menu_rect.width_end() + COLUMN_GAP, menu_rect.origin.y),
        Size::new(
            (content.size.width - menu_rect.size.width - COLUMN_GAP).max(0.0),
            menu_rect.size.height,
        ),
    );

    render_menu(
        scene,
        menu_rect,
        &hud.menu,
        theme,
        hud.overlay == OverlayState::Open && !hud.composed.is_open(),
    );
    render_settings(scene, settings_rect, hud, theme);

    if hud.overlay == OverlayState::Open && !hud.composed.is_open() && hud.tooltip.is_visible() {
        let bubble_rect = tooltip_rect(
            pause_menu_row_rect(menu_rect, QUIT_ROW),
            Size::new(140.0, 36.0),
            TooltipPlacement::Top,
            TOOLTIP_GAP_PX,
            viewport,
        );
        tooltip(scene, bubble_rect, QUIT_TOOLTIP, theme);
    }

    if hud.overlay == OverlayState::QuitConfirm {
        let confirm_rect = Rect::new(
            Point::new(viewport.width * 0.5 - 160.0, viewport.height * 0.5 - 110.0),
            Size::new(320.0, 220.0),
        );
        let confirm_content = titled_dialog(
            scene,
            confirm_rect,
            QUIT_TITLE,
            theme.dialog(),
            theme.title_style(),
        );
        render_menu(
            scene,
            confirm_content,
            &hud.quit_menu,
            theme,
            !hud.composed.is_open(),
        );
        Some((confirm_rect, confirm_content))
    } else if hud.overlay == OverlayState::Settings {
        Some((panel, settings_rect))
    } else {
        Some((panel, menu_rect))
    }
}

/// Build this frame's full HUD scene: the always-on base HUD, plus the
/// pause overlay (and its nested quit-confirm dialog) whenever
/// `hud.overlay` isn't [`OverlayState::Closed`]. The host retains HUD state
/// and world-label placements between scene builds.
fn build_hud_scene(
    viewport: Size,
    elapsed_secs: f32,
    hud: &HudState,
    theme: &WgpuTheme,
    mvp: mat4::Mat4,
    world_anchor_layout: &mut WorldAnchorLayout,
) -> Scene {
    build_hud_frame(viewport, elapsed_secs, hud, theme, mvp, world_anchor_layout).0
}

fn build_hud_frame(
    viewport: Size,
    elapsed_secs: f32,
    hud: &HudState,
    theme: &WgpuTheme,
    mvp: mat4::Mat4,
    world_anchor_layout: &mut WorldAnchorLayout,
) -> (Scene, Option<OverlayLayout>) {
    let mut scene = Scene::new(viewport);
    draw_base_hud(&mut scene, viewport, elapsed_secs, hud, theme);
    world_labels::draw(&mut scene, mvp, theme, world_anchor_layout);
    let layout = if hud.overlay != OverlayState::Closed {
        draw_pause_overlay(&mut scene, viewport, hud, theme)
    } else {
        None
    };
    if hud.composed.is_open() {
        render_composed_menu_demo(&mut scene, viewport, hud, theme);
        return (scene, None);
    }
    (scene, layout)
}

struct HostApp {
    window: Option<Arc<Window>>,
    gpu: Option<Gpu<'static>>,
    viewport: Size,
    theme: WgpuTheme,
    hud: HudState,
    world_anchor_layout: WorldAnchorLayout,
    // Real anti-aliased TTF text via the Slug lane (#259), gated on this
    // crate's own `slug` feature (default ON — see its `Cargo.toml`): a
    // composite registry seeded with the built-in bitmap face plus Lato
    // Medium, selected by `EmbeddedRenderer::set_slug_font` in `resumed`.
    // With `--no-default-features`, HUD components use the built-in bitmap face.
    text_system: CompositeTextSystem,
    #[cfg(feature = "slug")]
    hud_font_id: mikui_text::FontId,
    start: Instant,
    tooltip_updated_at: Instant,
    window_focused: bool,
    #[cfg(feature = "game")]
    gamepad: Option<gilrs::Gilrs>,
    #[cfg(feature = "game")]
    sticks: std::collections::HashMap<usize, controller::VerticalStick>,
    last_toast_at: f32,
    toast_cycle: usize,
    /// Latest `CursorMoved` position, in logical window coordinates —
    /// `None` until the first move this window ever receives. Backs
    /// [`Self::on_primary_press`]: a `MouseInput` press needs
    /// *somewhere* to test against `OverlayStack::
    /// outside_press_dismisses`, and winit reports a button press with
    /// no position of its own.
    cursor_pos: Option<Point>,
}

impl HostApp {
    fn new() -> Self {
        #[cfg_attr(not(feature = "slug"), allow(unused_mut))]
        let mut text_system = CompositeTextSystem::new();
        #[cfg(feature = "slug")]
        let hud_font_id = text_system
            .register_sfnt_face(std::sync::Arc::from(LATO_MEDIUM_TTF), 0)
            .expect("Lato Medium registers");
        Self {
            window: None,
            gpu: None,
            viewport: Size::new(960.0, 720.0),
            theme: WgpuTheme::default(),
            hud: HudState::new(),
            world_anchor_layout: WorldAnchorLayout::default(),
            text_system,
            #[cfg(feature = "slug")]
            hud_font_id,
            start: Instant::now(),
            tooltip_updated_at: Instant::now(),
            window_focused: true,
            #[cfg(feature = "game")]
            gamepad: None,
            #[cfg(feature = "game")]
            sticks: std::collections::HashMap::new(),
            // Negative, not zero: the first `RedrawRequested` (elapsed ≈ 0)
            // must already satisfy `elapsed - last_toast_at >=
            // TOAST_INTERVAL_SECS`, so the first toast fires promptly
            // rather than only after one full interval of silence.
            last_toast_at: -TOAST_INTERVAL_SECS,
            toast_cycle: 0,
            cursor_pos: None,
        }
    }

    #[cfg(feature = "slug")]
    fn configure_font(&self, gpu: &mut Gpu<'_>) {
        gpu.embedded.set_slug_font(Some(self.hud_font_id));
        // #261 manual visual check: `MIKUI_SLUG_HINTING=light` opts the HUD
        // text into grid-fit glyph outlines, for an A/B screenshot against
        // the unset (`HintingMode::None`, byte-identical pre-#261) default —
        // see the #261 PR body for the exact comparison this drives.
        if std::env::var("MIKUI_SLUG_HINTING").as_deref() == Ok("light") {
            gpu.embedded
                .set_slug_hinting(mikui_text::HintingMode::Light);
        }
    }

    fn frame(&mut self) -> (mat4::Mat4, Scene, Option<OverlayLayout>, f64) {
        let elapsed = self.start.elapsed().as_secs_f32();
        // #263: `cpu_update_ms` times only the pure-CPU scene-build
        // work below — no GPU involvement — stopped before
        // `Gpu::render` starts its own `cpu_render_ms` clock.
        let update_start = Instant::now();
        maybe_fire_toast(
            &mut self.hud.toasts,
            &mut self.last_toast_at,
            &mut self.toast_cycle,
            elapsed,
        );
        self.update_tooltip(update_start);
        let mvp = world_labels::cube_mvp(self.viewport, elapsed);
        let (scene, layout) = build_hud_frame(
            self.viewport,
            elapsed,
            &self.hud,
            &self.theme,
            mvp,
            &mut self.world_anchor_layout,
        );
        let cpu_update_ms = update_start.elapsed().as_secs_f64() * 1000.0;
        (mvp, scene, layout, cpu_update_ms)
    }

    /// Re-registers the composed demo's stack-entry rect against its
    /// current real, painted bounds — see [`composed_menu_rect`]'s own
    /// doc for why this must run anywhere that rect could change: right
    /// after opening or cycling kind (both change row count, hence
    /// height) and on every resize (the anchor point depends on
    /// `viewport`). A no-op call while closed is harmless —
    /// `ComposedDemo::sync_rect` only ever touches the top stack entry,
    /// and there isn't one.
    fn sync_composed_rect(&mut self) {
        if !self.hud.composed.is_open() {
            return;
        }
        let rect = composed_menu_rect(self.viewport, &self.hud, &self.theme);
        self.hud.composed.sync_rect(to_core_rect(rect));
    }

    fn resize_hud(&mut self, size: winit::dpi::PhysicalSize<u32>, scale: f64) {
        // Match Gpu::resize: a minimized surface retains its last valid geometry.
        if size.width == 0 || size.height == 0 {
            return;
        }
        self.viewport = logical_viewport(size, scale);
        self.hud
            .field_guide
            .sync_viewport(field_guide_rect(self.viewport, &self.theme));
        self.sync_composed_rect();
    }

    /// `WindowEvent::CursorMoved`'s own handling, pulled out of
    /// `window_event` so it's callable (and testable) with no
    /// `ActiveEventLoop`/live window. `position` is already converted to
    /// logical window coordinates by the caller.
    fn on_cursor_moved(&mut self, position: Point) {
        self.cursor_pos = Some(position);
    }

    /// The composed demo's outside-press dismissal leg (#271 PR review:
    /// "the window handler ignores mouse ... events" — this is that
    /// handler) — `OverlayStack::outside_press_dismisses`, called
    /// directly the same way `handle_key` already calls `stack.pop()`
    /// directly for Escape, since this host has no `InputRouter` to do
    /// it for it (ADR 0012). Re-syncs the rect first, not just on open/
    /// cycle/resize: a Combobox's `row_count` shrinks and grows as its
    /// query filters rows (`ComposedMenuState::row_count`), which moves
    /// the `Side::Top`-anchored panel's `origin.y` on every keystroke —
    /// syncing right here, on the one path that actually reads the rect,
    /// means every other sync point is a (still worth keeping, cheaper
    /// than debugging why a stale one briefly existed) optimization, not
    /// what dismissal correctness depends on. No known cursor position
    /// yet (the very first event this window ever sees could be a press
    /// before any move) — nothing to test the press against, so skip
    /// rather than guess.
    fn on_primary_press(&mut self) {
        self.sync_composed_rect();
        if let Some(point) = self.cursor_pos {
            self.hud
                .composed
                .dismiss_on_outside_press(to_core_point(point));
        }
    }

    /// The composed demo's focus-loss dismissal leg (#271 PR review:
    /// "the window handler ignores ... focus-loss events" — this is that
    /// handler) — same ADR-0012 reason [`Self::on_primary_press`] calls
    /// `OverlayStack`'s own dismissal check directly rather than through
    /// a router.
    fn on_focus_lost(&mut self) {
        self.window_focused = false;
        self.hud.call_sign.cancel();
        #[cfg(feature = "game")]
        self.sticks.clear();
        self.cursor_pos = None;
        self.hud.composed.dismiss_on_focus_lost();
    }

    fn update_tooltip(&mut self, now: Instant) {
        let elapsed = now.duration_since(self.tooltip_updated_at);
        self.tooltip_updated_at = now;
        let active = self.window_focused
            && self.hud.overlay == OverlayState::Open
            && !self.hud.composed.is_open();
        let hovered = active
            && self.cursor_pos.is_some_and(|point| {
                let viewport = pause_overlay_viewport(self.viewport);
                let scale = pause_overlay_scale(self.viewport);
                let point = Point::new(point.x / scale, point.y / scale);
                let content =
                    pause_panel_rect(viewport).inset(self.theme.glass_panel_style().padding);
                let menu = pause_menu_rect(content, self.theme.title_style().line_height_px);
                mikui_graphics::rect_contains(pause_menu_row_rect(menu, QUIT_ROW), point)
            });
        self.hud.update_pause_tooltip(elapsed, active, hovered);
    }

    /// Routes keyboard and controller navigation to the active overlay (ADR 0012).
    fn handle_navigation(&mut self, key: Key) -> bool {
        if !self.window_focused {
            return false;
        }
        if self.hud.composed.is_open() {
            self.hud.composed.handle_key(key);
            return false;
        }
        match (self.hud.overlay, key) {
            (OverlayState::Closed, Key::Escape) => {
                self.hud.menu = build_pause_menu();
                self.hud.overlay = OverlayState::Open;
            }
            (OverlayState::Open, Key::Escape) => self.hud.overlay = OverlayState::Closed,
            (OverlayState::Open, key @ (Key::Up | Key::Down)) => self.hud.navigate_pause_menu(key),
            (OverlayState::Open, key) if key.is_activation() => {
                self.hud.menu.navigate(NavigationIntent::Activate);
                match self
                    .hud
                    .menu
                    .selected_item()
                    .filter(|item| !item.is_disabled())
                    .map(|item| item.label())
                {
                    Some("Resume") => self.hud.overlay = OverlayState::Closed,
                    Some("Settings") => {
                        self.hud.settings_menu = build_settings_menu(self.hud.mute);
                        self.hud.overlay = OverlayState::Settings;
                    }
                    Some("Field guide") => self.hud.overlay = OverlayState::Collection,
                    Some("Call sign") => self.hud.overlay = OverlayState::CallSign,
                    Some("Quit") => {
                        self.hud.quit_menu =
                            MenuList::builder().item("Cancel").item("Quit").build();
                        self.hud.overlay = OverlayState::QuitConfirm;
                    }
                    _ => {}
                }
            }
            (OverlayState::QuitConfirm, Key::Escape) => self.hud.overlay = OverlayState::Open,
            (OverlayState::QuitConfirm, key @ (Key::Up | Key::Down)) => {
                self.hud.quit_menu.navigate(if key == Key::Up {
                    NavigationIntent::Previous
                } else {
                    NavigationIntent::Next
                });
            }
            (OverlayState::QuitConfirm, key) if key.is_activation() => {
                if self.hud.quit_menu.navigate(NavigationIntent::Activate) != Routed::Consumed {
                    return false;
                }
                if self.hud.quit_menu.is_selected(1) {
                    return true;
                }
                self.hud.overlay = OverlayState::Open;
            }
            _ => {}
        }
        false
    }

    /// Returns an exit request; only the host event loop can terminate the app.
    fn handle_intent(&mut self, intent: NavigationIntent, now: Instant) -> bool {
        if self.keyboard_scope_active() {
            self.navigate_call_sign(intent, now);
            self.update_tooltip(now);
            return false;
        }
        let exit = if self.window_focused
            && !self.hud.composed.is_open()
            && matches!(
                self.hud.overlay,
                OverlayState::Settings | OverlayState::Collection
            ) {
            if self.hud.overlay == OverlayState::Settings {
                self.hud.navigate_settings(intent);
            } else if self.hud.field_guide.navigate(intent) == Routed::Ignored
                && matches!(intent, NavigationIntent::Back | NavigationIntent::Activate)
            {
                self.hud.menu.select_index(COLLECTION_ROW);
                self.hud.overlay = OverlayState::Open;
            }
            false
        } else {
            self.handle_navigation(intent.menu_key())
        };
        if self.hud.overlay == OverlayState::Collection {
            self.hud
                .field_guide
                .sync_viewport(field_guide_rect(self.viewport, &self.theme));
        }
        self.update_tooltip(now);
        exit
    }

    #[cfg(feature = "game")]
    fn handle_gamepad_button(&mut self, button: gilrs::Button, now: Instant) -> bool {
        controller::button_intent(button).is_some_and(|intent| self.handle_intent(intent, now))
    }

    /// The actual gilrs polling boundary. IDs are context-local numeric keys;
    /// native event codes are deliberately irrelevant to these logical bindings.
    /// Returns only an exit request, just like the keyboard/intent adapters.
    #[cfg(feature = "game")]
    fn handle_gamepad_event(&mut self, id: usize, event: gilrs::EventType, now: Instant) -> bool {
        match event {
            gilrs::EventType::ButtonPressed(button, _) => self.handle_gamepad_button(button, now),
            gilrs::EventType::AxisChanged(gilrs::Axis::LeftStickY, value, _)
                if self.window_focused =>
            {
                let intent = self.sticks.entry(id).or_default().update(value);
                intent.is_some_and(|intent| self.handle_intent(intent, now))
            }
            gilrs::EventType::Disconnected => {
                self.sticks.remove(&id);
                false
            }
            _ => false,
        }
    }

    /// Host-owned keyboard routing (ADR 0012).
    fn handle_key(&mut self, event: &KeyEvent, event_loop: &ActiveEventLoop) {
        if self.handle_host_key(&event.logical_key, event.physical_key, Instant::now()) {
            event_loop.exit();
        }
    }

    /// The actual winit key adapter, callable without a window or event loop.
    fn handle_host_key(&mut self, logical: &WinitKey, physical: PhysicalKey, now: Instant) -> bool {
        if !self.window_focused {
            return false;
        }
        if self.hud.composed.is_open() && physical == PhysicalKey::Code(KeyCode::Tab) {
            self.hud.composed.cycle();
            self.sync_composed_rect();
            return false;
        }
        let navigation = match logical {
            WinitKey::Named(NamedKey::Escape) => Some(NavigationIntent::Back),
            WinitKey::Named(NamedKey::ArrowUp) => Some(NavigationIntent::Previous),
            WinitKey::Named(NamedKey::ArrowDown) => Some(NavigationIntent::Next),
            WinitKey::Named(NamedKey::Enter) => Some(NavigationIntent::Activate),
            WinitKey::Named(NamedKey::Space) if !self.hud.composed.is_open() => {
                Some(NavigationIntent::Activate)
            }
            WinitKey::Character(s) if s == " " && !self.hud.composed.is_open() => {
                Some(NavigationIntent::Activate)
            }
            _ => None,
        };
        if let Some(key) = navigation {
            return self.handle_intent(key, now);
        }

        // The composed-menu demo (#271) takes priority over the pause
        // menu while it's open — same "only the topmost thing is live"
        // rule `OverlayBinding::handle_key` itself enforces one layer
        // down, just applied here to this file's own two independent
        // overlays instead of two stacked `OverlayEntry`s.
        if self.hud.composed.is_open() {
            // Alongside navigation and confirmation, forward typed characters and
            // Backspace — `Combobox`'s own `handle_key_down` appends/trims
            // its query on these (see its doc comment); `Dropdown`/
            // `Select` just pass them on to their shared `MenuList`,
            // which already ignores anything that isn't a key it knows.
            let key = match logical {
                WinitKey::Named(NamedKey::Enter) => mikui_core::input::Key::Enter,
                WinitKey::Named(NamedKey::Backspace) => mikui_core::input::Key::Backspace,
                // `Key::Char(' ')` would also reach Dropdown/Select's own
                // `" "`-confirms check via `as_str()`, but
                // `Key::is_activation()` only matches `Key::Space` — use
                // the real variant so a confirmed `KeyOutcome` reports it.
                WinitKey::Named(NamedKey::Space) => mikui_core::input::Key::Space,
                WinitKey::Character(s) => match s.chars().next() {
                    Some(c) if s.chars().count() == 1 => mikui_core::input::Key::Char(c),
                    _ => return false,
                },
                _ => return false,
            };
            self.hud.composed.handle_key(key);
            return false;
        }
        match self.hud.overlay {
            OverlayState::Closed => {
                if physical == PhysicalKey::Code(KeyCode::KeyC) {
                    self.hud.composed.open();
                    self.sync_composed_rect();
                }
            }
            OverlayState::Open | OverlayState::Settings => {
                if physical == PhysicalKey::Code(KeyCode::KeyM) {
                    self.hud.toggle_mute();
                }
            }
            OverlayState::QuitConfirm | OverlayState::Collection | OverlayState::CallSign => {}
        }
        false
    }
}

impl ApplicationHandler for HostApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let window = match event_loop.create_window(
            Window::default_attributes()
                .with_title("host-embed-wgpu — host-owned 3D + mikui HUD (#175)")
                .with_inner_size(winit::dpi::LogicalSize::new(960.0, 720.0))
                .with_min_inner_size(winit::dpi::LogicalSize::new(
                    MIN_HOST_SIZE.width,
                    MIN_HOST_SIZE.height,
                )),
        ) {
            Ok(window) => Arc::new(window),
            Err(error) => {
                eprintln!("host-embed-wgpu: failed to create window: {error}");
                event_loop.exit();
                return;
            }
        };
        #[cfg_attr(not(feature = "slug"), allow(unused_mut))]
        let mut gpu = pollster::block_on(Gpu::new(window.clone()));
        #[cfg(feature = "slug")]
        self.configure_font(&mut gpu);
        self.gpu = Some(gpu);
        self.window = Some(window.clone());
        self.resize_hud(window.inner_size(), window.scale_factor());
        window.request_redraw();
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        let window_matches = self
            .window
            .as_ref()
            .is_some_and(|window| window.id() == window_id);
        if !window_matches {
            return;
        }
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(gpu) = self.gpu.as_mut() {
                    gpu.resize(size.width, size.height);
                }
                let scale = self
                    .window
                    .as_ref()
                    .map(|window| window.scale_factor())
                    .unwrap_or(1.0);
                // The anchor point `composed_menu_rect` places the panel
                // against depends on `viewport` — re-register it so a
                // resize while the composed demo is open can't leave a
                // stale rect behind for the next outside-press check.
                self.resize_hud(size, scale);
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed && !event.repeat {
                    self.handle_key(&event, event_loop);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let scale = self
                    .window
                    .as_ref()
                    .map(|window| window.scale_factor())
                    .unwrap_or(1.0) as f32;
                self.on_cursor_moved(Point::new(
                    position.x as f32 / scale,
                    position.y as f32 / scale,
                ));
            }
            WindowEvent::CursorLeft { .. } => self.cursor_pos = None,
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => self.on_primary_press(),
            WindowEvent::Focused(false) => self.on_focus_lost(),
            WindowEvent::Focused(true) => self.window_focused = true,
            WindowEvent::RedrawRequested => {
                self.poll_keyboard(Instant::now());
                let (mvp, scene, _, cpu_update_ms) = self.frame();
                if let Some(gpu) = self.gpu.as_mut() {
                    if let Some(stats) = gpu.render(mvp, &scene, &self.text_system) {
                        log_frame_stats(cpu_update_ms, &stats, gpu.config.width, gpu.config.height);
                    }
                }
                if let Some(window) = self.window.as_ref() {
                    window.request_redraw();
                }
                return;
            }
            _ => {}
        }
        self.update_tooltip(Instant::now());
    }

    #[cfg(feature = "game")]
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // The host's continuous redraws already wake the event loop.
        while let Some(event) = self.gamepad.as_mut().and_then(gilrs::Gilrs::next_event) {
            let now = Instant::now();
            if self.handle_gamepad_event(event.id.into(), event.event, now) {
                event_loop.exit();
                break;
            }
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // CI smoke (no display server): build the HUD scene once, then return
    // *before* `EventLoop::new()` — not inside `resumed`. On a displayless
    // Linux host (no X11, no Wayland) `EventLoop::new()` itself fails, so
    // `resumed` never runs to reach a headless check placed there; the
    // check has to happen before the event loop is constructed at all.
    if std::env::var_os("HEADLESS").is_some() {
        let viewport = Size::new(960.0, 720.0);
        let _ = build_hud_scene(
            viewport,
            0.0,
            &HudState::new(),
            &WgpuTheme::default(),
            world_labels::cube_mvp(viewport, 0.0),
            &mut WorldAnchorLayout::default(),
        );
        return Ok(());
    }

    #[cfg(all(target_os = "macos", feature = "appkit-accessibility"))]
    if std::env::var("MIKUI_APPKIT").as_deref() == Ok("1") {
        return appkit::run(HostApp::new());
    }
    let event_loop = EventLoop::new()?;
    event_loop.run_app(&mut desktop_host())?;
    Ok(())
}

fn desktop_host() -> HostApp {
    #[cfg_attr(not(feature = "game"), allow(unused_mut))]
    let mut app = HostApp::new();
    #[cfg(feature = "game")]
    match gilrs::Gilrs::new() {
        Ok(gamepad) => app.gamepad = Some(gamepad),
        Err(error) => eprintln!("gamepad support unavailable ({error})"),
    }
    app
}

/// A filled circle of `radius` at `center`, with an optional halo ring of 1.5
/// times the radius at 35 % alpha. A plain scene circle: this host draws its
/// HUD straight into a `Scene`, with no element tree.
fn status_pip(scene: &mut Scene, center: Point, radius: f32, color: Color, halo: bool) {
    let circle = |scene: &mut Scene, radius: f32, fill: Color| {
        scene.quad(Quad {
            rect: Rect::new(
                Point::new(center.x - radius, center.y - radius),
                Size::new(radius * 2.0, radius * 2.0),
            ),
            fill,
            corner_radii: CornerRadii::all(radius),
            stroke: None,
        });
    };
    if halo {
        circle(scene, radius * 1.5, color.multiply_alpha(0.35));
    }
    circle(scene, radius, color);
}

#[cfg(test)]
mod profile;

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_graphics::Primitive;

    fn host_key(app: &mut HostApp, key: NamedKey) {
        assert!(!app.handle_host_key(
            &WinitKey::Named(key),
            PhysicalKey::Unidentified(winit::keyboard::NativeKeyCode::Unidentified),
            app.tooltip_updated_at,
        ));
    }

    fn assert_settings_focus(app: &HostApp, selected: usize) {
        assert_eq!(app.hud.overlay, OverlayState::Settings);
        assert_eq!(app.hud.settings_menu.selected_index(), Some(selected));
        let scene = demo_scene(app.viewport, 0.0, &app.hud, &app.theme);
        let highlights: Vec<_> = scene
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Quad(q) if q.fill == Color::rgba(0.4, 0.6, 0.9, 0.35) => Some(q.rect),
                _ => None,
            })
            .collect();
        let content = pause_panel_rect(app.viewport).inset(app.theme.glass_panel_style().padding);
        let menu = pause_menu_rect(content, app.theme.title_style().line_height_px);
        let settings = Rect::new(
            Point::new(menu.width_end() + 24.0, menu.origin.y),
            Size::new(
                content.size.width - menu.size.width - 24.0,
                menu.size.height,
            ),
        );
        assert_eq!(highlights, [settings_focus_rect(settings, selected)]);
        for rect in highlights
            .into_iter()
            .chain(scene.primitives.iter().filter_map(|p| match p {
                Primitive::Text(t) => Some(t.rect),
                _ => None,
            }))
        {
            assert!(rect.origin.x >= 0.0 && rect.origin.y >= 0.0, "{rect:?}");
            assert!(
                rect.width_end() <= app.viewport.width && rect.height_end() <= app.viewport.height,
                "{rect:?}"
            );
        }
        assert!(!has_text(&scene, QUIT_TOOLTIP));
    }

    #[test]
    fn settings_keyboard_tour_skips_disabled_volume_and_restores_focus() {
        let mut app = HostApp::new();
        app.viewport = Size::new(1280.0, 800.0);
        for key in [NamedKey::Escape, NamedKey::ArrowDown, NamedKey::Enter] {
            host_key(&mut app, key);
        }
        assert_settings_focus(&app, AUDIO_SETTING);
        host_key(&mut app, NamedKey::Space);
        assert!(app.hud.mute);
        assert!(app.hud.settings_menu.is_item_disabled(VOLUME_SETTING));
        host_key(&mut app, NamedKey::ArrowDown);
        assert_settings_focus(&app, QUALITY_SETTING);
        host_key(&mut app, NamedKey::Enter);
        assert_eq!(app.hud.quality, 2);
        host_key(&mut app, NamedKey::Enter);
        assert_eq!(app.hud.quality, 0);
        host_key(&mut app, NamedKey::ArrowUp);
        assert_settings_focus(&app, AUDIO_SETTING);
        host_key(&mut app, NamedKey::Enter);
        assert!(!app.hud.mute);
        host_key(&mut app, NamedKey::ArrowDown);
        assert_settings_focus(&app, VOLUME_SETTING);
        for expected in [0.75, 0.85, 0.95, 1.0, 0.0] {
            host_key(&mut app, NamedKey::Enter);
            assert_eq!(app.hud.volume, expected);
            assert_settings_focus(&app, VOLUME_SETTING);
        }
        assert_eq!(app.hud.volume, 0.0, "volume cycles through 100% to 0%");
        host_key(&mut app, NamedKey::Enter);
        assert_eq!(app.hud.volume, 0.1);

        // The existing shortcut can disable the selected control. Repair focus.
        assert!(!app.handle_host_key(
            &WinitKey::Character("m".into()),
            PhysicalKey::Code(KeyCode::KeyM),
            app.tooltip_updated_at
        ));
        assert_settings_focus(&app, AUDIO_SETTING);
        app.hud.settings_menu.select_index(VOLUME_SETTING);
        host_key(&mut app, NamedKey::Enter);
        assert_eq!(
            app.hud.volume, 0.1,
            "even an explicit disabled selection cannot activate"
        );
        host_key(&mut app, NamedKey::ArrowUp);
        host_key(&mut app, NamedKey::ArrowUp);
        assert_settings_focus(&app, BACK_SETTING);
        host_key(&mut app, NamedKey::ArrowDown);
        assert_settings_focus(&app, AUDIO_SETTING);
        host_key(&mut app, NamedKey::ArrowUp);
        assert_settings_focus(&app, BACK_SETTING);
        host_key(&mut app, NamedKey::Enter);
        assert_eq!(app.hud.overlay, OverlayState::Open);
        assert!(app.hud.menu.is_selected(SETTINGS_ROW));
        host_key(&mut app, NamedKey::Enter);
        assert_settings_focus(&app, AUDIO_SETTING);
        assert!(app.hud.mute);
        assert_eq!(app.hud.volume, 0.1);
        assert_eq!(app.hud.quality, 0);
        host_key(&mut app, NamedKey::Escape);
        assert_eq!(app.hud.overlay, OverlayState::Open);
        assert!(app.hud.menu.is_selected(SETTINGS_ROW));
        host_key(&mut app, NamedKey::Escape);
        assert_eq!(app.hud.overlay, OverlayState::Closed);
    }

    #[test]
    fn settings_overlays_and_blur_block_underlying_actions() {
        let mut app = HostApp::new();
        for key in [NamedKey::Escape, NamedKey::ArrowDown, NamedKey::Enter] {
            host_key(&mut app, key);
        }
        app.hud.composed.open();
        host_key(&mut app, NamedKey::ArrowDown);
        assert_eq!(app.hud.settings_menu.selected_index(), Some(AUDIO_SETTING));
        host_key(&mut app, NamedKey::Enter);
        assert!(!app.hud.composed.is_open());
        assert!(
            !app.hud.mute,
            "top overlay confirmation must not toggle settings"
        );
        app.hud.composed.open();
        let scene = demo_scene(app.viewport, 0.0, &app.hud, &app.theme);
        assert!(!scene.primitives.iter().any(
            |p| matches!(p, Primitive::Quad(q) if q.fill == Color::rgba(0.4, 0.6, 0.9, 0.35))
        ));
        host_key(&mut app, NamedKey::Escape);
        assert_settings_focus(&app, AUDIO_SETTING);
        app.on_focus_lost();
        for key in [NamedKey::Enter, NamedKey::ArrowDown, NamedKey::Escape] {
            host_key(&mut app, key);
        }
        assert!(!app.hud.mute);
        assert_settings_focus(&app, AUDIO_SETTING);
        app.window_focused = true;
        host_key(&mut app, NamedKey::Enter);
        assert!(app.hud.mute);

        // A quit confirmation owns activation; M must not affect audio there.
        host_key(&mut app, NamedKey::Escape);
        host_key(&mut app, NamedKey::ArrowUp);
        host_key(&mut app, NamedKey::ArrowUp);
        host_key(&mut app, NamedKey::Enter);
        assert_eq!(app.hud.overlay, OverlayState::QuitConfirm);
        assert!(!app.handle_host_key(
            &WinitKey::Character("m".into()),
            PhysicalKey::Code(KeyCode::KeyM),
            app.tooltip_updated_at
        ));
        assert!(app.hud.mute);
        host_key(&mut app, NamedKey::Space);
        assert_eq!(app.hud.overlay, OverlayState::Open);
    }

    #[cfg(feature = "game")]
    #[test]
    fn settings_controller_buttons_and_stick_use_the_host_intent_path() {
        use gilrs::Button;
        let mut app = HostApp::new();
        app.viewport = Size::new(1280.0, 800.0);
        let now = app.tooltip_updated_at;
        for button in [Button::Start, Button::DPadDown, Button::South] {
            assert!(!app.handle_gamepad_button(button, now));
        }
        assert_settings_focus(&app, AUDIO_SETTING);
        app.handle_gamepad_button(Button::South, now);
        assert!(app.hud.mute);
        let mut stick = controller::VerticalStick::default();
        let intent = stick.update(-0.7).expect("down tilt");
        assert!(!app.handle_intent(intent, now));
        assert_settings_focus(&app, QUALITY_SETTING);
        assert_eq!(stick.update(-1.0), None, "no held-stick repeat");
        app.handle_gamepad_button(Button::South, now);
        assert_eq!(app.hud.quality, 2);
        app.handle_gamepad_button(Button::DPadDown, now);
        assert_settings_focus(&app, BACK_SETTING);
        app.handle_gamepad_button(Button::South, now);
        assert_eq!(app.hud.overlay, OverlayState::Open);
        assert!(app.hud.menu.is_selected(SETTINGS_ROW));
        app.handle_gamepad_button(Button::South, now);
        assert_settings_focus(&app, AUDIO_SETTING);
        app.handle_gamepad_button(Button::South, now);
        assert!(!app.hud.mute);
        app.handle_gamepad_button(Button::DPadDown, now);
        assert_settings_focus(&app, VOLUME_SETTING);
        app.handle_gamepad_button(Button::South, now);
        assert_eq!(app.hud.volume, 0.75);
        app.handle_gamepad_button(Button::East, now);
        assert_eq!(app.hud.overlay, OverlayState::Open);
        app.handle_gamepad_button(Button::South, now);
        app.hud.composed.open();
        app.handle_gamepad_button(Button::South, now);
        assert!(!app.hud.mute, "top overlay owns confirm");
        app.on_focus_lost();
        app.handle_gamepad_button(Button::South, now);
        app.handle_gamepad_button(Button::East, now);
        assert!(!app.hud.mute);
        assert_eq!(app.hud.overlay, OverlayState::Settings);
    }

    #[test]
    fn controller_intent_tour_at_handheld_size() {
        let mut app = HostApp::new();
        app.viewport = Size::new(1280.0, 800.0);
        let now = app.tooltip_updated_at;
        let started = Instant::now();
        let mut scenes = 0;
        for (intent, overlay, selected) in [
            (NavigationIntent::Back, OverlayState::Open, 0),
            (NavigationIntent::Previous, OverlayState::Open, QUIT_ROW),
            (NavigationIntent::Next, OverlayState::Open, 0),
            (NavigationIntent::Activate, OverlayState::Closed, 0),
            (NavigationIntent::Back, OverlayState::Open, 0),
            (NavigationIntent::Previous, OverlayState::Open, QUIT_ROW),
            (NavigationIntent::Activate, OverlayState::QuitConfirm, 0),
            (NavigationIntent::Activate, OverlayState::Open, QUIT_ROW),
            (NavigationIntent::Activate, OverlayState::QuitConfirm, 0),
            (NavigationIntent::Next, OverlayState::QuitConfirm, 1),
            (NavigationIntent::Back, OverlayState::Open, QUIT_ROW),
            (NavigationIntent::Activate, OverlayState::QuitConfirm, 0),
            (NavigationIntent::Previous, OverlayState::QuitConfirm, 1),
        ] {
            assert!(!app.handle_intent(intent, now));
            assert_eq!(app.hud.overlay, overlay);
            let menu = if overlay == OverlayState::QuitConfirm {
                &app.hud.quit_menu
            } else {
                &app.hud.menu
            };
            assert!(menu.is_selected(selected));
            let scene = demo_scene(app.viewport, 0.0, &app.hud, &app.theme);
            let highlights: Vec<_> = scene
                .primitives
                .iter()
                .filter_map(|p| match p {
                    Primitive::Quad(q) if q.fill == Color::rgba(0.4, 0.6, 0.9, 0.35) => Some(q),
                    _ => None,
                })
                .collect();
            assert_eq!(
                highlights.len(),
                usize::from(overlay != OverlayState::Closed)
            );
            for quad in highlights {
                assert!(quad.rect.origin.x >= 0.0 && quad.rect.origin.y >= 0.0);
                assert!(quad.rect.width_end() <= 1280.0 && quad.rect.height_end() <= 800.0);
                assert_eq!(quad.rect.size.height, 36.0);
            }
            for primitive in &scene.primitives {
                if let Primitive::Text(text) = primitive {
                    assert!(
                        text.rect.origin.x >= 0.0 && text.rect.origin.y >= 0.0,
                        "{}",
                        text.content
                    );
                    assert!(
                        text.rect.width_end() <= 1280.0 && text.rect.height_end() <= 800.0,
                        "{}",
                        text.content
                    );
                }
            }
            scenes += 1;
        }
        assert!(app.handle_intent(NavigationIntent::Activate, now));
        app.on_focus_lost();
        assert!(!app.handle_intent(NavigationIntent::Activate, now));
        assert!(!app.handle_intent(NavigationIntent::Back, now));
        assert_eq!(app.hud.overlay, OverlayState::QuitConfirm);
        println!(
            "navigation_tour viewport=1280x800 scenes={scenes} cpu_tour_us={} mode=cpu_scene_only",
            started.elapsed().as_micros()
        );
    }

    #[cfg(feature = "game")]
    #[test]
    fn controller_buttons_confirm_cancel_and_respect_window_focus() {
        use gilrs::Button;
        let mut app = HostApp::new();
        let now = app.tooltip_updated_at;
        for button in [Button::Start, Button::DPadUp, Button::South] {
            assert!(!app.handle_gamepad_button(button, now));
        }
        assert_eq!(app.hud.overlay, OverlayState::QuitConfirm);
        assert!(!app.handle_gamepad_button(Button::East, now));
        assert_eq!(app.hud.overlay, OverlayState::Open);
        assert!(app.hud.menu.is_selected(QUIT_ROW));
        assert!(!app.handle_gamepad_button(Button::South, now));
        assert!(!app.handle_gamepad_button(Button::DPadDown, now));
        assert!(app.handle_gamepad_button(Button::South, now));
        app.on_focus_lost();
        assert!(!app.handle_gamepad_button(Button::South, now));
        assert!(!app.handle_gamepad_button(Button::East, now));
        assert_eq!(app.hud.overlay, OverlayState::QuitConfirm);
    }

    /// Run alone in release with default features (Slug) or
    /// --no-default-features (bitmap). See PROFILING.md for exact commands.
    #[test]
    #[ignore = "requires a GPU adapter for HUD profiling"]
    fn profile_embedded_hud_geometry() {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
                .expect("HUD profiling GPU adapter");
        let info = adapter.get_info();
        assert_ne!(info.device_type, wgpu::DeviceType::Cpu);
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_features: wgpu::Features::TIMESTAMP_QUERY,
            ..Default::default()
        }))
        .expect("HUD profiling requires real GPU timestamp queries");
        let (width, height) = if std::env::var_os("MIKUI_HUD_PROFILE_HANDHELD").is_some() {
            (1280, 800)
        } else {
            (1920, 1080)
        };
        let format = wgpu::TextureFormat::Bgra8UnormSrgb;
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Embedded HUD profiling target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let period_ns = queue.get_timestamp_period();
        assert!(period_ns.is_finite() && period_ns > 0.0);
        println!(
            "hud_profile schema=4 mode=offscreen backend={:?} text_lane={} target_px={width}x{height} scene_size={width}x{height} format={format:?} timestamp_period_ns={period_ns} cold_frames=1 warm_frames=60",
            info.backend, profile::TEXT_LANE
        );
        let (queries, resolve, readback) = make_gpu_timing_slot(&device);
        let viewport = Size::new(width as f32, height as f32);
        let elapsed = 0.0;
        let mvp = world_labels::cube_mvp(viewport, elapsed);

        for overlay in [
            OverlayState::Open,
            OverlayState::Settings,
            OverlayState::QuitConfirm,
        ] {
            let mut host = HostApp::new();
            host.hud.overlay = overlay;
            maybe_fire_toast(
                &mut host.hud.toasts,
                &mut host.last_toast_at,
                &mut host.toast_cycle,
                elapsed,
            );
            host.hud.menu.select_index(QUIT_ROW);
            host.hud.settings_menu.select_index(QUALITY_SETTING);
            let tooltip_active = overlay == OverlayState::Open;
            host.hud
                .update_pause_tooltip(Duration::ZERO, tooltip_active, false);
            host.hud
                .update_pause_tooltip(TOOLTIP_SHOW_DELAY, tooltip_active, false);
            assert_eq!(host.hud.tooltip.is_visible(), tooltip_active);
            let mut embedded = EmbeddedRenderer::new(&device, format, EmbeddedColorSpace::Linear);
            #[cfg(feature = "slug")]
            embedded.set_slug_font(Some(host.hud_font_id));

            let mut previous_end_tick = 0;
            for frame in 0..61 {
                let update_start = Instant::now();
                let scene = build_hud_scene(
                    viewport,
                    elapsed,
                    &host.hud,
                    &host.theme,
                    mvp,
                    &mut host.world_anchor_layout,
                );
                let cpu_update_ms = update_start.elapsed().as_secs_f64() * 1000.0;

                let render_start = Instant::now();
                let mut encoder = device.create_command_encoder(&Default::default());
                drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                }));
                let ui_start = Instant::now();
                embedded.render_into_timed(
                    &device,
                    &queue,
                    &mut encoder,
                    &view,
                    (width, height),
                    &scene,
                    &host.text_system,
                    Some(wgpu::RenderPassTimestampWrites {
                        query_set: &queries,
                        beginning_of_pass_write_index: Some(0),
                        end_of_pass_write_index: Some(1),
                    }),
                );
                let cpu_ui_ms = ui_start.elapsed().as_secs_f64() * 1000.0;
                queue.submit([encoder.finish()]);
                let cpu_render_ms = render_start.elapsed().as_secs_f64() * 1000.0;

                // Resolve in a later submission, after the timestamp writes complete.
                device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
                let mut encoder = device.create_command_encoder(&Default::default());
                encoder.resolve_query_set(&queries, 0..2, &resolve, 0);
                encoder.copy_buffer_to_buffer(&resolve, 0, &readback, 0, 16);
                queue.submit([encoder.finish()]);
                let slice = readback.slice(..16);
                slice.map_async(wgpu::MapMode::Read, |result| result.unwrap());
                device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
                let mapped = slice.get_mapped_range().unwrap();
                let ticks: &[u64] = bytemuck::cast_slice(&mapped);
                let (begin_tick, end_tick) = (ticks[0], ticks[1]);
                drop(mapped);
                readback.unmap();
                assert!(begin_tick > previous_end_tick && end_tick > begin_tick);
                previous_end_tick = end_tick;
                let gpu_hud_ms = (end_tick - begin_tick) as f64 * f64::from(period_ns) / 1e6;
                let stats = FrameStats::new(
                    &embedded,
                    0.0,
                    cpu_render_ms,
                    cpu_ui_ms,
                    GpuTimingStatus::HudOnly(gpu_hud_ms),
                    u64::from(width * height) * 4,
                );
                let memory = stats.memory;
                assert_eq!(
                    memory.slug_geometry_uploaded_bytes > 0,
                    cfg!(feature = "slug") && frame == 0
                );
                let line = format_frame_stats(cpu_update_ms, &stats);
                // The live bitmap logger omits Slug fields. Keep both offscreen
                // lanes comparable without reporting a measured preparation time.
                #[cfg(not(feature = "slug"))]
                let line = format!(
                    "{line} slug_prepare_ms=unavailable slug_geometry_upload_bytes={} slug_geometry_resident_bytes={}",
                    memory.slug_geometry_uploaded_bytes, memory.slug_geometry_resident_bytes,
                );
                println!(
                    "{line} overlay={overlay:?} frame={frame} phase={} gpu_hud_begin_tick={begin_tick} gpu_hud_end_tick={end_tick} ui_cpu_ms={:.3} triangle_vertex_bytes={} shadow_vertex_bytes={} slug_draw_buffer_bytes={} {}",
                    if frame == 0 { "cold" } else { "warm" },
                    cpu_update_ms + cpu_ui_ms,
                    memory.triangle_vertex_bytes,
                    memory.shadow_vertex_bytes,
                    memory.slug_draw_bytes,
                    profile::slug_cache_fields(&embedded),
                );
            }
        }
    }

    #[test]
    fn build_cube_vertices_emits_six_faces_of_two_triangles() {
        let vertices = build_cube_vertices();
        assert_eq!(vertices.len(), 36, "6 faces x 2 triangles x 3 vertices");
    }

    #[test]
    fn build_cube_vertices_shades_the_lit_face_brighter_than_its_opposite() {
        // The +Y face (index 2 -> vertices[12]) points mostly toward the
        // fixed light; its opposite, -Y (index 3 -> vertices[18]), points
        // away from it and must come out darker despite a lighter base
        // color — proving the per-face Lambertian term, not just the base
        // color, drives the baked vertex color.
        let vertices = build_cube_vertices();
        let top: f32 = vertices[12].color.iter().sum();
        let bottom: f32 = vertices[18].color.iter().sum();
        assert!(
            top > bottom,
            "lit +Y face ({top}) must be brighter than its opposite -Y face ({bottom})"
        );
    }

    #[test]
    fn slot_ring_alternates_write_slots_and_lags_the_resolve_slot_by_one() {
        // The exact sequence #263's review asked to see pinned down: no
        // resolve target until a slot has actually been written once, then
        // alternating write slots with the resolve slot always one step
        // behind (never the slot just written this same call).
        let mut ring = SlotRing::new();
        assert_eq!(
            ring.advance(),
            (0, None),
            "first call: nothing to resolve yet"
        );
        assert_eq!(
            ring.advance(),
            (1, Some(0)),
            "second call: write slot 1, resolve the slot the first call wrote"
        );
        assert_eq!(
            ring.advance(),
            (0, Some(1)),
            "third call: write slot 0 again, resolve the slot the second call wrote"
        );
        assert_eq!(ring.advance(), (1, Some(0)));
    }

    #[test]
    fn depth_texture_bytes_is_four_bytes_per_texel() {
        assert_eq!(depth_texture_bytes(960, 720), 960 * 720 * 4);
    }

    #[test]
    fn depth_texture_bytes_floors_zero_dimensions_to_one_pixel() {
        // `.max(1)` inside the helper, mirroring `create_depth_view`'s own
        // zero-size guard — a 0-sized texture is invalid, not 0 bytes.
        assert_eq!(depth_texture_bytes(0, 0), 4);
    }

    #[test]
    fn gpu_frame_timings_converts_ticks_to_milliseconds_via_the_period() {
        // 1,000,000 ticks at a 1ns period is 1ms; period scaling must apply
        // per delta, not just to the final total. `hud_ms` is `t2..t3`
        // (the HUD pass's own begin/end, bracketed directly since #264),
        // independent of `t1`; `total_ms` is `t0..t3`, not `cube_ms +
        // hud_ms` summed.
        let timings = gpu_frame_timings(0, 1_000_000, 2_000_000, 4_000_000, 1.0);
        assert_eq!(timings.cube_ms, Some(1.0));
        assert_eq!(timings.hud_ms, Some(2.0));
        assert_eq!(timings.total_ms, Some(4.0));
    }

    #[test]
    fn gpu_frame_timings_reports_unreliable_for_an_out_of_order_pair() {
        // The regression this guards: a `to < from` pair (observed on real
        // hardware — see the module doc) must become `None`, never a
        // `u64::wrapping_sub` artifact that reads as a bogus
        // multi-trillion-millisecond value. Period `1_000_000.0` ns/tick
        // makes each tick exactly 1ms, so the expected deltas below are
        // round numbers.
        let timings = gpu_frame_timings(10, 5, 5, 20, 1_000_000.0);
        assert_eq!(
            timings.cube_ms, None,
            "an out-of-order (t1 < t0) pair must not produce a wrapped value"
        );
        assert_eq!(
            timings.hud_ms,
            Some(15.0),
            "a well-ordered pair elsewhere in the same frame stays unaffected"
        );
        assert_eq!(
            timings.total_ms,
            Some(10.0),
            "t0..t3 is independently well-ordered even though t0..t1 is not"
        );
    }

    fn sample_frame_stats(gpu: GpuTimingStatus) -> FrameStats {
        FrameStats {
            #[cfg(feature = "slug")]
            slug_prepare_ms: 0.025,
            cpu_acquire_ms: 0.001,
            cpu_render_ms: 0.412,
            cpu_ui_ms: 0.183,
            gpu,
            memory: EmbeddedFrameMemory {
                triangle_vertex_bytes: 100,
                image_vertex_bytes: 264,
                image_texture_allocated_bytes: 8,
                image_texture_referenced_bytes: 24,
                image_cache_bytes: 80,
                clip_mask_bytes: 128,
                noop_clip_mask_bytes: 48,
                used_noop_clip_mask: true,
                ..Default::default()
            },
            host_gpu_mem_bytes: 2_764_864,
        }
    }

    #[test]
    fn format_frame_stats_is_grep_and_parse_friendly_when_gpu_timing_is_supported() {
        let stats = sample_frame_stats(GpuTimingStatus::Timings(GpuFrameTimings {
            cube_ms: Some(0.02),
            hud_ms: Some(0.061),
            total_ms: Some(0.081),
        }));
        let line = format_frame_stats(0.015, &stats);

        assert!(line.starts_with("frame_stats "), "{line}");
        for key in [
            "cpu_update_ms=",
            "cpu_acquire_ms=",
            "cpu_render_ms=",
            "cpu_ui_ms=",
            "gpu_cube_ms=",
            "gpu_hud_ms=",
            "gpu_frame_ms=",
            "ui_gpu_mem_bytes=564",
            "host_gpu_mem_bytes=2764864",
            "transient_buffer_allocation_bytes=492",
            "triangle_reused_bytes=0",
            "triangle_cache_bytes=0",
            "image_vertex_bytes=264",
            "image_texture_allocated_bytes=8",
            "image_texture_referenced_bytes=24",
            "image_cache_bytes=80",
            "clip_mask_bytes=128",
            "noop_clip_mask_bytes=48",
            "used_noop_clip_mask=true",
        ] {
            assert!(line.contains(key), "{line} must contain {key}");
        }
        assert!(
            !line.contains("unsupported") && !line.contains("pending"),
            "{line}"
        );
    }

    #[test]
    fn format_frame_stats_marks_gpu_timing_unsupported_without_cube_or_hud_fields() {
        let stats = sample_frame_stats(GpuTimingStatus::Unsupported);
        let line = format_frame_stats(0.015, &stats);

        assert!(line.contains("gpu_frame_ms=unsupported"), "{line}");
        assert!(
            !line.contains("gpu_cube_ms=") && !line.contains("gpu_hud_ms="),
            "an unsupported adapter must not print per-pass GPU fields at all: {line}"
        );
        for key in [
            "cpu_update_ms=",
            "cpu_acquire_ms=",
            "cpu_render_ms=",
            "cpu_ui_ms=",
            "ui_gpu_mem_bytes=",
            "host_gpu_mem_bytes=",
        ] {
            assert!(line.contains(key), "{line} must contain {key}");
        }
    }

    #[test]
    fn format_frame_stats_marks_gpu_timing_pending_without_cube_or_hud_fields() {
        // Distinct from `Unsupported` (#263 review): the first frame only,
        // before double-buffering has anything to resolve yet — not a
        // permanent "this adapter can't do it" state.
        let stats = sample_frame_stats(GpuTimingStatus::Pending);
        let line = format_frame_stats(0.015, &stats);

        assert!(line.contains("gpu_frame_ms=pending"), "{line}");
        assert!(
            !line.contains("gpu_cube_ms=") && !line.contains("gpu_hud_ms="),
            "a pending sample must not print per-pass GPU fields at all: {line}"
        );
    }

    #[test]
    fn format_frame_stats_surfaces_unreliable_gpu_deltas_by_name() {
        let stats = sample_frame_stats(GpuTimingStatus::Timings(GpuFrameTimings {
            cube_ms: None,
            hud_ms: Some(0.061),
            total_ms: None,
        }));
        let line = format_frame_stats(0.015, &stats);

        assert!(line.contains("gpu_cube_ms=unreliable"), "{line}");
        assert!(line.contains("gpu_hud_ms=0.061"), "{line}");
        assert!(line.contains("gpu_frame_ms=unreliable"), "{line}");
    }

    fn viewport() -> Size {
        Size::new(960.0, 720.0)
    }

    fn demo_scene(viewport: Size, elapsed: f32, hud: &HudState, theme: &WgpuTheme) -> Scene {
        build_hud_scene(
            viewport,
            elapsed,
            hud,
            theme,
            world_labels::cube_mvp(viewport, elapsed),
            &mut WorldAnchorLayout::default(),
        )
    }

    fn has_text(scene: &Scene, content: &str) -> bool {
        scene
            .primitives
            .iter()
            .any(|p| matches!(p, Primitive::Text(t) if t.content == content))
    }

    fn badge_rect(scene: &Scene, label: &str) -> Option<Rect> {
        scene.primitives.windows(2).find_map(|pair| match pair {
            [Primitive::Quad(quad), Primitive::Text(text)] if text.content == label => {
                Some(quad.rect)
            }
            #[cfg(feature = "slug")]
            [Primitive::VectorPath(path), Primitive::Text(text)] if text.content == label => {
                let bounds = path.path.bounds;
                Some(Rect::new(
                    Point::new(
                        path.origin_px[0] + bounds.min.x * path.scale_px_per_unit,
                        path.origin_px[1] - bounds.max.y * path.scale_px_per_unit,
                    ),
                    Size::new(
                        (bounds.max.x - bounds.min.x) * path.scale_px_per_unit,
                        (bounds.max.y - bounds.min.y) * path.scale_px_per_unit,
                    ),
                ))
            }
            _ => None,
        })
    }

    #[test]
    fn hud_scene_tracks_projected_labels_in_the_shared_cube_frame() {
        let hud = HudState::new();
        let theme = WgpuTheme::default();
        let viewport = viewport();
        let mut layout = WorldAnchorLayout::default();
        let mut scene_at = |elapsed| {
            build_hud_scene(
                viewport,
                elapsed,
                &hud,
                &theme,
                world_labels::cube_mvp(viewport, elapsed),
                &mut layout,
            )
        };
        let first = scene_at(0.0);
        assert!(!has_text(&first, "Orbit"), "point starts behind the camera");
        let mut previous = badge_rect(&first, "Cube").unwrap();
        for frame in 1..=60 {
            let scene = scene_at(frame as f32 / 60.0);
            let cube = badge_rect(&scene, "Cube").unwrap();
            let inspect = badge_rect(&scene, "Inspect").unwrap();
            assert!(inspect.origin.y + inspect.size.height <= cube.origin.y);
            assert!((cube.origin.x - previous.origin.x).abs() < 3.0);
            assert_ne!(cube.origin.x, previous.origin.x);
            previous = cube;
        }

        assert!((1..=60).any(|frame| {
            let scene = scene_at(frame as f32 / 12.0);
            badge_rect(&scene, "Orbit").is_some_and(|rect| {
                rect.origin.x == 0.0
                    || rect.origin.y == 0.0
                    || rect.width_end() == viewport.width
                    || rect.origin.y + rect.size.height == viewport.height
            })
        }));
    }

    #[test]
    fn build_hud_scene_always_paints_the_base_hud_without_a_pause_overlay() {
        let theme = WgpuTheme::default();
        let hud = HudState::new();
        let scene = demo_scene(viewport(), 0.0, &hud, &theme);
        assert!(
            !scene.primitives.is_empty(),
            "base HUD must paint something"
        );
        assert!(
            !has_text(&scene, "Paused"),
            "pause overlay must stay hidden until Escape is pressed"
        );
    }

    #[test]
    fn build_hud_scene_shows_the_pause_overlay_once_open() {
        let theme = WgpuTheme::default();
        let mut hud = HudState::new();
        hud.overlay = OverlayState::Open;
        let scene = demo_scene(viewport(), 0.0, &hud, &theme);
        assert!(has_text(&scene, "Paused"));
        assert!(has_text(&scene, "Resume"));
        assert!(has_text(&scene, "Quit"));
    }

    #[test]
    fn build_hud_scene_stacks_the_quit_confirm_dialog_over_the_pause_menu() {
        let theme = WgpuTheme::default();
        let mut hud = HudState::new();
        hud.overlay = OverlayState::QuitConfirm;
        let scene = demo_scene(viewport(), 0.0, &hud, &theme);
        assert!(has_text(&scene, "Quit to desktop?"));
        let backdrop_quads = scene
            .primitives
            .iter()
            .filter(|p| matches!(p, Primitive::Quad(q) if q.fill == theme.dialog().backdrop))
            .count();
        assert_eq!(
            backdrop_quads, 1,
            "only the stacked quit-confirm dialog paints a full-viewport dialog backdrop"
        );
    }

    #[test]
    fn composed_demo_starts_closed_on_dropdown() {
        let demo = ComposedDemo::new();
        assert!(!demo.is_open());
        assert_eq!(demo.kind, ComposedMenuKind::Dropdown);
    }

    #[test]
    fn composed_demo_open_pushes_exactly_one_overlay_entry() {
        let mut demo = ComposedDemo::new();
        demo.open();
        assert!(demo.is_open());
        assert_eq!(demo.stack.len(), 1, "open() must push exactly one entry");
    }

    // ---- outside-press/focus-loss dismissal for the composed demo ----

    fn some_rect() -> mikui_core::geometry::Rect {
        mikui_core::geometry::Rect::new(
            mikui_core::geometry::Point::new(100.0, 100.0),
            mikui_core::geometry::Size::new(220.0, 160.0),
        )
    }

    #[test]
    fn composed_demo_sync_rect_replaces_the_placeholder() {
        let mut demo = ComposedDemo::new();
        demo.open();
        demo.sync_rect(some_rect());
        assert_eq!(demo.stack.top_rect(), Some(some_rect()));
    }

    #[test]
    fn composed_demo_dismiss_on_outside_press_closes_for_a_point_outside_the_synced_rect() {
        let mut demo = ComposedDemo::new();
        demo.open();
        demo.sync_rect(some_rect());
        let outside = mikui_core::geometry::Point::new(0.0, 0.0);
        assert!(demo.dismiss_on_outside_press(outside));
        assert!(!demo.is_open());
        assert_eq!(demo.stack.len(), 0);
    }

    #[test]
    fn composed_demo_dismiss_on_outside_press_leaves_it_open_for_a_point_inside_the_synced_rect() {
        let mut demo = ComposedDemo::new();
        demo.open();
        demo.sync_rect(some_rect());
        let inside = mikui_core::geometry::Point::new(150.0, 150.0);
        assert!(!demo.dismiss_on_outside_press(inside));
        assert!(demo.is_open());
        assert_eq!(demo.stack.len(), 1);
    }

    #[test]
    fn composed_demo_dismiss_on_outside_press_is_a_no_op_while_closed() {
        let mut demo = ComposedDemo::new();
        assert!(!demo.dismiss_on_outside_press(mikui_core::geometry::Point::new(0.0, 0.0)));
    }

    #[test]
    fn composed_demo_dismiss_on_focus_lost_closes_the_open_entry() {
        let mut demo = ComposedDemo::new();
        demo.open();
        demo.sync_rect(some_rect());
        assert!(demo.dismiss_on_focus_lost());
        assert!(!demo.is_open());
        assert_eq!(demo.stack.len(), 0);
    }

    #[test]
    fn composed_demo_dismiss_on_focus_lost_is_a_no_op_while_closed() {
        let mut demo = ComposedDemo::new();
        assert!(!demo.dismiss_on_focus_lost());
    }

    #[test]
    fn host_app_sync_composed_rect_registers_the_real_painted_panel_rect() {
        // The actual integration the review asked for: `HostApp` must
        // register the *same* rect `render_composed_menu_demo` paints,
        // not a stale placeholder, so a real outside-press is judged
        // against where the panel genuinely is on screen.
        let mut app = HostApp::new();
        app.hud.composed.open();
        app.sync_composed_rect();

        let expected = composed_menu_rect(app.viewport, &app.hud, &app.theme);
        assert_eq!(
            app.hud.composed.stack.top_rect(),
            Some(to_core_rect(expected))
        );
        assert!(
            expected.size.width > 0.0 && expected.size.height > 0.0,
            "the registered rect must have real area, not the open()-time \
             zero-size placeholder, got {expected:?}"
        );
    }

    #[test]
    fn host_app_sync_composed_rect_is_a_no_op_while_closed() {
        let mut app = HostApp::new();
        app.sync_composed_rect();
        assert_eq!(app.hud.composed.stack.top_rect(), None);
    }

    // ---- `HostApp`'s own window-event handlers (`on_cursor_moved`/
    // `on_primary_press`/`on_focus_lost`) — the actual fix for "the
    // window handler ignores mouse and focus-loss events": these are
    // that handler, exercised end to end against a real `HostApp`,
    // not just the lower-level `ComposedDemo` methods they call. ----

    #[test]
    fn host_app_primary_press_outside_the_real_panel_dismisses_the_composed_demo() {
        let mut app = HostApp::new();
        app.hud.composed.open();
        app.sync_composed_rect();
        let rect = composed_menu_rect(app.viewport, &app.hud, &app.theme);

        app.on_cursor_moved(Point::new(rect.origin.x - 10.0, rect.origin.y - 10.0));
        app.on_primary_press();

        assert!(!app.hud.composed.is_open());
    }

    #[test]
    fn host_app_primary_press_inside_the_real_panel_leaves_the_composed_demo_open() {
        let mut app = HostApp::new();
        app.hud.composed.open();
        app.sync_composed_rect();
        let rect = composed_menu_rect(app.viewport, &app.hud, &app.theme);

        app.on_cursor_moved(Point::new(
            rect.origin.x + rect.size.width * 0.5,
            rect.origin.y + rect.size.height * 0.5,
        ));
        app.on_primary_press();

        assert!(app.hud.composed.is_open());
    }

    #[test]
    fn host_app_primary_press_with_no_known_cursor_position_is_a_no_op() {
        let mut app = HostApp::new();
        app.hud.composed.open();
        app.sync_composed_rect();
        assert_eq!(app.cursor_pos, None, "no CursorMoved has been seen yet");

        app.on_primary_press();

        assert!(
            app.hud.composed.is_open(),
            "a press with nothing to test against must not guess and dismiss"
        );
    }

    #[test]
    fn host_app_focus_lost_dismisses_the_composed_demo() {
        let mut app = HostApp::new();
        app.hud.composed.open();
        app.sync_composed_rect();

        app.on_focus_lost();

        assert!(!app.hud.composed.is_open());
    }

    #[test]
    fn pause_tooltip_follows_navigation_focus_and_window_blur() {
        let mut app = HostApp::new();
        app.hud.overlay = OverlayState::Open;
        let now = app.tooltip_updated_at;
        app.update_tooltip(now);
        assert!(!app.hud.tooltip.is_visible());

        app.handle_navigation(Key::Up);
        app.update_tooltip(now);
        let scene = demo_scene(app.viewport, 0.0, &app.hud, &app.theme);
        assert!(has_text(&scene, QUIT_TOOLTIP));

        app.handle_navigation(Key::Up);
        app.update_tooltip(now);
        assert!(!app.hud.tooltip.is_visible());

        app.handle_navigation(Key::Down);
        app.update_tooltip(now);
        assert!(app.hud.tooltip.is_visible());
        app.on_focus_lost();
        app.update_tooltip(now);
        assert!(!app.hud.tooltip.is_visible());
    }

    #[cfg(feature = "game")]
    #[test]
    fn gamepad_navigation_shows_and_hides_the_quit_tooltip() {
        use gilrs::Button;

        let mut app = HostApp::new();
        let now = app.tooltip_updated_at;
        app.handle_gamepad_button(Button::DPadDown, now);
        assert_eq!(app.hud.overlay, OverlayState::Closed);
        app.handle_gamepad_button(Button::Start, now);
        assert_eq!(app.hud.overlay, OverlayState::Open);
        assert!(!app.hud.tooltip.is_visible());

        for _ in 0..QUIT_ROW {
            app.handle_gamepad_button(Button::DPadDown, now);
        }
        assert!(app.hud.menu.is_selected(QUIT_ROW));
        let scene = demo_scene(app.viewport, 0.0, &app.hud, &app.theme);
        assert!(has_text(&scene, QUIT_TOOLTIP));

        app.handle_gamepad_button(Button::DPadUp, now);
        assert!(!app.hud.menu.is_selected(QUIT_ROW));
        assert!(!app.hud.tooltip.is_visible());

        app.on_focus_lost();
        app.handle_gamepad_button(Button::DPadDown, now);
        assert!(!app.hud.menu.is_selected(QUIT_ROW));
        assert!(!app.hud.tooltip.is_visible());
    }

    #[test]
    fn pause_tooltip_hover_uses_the_quit_row_and_cancels_on_pointer_exit() {
        let mut app = HostApp::new();
        app.hud.overlay = OverlayState::Open;
        let now = app.tooltip_updated_at;
        let content = pause_panel_rect(app.viewport).inset(app.theme.glass_panel_style().padding);
        let menu = pause_menu_rect(content, app.theme.title_style().line_height_px);
        let row = pause_menu_row_rect(menu, QUIT_ROW);
        let inside = Point::new(row.origin.x + 1.0, row.origin.y + 1.0);

        app.on_cursor_moved(inside);
        app.update_tooltip(now);
        assert!(app.hud.tooltip.is_hovered());
        assert!(!app.hud.tooltip.is_visible());
        app.on_cursor_moved(menu.origin);
        app.update_tooltip(now + TOOLTIP_SHOW_DELAY / 2);
        app.update_tooltip(now + TOOLTIP_SHOW_DELAY);
        assert!(!app.hud.tooltip.is_visible());

        app.on_cursor_moved(inside);
        app.update_tooltip(now + TOOLTIP_SHOW_DELAY);
        app.update_tooltip(now + TOOLTIP_SHOW_DELAY * 2);
        assert!(app.hud.tooltip.is_visible());
    }

    #[test]
    fn host_app_primary_press_resyncs_the_rect_first_so_a_combobox_query_cant_leave_it_stale() {
        // #271 PR review follow-up: `composed_menu_rect`'s height (hence,
        // anchored `Side::Top`, its `origin.y`) depends on
        // `ComposedMenuState::row_count`, which for a `Combobox` shrinks
        // and grows as its query filters rows — on every keystroke, not
        // just on open/cycle/resize. If `on_primary_press` judged a press
        // against whatever rect was last registered instead of
        // re-syncing first, a query cleared back to the full list (more
        // rows, taller panel, smaller `origin.y`) after a narrower sync
        // would leave a stale, shorter rect behind — reading a press on
        // the real panel's own now-visible top rows as "outside" it.
        let mut app = HostApp::new();
        app.hud.composed.kind = ComposedMenuKind::Combobox;
        app.hud.composed.open();
        app.hud
            .composed
            .handle_key(mikui_core::input::Key::Char('b'));
        assert_eq!(
            app.hud.composed.menu.row_count(),
            1,
            "only \"Bravo\" matches \"b\""
        );
        let narrow_rect = composed_menu_rect(app.viewport, &app.hud, &app.theme);
        app.sync_composed_rect();
        assert_eq!(
            app.hud.composed.stack.top_rect(),
            Some(to_core_rect(narrow_rect))
        );

        app.hud
            .composed
            .handle_key(mikui_core::input::Key::Backspace);
        let full_rect = composed_menu_rect(app.viewport, &app.hud, &app.theme);
        assert!(
            full_rect.size.height > narrow_rect.size.height,
            "the full, unfiltered list must be taller than the one-match \
             filtered view, got full={full_rect:?} narrow={narrow_rect:?}"
        );
        // Still inside the real, current (full-list) panel, but above
        // the stale narrow rect's own top edge — the exact point a
        // stale-rect bug would misjudge as "outside".
        let point_only_in_the_full_rect =
            Point::new(full_rect.origin.x + 10.0, full_rect.origin.y + 2.0);

        app.on_cursor_moved(point_only_in_the_full_rect);
        app.on_primary_press();

        assert!(
            app.hud.composed.is_open(),
            "a press inside the real, current panel must not dismiss it \
             just because an earlier, narrower sync is stale"
        );
        assert_eq!(
            app.hud.composed.stack.top_rect(),
            Some(to_core_rect(full_rect)),
            "on_primary_press must leave the stack's rect re-synced to \
             the current panel, not the stale one it started with"
        );
    }

    #[test]
    fn composed_demo_arrow_down_then_enter_commits_a_select_value() {
        let mut demo = ComposedDemo::new();
        demo.kind = ComposedMenuKind::Select;
        demo.open();
        demo.handle_key(mikui_core::input::Key::Down);
        demo.handle_key(mikui_core::input::Key::Enter);
        assert!(
            !demo.is_open(),
            "Enter on a Select must confirm and close, same as every other backend's harness"
        );
        assert_eq!(demo.stack.len(), 0, "the confirmed entry must be popped");
    }

    #[test]
    fn composed_demo_escape_closes_without_confirming() {
        let mut demo = ComposedDemo::new();
        demo.open();
        demo.handle_key(mikui_core::input::Key::Escape);
        assert!(!demo.is_open());
        assert_eq!(demo.stack.len(), 0);
    }

    #[test]
    fn composed_demo_space_confirms_and_closes_a_dropdown() {
        let mut demo = ComposedDemo::new();
        demo.open();
        demo.handle_key(mikui_core::input::Key::Space);
        assert!(
            !demo.is_open(),
            "Key::Space must confirm Dropdown, same as Key::Enter"
        );
        assert_eq!(demo.stack.len(), 0);
    }

    #[test]
    fn composed_demo_cycle_advances_through_all_three_kinds_and_wraps() {
        let mut demo = ComposedDemo::new();
        demo.open();
        assert_eq!(demo.kind, ComposedMenuKind::Dropdown);
        demo.cycle();
        assert_eq!(demo.kind, ComposedMenuKind::Select);
        demo.cycle();
        assert_eq!(demo.kind, ComposedMenuKind::Combobox);
        demo.cycle();
        assert_eq!(demo.kind, ComposedMenuKind::Dropdown);
        assert!(
            demo.is_open(),
            "cycling must leave the demo open throughout"
        );
        assert_eq!(
            demo.stack.len(),
            1,
            "cycling must never leave more than its own one entry on the stack"
        );
    }

    #[test]
    fn composed_demo_cycle_is_a_no_op_while_closed() {
        let mut demo = ComposedDemo::new();
        demo.cycle();
        assert!(!demo.is_open());
        assert_eq!(demo.kind, ComposedMenuKind::Dropdown);
    }

    #[test]
    fn composed_demo_typing_filters_the_open_comboboxs_query() {
        let mut demo = ComposedDemo::new();
        demo.kind = ComposedMenuKind::Combobox;
        demo.open();
        demo.handle_key(mikui_core::input::Key::Char('b'));
        let ComposedMenuState::Combobox(combobox) = &demo.menu else {
            panic!("expected the Combobox variant after opening with kind = Combobox");
        };
        assert_eq!(combobox.query(), "b");
        assert_eq!(demo.menu.row_count(), 1, "only \"Bravo\" matches \"b\"");
        assert!(
            demo.is_open(),
            "typing a filter character must not close the menu"
        );
    }

    #[test]
    fn composed_demo_backspace_trims_the_open_comboboxs_query() {
        let mut demo = ComposedDemo::new();
        demo.kind = ComposedMenuKind::Combobox;
        demo.open();
        demo.handle_key(mikui_core::input::Key::Char('b'));
        demo.handle_key(mikui_core::input::Key::Backspace);
        let ComposedMenuState::Combobox(combobox) = &demo.menu else {
            panic!("expected the Combobox variant after opening with kind = Combobox");
        };
        assert_eq!(combobox.query(), "");
    }

    #[test]
    fn build_hud_scene_paints_nothing_extra_for_the_composed_demo_while_closed() {
        let theme = WgpuTheme::default();
        let hud = HudState::new();
        let scene = demo_scene(viewport(), 0.0, &hud, &theme);
        assert!(!has_text(&scene, "Dropdown"));
    }

    #[test]
    fn build_hud_scene_paints_the_composed_demos_rows_once_open() {
        let theme = WgpuTheme::default();
        let mut hud = HudState::new();
        hud.composed.open();
        let scene = demo_scene(viewport(), 0.0, &hud, &theme);
        assert!(has_text(&scene, "Dropdown"), "the panel title");
        assert!(has_text(&scene, "Profile"));
        assert!(has_text(&scene, "Sign out"));

        let panel_rect = scene
            .primitives
            .iter()
            .find_map(|p| match p {
                Primitive::Quad(q) if (q.rect.size.width - 220.0).abs() < 0.5 => Some(q.rect),
                #[cfg(feature = "slug")]
                Primitive::VectorPathWithBorder { fill, .. }
                    if ((fill.path.bounds.max.x - fill.path.bounds.min.x)
                        * fill.scale_px_per_unit
                        - 220.0)
                        .abs()
                        < 0.5 =>
                {
                    Some(Rect::new(
                        Point::new(fill.origin_px[0], fill.origin_px[1]),
                        Size::new(
                            (fill.path.bounds.max.x - fill.path.bounds.min.x)
                                * fill.scale_px_per_unit,
                            (fill.path.bounds.max.y - fill.path.bounds.min.y)
                                * fill.scale_px_per_unit,
                        ),
                    ))
                }
                _ => None,
            })
            .expect("the composed-menu panel's own background paint");
        assert!(
            (panel_rect.origin.x - 24.0).abs() < 0.5,
            "the panel must align with the hint label's own left edge \
             (x=24), not be flush against the window edge — got {panel_rect:?}"
        );
    }

    #[test]
    fn build_hud_scene_paints_the_combobox_kind_once_cycled_to() {
        let theme = WgpuTheme::default();
        let mut hud = HudState::new();
        hud.composed.kind = ComposedMenuKind::Combobox;
        hud.composed.open();
        let scene = demo_scene(viewport(), 0.0, &hud, &theme);
        assert!(has_text(&scene, "Combobox"), "the panel title");
        assert!(has_text(&scene, "Alpha"));
    }

    #[test]
    fn build_pause_menu_preselects_resume() {
        let menu = build_pause_menu();
        assert_eq!(
            menu.selected_item().map(|item| item.label()),
            Some("Resume")
        );
    }

    #[test]
    fn maybe_fire_toast_pushes_one_toast_per_interval_and_cycles_messages() {
        let mut toasts = ToastStack::new();
        let mut last_toast_at = -TOAST_INTERVAL_SECS;
        let mut cycle = 0usize;

        maybe_fire_toast(&mut toasts, &mut last_toast_at, &mut cycle, 0.0);
        assert_eq!(
            toasts.active().len(),
            1,
            "first tick fires promptly at startup"
        );

        maybe_fire_toast(&mut toasts, &mut last_toast_at, &mut cycle, 1.0);
        assert_eq!(
            toasts.active().len(),
            1,
            "no new toast before the interval elapses"
        );

        maybe_fire_toast(
            &mut toasts,
            &mut last_toast_at,
            &mut cycle,
            TOAST_INTERVAL_SECS + 1.1,
        );
        assert_eq!(
            toasts.active().len(),
            2,
            "a new toast fires once the interval elapses"
        );
    }

    #[test]
    fn logical_viewport_divides_by_scale_factor() {
        let viewport = logical_viewport(winit::dpi::PhysicalSize::new(1920, 1440), 2.0);
        assert_eq!(viewport.width, 960.0);
        assert_eq!(viewport.height, 720.0);
    }

    // Verify the registered HUD face using the same Slug expansion that
    // `EmbeddedRenderer::render_into` uses at runtime.
    #[cfg(feature = "slug")]
    #[test]
    fn hud_text_routes_through_the_slug_lane_with_lato_medium() {
        use mikui_graphics::slug_text::expand_slug_text;
        use mikui_text::{LayoutSpec, TextSystem};
        use mikui_vector::{SlugBlobCache, SlugConfig};

        let app = HostApp::new();
        let mut cache = SlugBlobCache::new(SlugConfig::new(16, 16, 1));

        for (overlay, detail) in [
            (OverlayState::Closed, false),
            (OverlayState::Open, false),
            (OverlayState::Settings, false),
            (OverlayState::QuitConfirm, false),
            (OverlayState::Collection, false),
            (OverlayState::Collection, true),
            (OverlayState::CallSign, false),
        ] {
            let mut hud = HudState::new();
            hud.overlay = overlay;
            hud.field_guide
                .menu
                .select_index(field_guide::ENTRIES.len() - 1);
            hud.field_guide.detail = detail;
            hud.volume = 1.0;
            let mut last_toast_at = -TOAST_INTERVAL_SECS;
            let mut cycle = 0usize;
            maybe_fire_toast(&mut hud.toasts, &mut last_toast_at, &mut cycle, 0.0);
            hud.menu.select_index(QUIT_ROW);
            hud.update_pause_tooltip(Duration::ZERO, overlay == OverlayState::Open, false);

            let scene = demo_scene(viewport(), 0.0, &hud, &app.theme);
            let text_count = scene
                .primitives
                .iter()
                .filter(|p| matches!(p, Primitive::Text(_)))
                .count();
            assert!(text_count > 0, "{overlay:?}'s scene must contain text");

            // Named labels, not just a count — proves specific tight-rect
            // content is actually present before asserting it all survives
            // Slug routing below. "LIVE" (56x24 badge), "2480" (the score
            // `counter_chip`'s count label — its own "Score" tooltip string
            // never paints here since this call site passes
            // hovered=focused=false), and the first toast string are always
            // present (base HUD); "Audio (M)" (80x20) + the default-quality
            // "MEDIUM" badge only once the pause overlay is open; the
            // tooltip only when `Open` specifically (see above).
            for label in ["LIVE", "2480", "Checkpoint saved"] {
                assert!(
                    has_text(&scene, label),
                    "{overlay:?}'s scene must contain the \"{label}\" label"
                );
            }
            if matches!(
                overlay,
                OverlayState::Open | OverlayState::Settings | OverlayState::QuitConfirm
            ) {
                for label in ["Audio (M)", "MEDIUM"] {
                    assert!(
                        has_text(&scene, label),
                        "{overlay:?}'s scene must contain the \"{label}\" label"
                    );
                }
            }
            if overlay == OverlayState::Collection {
                assert!(has_text(&scene, "Field guide"));
                assert!(has_text(&scene, "Serpentine"));
            }
            if overlay == OverlayState::Open {
                assert!(
                    has_text(&scene, QUIT_TOOLTIP),
                    "{overlay:?}'s scene must contain the focus-driven tooltip text"
                );
                for content in [COMPOSED_MENU_HINT, "100%"] {
                    let text = scene
                        .primitives
                        .iter()
                        .find_map(|primitive| match primitive {
                            Primitive::Text(text) if text.content == content => Some(text),
                            _ => None,
                        })
                        .expect("the HUD must contain the label");
                    let spec = LayoutSpec {
                        font_id: app.hud_font_id,
                        font_size_px: text.style.font_size_px,
                        line_height_px: text.style.line_height_px,
                        max_lines: Some(1),
                        ..LayoutSpec::default()
                    };
                    let runs = app
                        .text_system
                        .layout(content, &spec, Some(text.rect.size.width));
                    let mut glyphs = runs.iter().flat_map(|run| &run.glyphs);
                    assert!(
                        glyphs.clone().count() == content.chars().count()
                            && glyphs.all(|glyph| glyph.fallback_char.is_none()),
                        "{content:?} must fit without an ellipsis"
                    );
                }
            }

            let expanded = expand_slug_text(
                &scene.primitives,
                Some(app.hud_font_id),
                None,
                None,
                mikui_text::HintingMode::None,
                1.0,
                &app.text_system,
                &mut cache,
            );
            let slug_glyphs = expanded
                .iter()
                .filter(|p| matches!(p, Primitive::SlugGlyph(_)))
                .count();
            assert!(
                slug_glyphs > 0,
                "{overlay:?}'s HUD scene must route at least one glyph through the Slug lane"
            );

            // Every tight-rect label ("LIVE"/quality badges, "Audio (M)", the
            // menu rows, the toast) must actually route through Slug, not
            // silently stay on `expand_text_primitive`'s whole-primitive
            // bitmap-lane bail (its two guards: no Slug run at all for this
            // face, or a line still too wide even after ellipsizing) — #259's
            // acceptance bar is "throughout the HUD", not "somewhere in the
            // HUD". A single whitespace-only leftover is NOT that bug: it's
            // `place_slug_run`'s documented *per-glyph* fallback (a space
            // glyph's own outline has no drawable curves, so just that one
            // character's bitmap_fallback degrades — functionally invisible,
            // since the bitmap space glyph is itself blank) — distinct from a
            // whole label bailing, which would carry the label's full
            // original (non-whitespace) content.
            let bailed_labels: Vec<&str> = expanded
                .iter()
                .filter_map(|p| match p {
                    Primitive::Text(t) if !t.content.trim().is_empty() => Some(t.content.as_str()),
                    _ => None,
                })
                .collect();
            assert!(
                bailed_labels.is_empty(),
                "{overlay:?}'s HUD scene bailed these labels to the bitmap lane entirely: \
                 {bailed_labels:?} — every one of {text_count} must route through Slug"
            );
        }
    }
}
