//! Share immutable instance storage without merging painter-order draws.

use std::collections::HashSet;
use std::ops::Range;

use super::geometry::UploadedBatch;
use super::{GpuGlyph, PathPaint, PlacedSlugGlyph, PreparedSlug, SlugAdapter};

/// A draw in a single list. Keep it in scene order with the caller's
/// scissor and clip mask, even across intervening non-Slug draws.
pub struct SlugRun {
    batch: usize,
    instances: Range<u32>,
}

/// Preparation for one viewport. Geometry is resolved in command order.
/// Only draw buffer and bind group creation wait until the batch is full.
pub struct SlugDrawList<'a> {
    adapter: &'a SlugAdapter,
    device: &'a wgpu::Device,
    queue: &'a wgpu::Queue,
    viewport: [f32; 2],
    dpr: f32,
    pending: Option<UploadedBatch>,
    batches: Vec<PreparedSlug>,
}

impl<'a> SlugDrawList<'a> {
    /// Start a fresh list with the same viewport and scale as [SlugAdapter::prepare].
    pub fn new(
        adapter: &'a SlugAdapter,
        device: &'a wgpu::Device,
        queue: &'a wgpu::Queue,
        viewport: [f32; 2],
        dpr: f32,
    ) -> Self {
        Self {
            adapter,
            device,
            queue,
            viewport,
            dpr,
            pending: None,
            batches: Vec::new(),
        }
    }

    /// Append drawable glyphs, skipping empty outlines.
    pub fn glyphs(&mut self, glyphs: &[PlacedSlugGlyph]) -> Option<SlugRun> {
        let batch = self.adapter.geometry.lock().unwrap().prepare(
            self.device,
            self.queue,
            self.dpr,
            true,
            glyphs.iter().map(|g| (g, None)),
        )?;
        Some(self.push(batch))
    }

    /// Append paths in painter order. Preserve the analytic stroke lane
    /// when the caller has no rounded mask.
    pub fn paths(&mut self, paints: &[PathPaint], rotation: f32, masked: bool) -> Vec<SlugRun> {
        if !masked && paints.iter().any(|p| matches!(p, PathPaint::Stroke(_))) {
            let draws = self.adapter.prepare_vector_paints(
                self.device,
                self.queue,
                self.viewport,
                self.dpr,
                paints,
                rotation,
            );
            self.flush();
            return draws
                .into_iter()
                .map(|draw| {
                    let run = SlugRun {
                        batch: self.batches.len(),
                        instances: 0..draw.instance_count,
                    };
                    self.batches.push(draw);
                    run
                })
                .collect();
        }
        self.adapter
            .pack_path_paints(self.device, self.queue, self.dpr, paints, rotation)
            .map(|batch| self.push(batch))
            .into_iter()
            .collect()
    }

    fn push(&mut self, mut batch: UploadedBatch) -> SlugRun {
        let count = batch.instance_count;
        let start = if let Some(previous) = self.pending.as_mut().filter(|p| p.can_append(&batch)) {
            let start = previous.glyphs.len() as u32;
            // Each run includes its own trailing coverage-only glyphs.
            // Rebase their indices, but never issue instances for them.
            for glyph in &mut batch.glyphs {
                if glyph.border_glyph != 0 {
                    glyph.border_glyph += start;
                }
            }
            previous.glyphs.append(&mut batch.glyphs);
            previous.uploaded_bytes += batch.uploaded_bytes;
            previous.instance_count += count;
            start
        } else {
            self.flush();
            self.pending = Some(batch);
            0
        };
        SlugRun {
            batch: self.batches.len(),
            instances: start..start + count,
        }
    }

    fn flush(&mut self) {
        if let Some(draw) =
            self.adapter
                .prepare_batch(self.device, self.viewport, self.pending.take())
        {
            self.batches.push(draw);
        }
    }

    /// Finalize the immutable buffers before recording any runs.
    pub fn finish(mut self) -> PreparedSlugList<'a> {
        self.flush();
        PreparedSlugList {
            adapter: self.adapter,
            batches: self.batches,
        }
    }
}

impl UploadedBatch {
    fn can_append(&self, next: &Self) -> bool {
        // Bound extra CPU staging even on devices with very large bindings.
        // A single larger run still uses its original preparation path.
        const MAX_SHARED_BYTES: u64 = 64 * 1024;
        // Different generations and transient geometry use different
        // bindings. Keep gradient offsets local to their original draw.
        matches!((&self.arena, &next.arena), (Some(a), Some(b)) if a.generation == b.generation)
            && self.paint.is_empty()
            && next.paint.is_empty()
            && (self.glyphs.len() + next.glyphs.len()) as u64
                <= self.binding_limit.min(MAX_SHARED_BYTES) / size_of::<GpuGlyph>() as u64
    }
}

/// Immutable buffers and bind groups shared by a list of runs.
pub struct PreparedSlugList<'a> {
    adapter: &'a SlugAdapter,
    batches: Vec<PreparedSlug>,
}

impl PreparedSlugList<'_> {
    /// Transient draw allocations, counted once per shared buffer.
    pub fn memory_bytes(&self) -> u64 {
        self.batches.iter().map(PreparedSlug::memory_bytes).sum()
    }

    /// Geometry payload written while preparing the list.
    pub fn geometry_uploaded_bytes(&self) -> u64 {
        self.batches
            .iter()
            .map(PreparedSlug::geometry_uploaded_bytes)
            .sum()
    }

    /// Total capacity of the distinct resident arenas used by the list.
    pub fn resident_geometry_bytes(&self) -> u64 {
        let mut arenas = HashSet::new();
        self.batches
            .iter()
            .filter_map(PreparedSlug::resident_geometry_arena)
            .filter(|(generation, _)| arenas.insert(*generation))
            .map(|(_, bytes)| bytes)
            .sum()
    }

    /// Record a run from this list using the adapter's clipped pipeline.
    pub fn draw_clipped(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        run: &SlugRun,
        mask: &wgpu::BindGroup,
    ) {
        self.adapter.draw_clipped_instances(
            pass,
            &self.batches[run.batch],
            mask,
            run.instances.clone(),
        );
    }
}
