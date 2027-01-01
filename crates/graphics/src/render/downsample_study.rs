//! Isolated #250 experiment. Only compiled inside the gpu-tests test module;
//! no public API, production dispatch, format, theme, or host HUD changes.

use super::super::{composite_vertices, create_scratch_view, CompositeParams, CompositeVertex};
use super::*;
use wgpu::util::DeviceExt;

#[path = "host_region_study.rs"]
mod host_region_study;

struct HalfResolution {
    // Reuse the shipped layout/sampler and full-size geometry conventions.
    shared: BackdropBlur,
    pipelines: [wgpu::RenderPipeline; 4],
    views: [wgpu::TextureView; 3],
    size: (u32, u32),
}

impl HalfResolution {
    fn new(device: &wgpu::Device, size: (u32, u32), format: wgpu::TextureFormat) -> Self {
        let clip_layout = build_clip_mask_bind_group_layout(device);
        // A 1x1 shared scratch is unused; include its four bytes in accounting.
        let shared = BackdropBlur::new(device, format, 1, 1, 1, &clip_layout);
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("#250 isolated half-resolution shader"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("backdrop.wgsl"),
                    include_str!("backdrop_reduced.wgsl")
                )
                .into(),
            ),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&shared.bind_group_layout)],
            immediate_size: 0,
        });
        let final_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&shared.bind_group_layout), Some(&clip_layout)],
            immediate_size: 0,
        });
        let pipelines =
            ["fs_reduce", "fs_blur_h", "fs_blur_v_low", "fs_reconstruct"].map(|entry| {
                let final_pass = entry == "fs_reconstruct";
                let vertex_layout = [Some(CompositeVertex::layout())];
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(entry),
                    layout: Some(if final_pass { &final_layout } else { &layout }),
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: Some(if final_pass {
                            "vs_composite"
                        } else {
                            "vs_fullscreen"
                        }),
                        compilation_options: Default::default(),
                        buffers: if final_pass { &vertex_layout } else { &[] },
                    },
                    primitive: Default::default(),
                    depth_stencil: None,
                    multisample: Default::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &shader,
                        entry_point: Some(entry),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            });
        let low = (size.0.div_ceil(2), size.1.div_ceil(2));
        Self {
            shared,
            pipelines,
            views: std::array::from_fn(|_| create_scratch_view(device, format, low.0, low.1)),
            size,
        }
    }

    fn scratch_bytes(&self) -> u64 {
        u64::from(self.size.0.div_ceil(2)) * u64::from(self.size.1.div_ceil(2)) * 12 + 4
    }

    #[allow(clippy::too_many_arguments)] // Mirrors the private baseline seam.
    fn composite(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        source: &wgpu::TextureView,
        destination: &wgpu::TextureView,
        panel: &Backdrop,
        dpr: f32,
        clip: &wgpu::BindGroup,
        queries: Option<(&wgpu::QuerySet, bool, bool)>,
    ) {
        let sigma = (panel.blur_radius.max(0.0) * dpr * 0.5).max(0.0001);
        // Preserve the shipped *physical* tap spacing and tap weights. Merely
        // halving the radius would also change gaussian_tap's index weights.
        let params = CompositeParams {
            texel: [1.0 / self.size.0 as f32, 1.0 / self.size.1 as f32],
            sigma,
            step: (sigma / 4.0).max(1.0),
            tint: panel.tint.to_linear_rgba(),
        };
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::bytes_of(&params),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let vertices = composite_vertices(
            panel,
            None,
            dpr,
            None,
            self.size.0 as f32,
            self.size.1 as f32,
        );
        let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        for i in 0..4 {
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &self.shared.bind_group_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(if i == 0 {
                            source
                        } else {
                            &self.views[i - 1]
                        }),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.shared.sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: uniform.as_entire_binding(),
                    },
                ],
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("#250 candidate actual pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: if i == 3 { destination } else { &self.views[i] },
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: if i == 3 {
                            wgpu::LoadOp::Load
                        } else {
                            wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                        },
                        store: wgpu::StoreOp::Store,
                    },
                })],
                timestamp_writes: queries.and_then(|(query_set, first, last)| match i {
                    0 if first => Some(wgpu::RenderPassTimestampWrites {
                        query_set,
                        beginning_of_pass_write_index: Some(0),
                        end_of_pass_write_index: None,
                    }),
                    3 if last => Some(wgpu::RenderPassTimestampWrites {
                        query_set,
                        beginning_of_pass_write_index: None,
                        end_of_pass_write_index: Some(1),
                    }),
                    _ => None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(&self.pipelines[i]);
            pass.set_bind_group(0, &group, &[]);
            if i == 3 {
                pass.set_bind_group(1, clip, &[]);
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.set_scissor_rect(0, 0, self.size.0, self.size.1);
                pass.draw(0..vertices.len() as u32, 0..1);
            } else {
                pass.draw(0..3, 0..1);
            }
        }
    }
}

const CONTENTS: [&str; 4] = ["scene", "grid", "alpha", "edge"];
const RADII: [f32; 4] = [16.0, 32.0, 64.0, 128.0];
const LAYOUTS: [&str; 3] = ["full", "quarter", "overlap"];

const HALF_ID: &str = "half-bilinear-physical-taps-v1";
const SELECTIVE_ID: &str = "selective-full-resolution-halo-v1";

enum Candidate {
    Half(Box<HalfResolution>),
    Selective(Box<BackdropBlur>),
}

impl Candidate {
    fn scratch_bytes(&self) -> u64 {
        match self {
            Self::Half(half) => half.scratch_bytes(),
            Self::Selective(exact) => exact.scratch_bytes(),
        }
    }

    fn timing(&mut self, queries: &wgpu::QuerySet, first: bool, last: bool) {
        if let Self::Selective(exact) = self {
            exact.timing_queries = Some(queries.clone());
            exact.timing_indices = (first.then_some(0), last.then_some(1));
        }
    }

    #[allow(clippy::too_many_arguments)] // Same private baseline seam.
    fn composite(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        source: &wgpu::TextureView,
        destination: &wgpu::TextureView,
        panel: &Backdrop,
        dpr: f32,
        clip: &wgpu::BindGroup,
        queries: Option<(&wgpu::QuerySet, bool, bool)>,
    ) {
        match self {
            Self::Half(half) => half.composite(
                device,
                encoder,
                source,
                destination,
                panel,
                dpr,
                clip,
                queries,
            ),
            Self::Selective(exact) => exact.composite(
                device,
                encoder,
                BackdropCompositeTarget {
                    source,
                    draw_target: destination,
                    resolve_target: None,
                },
                panel,
                None,
                dpr,
                None,
                (0, 0, exact.width, exact.height),
                clip,
                |_| {},
            ),
        }
    }
}

// Deterministic generated host snapshots. The scene combines a sky/ground
// gradient, silhouettes, light disks and HUD-like one-pixel strokes. These
// are reproducible stress fixtures, not a captured game or photograph.
fn content(size: (u32, u32), kind: &str) -> Vec<u8> {
    let (width, height) = size;
    (0..height)
        .flat_map(|y| {
            (0..width).flat_map(move |x| {
                let u = x as f32 / width as f32;
                let v = y as f32 / height as f32;
                let rgb = match kind {
                    "grid" => {
                        if (x / 8 + y / 8) % 2 == 0 {
                            [255, 32, 0]
                        } else {
                            [0, 64, 255]
                        }
                    }
                    "edge" => {
                        if x == width / 2 || y == height / 2 {
                            [255; 3]
                        } else if x < width / 2 {
                            [12, 24, 80]
                        } else {
                            [220, 100, 8]
                        }
                    }
                    _ => {
                        let mut c = [30.0 + 100.0 * u, 45.0 + 130.0 * v, 180.0 - 100.0 * v];
                        if v > 0.65 + 0.1 * (u * 20.0).sin() {
                            c = [35.0, 70.0 + u * 60.0, 25.0];
                        }
                        if (u - 0.73).powi(2) + (v - 0.23).powi(2) < 0.009 {
                            c = [250.0, 220.0, 170.0];
                        }
                        if x % 53 < 18 && y % 31 == 0 {
                            c = [240.0; 3];
                        }
                        c.map(|c| c as u8)
                    }
                };
                let a = if kind == "alpha" {
                    if u < 0.2 {
                        0
                    } else {
                        ((0.15 + 0.8 * v) * 255.0) as u8
                    }
                } else {
                    255
                };
                [
                    ((u16::from(rgb[0]) * u16::from(a)) / 255) as u8,
                    ((u16::from(rgb[1]) * u16::from(a)) / 255) as u8,
                    ((u16::from(rgb[2]) * u16::from(a)) / 255) as u8,
                    a,
                ]
            })
        })
        .collect()
}

fn upload(queue: &wgpu::Queue, source: &wgpu::Texture, bytes: &[u8]) {
    queue.write_texture(
        source.as_image_copy(),
        bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(source.width() * 4),
            rows_per_image: Some(source.height()),
        },
        source.size(),
    );
}

fn panels(size: (u32, u32), radius: f32, dpr: f32, layout: &str) -> Vec<Backdrop> {
    let (w, h) = (size.0 as f32 / dpr, size.1 as f32 / dpr);
    let (x, y, width, height) = if layout == "full" {
        (0.0, 0.0, w, h)
    } else {
        (w * 0.125, h * 0.125, w * 0.5, h * 0.5)
    };
    let first = Backdrop {
        rect: Rect::new(Point::new(x, y), Size::new(width, height)),
        corner_radii: CornerRadii::all(12.0 / dpr),
        blur_radius: radius,
        tint: Color::rgba(0.12, 0.2, 0.3, 0.2),
    };
    let mut result = vec![first];
    if layout == "overlap" {
        result.push(Backdrop {
            rect: Rect::new(
                Point::new(w * 0.375, h * 0.375),
                Size::new(w * 0.5, h * 0.5),
            ),
            tint: Color::rgba(0.35, 0.1, 0.05, 0.35),
            ..first
        });
    }
    result
}

struct Fixture {
    source: wgpu::Texture,
    target: wgpu::Texture,
    baseline: BackdropBlur,
    candidate: Candidate,
    clip: wgpu::BindGroup,
    size: (u32, u32),
    setup_ms: [f64; 2],
}

impl Fixture {
    fn with_candidate(
        device: &wgpu::Device,
        size: (u32, u32),
        format: wgpu::TextureFormat,
        candidate_id: &str,
    ) -> Self {
        let layout = build_clip_mask_bind_group_layout(device);
        let start = Instant::now();
        let baseline = BackdropBlur::new(device, format, size.0, size.1, 1, &layout);
        let baseline_ms = start.elapsed().as_secs_f64() * 1000.0;
        let start = Instant::now();
        let candidate = if candidate_id == SELECTIVE_ID {
            let mut exact = BackdropBlur::new(device, format, size.0, size.1, 1, &layout);
            exact.study_selective_horizontal = true;
            Candidate::Selective(Box::new(exact))
        } else {
            assert_eq!(candidate_id, HALF_ID);
            Candidate::Half(Box::new(HalfResolution::new(device, size, format)))
        };
        let candidate_ms = start.elapsed().as_secs_f64() * 1000.0;
        Self {
            source: texture(
                device,
                size,
                format,
                wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            ),
            target: texture(
                device,
                size,
                format,
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            ),
            baseline,
            candidate,
            clip: build_clip_mask_bind_group(device, &layout, &[], 1.0, 1.0),
            size,
            setup_ms: [baseline_ms, candidate_ms],
        }
    }

    fn draw(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        panels: &[Backdrop],
        dpr: f32,
        half: bool,
    ) {
        let source = self.source.create_view(&Default::default());
        let destination = self.target.create_view(&Default::default());
        for panel in panels {
            if half {
                self.candidate.composite(
                    device,
                    encoder,
                    &source,
                    &destination,
                    panel,
                    dpr,
                    &self.clip,
                    None,
                );
            } else {
                self.baseline.composite(
                    device,
                    encoder,
                    BackdropCompositeTarget {
                        source: &source,
                        draw_target: &destination,
                        resolve_target: None,
                    },
                    panel,
                    None,
                    dpr,
                    None,
                    (0, 0, self.size.0, self.size.1),
                    &self.clip,
                    |_| {},
                );
            }
        }
    }

    fn image(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        panels: &[Backdrop],
        dpr: f32,
        half: bool,
    ) -> Vec<u8> {
        let mut encoder = device.create_command_encoder(&Default::default());
        clear(
            &mut encoder,
            &self.target.create_view(&Default::default()),
            wgpu::Color::TRANSPARENT,
        );
        self.draw(device, &mut encoder, panels, dpr, half);
        queue.submit([encoder.finish()]);
        read(device, queue, &self.target)
    }
}

struct ErrorMetric {
    hist: [u64; 256],
    sum: u64,
    squares: u64,
    n: u64,
}

impl Default for ErrorMetric {
    fn default() -> Self {
        Self {
            hist: [0; 256],
            sum: 0,
            squares: 0,
            n: 0,
        }
    }
}

impl ErrorMetric {
    fn add(&mut self, a: u8, b: u8) {
        let d = a.abs_diff(b);
        self.hist[d as usize] += 1;
        self.n += 1;
        self.sum += u64::from(d);
        self.squares += u64::from(d).pow(2);
    }

    fn json(&self) -> serde_json::Value {
        assert!(self.n > 0);
        let mut cumulative = 0;
        let mut p99 = 0;
        for (i, n) in self.hist.iter().enumerate() {
            cumulative += n;
            if cumulative * 100 >= self.n * 99 {
                p99 = i;
                break;
            }
        }
        let max = self.hist.iter().rposition(|n| *n > 0).unwrap();
        let mae = self.sum as f64 / self.n as f64;
        serde_json::json!({"n": self.n, "mae_byte": mae, "rmse_byte": (self.squares as f64 / self.n as f64).sqrt(), "p99_byte": p99, "max_byte": max, "pass": mae <= 1.0 && p99 <= 4 && max <= 16})
    }
}

fn quality(size: (u32, u32), reference: &[u8], candidate: &[u8], mask: &[u8]) -> serde_json::Value {
    let mut regions: [ErrorMetric; 4] = Default::default();
    let mut alpha = ErrorMetric::default();
    let mut outside_mismatches = 0;
    for y in 0..size.1 {
        for x in 0..size.0 {
            let offset = ((y * size.0 + x) * 4) as usize;
            let owner = mask[offset];
            if owner == 0 {
                outside_mismatches +=
                    u64::from(reference[offset..offset + 4] != candidate[offset..offset + 4]);
                continue;
            }
            // A four-physical-pixel band inside the exact rasterized pane
            // boundary, including rounded corners and the screen boundary.
            let edge = [-4_i32, 4].iter().any(|d| {
                let xx = x as i32 + d;
                let yy = y as i32 + d;
                xx < 0
                    || yy < 0
                    || xx >= size.0 as i32
                    || yy >= size.1 as i32
                    || mask[((y * size.0 + xx as u32) * 4) as usize] != owner
                    || mask[((yy as u32 * size.0 + x) * 4) as usize] != owner
            });
            // Mask's green channel counts exact overlap (see mask generation).
            let overlap = mask[offset + 1] == 255;
            for c in 0..4 {
                regions[0].add(reference[offset + c], candidate[offset + c]);
                regions[if edge { 1 } else { 2 }].add(reference[offset + c], candidate[offset + c]);
                if overlap {
                    regions[3].add(reference[offset + c], candidate[offset + c]);
                }
            }
            alpha.add(reference[offset + 3], candidate[offset + 3]);
        }
    }
    assert_eq!(
        outside_mismatches, 0,
        "candidate altered pixels outside pane geometry"
    );
    let names = ["covered", "pane_edge", "interior", "overlap"];
    let mut result = serde_json::Map::new();
    for (name, metric) in names.into_iter().zip(regions) {
        if metric.n > 0 {
            result.insert(name.into(), metric.json());
        }
    }
    result.insert("alpha".into(), alpha.json());
    result.insert("outside_mismatches".into(), outside_mismatches.into());
    result.into()
}

fn coverage_mask(
    f: &Fixture,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    p: &[Backdrop],
    dpr: f32,
) -> Vec<u8> {
    let mut masks = Vec::new();
    for panel in p {
        masks.push(f.image(
            device,
            queue,
            &[Backdrop {
                tint: Color::rgba(1.0, 0.0, 0.0, 1.0),
                ..*panel
            }],
            dpr,
            false,
        ));
    }
    let mut result = masks[0].clone();
    if masks.len() > 1 {
        for (out, second) in result.chunks_mut(4).zip(masks[1].chunks(4)) {
            if second[0] != 0 {
                out[1] = out[0];
                out[0] = 128;
            }
        }
    }
    result
}

#[test]
fn downsample_candidate_preserves_snapshot_alpha_edges_and_order() {
    candidate_semantics(HALF_ID);
}

#[test]
fn selective_candidate_preserves_snapshot_alpha_edges_and_order() {
    candidate_semantics(SELECTIVE_ID);
}

#[test]
fn selective_matches_exact_for_fractional_and_screen_edge_panes() {
    let host =
        crate::render::offscreen::OffscreenRenderer::with_backends(backends(), 1, 1).unwrap();
    let (device, queue) = (host.device(), host.queue());
    for size in [(127, 73), (256, 192)] {
        let f =
            Fixture::with_candidate(device, size, wgpu::TextureFormat::Rgba8Unorm, SELECTIVE_ID);
        for kind in CONTENTS {
            upload(queue, &f.source, &content(size, kind));
            for dpr in [1.0, 1.5, 2.0] {
                for radius in [17.0, 65.0, 129.0] {
                    let mut p = panels(size, radius / dpr, dpr, "overlap");
                    p[0].rect.origin = Point::new(-3.25 / dpr, -0.75 / dpr);
                    p[1].rect.origin.x += 0.375 / dpr;
                    p[1].rect.origin.y += 0.625 / dpr;
                    assert_eq!(
                        f.image(device, queue, &p, dpr, false),
                        f.image(device, queue, &p, dpr, true),
                        "selective footprint must preserve all taps: {size:?} {kind} {dpr} {radius}"
                    );
                }
            }
        }
    }
    // Prove the candidate actually restricts work, while retaining a full
    // target control. This is pixel coverage, not an asserted timing gain.
    for size in [(1920, 1080), (3840, 2160)] {
        let p = panels(size, 128.0, 1.0, "quarter");
        let (_, _, w, h) = super::super::selective_horizontal_bounds(&p[0], 1.0, size);
        assert!(u64::from(w) * u64::from(h) < u64::from(size.0) * u64::from(size.1) / 3);
        let p = panels(size, 128.0, 1.0, "full");
        assert_eq!(
            super::super::selective_horizontal_bounds(&p[0], 1.0, size),
            (0, 0, size.0, size.1)
        );
    }
}

fn candidate_semantics(candidate_id: &str) {
    let host =
        crate::render::offscreen::OffscreenRenderer::with_backends(backends(), 1, 1).unwrap();
    eprintln!("#250 candidate semantics adapter={:?}", host.adapter_info());
    let (device, queue) = (host.device(), host.queue());
    for size in [(96, 64), (127, 73)] {
        for format in [
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureFormat::Rgba8UnormSrgb,
        ] {
            let f = Fixture::with_candidate(device, size, format, candidate_id);
            for dpr in [1.0, 2.0] {
                let p = panels(size, 64.0 / dpr, dpr, "overlap");
                for a in [64_u8, 160] {
                    // Constant premultiplied source gives an independent tint
                    // + alpha oracle, in addition to baseline equivalence.
                    let value = [a / 2, a / 4, a / 8, a];
                    upload(queue, &f.source, &value.repeat((size.0 * size.1) as usize));
                    let reference = f.image(device, queue, &p, dpr, false);
                    let candidate = f.image(device, queue, &p, dpr, true);
                    assert!(reference
                        .iter()
                        .zip(&candidate)
                        .all(|(a, b)| a.abs_diff(*b) <= 2));
                    assert_eq!(pixel(&candidate, size.0, 0, 0), [0; 4]);
                    let sample = pixel(&candidate, size.0, size.0 / 2, size.1 / 2);
                    let expected_alpha = (0.35 + f32::from(a) / 255.0 * 0.65) * 255.0;
                    assert!(
                        (f32::from(sample[3]) - expected_alpha).abs() <= 2.0,
                        "premultiplied tint alpha: {sample:?}"
                    );
                    let tint = p[1].tint.to_linear_rgba();
                    for c in 0..3 {
                        let source = f32::from(value[c]) / 255.0;
                        let source = if format.is_srgb() {
                            crate::types::srgb_to_linear(source)
                        } else {
                            source
                        };
                        let expected = tint[c] * tint[3] + source * (1.0 - tint[3]);
                        let expected = if format.is_srgb() {
                            crate::types::linear_to_srgb(expected)
                        } else {
                            expected
                        };
                        assert!(
                            (f32::from(sample[c]) - expected * 255.0).abs() <= 3.0,
                            "linear premultiplied color oracle: {sample:?}"
                        );
                    }
                    // Last overlapping pane samples the original snapshot,
                    // independent of first pane's tinted destination.
                    let alone = f.image(device, queue, &p[1..], dpr, true);
                    assert_eq!(sample, pixel(&alone, size.0, size.0 / 2, size.1 / 2));
                }
                // Later ordinary UI must stay sharp. Target lacks sampling
                // usage; no destination copy is used by the candidate.
                let mut encoder = device.create_command_encoder(&Default::default());
                clear(
                    &mut encoder,
                    &f.target.create_view(&Default::default()),
                    wgpu::Color::RED,
                );
                f.draw(device, &mut encoder, &p, dpr, true);
                let mut scene = Scene::new(Size::new(size.0 as f32 / dpr, size.1 as f32 / dpr));
                quad(
                    &mut scene,
                    Rect::new(
                        Point::new(30.0 / dpr, 20.0 / dpr),
                        Size::new(2.0 / dpr, 2.0 / dpr),
                    ),
                    Color::rgba(1.0, 1.0, 1.0, 1.0),
                );
                EmbeddedRenderer::new(device, format, EmbeddedColorSpace::Linear).render_into(
                    device,
                    queue,
                    &mut encoder,
                    &f.target.create_view(&Default::default()),
                    size,
                    &scene,
                    &mikui_text::BitmapTextSystem::new(),
                );
                queue.submit([encoder.finish()]);
                let bytes = read(device, queue, &f.target);
                assert_eq!(pixel(&bytes, size.0, 0, 0), [255, 0, 0, 255]);
                assert_eq!(
                    pixel(&bytes, size.0, size.0 / 8, size.1 / 8),
                    [255, 0, 0, 255],
                    "host pixels survive rounded pane corners"
                );
                assert_eq!(pixel(&bytes, size.0, 30, 20), [255; 4]);
                assert_ne!(pixel(&bytes, size.0, 29, 20), [255; 4]);
            }
            upload(queue, &f.source, &content(size, "scene"));
            let logical = panels(size, 64.0, 1.0, "overlap");
            let high_dpi = panels(size, 32.0, 2.0, "overlap");
            for half in [false, true] {
                assert_eq!(
                    f.image(device, queue, &logical, 1.0, half),
                    f.image(device, queue, &high_dpi, 2.0, half),
                    "equal physical radius and coverage across DPR"
                );
            }
            // Rounded clipping must affect only the final reconstruction,
            // never cut off samples needed from outside the pane/clip.
            let layout = build_clip_mask_bind_group_layout(device);
            let mut f = f;
            f.clip = build_clip_mask_bind_group(
                device,
                &layout,
                &[crate::render::ClipMaskEntry {
                    center: [size.0 as f32 * 0.5, size.1 as f32 * 0.5],
                    half_size: [size.0 as f32 * 0.25, size.1 as f32 * 0.25],
                    radii: [12.0; 4],
                }],
                1.0,
                1.0,
            );
            let reference = f.image(device, queue, &logical, 1.0, false);
            let candidate = f.image(device, queue, &logical, 1.0, true);
            assert_eq!(pixel(&candidate, size.0, size.0 / 4, size.1 / 4), [0; 4]);
            for (a, b) in reference.chunks(4).zip(candidate.chunks(4)) {
                assert_eq!(a[3] == 0, b[3] == 0, "exact clipped coverage");
            }
        }
    }
}

#[test]
#[ignore = "explicit reproducible full-size quality experiment"]
fn compare_downsample_quality() {
    compare_quality(HALF_ID);
}

#[test]
#[ignore = "explicit reproducible full-size quality experiment"]
fn compare_selective_quality() {
    compare_quality(SELECTIVE_ID);
}

fn compare_quality(candidate_id: &str) {
    let host =
        crate::render::offscreen::OffscreenRenderer::with_backends(backends(), 1, 1).unwrap();
    let (device, queue) = (host.device(), host.queue());
    eprintln!(
        "downsample_json {}",
        serde_json::json!({"type":"quality_header", "schema":1, "slug":cfg!(feature = "slug"), "candidate":candidate_id, "adapter":format!("{:?}", host.adapter_info()), "format":"Rgba8Unorm", "threshold":{"mae_byte":1,"p99_byte":4,"max_byte":16}, "scope":"four-channel linear premultiplied bytes relative to shipped full-resolution nine-tap baseline"})
    );
    for size in [(127, 73), (640, 360), (1920, 1080), (3840, 2160)] {
        let f =
            Fixture::with_candidate(device, size, wgpu::TextureFormat::Rgba8Unorm, candidate_id);
        for kind in CONTENTS {
            upload(queue, &f.source, &content(size, kind));
            for radius in RADII {
                for layout in LAYOUTS {
                    let p = panels(size, radius, 1.0, layout);
                    let mask = coverage_mask(&f, device, queue, &p, 1.0);
                    let reference = f.image(device, queue, &p, 1.0, false);
                    let candidate = f.image(device, queue, &p, 1.0, true);
                    let metrics = quality(size, &reference, &candidate, &mask);
                    eprintln!(
                        "downsample_json {}",
                        serde_json::json!({"type":"quality", "width":size.0,"height":size.1,"content":kind,"radius":radius,"dpr":1,"layout":layout,"metrics":metrics})
                    );
                }
            }
        }
    }
}

#[test]
#[ignore = "explicit release paired actual-pass timing experiment"]
fn profile_downsample_host_glass() {
    profile_candidate(HALF_ID);
}

#[test]
#[ignore = "explicit release paired actual-pass timing experiment"]
fn profile_selective_host_glass() {
    profile_candidate(SELECTIVE_ID);
}

fn profile_candidate(candidate_id: &str) {
    if cfg!(debug_assertions) {
        panic!("run the timing experiment with --release");
    }
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = backends();
    let instance = wgpu::Instance::new(descriptor);
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        apply_limit_buckets: false,
        ..Default::default()
    }))
    .expect("#250 paired timing adapter");
    let info = adapter.get_info();
    assert!(adapter.features().contains(wgpu::Features::TIMESTAMP_QUERY));
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_features: wgpu::Features::TIMESTAMP_QUERY,
        ..crate::render::device_descriptor(crate::render::device_limits(&adapter))
    }))
    .unwrap();
    let period = queue.get_timestamp_period();
    assert!(period.is_finite() && period > 0.0);
    eprintln!(
        "downsample_json {}",
        serde_json::json!({"type":"timing_header", "schema":1, "slug":cfg!(feature = "slug"), "candidate":candidate_id, "build":"release","adapter":format!("{info:?}"),"period_ns":period,"format":"Rgba8Unorm","cold":1,"warm":30,"dpr":1,"order":"alternating per frame","interval":"first actual pass beginning to last composite end; empty uses markers","mode":"offscreen submit and wait per sample"})
    );
    let queries = device.create_query_set(&wgpu::QuerySetDescriptor {
        label: None,
        ty: wgpu::QueryType::Timestamp,
        count: 2,
    });
    let resolve = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 16,
        usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 16,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    for size in [(640, 360), (1920, 1080), (3840, 2160)] {
        for kind in ["scene", "alpha"] {
            for radius in RADII {
                for layout in ["empty", "full", "quarter", "overlap"] {
                    // The small size is a crossover control, not a full matrix.
                    if size.0 == 640 && (kind != "scene" || radius != 128.0 || layout == "overlap")
                    {
                        continue;
                    }
                    // One empty control per dimension, independent of source/radius.
                    if layout == "empty" && (kind != "scene" || radius != 128.0) {
                        continue;
                    }
                    let mut f = Fixture::with_candidate(
                        &device,
                        size,
                        wgpu::TextureFormat::Rgba8Unorm,
                        candidate_id,
                    );
                    f.target = texture(
                        &device,
                        size,
                        wgpu::TextureFormat::Rgba8Unorm,
                        wgpu::TextureUsages::RENDER_ATTACHMENT,
                    );
                    upload(&queue, &f.source, &content(size, kind));
                    let source = f.source.create_view(&Default::default());
                    let destination = f.target.create_view(&Default::default());
                    let mut encoder = device.create_command_encoder(&Default::default());
                    clear(&mut encoder, &destination, wgpu::Color::TRANSPARENT);
                    queue.submit([encoder.finish()]);
                    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
                    let p = panels(size, radius, 1.0, layout);
                    for frame in 0..31 {
                        for order in 0..2 {
                            let half = (frame + order) % 2 == 1;
                            let mut encoder = device.create_command_encoder(&Default::default());
                            let start = Instant::now();
                            if layout == "empty" {
                                marker(&mut encoder, &destination, &queries, 0);
                                marker(&mut encoder, &destination, &queries, 1);
                            } else {
                                for (index, panel) in p.iter().enumerate() {
                                    let first = index == 0;
                                    let last = index == p.len() - 1;
                                    if half {
                                        f.candidate.timing(&queries, first, last);
                                        f.candidate.composite(
                                            &device,
                                            &mut encoder,
                                            &source,
                                            &destination,
                                            panel,
                                            1.0,
                                            &f.clip,
                                            Some((&queries, first, last)),
                                        );
                                    } else {
                                        f.baseline.timing_queries = Some(queries.clone());
                                        f.baseline.timing_indices =
                                            (first.then_some(0), last.then_some(1));
                                        f.baseline.composite(
                                            &device,
                                            &mut encoder,
                                            BackdropCompositeTarget {
                                                source: &source,
                                                draw_target: &destination,
                                                resolve_target: None,
                                            },
                                            panel,
                                            None,
                                            1.0,
                                            None,
                                            (0, 0, size.0, size.1),
                                            &f.clip,
                                            |_| {},
                                        );
                                    }
                                }
                            }
                            let cpu_encode_ms = start.elapsed().as_secs_f64() * 1000.0;
                            let start = Instant::now();
                            queue.submit([encoder.finish()]);
                            device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
                            let submit_wait_ms = start.elapsed().as_secs_f64() * 1000.0;
                            let mut encoder = device.create_command_encoder(&Default::default());
                            encoder.resolve_query_set(&queries, 0..2, &resolve, 0);
                            encoder.copy_buffer_to_buffer(&resolve, 0, &readback, 0, 16);
                            queue.submit([encoder.finish()]);
                            let bytes = mapped(&device, &readback);
                            let ticks: &[u64] = bytemuck::cast_slice(&bytes);
                            assert!(ticks[1] > ticks[0]);
                            let gpu_ms = (ticks[1] - ticks[0]) as f64 * f64::from(period) / 1e6;
                            eprintln!(
                                "downsample_json {}",
                                serde_json::json!({"type":"timing","width":size.0,"height":size.1,"content":kind,"radius":radius,"layout":layout,"algorithm":if half {if candidate_id == SELECTIVE_ID {"selective"} else {"half"}} else {"full"},"frame":frame,"order":order,"phase":if frame==0 {"cold"} else {"warm"},"setup_ms":f.setup_ms[usize::from(half)],"cpu_encode_ms":cpu_encode_ms,"submit_wait_ms":submit_wait_ms,"gpu_ms":gpu_ms,"begin_tick":ticks[0],"end_tick":ticks[1],"scratch_bytes":if half {f.candidate.scratch_bytes()} else {f.baseline.scratch_bytes()}})
                            );
                        }
                    }
                }
            }
        }
    }
}
