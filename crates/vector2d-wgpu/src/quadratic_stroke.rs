//! Analytic coverage for solid-color quadratic strokes.

use super::buffer_init::BufferInit as _;
use bytemuck::{Pod, Zeroable};
use mikui_vector::{LineCap, LineJoin, PathCommand, Vec2};
use std::sync::OnceLock;

use crate::PlacedStroke;

const MAX_PIECES: usize = 128;
// Count traversal work even when a gap emits no geometry. Shared by contours.
const MAX_DASH_STEPS: usize = 512;
const MIN_LENGTH: f64 = 1e-6;
type Point = [f64; 2];

fn add(a: Point, b: Point) -> Point {
    [a[0] + b[0], a[1] + b[1]]
}
fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1]]
}
fn mul(p: Point, s: f64) -> Point {
    [p[0] * s, p[1] * s]
}
fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn cross(a: Point, b: Point) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn length(p: Point) -> f64 {
    p[0].hypot(p[1])
}
fn mix(a: Point, b: Point, t: f64) -> Point {
    add(a, mul(sub(b, a), t))
}

#[derive(Clone, Copy, Debug)]
struct Quad([Point; 3]);

impl Quad {
    fn line(a: Point, b: Point) -> Self {
        Self([a, mix(a, b, 0.5), b])
    }

    fn edges(self) -> [Point; 2] {
        let [a, b, c] = self.0;
        [sub(b, a), sub(c, b)]
    }

    fn tangents(self) -> [Point; 2] {
        self.edges().map(|edge| mul(edge, 1.0 / length(edge)))
    }

    fn split(self, t: f64) -> [Self; 2] {
        let [a, b, c] = self.0;
        let ab = mix(a, b, t);
        let bc = mix(b, c, t);
        let middle = mix(ab, bc, t);
        [Self([a, ab, middle]), Self([middle, bc, c])]
    }

    fn subdivide(self, out: &mut Vec<Self>, depth: u8) -> Option<()> {
        if out.len() == MAX_PIECES || self.edges().iter().any(|&v| length(v) <= MIN_LENGTH) {
            return None;
        }
        let [a, b] = self.tangents();
        // The derivative interpolates the two control edges. Their angle
        // bounds the tangent turn on a regular quadratic.
        if dot(a, b) >= std::f64::consts::FRAC_1_SQRT_2 {
            out.push(self);
            return Some(());
        }
        if depth == 12 {
            return None;
        }
        let [left, right] = self.split(0.5);
        left.subdivide(out, depth + 1)?;
        right.subdivide(out, depth + 1)
    }

    fn arc_length(self, t: f64) -> f64 {
        // Integrate the speed 2|v + delta*t| by projecting v onto delta.
        let [v, end] = self.edges();
        let delta = sub(end, v);
        let change = length(delta);
        if change * t <= length(v) * 1e-4 {
            // Midpoint integration avoids cancellation for nearly constant
            // velocity. The relative error is O((change*t / |v|)^2).
            return 2.0 * t * length(add(v, mul(delta, t * 0.5)));
        }
        let axis = mul(delta, 1.0 / change);
        let x = dot(v, axis);
        let h = cross(axis, v).abs();
        let primitive = |x: f64| {
            if h == 0.0 {
                x * x.abs()
            } else {
                x * x.hypot(h) + h * h * (x / h).asinh()
            }
        };
        (primitive(x + change * t) - primitive(x)) / change
    }

    fn parameter_at(self, distance: f64, total: f64) -> f64 {
        if distance <= 0.0 {
            return 0.0;
        }
        if distance >= total {
            return 1.0;
        }
        let [a, b] = self.edges();
        let mut low = 0.0;
        let mut high = 1.0;
        let mut t = distance / total;
        for _ in 0..32 {
            let error = self.arc_length(t) - distance;
            if error.abs() <= 1e-8 {
                break;
            }
            if error < 0.0 {
                low = t;
            } else {
                high = t;
            }
            let next = t - error / (2.0 * length(mix(a, b, t)));
            t = if next > low && next < high {
                next
            } else {
                (low + high) * 0.5
            };
        }
        t
    }

    fn trim(self, from: f64, to: f64) -> Self {
        self.split(to)[0].split(from / to)[1]
    }

    fn minimum_radius(self) -> f64 {
        let [a, b] = self.edges();
        let d = sub(b, a);
        let area = cross(a, b).abs();
        if area == 0.0 {
            return f64::INFINITY;
        }
        let t = (-dot(a, d) / dot(d, d)).clamp(0.0, 1.0);
        2.0 * length(mix(a, b, t)).powi(3) / area
    }
}

struct Contour {
    curves: Vec<Quad>,
    closed: bool,
}

fn contours(stroke: &PlacedStroke, rotation: f32, scale: f64) -> Option<Vec<Contour>> {
    let path = &stroke.path;
    if path.commands.len() > MAX_PIECES {
        return None;
    }
    let (sin, cos) = f64::from(rotation).sin_cos();
    let m = path.transform;
    let place = |p: Vec2| {
        let p = [f64::from(p.x), f64::from(p.y)];
        let x = dot(p, [f64::from(m.a), f64::from(m.c)]) + f64::from(m.tx);
        let y = -dot(p, [f64::from(m.b), f64::from(m.d)]) - f64::from(m.ty);
        let projected = [
            f64::from(stroke.origin_px[0]) + scale * (cos * x - sin * y),
            f64::from(stroke.origin_px[1]) + scale * (sin * x + cos * y),
        ];
        projected
            .iter()
            .all(|v| v.abs() <= 65_536.0)
            .then_some(projected)
    };
    let mut result = Vec::new();
    let mut curves = Vec::new();
    let mut start = None;
    let mut pen = None;
    let mut has_curve = false;
    for command in &path.commands {
        let next = match *command {
            PathCommand::MoveTo(p) => {
                if !curves.is_empty() {
                    result.push(Contour {
                        curves: std::mem::take(&mut curves),
                        closed: false,
                    });
                }
                start = Some(place(p)?);
                pen = start;
                continue;
            }
            PathCommand::Close => {
                let (a, b) = (pen?, start?);
                if curves.is_empty() {
                    return None;
                }
                if length(sub(a, b)) > MIN_LENGTH {
                    curves.push(Quad::line(a, b));
                }
                result.push(Contour {
                    curves: std::mem::take(&mut curves),
                    closed: true,
                });
                pen = start;
                continue;
            }
            PathCommand::LineTo(p) => Quad::line(pen?, place(p)?),
            PathCommand::QuadTo { control, to } => {
                let quad = Quad([pen?, place(control)?, place(to)?]);
                let [a, b] = quad.edges();
                has_curve |= cross(a, b).abs() > 0.0;
                quad
            }
            _ => return None,
        };
        pen = Some(next.0[2]);
        curves.push(next);
    }
    if !curves.is_empty() {
        result.push(Contour {
            curves,
            closed: false,
        });
    }
    has_curve.then_some(result)
}

/// Dash lengths and phase are in screen units, scaled together with the path.
struct Dash<'a> {
    intervals: &'a [f32],
    scale: f64,
    phase: f64,
}

impl<'a> Dash<'a> {
    fn new(stroke: &'a PlacedStroke, scale: f64) -> Option<Option<Self>> {
        let Some(dash) = stroke
            .stroke
            .dash
            .as_ref()
            .filter(|dash| !dash.intervals.is_empty())
        else {
            return Some(None);
        };
        // Odd, zero or malformed patterns use the baseline's existing
        // interpretation of the public DashPattern descriptor.
        // A retained quadratic needs two control edges above MIN_LENGTH;
        // shorter intervals can still carry visible caps in the baseline.
        if !dash.intervals.len().is_multiple_of(2)
            || dash.intervals.len() > MAX_PIECES
            || dash
                .intervals
                .iter()
                .any(|&v| f64::from(v) * scale <= 2.0 * MIN_LENGTH)
        {
            return None;
        }
        let period = dash.intervals.iter().map(|&v| f64::from(v)).sum::<f64>();
        Some(Some(Self {
            intervals: &dash.intervals,
            scale,
            phase: f64::from(dash.offset).rem_euclid(period) * scale,
        }))
    }

    fn runs(
        &self,
        curves: &[Quad],
        out: &mut Vec<Piece>,
        radius: f64,
        butt: bool,
        steps: &mut usize,
    ) -> Option<()> {
        let mut index = 0;
        let mut phase = self.phase;
        let mut remaining = f64::from(self.intervals[0]) * self.scale;
        while phase >= remaining {
            *steps = steps.checked_sub(1)?;
            phase -= remaining;
            index = (index + 1) % self.intervals.len();
            remaining = f64::from(self.intervals[index]) * self.scale;
        }
        remaining -= phase;
        let mut run = Vec::new();
        for &curve in curves {
            let total = curve.arc_length(1.0);
            let mut start = 0.0;
            let mut t0 = 0.0;
            while start < total {
                *steps = steps.checked_sub(1)?;
                let end = (start + remaining).min(total);
                if end <= start {
                    return None;
                }
                if index.is_multiple_of(2) {
                    // A tiny positive run still paints a round-cap dot in
                    // the baseline. Never turn it into an analytic gap.
                    if end - start <= 2.0 * MIN_LENGTH {
                        return None;
                    }
                    let t1 = curve.parameter_at(end, total);
                    run.push(curve.trim(t0, t1));
                }
                if remaining > total - start {
                    remaining -= total - start;
                    break;
                }
                emit_run(&run, out, radius, butt)?;
                run.clear();
                index = (index + 1) % self.intervals.len();
                remaining = f64::from(self.intervals[index]) * self.scale;
                start = end;
                t0 = curve.parameter_at(start, total);
            }
        }
        emit_run(&run, out, radius, butt)
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Piece {
    start: [f32; 2],
    velocity: [f32; 2],
    acceleration: [f32; 2],
    min: [f32; 2],
    max: [f32; 2],
    cap_start: [f32; 2],
    cap_end: [f32; 2],
    tangent_start: [f32; 2],
    tangent_end: [f32; 2],
}

fn emit_run(curves: &[Quad], out: &mut Vec<Piece>, radius: f64, butt: bool) -> Option<()> {
    let (Some(first), Some(last)) = (curves.first(), curves.last()) else {
        return Some(());
    };
    if out.len() + curves.len() > MAX_PIECES
        || curves
            .iter()
            .any(|curve| curve.edges().iter().any(|&v| length(v) <= MIN_LENGTH))
    {
        return None;
    }
    let [start, end] = [first.0[0], last.0[2]];
    let a = first.tangents()[0];
    let b = last.tangents()[1];
    if butt {
        // Clip the round sweep at the cap planes when both offset sides
        // advance through those planes and all corner joins lie inside.
        for curve in curves {
            if curve.minimum_radius() <= radius
                || curve
                    .tangents()
                    .iter()
                    .any(|&t| dot(t, a) <= 0.0 || dot(t, b) <= 0.0)
            {
                return None;
            }
        }
        for pair in curves.windows(2) {
            let p = pair[0].0[2];
            if dot(pair[0].tangents()[1], pair[1].tangents()[0]) < 1.0 - 1e-10
                && (dot(sub(p, start), a) < radius || dot(sub(end, p), b) < radius)
            {
                return None;
            }
        }
    }
    let f32s = |p: Point| p.map(|x| x as f32);
    for &curve in curves {
        let [a_edge, b_edge] = curve.edges();
        let [p, q, r] = curve.0;
        out.push(Piece {
            start: f32s(p),
            velocity: f32s(mul(a_edge, 2.0)),
            acceleration: f32s(sub(b_edge, a_edge)),
            min: std::array::from_fn(|i| (p[i].min(q[i]).min(r[i]) - radius) as f32),
            max: std::array::from_fn(|i| (p[i].max(q[i]).max(r[i]) + radius) as f32),
            cap_start: f32s(start),
            cap_end: f32s(end),
            tangent_start: if butt { f32s(a) } else { [0.0; 2] },
            tangent_end: if butt { f32s(b) } else { [0.0; 2] },
        });
    }
    Some(())
}

fn geometry(placed: &PlacedStroke, rotation: f32) -> Option<(Vec<Piece>, f32)> {
    let stroke = &placed.stroke;
    if !stroke.is_finite()
        || !matches!(stroke.cap, LineCap::Butt | LineCap::Round)
        || !placed.color.iter().all(|v| (0.0..=1.0).contains(v))
    {
        return None;
    }
    let transform = placed.path.transform;
    let x = [f64::from(transform.a), f64::from(transform.b)];
    let y = [f64::from(transform.c), f64::from(transform.d)];
    let size = length(x);
    // A circular pen stays circular under a similarity, including reflection.
    let tolerance = size * size * 1e-6;
    if size <= 0.0 || (dot(y, y) - dot(x, x)).abs() > tolerance || dot(x, y).abs() > tolerance {
        return None;
    }
    let scale = f64::from(placed.scale_px_per_unit);
    let radius = f64::from(stroke.width_px) * scale * size * 0.5;
    if scale <= 0.0 || !(MIN_LENGTH..=65_536.0).contains(&radius) {
        return None;
    }
    let dash = Dash::new(placed, scale * size)?;
    let mut pieces = Vec::new();
    let mut dash_steps = MAX_DASH_STEPS;
    for contour in contours(placed, rotation, scale)? {
        if (contour.closed || contour.curves.len() > 1) && stroke.join != LineJoin::Round {
            return None;
        }
        let mut curves = Vec::new();
        for curve in contour.curves {
            curve.subdivide(&mut curves, 0)?;
        }
        let butt = stroke.cap == LineCap::Butt && !contour.closed;
        if let Some(dash) = &dash {
            if contour.closed {
                return None;
            }
            dash.runs(&curves, &mut pieces, radius, butt, &mut dash_steps)?;
        } else {
            emit_run(&curves, &mut pieces, radius, butt)?;
        }
    }
    Some((pieces, radius as f32))
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniforms {
    viewport: [f32; 2],
    radius: f32,
    aa: f32,
    min: [f32; 2],
    max: [f32; 2],
    color: [f32; 4],
}

#[derive(Debug)]
pub(crate) struct Pipeline {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Config {
    pub format: wgpu::TextureFormat,
    pub sample_count: u32,
    pub encode_srgb: bool,
}

#[derive(Debug)]
pub(crate) struct Draw {
    bind_group: wgpu::BindGroup,
    pub bytes: u64,
    pub geometry_bytes: u64,
}

impl Pipeline {
    fn new(device: &wgpu::Device, config: Config) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Quadratic stroke shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("quadratic_stroke.wgsl").into()),
        });
        let mut storage = crate::storage_entry(1);
        storage.visibility = wgpu::ShaderStages::FRAGMENT;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Quadratic stroke bindings"),
            entries: &[crate::uniform_entry(0), storage],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Quadratic stroke pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Quadratic stroke pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_stroke"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState {
                count: config.sample_count,
                ..Default::default()
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some(if config.encode_srgb {
                    "fs_stroke_srgb"
                } else {
                    "fs_stroke"
                }),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: config.format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self { pipeline, layout }
    }

    fn upload(
        &self,
        device: &wgpu::Device,
        viewport: [f32; 2],
        aa: f32,
        stroke: &PlacedStroke,
        geometry: (Vec<Piece>, f32),
    ) -> Draw {
        let (pieces, radius) = geometry;
        let mut min = [f32::INFINITY; 2];
        let mut max = [f32::NEG_INFINITY; 2];
        for piece in &pieces {
            for i in 0..2 {
                min[i] = min[i].min(piece.min[i] - aa);
                max[i] = max[i].max(piece.max[i] + aa);
            }
        }
        let uniforms = Uniforms {
            viewport,
            radius,
            aa,
            min,
            max,
            color: stroke.color,
        };
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Quadratic stroke uniforms"),
            contents: bytemuck::bytes_of(&uniforms),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let geometry = crate::storage_buffer(device, "Quadratic stroke pieces", &pieces);
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Quadratic stroke bind group"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: geometry.as_entire_binding(),
                },
            ],
        });
        Draw {
            bind_group,
            bytes: uniform.size() + geometry.size(),
            geometry_bytes: geometry.size(),
        }
    }

    pub(crate) fn draw(&self, pass: &mut wgpu::RenderPass<'_>, draw: &Draw) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &draw.bind_group, &[]);
        pass.draw(0..6, 0..1);
    }
}

pub(crate) fn prepare(
    device: &wgpu::Device,
    config: Config,
    pipeline: &OnceLock<Pipeline>,
    viewport: [f32; 2],
    dpr: f32,
    stroke: &PlacedStroke,
    rotation: f32,
) -> Option<Option<Draw>> {
    let aa = 1.0 / dpr;
    if !aa.is_finite() || aa <= 0.0 || !viewport.iter().all(|v| v.is_finite() && *v > 0.0) {
        return None;
    }
    let geometry = geometry(stroke, rotation)?;
    if geometry.0.is_empty() {
        return Some(None);
    }
    Some(Some(
        pipeline
            .get_or_init(|| Pipeline::new(device, config))
            .upload(device, viewport, aa, stroke, geometry),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_vector::{Bounds, DashPattern, FillRule, Stroke, VectorPath};

    fn dashed(intervals: Vec<f32>, offset: f32) -> PlacedStroke {
        PlacedStroke {
            path: VectorPath::new(
                vec![
                    PathCommand::MoveTo(Vec2::ZERO),
                    PathCommand::QuadTo {
                        control: Vec2::new(50.0, 1.0),
                        to: Vec2::new(100.0, 0.0),
                    },
                ],
                FillRule::NonZero,
                Bounds::new(Vec2::ZERO, Vec2::new(100.0, 1.0)),
            ),
            stroke: Stroke {
                width_px: 8.0,
                cap: LineCap::Round,
                join: LineJoin::Round,
                dash: Some(DashPattern::new(intervals, offset)),
            },
            origin_px: [0.0; 2],
            scale_px_per_unit: 1.0,
            color: [1.0; 4],
        }
    }

    #[test]
    fn tiny_dash_intervals_and_phase_remainders_require_baseline() {
        for intervals in [vec![1.5e-6, 10.0], vec![10.0, 1.5e-6], vec![1.5e-6; 2]] {
            assert!(geometry(&dashed(intervals, 0.0), 0.0).is_none());
        }
        // Full intervals are representable, but phase leaves a tiny on-run.
        assert!(geometry(&dashed(vec![10.0, 10.0], 10.0 - 1e-6), 0.0).is_none());
        assert!(!geometry(&dashed(vec![10.0, 10.0], 0.0), 0.0)
            .unwrap()
            .0
            .is_empty());
        // A contour wholly inside a gap is legitimately empty.
        assert!(geometry(&dashed(vec![10.0, 1000.0], 10.0), 0.0)
            .unwrap()
            .0
            .is_empty());
    }

    #[test]
    fn tiny_terminal_run_requires_baseline() {
        let dash = Dash {
            intervals: &[10.0, 10.0],
            scale: 1.0,
            phase: 0.0,
        };
        let mut pieces = Vec::new();
        let mut steps = MAX_DASH_STEPS;
        assert!(dash
            .runs(
                &[Quad::line([0.0; 2], [20.0 + 1.5e-6, 0.0])],
                &mut pieces,
                4.0,
                false,
                &mut steps,
            )
            .is_none());
    }

    #[test]
    fn dash_work_budget_counts_gaps_and_is_shared_across_contours() {
        let dash = Dash {
            intervals: &[10.0, 1000.0],
            scale: 1.0,
            phase: 10.0,
        };
        let mut steps = MAX_DASH_STEPS;
        let mut pieces = Vec::new();
        let curves = [Quad::line([0.0; 2], [100.0, 0.0])];
        // Each contour consumes one phase advance and one gap traversal,
        // without ever emitting a piece. The next contour must fail.
        for _ in 0..MAX_DASH_STEPS / 2 {
            assert!(dash
                .runs(&curves, &mut pieces, 4.0, false, &mut steps)
                .is_some());
        }
        assert_eq!(steps, 0);
        assert!(pieces.is_empty());
        assert!(dash
            .runs(&curves, &mut pieces, 4.0, false, &mut steps)
            .is_none());
    }

    #[test]
    fn quadratic_stroke_wgsl_validates() {
        let module =
            wgpu::naga::front::wgsl::parse_str(include_str!("quadratic_stroke.wgsl")).unwrap();
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .unwrap();
    }
}
