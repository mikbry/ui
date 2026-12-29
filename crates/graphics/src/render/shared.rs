//! The application's part of the Graphics renderer: what every window of one
//! application draws with (ADR 0022, "Renderer split"). A window's own part is
//! `NativeFrame`: its targets, bind groups and settings.
//!
//! The application keeps an [`ApplicationRenderer`]; window constructors borrow
//! it, so closing a window drops none of this.
//!
//! Immutable GPU objects are cloned handles. Only the caches that change while
//! drawing are behind a lock, and no lock is held while the caller's code runs.

use std::collections::HashMap;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

#[cfg(feature = "slug")]
use mikui_vector::{SlugBlobCache, SlugConfig};
#[cfg(feature = "slug")]
use mikui_vector2d_wgpu::{SlugAdapter, SlugGeometry};

use super::backdrop::BackdropPipelines;
use super::device_loss::DeviceState;
use super::disabled_layer::DisabledLayerPipelines;
use super::{
    build_clip_mask_bind_group, build_clip_mask_bind_group_layout,
    build_image_pipeline_clip_masked, build_present_bind_group_layout,
    build_present_pipeline_variant, build_present_shader_and_layout,
    build_shadow_pipeline_clip_masked, build_ui_pipeline_clip_masked, create_present_sampler,
    ImageTextures,
};
use crate::types::ImageSource;

pub(super) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The application's image textures. A texture registered through one window
/// can be drawn by all of them.
#[derive(Debug, Clone)]
pub(super) struct SharedImageTextures(Arc<Mutex<ImageTextures>>);

impl SharedImageTextures {
    pub(super) fn register_host_texture(
        &self,
        device: &wgpu::Device,
        view: &wgpu::TextureView,
    ) -> u64 {
        lock(&self.0).register_host_texture(device, view)
    }

    pub(super) fn unregister_host_texture(&self, handle: u64) {
        lock(&self.0).unregister_host_texture(handle);
    }

    pub(super) fn next_frame(&self, window: &Arc<AtomicU64>) {
        lock(&self.0).next_frame(window);
    }

    pub(super) fn resolve(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        source: &ImageSource,
    ) -> Option<wgpu::BindGroup> {
        lock(&self.0).resolve(device, queue, source).cloned()
    }

    /// Bytes uploaded for decoded images since the application started.
    #[cfg(all(test, feature = "gpu-tests"))]
    pub(super) fn uploaded_bytes(&self) -> u64 {
        lock(&self.0).allocated_bytes
    }
}

/// The renderer state an application keeps for all its windows. Empty until
/// the first window opens, because the adapter is chosen for its surface.
/// Clones are handles on the same state.
#[derive(Debug, Clone, Default)]
pub struct ApplicationRenderer(pub(super) Arc<Retained>);

#[derive(Debug, Default)]
pub(super) struct Retained {
    /// Every surface must come from the instance that owns the device.
    pub(super) instance: OnceLock<wgpu::Instance>,
    /// The adapter and GPU state, which are replaced when the device is lost.
    pub(super) device: Mutex<DeviceState>,
    /// The last handle given to a host texture. It goes on across devices, so
    /// that an old handle never names a new texture.
    pub(super) handles: Arc<AtomicU64>,
}

impl ApplicationRenderer {
    /// The application's instance, made by `create` for the first window.
    #[cfg_attr(not(any(winit_shell, target_os = "macos")), allow(dead_code))]
    pub(crate) fn instance(&self, create: impl FnOnce() -> wgpu::Instance) -> &wgpu::Instance {
        self.0.instance.get_or_init(create)
    }

    pub(super) fn instance_if_made(&self) -> Option<&wgpu::Instance> {
        self.0.instance.get()
    }

    /// The shared device, once a window has opened and while it is not lost.
    /// For tests.
    #[doc(hidden)]
    pub fn device(&self) -> Option<wgpu::Device> {
        self.present().map(|present| present.gpu.device.clone())
    }
}

/// The pipelines that draw into an intermediate of one format and sample count.
#[derive(Debug)]
pub(super) struct ScenePipelines {
    pub(super) ui: wgpu::RenderPipeline,
    pub(super) image: wgpu::RenderPipeline,
    pub(super) shadow: wgpu::RenderPipeline,
    pub(super) backdrop: BackdropPipelines,
    pub(super) disabled_layer: DisabledLayerPipelines,
    #[cfg(feature = "slug")]
    pub(super) slug: Arc<SlugAdapter>,
}

#[derive(Debug)]
pub(super) struct ApplicationGpu {
    pub(super) device: wgpu::Device,
    pub(super) queue: wgpu::Queue,
    pub(super) clip_mask_bind_group_layout: wgpu::BindGroupLayout,
    pub(super) noop_clip_mask_bind_group: wgpu::BindGroup,
    pub(super) present_bind_group_layout: wgpu::BindGroupLayout,
    present_shader: wgpu::ShaderModule,
    present_pipeline_layout: wgpu::PipelineLayout,
    pub(super) present_sampler: wgpu::Sampler,
    backdrop_sampler: wgpu::Sampler,
    disabled_layer_sampler: wgpu::Sampler,
    image_bind_group_layout: wgpu::BindGroupLayout,
    pub(super) image_textures: SharedImageTextures,
    #[cfg(feature = "slug")]
    pub(super) slug_blobs: Arc<Mutex<SlugBlobCache>>,
    #[cfg(feature = "slug")]
    slug_geometry: SlugGeometry,
    /// Keyed by intermediate format and sample count.
    scene_variants: Mutex<HashMap<(wgpu::TextureFormat, u32), Arc<ScenePipelines>>>,
    /// Keyed by surface format.
    present_variants: Mutex<HashMap<wgpu::TextureFormat, wgpu::RenderPipeline>>,
}

impl ApplicationGpu {
    #[cfg(all(test, feature = "gpu-tests"))]
    pub(super) fn new(device: wgpu::Device, queue: wgpu::Queue) -> Self {
        Self::with_handles(device, queue, Arc::default())
    }

    pub(super) fn with_handles(
        device: wgpu::Device,
        queue: wgpu::Queue,
        handles: Arc<AtomicU64>,
    ) -> Self {
        let clip_mask_bind_group_layout = build_clip_mask_bind_group_layout(&device);
        let noop_clip_mask_bind_group =
            build_clip_mask_bind_group(&device, &clip_mask_bind_group_layout, &[], 1.0, 1.0);
        let present_bind_group_layout = build_present_bind_group_layout(&device);
        let (present_shader, present_pipeline_layout) =
            build_present_shader_and_layout(&device, &present_bind_group_layout);
        let image_textures = ImageTextures::with_handles(&device, handles);
        Self {
            noop_clip_mask_bind_group,
            clip_mask_bind_group_layout,
            present_bind_group_layout,
            present_shader,
            present_pipeline_layout,
            present_sampler: create_present_sampler(&device),
            backdrop_sampler: BackdropPipelines::sampler(&device),
            disabled_layer_sampler: DisabledLayerPipelines::sampler(&device),
            image_bind_group_layout: image_textures.bind_group_layout().clone(),
            image_textures: SharedImageTextures(Arc::new(Mutex::new(image_textures))),
            #[cfg(feature = "slug")]
            slug_blobs: Arc::new(Mutex::new(SlugBlobCache::new(SlugConfig::new(16, 16, 1)))),
            #[cfg(feature = "slug")]
            slug_geometry: SlugGeometry::default(),
            scene_variants: Mutex::default(),
            present_variants: Mutex::default(),
            device,
            queue,
        }
    }

    pub(super) fn scene_pipelines(
        &self,
        format: wgpu::TextureFormat,
        sample_count: u32,
    ) -> Arc<ScenePipelines> {
        lock(&self.scene_variants)
            .entry((format, sample_count))
            .or_insert_with(|| Arc::new(self.build_scene_pipelines(format, sample_count)))
            .clone()
    }

    pub(super) fn present_pipeline(&self, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
        lock(&self.present_variants)
            .entry(format)
            .or_insert_with(|| {
                build_present_pipeline_variant(
                    &self.device,
                    format,
                    &self.present_shader,
                    &self.present_pipeline_layout,
                )
            })
            .clone()
    }

    fn build_scene_pipelines(
        &self,
        format: wgpu::TextureFormat,
        sample_count: u32,
    ) -> ScenePipelines {
        let device = &self.device;
        let clip_layout = &self.clip_mask_bind_group_layout;
        // #511: the windowed path always draws the clip-masked entry points,
        // whether or not a scene nests a rounded clip; the empty mask makes
        // the test a no-op. The standalone builders stay for the shader tests.
        ScenePipelines {
            ui: build_ui_pipeline_clip_masked(
                device,
                format,
                sample_count,
                "fs_ui_triangles_clip_masked",
                clip_layout,
            ),
            image: build_image_pipeline_clip_masked(
                device,
                format,
                sample_count,
                &self.image_bind_group_layout,
                "fs_image_clip_masked",
                clip_layout,
            ),
            shadow: build_shadow_pipeline_clip_masked(
                device,
                format,
                sample_count,
                "fs_shadow_clip_masked",
                clip_layout,
            ),
            backdrop: BackdropPipelines::new(
                device,
                format,
                sample_count,
                clip_layout,
                self.backdrop_sampler.clone(),
            ),
            disabled_layer: DisabledLayerPipelines::new(
                device,
                format,
                sample_count,
                self.disabled_layer_sampler.clone(),
            ),
            #[cfg(feature = "slug")]
            slug: Arc::new(
                SlugAdapter::with_fragment_entry_point_clip_masked(
                    device,
                    format,
                    // The intermediate blends in linear light on every path, so
                    // text takes the coverage curve
                    // (`mikui_color::text_coverage_for_linear_blend`).
                    "fs_slug_text",
                    "fs_slug_text_clip_masked",
                    sample_count,
                    clip_layout,
                )
                .with_geometry(&self.slug_geometry),
            ),
        }
    }
}
