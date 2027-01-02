//! Frame time and memory of one example screen, offscreen (#1213). Shared by
//! the components example and the native showcase through `#[path]`, so both
//! screens are measured by the same code. The README beside this file says
//! what each timed interval contains and what the numbers leave out.

use std::collections::HashSet;
use std::error::Error;
use std::time::Instant;

use mikui_graphics::{
    Color, EmbeddedColorSpace, EmbeddedFrameMemory, EmbeddedRenderer, OffscreenRenderer, Primitive,
    WgpuApp,
};
use serde_json::{json, Value};

#[path = "footprint.rs"]
mod footprint_reading;
use footprint_reading::footprint;

const LOGICAL: (u32, u32) = (1280, 720);
const SCALE: u32 = 2;
const PHYSICAL: (u32, u32) = (LOGICAL.0 * SCALE, LOGICAL.1 * SCALE);
const WARM_UP_FRAMES: usize = 120;
/// Uncounted idle frames before each phase: reading the footprint pauses the
/// process, and the first frames after a pause are not representative.
const SETTLE_FRAMES: usize = 30;
const PHASE_FRAMES: usize = 300;
/// Logical pixels per frame.
const SCROLL_STEP: f32 = 16.0;

type Failure = Box<dyn Error>;

/// The input of one frame. Returns an error when it changed nothing, so a
/// phase can never time frames in which its interaction did not happen.
type Input<'a> = dyn FnMut(&mut WgpuApp) -> Result<(), Failure> + 'a;

struct Frame {
    interaction: f64,
    update: f64,
    encode_submit: f64,
    gpu_wait: f64,
    rebuilt: bool,
}

struct Gpu {
    target: OffscreenRenderer,
    renderer: EmbeddedRenderer,
    /// `auto` or `antialiased`.
    smoothing: &'static str,
}

impl Gpu {
    fn new(app: &WgpuApp) -> Result<Self, Failure> {
        let backends = if cfg!(target_os = "macos") {
            wgpu::Backends::METAL
        } else {
            wgpu::Backends::PRIMARY
        };
        let target = OffscreenRenderer::with_backends(backends, PHYSICAL.0, PHYSICAL.1)?;
        #[allow(unused_mut)]
        let mut renderer =
            EmbeddedRenderer::new(target.device(), target.format(), EmbeddedColorSpace::Linear);
        #[allow(unused_mut)]
        let mut smoothing = "antialiased";
        #[cfg(feature = "slug")]
        {
            use mikui_graphics::TextSmoothing;
            // As the native window draws, unless asked for the plain outline.
            let chosen = match std::env::var("MIKUI_TEXT_SMOOTHING").as_deref() {
                Ok("antialiased") => TextSmoothing::Antialiased,
                Err(std::env::VarError::NotPresent) | Ok("auto") => app.text_smoothing(),
                _ => return Err("MIKUI_TEXT_SMOOTHING is `auto` or `antialiased`".into()),
            };
            if chosen == TextSmoothing::Auto {
                smoothing = "auto";
            }
            renderer.set_text_smoothing(chosen);
            renderer.set_slug_font(app.slug_font_id());
            renderer.set_slug_font_bold(app.slug_font_id_bold());
            renderer.set_slug_font_medium(app.slug_font_id_medium());
        }
        #[cfg(not(feature = "slug"))]
        let _ = app;
        Ok(Self {
            target,
            renderer,
            smoothing,
        })
    }

    /// The glyph outlines stored now and built since the start.
    fn outlines(&self) -> Option<(usize, u64)> {
        #[cfg(feature = "slug")]
        return Some(self.renderer.slug_outline_counts());
        #[cfg(not(feature = "slug"))]
        None
    }

    /// One frame: input, scene update, one submission, wait for that
    /// submission. Nothing is read back.
    fn frame(&mut self, app: &mut WgpuApp, input: &mut Input) -> Result<Frame, Failure> {
        let start = Instant::now();
        input(app)?;
        let after_input = Instant::now();
        let rebuilt = app.update_frame();
        let after_update = Instant::now();

        let device = self.target.device();
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("performance baseline frame"),
        });
        // The window clears to the active theme's opaque surface.
        let [r, g, b, _] = Color {
            a: 1.0,
            ..app.theme().tokens.surface
        }
        .to_linear_rgba();
        drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("performance baseline clear"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: self.target.view(),
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: r.into(),
                        g: g.into(),
                        b: b.into(),
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        }));
        self.renderer.render_into(
            device,
            self.target.queue(),
            &mut encoder,
            self.target.view(),
            PHYSICAL,
            app.scene(),
            app.text_system().as_ref(),
        );
        let submission = self.target.queue().submit(Some(encoder.finish()));
        let after_submit = Instant::now();
        device.poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: None,
        })?;
        let done = Instant::now();

        let us = |from: Instant, to: Instant| (to - from).as_secs_f64() * 1e6;
        Ok(Frame {
            interaction: us(start, after_input),
            update: us(after_input, after_update),
            encode_submit: us(after_update, after_submit),
            gpu_wait: us(after_submit, done),
            rebuilt,
        })
    }

    fn idle_frames(&mut self, app: &mut WgpuApp, count: usize) -> Result<(), Failure> {
        for _ in 0..count {
            self.frame(app, &mut |_| Ok(()))?;
        }
        Ok(())
    }
}

fn memory(sample: Option<(u64, u64)>) -> Value {
    sample.map_or(
        Value::Null,
        |(current, peak)| json!({ "footprint_bytes": current, "footprint_peak_bytes": peak }),
    )
}

fn frame_memory(m: EmbeddedFrameMemory) -> Value {
    json!({
        "ui_gpu_mem_bytes": m.ui_gpu_mem_bytes(),
        "transient_buffer_bytes": m.transient_buffer_bytes(),
        "triangle_vertex_bytes": m.triangle_vertex_bytes,
        "triangle_reused_bytes": m.triangle_reused_bytes,
        "triangle_cache_bytes": m.triangle_cache_bytes,
        "shadow_vertex_bytes": m.shadow_vertex_bytes,
        "image_vertex_bytes": m.image_vertex_bytes,
        "image_cache_bytes": m.image_cache_bytes,
        "clip_mask_bytes": m.clip_mask_bytes,
        "slug_draw_bytes": m.slug_draw_bytes,
        "slug_geometry_uploaded_bytes": m.slug_geometry_uploaded_bytes,
        "slug_geometry_resident_bytes": m.slug_geometry_resident_bytes,
    })
}

/// `built` counts from `before`.
fn outlines(counts: Option<(usize, u64)>, before: Option<u64>) -> Value {
    counts.map_or(
        Value::Null,
        |(stored, built)| json!({ "stored": stored, "built": built - before.unwrap_or(0) }),
    )
}

/// Nearest-rank percentiles.
fn stats(samples: &[f64]) -> Value {
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    let rank = |percent: usize| sorted[(sorted.len() * percent).div_ceil(100) - 1];
    json!({
        "median": rank(50),
        "p95": rank(95),
        "p99": rank(99),
        "max": rank(100),
    })
}

fn phase(
    gpu: &mut Gpu,
    app: &mut WgpuApp,
    name: &str,
    // What `update_frame` must answer, for the phases it can judge: scrolling
    // and Tab may rebuild inside the input call itself.
    expect_rebuilt: Option<bool>,
    input: &mut Input,
) -> Result<Value, Failure> {
    gpu.idle_frames(app, SETTLE_FRAMES)?;
    let built_before = gpu.outlines().map(|(_, built)| built);
    let mut frames = Vec::with_capacity(PHASE_FRAMES);
    for index in 0..PHASE_FRAMES {
        let frame = gpu.frame(app, input)?;
        if expect_rebuilt.is_some_and(|expected| frame.rebuilt != expected) {
            let state = if frame.rebuilt { "was" } else { "was not" };
            return Err(format!("{name} frame {index}: the scene {state} rebuilt").into());
        }
        frames.push(frame);
    }

    let column = |pick: fn(&Frame) -> f64| -> Vec<f64> {
        frames
            .iter()
            .map(|frame| (pick(frame) * 10.0).round() / 10.0)
            .collect()
    };
    let columns = [
        ("interaction_us", column(|f| f.interaction)),
        ("update_us", column(|f| f.update)),
        ("scene_us", column(|f| f.interaction + f.update)),
        ("encode_submit_us", column(|f| f.encode_submit)),
        ("gpu_wait_us", column(|f| f.gpu_wait)),
        (
            "frame_us",
            column(|f| f.interaction + f.update + f.encode_submit + f.gpu_wait),
        ),
    ];
    let mut samples = serde_json::Map::new();
    let mut summary = serde_json::Map::new();
    for (key, values) in columns {
        summary.insert(key.into(), stats(&values));
        samples.insert(key.into(), values.into());
    }

    let outlines = outlines(gpu.outlines(), built_before);

    // What the last scene holds that `render_into` does not draw in full.
    let primitives = &app.scene().primitives;
    let count = |wanted: fn(&Primitive) -> bool| primitives.iter().filter(|p| wanted(p)).count();
    Ok(json!({
        "name": name,
        "frames": frames.len(),
        "stats_us": summary,
        "glyph_outlines": outlines,
        "last_frame": {
            "primitives": primitives.len(),
            "layer_markers": count(|p| matches!(p, Primitive::PushLayer(_))),
            "backdrops": count(|p| {
                matches!(p, Primitive::Backdrop(_) | Primitive::BackdropWithShadow { .. })
            }),
            "embedded_memory": frame_memory(gpu.renderer.last_frame_memory()),
        },
        "memory": memory(footprint()?),
        "samples_us": samples,
    }))
}

/// Builds the screen with `build`, runs the fixed interaction script and
/// writes the raw samples to `out`.
pub fn run(
    out: &str,
    screen: &str,
    build: impl FnOnce() -> Result<WgpuApp, Failure>,
) -> Result<(), Failure> {
    let at_start = footprint()?;
    let mut app = build()?;
    app.set_surface_size(PHYSICAL.0, PHYSICAL.1, SCALE as f32);
    if !app.update_frame() || app.scene().primitives.is_empty() {
        return Err("the scene could not be built".into());
    }
    let viewport = app.scene().viewport;
    if (viewport.width, viewport.height) != (LOGICAL.0 as f32, LOGICAL.1 as f32) {
        return Err(format!("unexpected viewport {viewport:?}").into());
    }
    let mut gpu = Gpu::new(&app)?;
    gpu.idle_frames(&mut app, WARM_UP_FRAMES)?;
    let warm_up_outlines = outlines(gpu.outlines(), None);
    let after_warm_up = footprint()?;

    let idle = phase(&mut gpu, &mut app, "idle", Some(false), &mut |_| Ok(()))?;

    // The first area, in document order, that can move. It is put back.
    let areas = app.scroll_area_ids();
    let (area_index, area) = areas
        .iter()
        .enumerate()
        .find(|&(_, &id)| app.scroll_area_by(id, SCROLL_STEP))
        .map(|(index, &id)| (index, id))
        .ok_or("no scroll area can move")?;
    app.scroll_area_by(area, -SCROLL_STEP);
    let mut step = SCROLL_STEP;
    let mut reversals = 0_u32;
    let mut scroll = phase(&mut gpu, &mut app, "scroll", None, &mut |app| {
        if app.scroll_area_by(area, step) {
            return Ok(());
        }
        step = -step;
        reversals += 1;
        if app.scroll_area_by(area, step) {
            Ok(())
        } else {
            Err("scrolling did not move the scroll offset".into())
        }
    })?;
    scroll["scroll_area_index"] = area_index.into();
    scroll["reversals"] = reversals.into();

    let mut stops = HashSet::new();
    let mut tab = phase(&mut gpu, &mut app, "tab_focus", None, &mut |app| {
        let before = app.focused_node();
        app.apply_tab_press(false);
        let after = app.focused_node();
        if after.is_none() || after == before {
            return Err("Tab did not move focus".into());
        }
        stops.extend(after);
        Ok(())
    })?;
    tab["distinct_focus_stops"] = stops.len().into();

    let theme = phase(&mut gpu, &mut app, "theme_toggle", Some(true), &mut |app| {
        let before = *app.theme();
        app.toggle_theme();
        if *app.theme() == before {
            Err("the theme did not change".into())
        } else {
            Ok(())
        }
    })?;

    let adapter = gpu.target.adapter_info();
    let report = json!({
        "screen": screen,
        "text_smoothing": gpu.smoothing,
        "warm_up_glyph_outlines": warm_up_outlines,
        "build_profile": if cfg!(debug_assertions) { "debug" } else { "release" },
        "viewport": {
            "logical": [LOGICAL.0, LOGICAL.1],
            "scale": SCALE,
            "physical": [PHYSICAL.0, PHYSICAL.1],
        },
        "adapter": {
            "name": adapter.name,
            "backend": format!("{:?}", adapter.backend),
            "device_type": format!("{:?}", adapter.device_type),
        },
        "interaction_script": {
            "warm_up_frames": WARM_UP_FRAMES,
            "settle_frames_before_each_phase": SETTLE_FRAMES,
            "counted_frames_per_phase": PHASE_FRAMES,
            "phases": [
                "idle: no input, the scene stays unchanged",
                format!(
                    "scroll: {SCROLL_STEP} logical px per frame on the first scroll area \
                     that can move, reversing at the ends"
                ),
                "tab_focus: one Tab press per frame",
                "theme_toggle: one light/dark toggle per frame",
            ],
        },
        "memory": {
            "at_start": memory(at_start),
            "after_warm_up": memory(after_warm_up),
        },
        "phases": [idle, scroll, tab, theme],
    });
    std::fs::write(out, serde_json::to_string(&report)? + "\n")?;
    println!("Measured {screen}");
    Ok(())
}
