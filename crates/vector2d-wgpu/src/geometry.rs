use std::collections::HashMap;
use std::mem::{size_of, size_of_val};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};

use mikui_vector::VectorPathKey;

use super::{
    encode_path, pad_one, storage_buffer, GpuBand, GpuCurve, GpuGlyph, GpuViewport, LineCap,
    LineJoin, PathPaint, PlacedSlugGlyph, PlacedStroke, PlacedVectorPath, SlugGlyph, Stroke,
    VectorPath, TEXT_COVERAGE_FLAG,
};
use crate::gradient::MappedGradient;

const PATH_BYTES: usize = 2 * 1024 * 1024;
const PATH_ENTRIES: usize = 1024;
const ARENA_ENTRIES: usize = 4096;
const MAX_ARENA_GENERATIONS: usize = 2;
const ARENA_CAPACITY: GeometrySize = GeometrySize {
    curves: 8192,
    bands: 8192,
    indices: 32768,
};
// A page with more outlines than the arena holds would upload them again in each
// frame, so a full arena gets a larger successor, up to this many times the
// first one. It never shrinks.
const MAX_ARENA_GROWTH: usize = 8;

/// Geometry cache usage for one adapter.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GeometryCacheStats {
    /// Accounted CPU bytes of retained path keys and encoded blobs.
    pub cpu_path_bytes: usize,
    /// Number of retained encoded paths.
    pub cpu_path_entries: usize,
    /// Number of placements' distinct blobs addressable in the active arena.
    pub gpu_entries: usize,
    /// Allocated GPU bytes in the active arena, including its unused space.
    pub gpu_allocated_bytes: u64,
    /// Geometry payload bytes currently written in the active arena.
    pub gpu_used_bytes: u64,
    /// Number of times the CPU path cache was cleared under pressure.
    pub cpu_evictions: u64,
    /// Number of times the active arena was replaced under pressure.
    pub gpu_evictions: u64,
}

#[derive(Debug, Default)]
pub(super) struct GeometryCache {
    pub paths: PathCache,
    arena: Option<Arena>,
    evictions: u64,
    retired: Vec<RetiredArena>,
    completed_retirements: Arc<AtomicU64>,
}

#[derive(Debug)]
struct RetiredArena {
    retirement: u64,
    lease: Weak<()>,
    // Pending writes can retain the buffers even after every prepared draw drops.
    pending_writes: Option<Arc<()>>,
}

#[derive(Debug)]
pub(super) struct ArenaAllocation {
    pub generation: u64,
    pub bytes: u64,
    lease: Arc<()>,
}

impl GeometryCache {
    pub fn stats(&self) -> GeometryCacheStats {
        GeometryCacheStats {
            cpu_path_bytes: self.paths.bytes,
            cpu_path_entries: self.paths.blobs.len(),
            cpu_evictions: self.paths.evictions,
            gpu_entries: self.arena.as_ref().map_or(0, |arena| arena.entries.len()),
            gpu_allocated_bytes: self
                .arena
                .as_ref()
                .map_or(0, |arena| arena.capacity.bytes()),
            gpu_used_bytes: self.arena.as_ref().map_or(0, |arena| arena.used.bytes()),
            gpu_evictions: self.evictions,
        }
    }

    pub fn track_draw(&self, pass: &wgpu::RenderPass<'_>, arena: Option<&ArenaAllocation>) {
        let retirement = self.evictions;
        let completed = Arc::clone(&self.completed_retirements);
        let lease = arena.map(|arena| Arc::clone(&arena.lease));
        if lease.is_some() || retirement > completed.load(Ordering::Relaxed) {
            // Keep recorded and submitted draws charged to the budget. A
            // completed pass also covers queue writes issued before it was
            // recorded, including writes for discarded preparations.
            pass.on_submitted_work_done(move || {
                completed.fetch_max(retirement, Ordering::Relaxed);
                drop(lease);
            });
        }
    }

    fn can_replace(&mut self) -> bool {
        let completed = self.completed_retirements.load(Ordering::Relaxed);
        self.retired.retain_mut(|arena| {
            if arena.retirement <= completed {
                arena.pending_writes = None;
            }
            arena.lease.strong_count() > 0
        });
        self.retired.len() + 1 < MAX_ARENA_GENERATIONS
    }

    pub fn prepare<'a>(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        dpr: f32,
        text: bool,
        placements: impl Clone + Iterator<Item = (&'a PlacedSlugGlyph, Option<&'a GlyphPaint<'a>>)>,
    ) -> Option<UploadedBatch> {
        // Pack only missing streams against the current arena. Repack from
        // zero on overflow so all offsets belong to the same generation,
        // including the fallback when the new working set cannot fit.
        let mut batch = Batch::pack(placements.clone(), dpr, text, self.arena.as_ref());
        if batch.glyphs.is_empty() {
            return None;
        }
        let mut capacity = self
            .arena
            .as_ref()
            .map_or_else(|| GeometrySize::capacity(device), |arena| arena.capacity);
        let mut start = self
            .arena
            .as_ref()
            .map_or(GeometrySize::default(), |arena| arena.used);
        let old_entries = self.arena.as_ref().map_or(0, |arena| arena.entries.len());
        let full = !(start + batch.streams.size()).fits(capacity);
        let replace = full || old_entries + batch.entries.len() > ARENA_ENTRIES;

        let limits = device.limits();
        let binding_limit = limits
            .max_storage_buffer_binding_size
            .min(limits.max_buffer_size);
        let paint_in_indices = !batch.paint.is_empty()
            && frame_bytes(&batch.glyphs, &batch.paint) as u64 > binding_limit;
        if (replace || paint_in_indices) && self.arena.is_some() {
            batch = Batch::pack(placements, dpr, text, None);
            start = GeometrySize::default();
        }

        let size = batch.streams.size();
        if full {
            capacity = capacity.grown(size, binding_limit);
        }
        let resident = !paint_in_indices
            && size.fits(capacity)
            && batch.entries.len() <= ARENA_ENTRIES
            && (!replace || self.arena.is_none() || self.can_replace());
        let uploaded_bytes = size.bytes();
        let (geometry, arena) = if resident {
            if replace {
                if let Some(arena) = self.arena.take() {
                    self.evictions += 1;
                    self.retired.push(RetiredArena {
                        retirement: self.evictions,
                        lease: Arc::downgrade(&arena.lease),
                        pending_writes: Some(arena.lease),
                    });
                }
            }
            let arena = self
                .arena
                .get_or_insert_with(|| Arena::new(device, capacity));
            arena.append(queue, start, batch.streams);
            arena.entries.extend(batch.entries);
            (
                arena.buffers.clone(),
                Some(ArenaAllocation {
                    generation: self.evictions,
                    bytes: capacity.bytes(),
                    lease: Arc::clone(&arena.lease),
                }),
            )
        } else {
            // Upload only the working set, with the original index/paint
            // layout when the combined instance binding would be too large.
            if paint_in_indices {
                let paint_start = batch.streams.indices.len() as u32;
                for glyph in &mut batch.glyphs {
                    if glyph.gradient_base != 0 {
                        glyph.gradient_base += paint_start;
                        glyph.paint_in_indices = 1;
                    }
                }
                batch.streams.indices.append(&mut batch.paint);
            }
            (batch.streams.upload(device), None)
        };
        Some(UploadedBatch {
            geometry,
            glyphs: batch.glyphs,
            instance_count: batch.instance_count,
            paint: batch.paint,
            uploaded_bytes,
            binding_limit,
            arena,
        })
    }
}

// The shader reads storage as vec4<u32>, including the final partial paint word group.
fn frame_bytes(glyphs: &[GpuGlyph], paint: &[u32]) -> usize {
    (size_of_val(glyphs) + size_of_val(paint)).next_multiple_of(16)
}

/// Byte ranges in one immutable draw buffer. The uniform can share its
/// prefix without changing the device limit for glyphs and gradient data.
pub(super) struct FrameLayout {
    pub glyphs: std::ops::Range<usize>,
    pub paint: std::ops::Range<usize>,
    pub bytes: u64,
}

impl FrameLayout {
    pub(super) fn new(glyphs: &mut [GpuGlyph], paint: &[u32], binding_limit: u64) -> Self {
        let payload = frame_bytes(glyphs, paint);
        let header = if (payload + size_of::<GpuViewport>()) as u64 <= binding_limit {
            size_of::<GpuViewport>()
        } else {
            0
        };
        let paint_start = header + size_of_val(glyphs);
        // Fallback gradients in the index stream already have absolute
        // offsets and leave the frame paint slice empty.
        if !paint.is_empty() {
            for glyph in glyphs {
                if glyph.gradient_base != 0 {
                    glyph.gradient_base += (paint_start / size_of::<u32>()) as u32;
                }
            }
        }
        Self {
            glyphs: header..paint_start,
            paint: paint_start..paint_start + size_of_val(paint),
            bytes: (header + payload) as u64,
        }
    }
}

pub(super) struct UploadedBatch {
    pub geometry: [wgpu::Buffer; 3],
    pub glyphs: Vec<GpuGlyph>,
    pub instance_count: u32,
    pub paint: Vec<u32>,
    pub uploaded_bytes: u64,
    pub binding_limit: u64,
    pub arena: Option<ArenaAllocation>,
}

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct GeometrySize {
    pub curves: usize,
    pub bands: usize,
    pub indices: usize,
}

impl GeometrySize {
    fn capacity(device: &wgpu::Device) -> Self {
        let limits = device.limits();
        let limit = limits
            .max_buffer_size
            .min(limits.max_storage_buffer_binding_size);
        ARENA_CAPACITY.clamped(limit)
    }

    fn clamped(self, binding_limit: u64) -> Self {
        let limit = binding_limit as usize;
        Self {
            curves: self.curves.min(limit / size_of::<GpuCurve>()),
            bands: self.bands.min(limit / size_of::<GpuBand>()),
            indices: self.indices.min(limit / size_of::<u32>()),
        }
    }

    /// The successor of a full arena of this capacity: doubled at least once,
    /// and until `needed` fits or every stream is at its limit.
    fn grown(mut self, needed: Self, binding_limit: u64) -> Self {
        let limit = Self {
            curves: ARENA_CAPACITY.curves * MAX_ARENA_GROWTH,
            bands: ARENA_CAPACITY.bands * MAX_ARENA_GROWTH,
            indices: ARENA_CAPACITY.indices * MAX_ARENA_GROWTH,
        }
        .clamped(binding_limit);
        loop {
            self = Self {
                curves: (self.curves * 2).min(limit.curves),
                bands: (self.bands * 2).min(limit.bands),
                indices: (self.indices * 2).min(limit.indices),
            };
            if needed.fits(self) || self.bytes() == limit.bytes() {
                return self;
            }
        }
    }

    fn stream_bytes(self) -> [u64; 3] {
        [
            (self.curves * size_of::<GpuCurve>()) as u64,
            (self.bands * size_of::<GpuBand>()) as u64,
            (self.indices * size_of::<u32>()) as u64,
        ]
    }

    fn bytes(self) -> u64 {
        self.stream_bytes().into_iter().sum()
    }

    fn fits(self, capacity: Self) -> bool {
        self.curves <= capacity.curves
            && self.bands <= capacity.bands
            && self.indices <= capacity.indices
    }
}

impl std::ops::Add for GeometrySize {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self {
            curves: self.curves + other.curves,
            bands: self.bands + other.bands,
            indices: self.indices + other.indices,
        }
    }
}

#[derive(Debug)]
struct Entry {
    start: GeometrySize,
    // Pin the allocation identity without retaining the blob's heap streams.
    // Even after the final strong reference drops, the address cannot be
    // assigned to another blob while this entry exists.
    _identity: Weak<SlugGlyph>,
}

#[derive(Debug)]
pub(super) struct Arena {
    capacity: GeometrySize,
    used: GeometrySize,
    buffers: [wgpu::Buffer; 3],
    lease: Arc<()>,
    entries: HashMap<usize, Entry>,
}

const STREAM_LABELS: [&str; 3] = ["Slug Curves", "Slug Bands", "Slug Indices"];

impl Arena {
    fn new(device: &wgpu::Device, capacity: GeometrySize) -> Self {
        let sizes = capacity.stream_bytes();
        let buffers = std::array::from_fn(|i| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(STREAM_LABELS[i]),
                size: sizes[i],
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        });
        Self {
            capacity,
            used: GeometrySize::default(),
            buffers,
            lease: Arc::new(()),
            entries: HashMap::new(),
        }
    }

    fn append(&mut self, queue: &wgpu::Queue, start: GeometrySize, streams: Streams) {
        // Writes never touch an assigned range. Replacement allocates a new
        // arena, and the bind group (and recorded draws) keep old buffers
        // alive even when commands have been recorded but not yet submitted.
        let payloads = [
            bytemuck::cast_slice(&streams.curves),
            bytemuck::cast_slice(&streams.bands),
            bytemuck::cast_slice(&streams.indices),
        ];
        for ((buffer, offset), bytes) in self.buffers.iter().zip(start.stream_bytes()).zip(payloads)
        {
            if !bytes.is_empty() {
                queue.write_buffer(buffer, offset, bytes);
            }
        }
        self.used = start + streams.size();
    }
}

#[derive(Default)]
pub(super) struct Streams {
    pub curves: Vec<GpuCurve>,
    pub bands: Vec<GpuBand>,
    pub indices: Vec<u32>,
}

impl Streams {
    fn size(&self) -> GeometrySize {
        GeometrySize {
            curves: self.curves.len(),
            bands: self.bands.len(),
            indices: self.indices.len(),
        }
    }

    fn append(&mut self, blob: &SlugGlyph) {
        self.curves.extend(blob.curves.iter().map(|curve| GpuCurve {
            p0: [curve.p0.x, curve.p0.y],
            p1: [curve.p1.x, curve.p1.y],
            p2: [curve.p2.x, curve.p2.y],
        }));
        self.bands.extend(
            blob.horizontal_bands
                .iter()
                .chain(&blob.vertical_bands)
                .map(|band| GpuBand {
                    lower: band.lower,
                    upper: band.upper,
                    first_curve: band.first_curve,
                    curve_count: band.curve_count,
                }),
        );
        self.indices
            .extend_from_slice(&blob.horizontal_curve_indices);
        self.indices.extend_from_slice(&blob.vertical_curve_indices);
    }

    fn upload(self, device: &wgpu::Device) -> [wgpu::Buffer; 3] {
        [
            storage_buffer(device, STREAM_LABELS[0], &pad_one(self.curves)),
            storage_buffer(device, STREAM_LABELS[1], &pad_one(self.bands)),
            storage_buffer(device, STREAM_LABELS[2], &pad_one(self.indices)),
        ]
    }
}

#[derive(Default)]
pub(super) struct Batch {
    pub streams: Streams,
    pub glyphs: Vec<GpuGlyph>,
    instance_count: u32,
    pub paint: Vec<u32>,
    entries: HashMap<usize, Entry>,
}

impl Batch {
    pub fn pack<'a>(
        placements: impl Iterator<Item = (&'a PlacedSlugGlyph, Option<&'a GlyphPaint<'a>>)>,
        dpr: f32,
        text: bool,
        arena: Option<&Arena>,
    ) -> Self {
        let mut batch = Self::default();
        let mut borders = Vec::new();
        let start = arena.map_or(GeometrySize::default(), |arena| arena.used);
        for (glyph, paint) in placements {
            if glyph.blob.curves.is_empty() {
                continue;
            }
            let glyph_start = batch.geometry_start(&glyph.blob, arena, start);
            let mut instance = GpuGlyph::new(glyph, dpr, glyph_start);
            if text {
                instance.fill_rule |= TEXT_COVERAGE_FLAG;
            }
            match paint {
                Some(GlyphPaint::Gradient(gradient)) => {
                    instance.gradient_base = gradient.pack(&mut batch.paint);
                }
                Some(GlyphPaint::Border {
                    blob,
                    color,
                    opacity,
                }) => {
                    let border_start = batch.geometry_start(blob, arena, start);
                    let border = PlacedSlugGlyph {
                        blob: Arc::clone(blob),
                        color: *color,
                        ..glyph.clone()
                    };
                    borders.push(GpuGlyph::new(&border, dpr, border_start));
                    // Keep zero for glyphs without a border. Resolve the
                    // index into the shared buffer once the draw count is known.
                    instance.border_glyph = borders.len() as u32;
                    instance.opacity = *opacity;
                }
                None => {}
            }
            batch.glyphs.push(instance);
        }
        batch.instance_count = batch.glyphs.len() as u32;
        if !borders.is_empty() {
            for glyph in &mut batch.glyphs {
                if glyph.border_glyph != 0 {
                    glyph.border_glyph += batch.instance_count - 1;
                }
            }
            batch.glyphs.extend(borders);
        }
        batch
    }

    fn geometry_start(
        &mut self,
        blob: &Arc<SlugGlyph>,
        arena: Option<&Arena>,
        start: GeometrySize,
    ) -> GeometrySize {
        let id = Arc::as_ptr(blob) as usize;
        arena
            .and_then(|arena| arena.entries.get(&id))
            .unwrap_or_else(|| {
                self.entries.entry(id).or_insert_with(|| {
                    let start = start + self.streams.size();
                    self.streams.append(blob);
                    Entry {
                        start,
                        _identity: Arc::downgrade(blob),
                    }
                })
            })
            .start
    }
}

#[derive(Debug, PartialEq, Eq, Hash)]
struct StrokeKey {
    width: u32,
    cap: LineCap,
    join: LineJoin,
    dash: Option<Box<[u32]>>,
}

impl From<&Stroke> for StrokeKey {
    fn from(stroke: &Stroke) -> Self {
        Self {
            width: stroke.width_px.to_bits(),
            cap: stroke.cap,
            join: stroke.join,
            dash: stroke.dash.as_ref().map(|dash| {
                std::iter::once(dash.offset)
                    .chain(dash.intervals.iter().copied())
                    .map(f32::to_bits)
                    .collect()
            }),
        }
    }
}

#[derive(Debug, PartialEq, Eq, Hash)]
struct PathKey {
    path: VectorPathKey,
    stroke: Option<StrokeKey>,
}

impl PathKey {
    fn accounted_bytes(&self, blob: &SlugGlyph) -> usize {
        size_of::<(Self, Arc<SlugGlyph>)>() + size_of::<SlugGlyph>()
            // Upper bound for the growable canonical serialization.
            + self.path.as_bytes().len() * 2 + 8
            + self.stroke.as_ref().and_then(|stroke| stroke.dash.as_deref()).map_or(0, size_of_val)
            + blob.curves.capacity() * size_of::<super::SlugCurve>()
            + (blob.horizontal_bands.capacity() + blob.vertical_bands.capacity()) * size_of::<super::BandRange>()
            + (blob.horizontal_curve_indices.capacity() + blob.vertical_curve_indices.capacity()) * size_of::<u32>()
    }
}

#[derive(Debug, Default)]
pub(super) struct PathCache {
    blobs: HashMap<PathKey, Arc<SlugGlyph>>,
    bytes: usize,
    evictions: u64,
}

pub(super) enum GlyphPaint<'a> {
    Gradient(MappedGradient<'a>),
    Border {
        blob: Arc<SlugGlyph>,
        color: [f32; 4],
        opacity: f32,
    },
}

impl PathCache {
    pub fn place<'a>(
        &mut self,
        paths: impl IntoIterator<Item = PathPlacement<'a>>,
    ) -> Vec<(PlacedSlugGlyph, Option<GlyphPaint<'a>>)> {
        let mut misses = HashMap::new();
        let mut encode = |path: &VectorPath, stroke: Option<&Stroke>| {
            let Ok(key) = VectorPathKey::from_path(path) else {
                // Preserve the stroke expander's handling of invalid contours.
                return encode_path(path, stroke);
            };
            let key = PathKey {
                path: key,
                stroke: stroke.map(StrokeKey::from),
            };
            if let Some(blob) = self.blobs.get(&key) {
                Some(Arc::clone(blob))
            } else {
                // A per-batch map also shares oversize and failed encodes.
                misses
                    .entry(key)
                    .or_insert_with(|| encode_path(path, stroke))
                    .clone()
            }
        };
        let placed = paths
            .into_iter()
            .filter_map(|path| {
                let glyph = PlacedSlugGlyph {
                    blob: encode(path.path, path.stroke)?,
                    origin_px: path.origin_px,
                    scale_px_per_unit: path.scale,
                    color: path.color,
                    cap_height_px: f32::INFINITY,
                    snap_pen_x: false,
                    snap_baseline: false,
                    rotation: path.rotation,
                };
                let paint = match path.border {
                    Some((border, color, opacity)) => Some(GlyphPaint::Border {
                        blob: encode(border, None)?,
                        color,
                        opacity,
                    }),
                    None => path.gradient.map(GlyphPaint::Gradient),
                };
                Some((glyph, paint))
            })
            .collect();

        for (key, blob) in misses {
            if let Some(blob) = blob {
                self.retain(key, blob);
            }
        }
        placed
    }

    fn retain(&mut self, key: PathKey, blob: Arc<SlugGlyph>) {
        let bytes = key.accounted_bytes(&blob);
        if bytes > PATH_BYTES {
            return;
        }
        if self.bytes + bytes > PATH_BYTES || self.blobs.len() == PATH_ENTRIES {
            self.blobs.clear();
            self.bytes = 0;
            self.evictions += 1;
        }
        self.blobs.insert(key, blob);
        self.bytes += bytes;
    }
}

pub(super) struct PathPlacement<'a> {
    path: &'a VectorPath,
    stroke: Option<&'a Stroke>,
    origin_px: [f32; 2],
    scale: f32,
    pub rotation: f32,
    color: [f32; 4],
    gradient: Option<MappedGradient<'a>>,
    border: Option<(&'a VectorPath, [f32; 4], f32)>,
}

impl<'a> PathPlacement<'a> {
    pub fn from_paint(paint: &'a PathPaint) -> Option<Self> {
        Some(match paint {
            PathPaint::Fill(fill) => Self::from(fill),
            PathPaint::Stroke(stroke) => Self::from(stroke),
            PathPaint::Gradient(gradient) => Self {
                path: &gradient.path,
                stroke: gradient.stroke.as_ref(),
                origin_px: gradient.origin_px,
                scale: gradient.scale_px_per_unit,
                rotation: 0.0,
                color: [0.0; 4],
                gradient: Some(gradient.map_gradient()?),
                border: None,
            },
            PathPaint::BorderedFill {
                fill,
                border,
                border_color,
                opacity,
            } => Self {
                border: Some((border, *border_color, *opacity)),
                ..Self::from(fill)
            },
        })
    }
}

impl<'a> From<&'a PlacedVectorPath> for PathPlacement<'a> {
    fn from(fill: &'a PlacedVectorPath) -> Self {
        Self {
            path: &fill.path,
            stroke: None,
            origin_px: fill.origin_px,
            scale: fill.scale_px_per_unit,
            rotation: 0.0,
            color: fill.color,
            gradient: None,
            border: None,
        }
    }
}

impl<'a> From<&'a PlacedStroke> for PathPlacement<'a> {
    fn from(stroke: &'a PlacedStroke) -> Self {
        Self {
            path: &stroke.path,
            stroke: Some(&stroke.stroke),
            origin_px: stroke.origin_px,
            scale: stroke.scale_px_per_unit,
            rotation: 0.0,
            color: stroke.color,
            gradient: None,
            border: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bounds, DashPattern, FillRule, PathCommand, Vec2};

    #[test]
    fn a_full_arena_doubles_up_to_its_limit_and_the_device_limits() {
        let size = |curves, bands, indices| GeometrySize {
            curves,
            bands,
            indices,
        };
        let triple = |s: GeometrySize| (s.curves, s.bands, s.indices);
        let unlimited = u64::MAX;
        let first = ARENA_CAPACITY.clamped(unlimited);
        assert_eq!(triple(first), (8192, 8192, 32768));
        assert_eq!(first.bytes(), 448 * 1024);

        let doubled = (16384, 16384, 65536);
        assert_eq!(triple(first.grown(size(1, 1, 1), unlimited)), doubled);
        assert_eq!(triple(first.grown(size(16384, 0, 0), unlimited)), doubled);
        // Any one stream can ask for several doublings.
        let four_times = (32768, 32768, 131_072);
        for needed in [size(16385, 0, 0), size(0, 16385, 0), size(0, 0, 65537)] {
            assert_eq!(triple(first.grown(needed, unlimited)), four_times);
        }

        let limit = (65536, 65536, 262_144);
        let largest = first.grown(size(65536, 0, 0), unlimited);
        assert_eq!(triple(largest), limit);
        assert_eq!(largest.bytes(), 8 * 448 * 1024);
        assert_eq!(triple(largest.grown(size(1, 1, 1), unlimited)), limit);
        assert_eq!(triple(first.grown(size(65537, 0, 0), unlimited)), limit);

        // 256 KiB for each binding: 10,922 curves, 16,384 bands, 65,536 indices.
        let small = 256 * 1024;
        let first = ARENA_CAPACITY.clamped(small);
        assert_eq!(triple(first), (8192, 8192, 32768));
        let largest = (10922, 16384, 65536);
        assert_eq!(triple(first.grown(size(1, 1, 1), small)), largest);
        assert_eq!(triple(first.grown(size(20000, 0, 0), small)), largest);

        // A device too small for the first arena stays at what it has.
        let tiny = 64 * 1024;
        let first = ARENA_CAPACITY.clamped(tiny);
        assert_eq!(triple(first), (2730, 4096, 16384));
        assert_eq!(triple(first.grown(size(8192, 0, 0), tiny)), triple(first));
    }

    #[test]
    fn frame_layout_preserves_paint_offsets_at_the_binding_limit() {
        use bytemuck::Zeroable;
        // Two drawn glyphs and one coverage-only border. Padding the last
        // paint word makes this 352 bytes before the optional viewport.
        let mut glyphs = [GpuGlyph::zeroed(); 3];
        glyphs[0].border_glyph = 2;
        glyphs[1].gradient_base = 1;
        let mut shared = glyphs;
        let layout = FrameLayout::new(&mut shared, &[9], 368);
        assert_eq!(layout.glyphs, 16..352);
        assert_eq!(layout.paint, 352..356);
        assert_eq!(layout.bytes, 368);
        assert_eq!(shared[0], glyphs[0]);
        assert_eq!(shared[1].gradient_base, 89);

        let layout = FrameLayout::new(&mut glyphs, &[9], 364);
        assert_eq!(layout.glyphs, 0..336);
        assert_eq!(layout.paint, 336..340);
        assert_eq!(layout.bytes, 352);
        assert_eq!(glyphs[1].gradient_base, 85);

        glyphs[1].paint_in_indices = 1;
        let layout = FrameLayout::new(&mut glyphs, &[], 352);
        assert_eq!(layout.glyphs, 16..352);
        assert!(layout.paint.is_empty());
        assert_eq!(glyphs[1].gradient_base, 85);
    }

    fn fill() -> PlacedVectorPath {
        PlacedVectorPath {
            path: VectorPath::new(
                vec![
                    PathCommand::MoveTo(Vec2::ZERO),
                    PathCommand::LineTo(Vec2::new(100.0, 0.0)),
                    PathCommand::LineTo(Vec2::new(0.0, 100.0)),
                    PathCommand::Close,
                ],
                FillRule::NonZero,
                Bounds::new(Vec2::ZERO, Vec2::ZERO),
            ),
            origin_px: [0.0; 2],
            scale_px_per_unit: 1.0,
            color: [1.0; 4],
        }
    }

    #[test]
    fn path_cache_shares_coverage_across_placement_and_paint_changes() {
        let mut cache = PathCache::default();
        let fill = fill();
        let mut moved = fill.clone();
        moved.origin_px = [10.0, 20.0];
        moved.scale_px_per_unit = 2.0;
        moved.color = [0.0; 4];
        let first = cache.place([(&fill).into(), (&moved).into()]);
        assert!(Arc::ptr_eq(&first[0].0.blob, &first[1].0.blob));
        let warm = cache.place([(&moved).into()]);
        assert!(Arc::ptr_eq(&first[0].0.blob, &warm[0].0.blob));
        assert_eq!(warm[0].0.origin_px, moved.origin_px);
        assert_eq!(warm[0].0.color, moved.color);
        assert_eq!(warm[0].0.scale_px_per_unit, moved.scale_px_per_unit);

        let first = first[0].0.blob.clone();
        let mut moved = moved.clone();
        moved.path.fill = FillRule::EvenOdd;
        let even_odd = cache.place([(&moved).into()]);
        assert_eq!(even_odd[0].0.blob.fill_rule, FillRule::EvenOdd);
        moved.path.transform.tx = 10.0;
        let translated = cache.place([(&moved).into()]);
        assert_eq!(translated[0].0.blob.bounds.x_min, 10.0);

        let stroke = PlacedStroke {
            path: fill.path.clone(),
            stroke: Stroke::new(3.0),
            origin_px: moved.origin_px,
            scale_px_per_unit: 1.0,
            color: moved.color,
        };
        let solid = cache.place([(&stroke).into()]);
        assert!(!Arc::ptr_eq(&first, &solid[0].0.blob));
        let mut dashed = stroke.clone();
        dashed.stroke.dash = Some(DashPattern::new(vec![10.0, 3.0], 1.0));
        let dash = cache.place([(&dashed).into()]);
        assert!(!Arc::ptr_eq(&solid[0].0.blob, &dash[0].0.blob));
        let mut shifted = dashed.clone();
        shifted.stroke.dash.as_mut().unwrap().offset = 2.0;
        let shifted_dash = cache.place([(&shifted).into()]);
        assert!(!Arc::ptr_eq(&dash[0].0.blob, &shifted_dash[0].0.blob));
    }

    #[test]
    fn path_cache_bounds_entries_and_bytes_and_skips_oversized_blobs() {
        let mut cache = PathCache::default();
        let mut fill = fill();
        let first = cache.place([(&fill).into()]).pop().unwrap().0.blob;
        for i in 1..=PATH_ENTRIES {
            fill.path.transform.tx = i as f32;
            assert_eq!(cache.place([(&fill).into()]).len(), 1);
            assert!(cache.bytes <= PATH_BYTES);
            assert!(cache.blobs.len() <= PATH_ENTRIES);
        }
        assert!(cache.evictions > 0);
        fill.path.transform.tx = 0.0;
        let reencoded = cache.place([(&fill).into()]);
        assert_eq!(first, reencoded[0].0.blob);
        assert!(!Arc::ptr_eq(&first, &reencoded[0].0.blob));

        let mut large = (*first).clone();
        large
            .curves
            .reserve_exact(PATH_BYTES / size_of::<crate::SlugCurve>() + 1);
        let key = PathKey {
            path: VectorPathKey::from_path(&fill.path).unwrap(),
            stroke: None,
        };
        let before = cache.bytes;
        cache.retain(key, Arc::new(large));
        assert_eq!(cache.bytes, before);
    }
}
