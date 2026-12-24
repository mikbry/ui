//! Bounded host snapshot contract for #250. No host texture is retained.

use super::{EmbeddedColorSpace, EmbeddedRenderer};
use crate::Scene;
use mikui_text::TextSystem;

/// Per-call blur policy for an explicit host snapshot.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum EmbeddedBackdropPolicy {
    /// Established full-frame horizontal pass, including for all existing calls.
    #[default]
    FullFrame,
    /// Opt into the measured Apple M4 Max / Metal 4K regional tier.
    ///
    /// Requires exactly 3840×2160 linear RGBA8 source/output and uniform DPR
    /// 1 or 4. Only ordinary screen-space panes at physical radius 64 or 128
    /// with a sampling footprint strictly below half the frame select it.
    /// Other adapters, formats, extents, scales and panes use `FullFrame`.
    /// No allocation reduction or host frame-budget guarantee is implied.
    MetalM4Max4kRegions,
    /// Opt into approximate half-resolution blur with full-resolution pane coverage.
    ///
    /// Requires even physical extents from 1920×1080 through 3840×2160
    /// (inclusive on each axis), matching RGBA8 or BGRA8 source/output
    /// (linear UNORM or sRGB), and uniform DPR in 1..=4. Only visible,
    /// untransformed screen-space panes at physical radii 64..=128 qualify.
    /// The first eligible radius gets one shared filter chain per call.
    /// Panes at other radii and unsupported
    /// inputs use `FullFrame` after the usual snapshot validation.
    ///
    /// Bilinear reduction and reconstruction soften fine detail and can
    /// visibly differ from the full-resolution kernel on periodic content.
    HalfResolutionLargeRadius,
}

fn measured_adapter(backend: wgpu::Backend, name: &str) -> bool {
    backend == wgpu::Backend::Metal && name == "Apple M4 Max"
}

fn exact_4k_target(
    size: (u32, u32),
    viewport: crate::Size,
    source: wgpu::TextureFormat,
    destination: wgpu::TextureFormat,
) -> bool {
    let sx = size.0 as f32 / viewport.width;
    let sy = size.1 as f32 / viewport.height;
    size == (3840, 2160)
        && source == wgpu::TextureFormat::Rgba8Unorm
        && destination == wgpu::TextureFormat::Rgba8Unorm
        && sx == sy
        && [1.0, 4.0].contains(&sx)
}

fn half_resolution_target(
    (width, height): (u32, u32),
    viewport: crate::Size,
    source: wgpu::TextureFormat,
    destination: wgpu::TextureFormat,
) -> bool {
    let sx = width as f32 / viewport.width;
    let sy = height as f32 / viewport.height;
    (1920..=3840).contains(&width)
        && (1080..=2160).contains(&height)
        && width % 2 == 0
        && height % 2 == 0
        && source == destination
        && supported(source)
        && sx == sy
        && (1.0..=4.0).contains(&sx)
}

/// A full-frame host snapshot and a separate output texture.
///
/// Both must belong to the renderer's device, be live single-sample 2D
/// textures with one mip and one layer, and have identical physical extents.
/// The source needs `TEXTURE_BINDING`; the destination needs only
/// `RENDER_ATTACHMENT`. The renderer creates whole-texture views itself so
/// subresource, view-format and size declarations cannot disagree.
///
/// Supported source/output formats are RGBA8/BGRA8 UNORM and sRGB. Sampling
/// an sRGB source decodes it; a plain UNORM source MUST contain linear values.
/// The destination uses the renderer's format and `EmbeddedColorSpace::Linear`.
/// Alpha follows the existing backdrop shader's premultiplied composition.
/// Encoded bytes in a plain UNORM source, HDR, MSAA, scaling/cropping and
/// tone mapping are outside this contract.
#[derive(Debug, Clone, Copy)]
pub struct EmbeddedBackdropTarget<'a> {
    pub source: &'a wgpu::Texture,
    pub destination: &'a wgpu::Texture,
}

/// Rejected before recording commands or changing frame counters/resources.
/// Device ownership and destroyed-resource errors remain wgpu validation errors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmbeddedBackdropError {
    AliasedTextures,
    UnsupportedColorSpace,
    UnsupportedFormat,
    DestinationFormatMismatch,
    UnsupportedShape,
    ExtentMismatch,
    MissingSourceUsage,
    MissingDestinationUsage,
    InvalidViewport,
}

impl std::fmt::Display for EmbeddedBackdropError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::AliasedTextures => "backdrop source and destination must be separate textures",
            Self::UnsupportedColorSpace => "backdrop output requires EmbeddedColorSpace::Linear",
            Self::UnsupportedFormat => "backdrop textures require RGBA8/BGRA8 UNORM or sRGB",
            Self::DestinationFormatMismatch => "backdrop destination must match renderer format",
            Self::UnsupportedShape => {
                "backdrop textures require single-sample 2D, one mip and layer"
            }
            Self::ExtentMismatch => "backdrop source and destination extents must match",
            Self::MissingSourceUsage => "backdrop source requires TEXTURE_BINDING",
            Self::MissingDestinationUsage => "backdrop destination requires RENDER_ATTACHMENT",
            Self::InvalidViewport => "backdrop viewport axes must be finite and at least one",
        })
    }
}

impl std::error::Error for EmbeddedBackdropError {}

fn supported(format: wgpu::TextureFormat) -> bool {
    matches!(
        format,
        wgpu::TextureFormat::Rgba8Unorm
            | wgpu::TextureFormat::Rgba8UnormSrgb
            | wgpu::TextureFormat::Bgra8Unorm
            | wgpu::TextureFormat::Bgra8UnormSrgb
    )
}

impl EmbeddedBackdropTarget<'_> {
    fn validate(
        self,
        renderer: &EmbeddedRenderer,
        scene: &Scene,
    ) -> Result<(), EmbeddedBackdropError> {
        use EmbeddedBackdropError as E;
        if self.source == self.destination {
            return Err(E::AliasedTextures);
        }
        if renderer.color_space != EmbeddedColorSpace::Linear {
            return Err(E::UnsupportedColorSpace);
        }
        if !supported(self.source.format()) || !supported(self.destination.format()) {
            return Err(E::UnsupportedFormat);
        }
        if self.destination.format() != renderer.target_format {
            return Err(E::DestinationFormatMismatch);
        }
        for texture in [self.source, self.destination] {
            if texture.dimension() != wgpu::TextureDimension::D2
                || texture.sample_count() != 1
                || texture.mip_level_count() != 1
                || texture.depth_or_array_layers() != 1
            {
                return Err(E::UnsupportedShape);
            }
        }
        if self.source.size() != self.destination.size() {
            return Err(E::ExtentMismatch);
        }
        if !self
            .source
            .usage()
            .contains(wgpu::TextureUsages::TEXTURE_BINDING)
        {
            return Err(E::MissingSourceUsage);
        }
        if !self
            .destination
            .usage()
            .contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
        {
            return Err(E::MissingDestinationUsage);
        }
        if ![scene.viewport.width, scene.viewport.height]
            .into_iter()
            .all(|axis| axis.is_finite() && axis >= 1.0)
        {
            return Err(E::InvalidViewport);
        }
        Ok(())
    }
}

impl EmbeddedRenderer {
    #[cfg(all(test, feature = "gpu-tests"))]
    pub(in crate::render) fn study_region_draws(&self) -> u32 {
        self.backdrop
            .as_ref()
            .map_or(0, |blur| blur.study_region_draws.get())
    }

    #[cfg(all(test, feature = "gpu-tests"))]
    pub(in crate::render) fn study_blur_transient_bytes(&self) -> u64 {
        self.backdrop
            .as_ref()
            .map_or(0, |blur| blur.study_transient_bytes.get())
    }

    /// Record UI and blurred glass against an explicit host snapshot.
    ///
    /// The host finishes writing/resolving `target.source` before this call,
    /// possibly earlier in this same encoder. Every backdrop in this call
    /// samples that same snapshot, including overlapping panels. Earlier UI
    /// on the destination is NOT part of the sample; later UI remains sharp.
    /// To include intervening UI, split the scene into calls and explicitly
    /// refresh a separate source between them. The destination is loaded,
    /// never cleared, sampled or copied. Screen-space UVs map the entire
    /// source one-to-one to the entire destination, with scene viewport/DPR
    /// and coverage conventions matching the existing renderer.
    ///
    /// No submission, acquisition, resolve or presentation occurs here.
    /// The host owns freshness, color interpretation, synchronization and
    /// resource lifetime through GPU execution. See [`EmbeddedBackdropTarget`]
    /// for the enforced texture restrictions. Unsupported inputs return an
    /// error; choose `GlassMode::Solid` explicitly if blur is unavailable.
    /// Older rendering entry points retain their existing skip behavior.
    ///
    /// Scratch is allocated lazily for a scene containing backdrops, reused
    /// across panels/frames, and resized on the next such call. Its logical
    /// size is four bytes per physical pixel. No host source is cached.
    #[allow(clippy::too_many_arguments)]
    pub fn render_into_with_backdrop(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: EmbeddedBackdropTarget<'_>,
        scene: &Scene,
        text_system: &dyn TextSystem,
    ) -> Result<(), EmbeddedBackdropError> {
        self.render_into_with_backdrop_policy(
            device,
            queue,
            encoder,
            target,
            scene,
            text_system,
            EmbeddedBackdropPolicy::FullFrame,
        )
    }

    /// Record a host snapshot call with an explicit, per-call blur policy.
    ///
    /// The validation, immutable snapshot, scene ordering, color, resource and
    /// host submission contract is identical to [`Self::render_into_with_backdrop`].
    /// Adapter identity is read from `device`, never supplied as caller metadata.
    /// Unsupported tier inputs retain the established full-frame draw. The
    /// policy does not carry over to subsequent snapshot, legacy or layer calls.
    #[allow(clippy::too_many_arguments)]
    pub fn render_into_with_backdrop_policy(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: EmbeddedBackdropTarget<'_>,
        scene: &Scene,
        text_system: &dyn TextSystem,
        policy: EmbeddedBackdropPolicy,
    ) -> Result<(), EmbeddedBackdropError> {
        target.validate(self, scene)?;
        let size = (target.destination.width(), target.destination.height());
        let half_resolution = policy == EmbeddedBackdropPolicy::HalfResolutionLargeRadius
            && half_resolution_target(
                size,
                scene.viewport,
                target.source.format(),
                target.destination.format(),
            );
        if scene.primitives.iter().any(|primitive| {
            matches!(
                primitive,
                crate::Primitive::Backdrop(_) | crate::Primitive::BackdropWithShadow { .. }
            )
        }) {
            let blur = self.backdrop.get_or_insert_with(|| {
                super::super::backdrop::BackdropBlur::new_lazy(
                    device,
                    self.target_format,
                    size.0,
                    size.1,
                    1,
                    &self.clip_mask_bind_group_layout,
                )
            });
            blur.resize_lazy(size.0, size.1);
            if !half_resolution {
                blur.full_scratch(device);
            }
        }
        if let Some(blur) = &mut self.backdrop {
            let adapter_fits = if policy == EmbeddedBackdropPolicy::MetalM4Max4kRegions {
                let info = device.adapter_info();
                measured_adapter(info.backend, &info.name)
            } else {
                false
            };
            #[cfg(all(test, feature = "gpu-tests"))]
            let adapter_fits = adapter_fits || self.study_host_4k_replay;
            blur.host_half_resolution = half_resolution;
            blur.host_region_4k = policy == EmbeddedBackdropPolicy::MetalM4Max4kRegions
                && adapter_fits
                && exact_4k_target(
                    size,
                    scene.viewport,
                    target.source.format(),
                    target.destination.format(),
                );
        }
        #[cfg(all(test, feature = "gpu-tests"))]
        if let Some(blur) = &mut self.backdrop {
            let sx = size.0 as f32 / scene.viewport.width;
            let sy = size.1 as f32 / scene.viewport.height;
            blur.study_host_region = self.study_host_regions
                && target.source.format() == target.destination.format()
                && (1920..=3841).contains(&size.0)
                && (1080..=2161).contains(&size.1)
                && sx == sy
                && [1.0, 4.0].contains(&sx);
            blur.study_region_draws.set(0);
            blur.study_transient_bytes.set(0);
            blur.study_host_timing = self.study_host_timing.clone();
        }
        let source = target.source.create_view(&Default::default());
        let destination = target.destination.create_view(&Default::default());
        self.render_into_internal(
            device,
            queue,
            encoder,
            &destination,
            size,
            scene,
            text_system,
            None,
            Some(&source),
            None,
            // The source is a caller's snapshot without the UI: a scrim must not
            // sample it.
            false,
        );
        if let Some(blur) = &mut self.backdrop {
            blur.host_region_4k = false;
            blur.host_half_resolution = false;
        }
        Ok(())
    }

    /// Retained blur scratch's logical bytes, separate from triangle, Slug
    /// and #722 shadow counters. Excludes host textures, transient blur
    /// uniforms/vertices, clip buffers, pipelines and driver overhead.
    /// Old frame counters remain per-call allocations; this is retained
    /// storage, including on an empty or legacy call after blur was used.
    /// The half-resolution tier uses two quarter-area textures. Both
    /// scratch types are retained if used at the same extent.
    pub fn backdrop_scratch_bytes(&self) -> u64 {
        self.backdrop
            .as_ref()
            .map_or(0, |blur| blur.scratch_bytes())
    }

    /// Release retained blur scratch/pipelines when the host disables blur.
    /// Resources referenced by in-flight commands live until wgpu releases them.
    pub fn release_backdrop_resources(&mut self) {
        self.backdrop = None;
    }
}

#[cfg(test)]
mod policy_tests {
    use super::*;

    #[test]
    fn half_resolution_checks_extent_format_and_scale() {
        let rgba = wgpu::TextureFormat::Rgba8Unorm;
        for size in [(1920, 1080), (2560, 1440), (3840, 2160)] {
            for dpr in [1.0, 1.5, 2.0, 4.0] {
                assert!(half_resolution_target(
                    size,
                    crate::Size::new(size.0 as f32 / dpr, size.1 as f32 / dpr),
                    rgba,
                    rgba,
                ));
            }
        }
        for size in [
            (1918, 1080),
            (1920, 1078),
            (1921, 1080),
            (1920, 1081),
            (3842, 2160),
            (3840, 2162),
        ] {
            assert!(!half_resolution_target(
                size,
                crate::Size::new(size.0 as f32, size.1 as f32),
                rgba,
                rgba,
            ));
        }
        let size = (1920, 1080);
        let viewport = crate::Size::new(1920.0, 1080.0);
        for format in [
            wgpu::TextureFormat::Rgba8UnormSrgb,
            wgpu::TextureFormat::Bgra8Unorm,
            wgpu::TextureFormat::Bgra8UnormSrgb,
        ] {
            assert!(half_resolution_target(size, viewport, format, format));
            assert!(!half_resolution_target(size, viewport, format, rgba));
            assert!(!half_resolution_target(size, viewport, rgba, format));
        }
        let hdr = wgpu::TextureFormat::Rgba16Float;
        assert!(!half_resolution_target(size, viewport, hdr, hdr));
        for viewport in [
            crate::Size::new(1920.0, 540.0),
            crate::Size::new(3840.0, 2160.0),
            crate::Size::new(384.0, 216.0),
        ] {
            assert!(!half_resolution_target(size, viewport, rgba, rgba));
        }
    }

    #[test]
    fn adapter_policy_does_not_generalize() {
        assert_eq!(
            EmbeddedBackdropPolicy::default(),
            EmbeddedBackdropPolicy::FullFrame
        );
        assert!(measured_adapter(wgpu::Backend::Metal, "Apple M4 Max"));
        for backend in [
            wgpu::Backend::Vulkan,
            wgpu::Backend::Dx12,
            wgpu::Backend::BrowserWebGpu,
        ] {
            assert!(!measured_adapter(backend, "Apple M4 Max"));
        }
        for name in [
            "Apple M4",
            "Apple M4 Pro",
            "Apple M3 Max",
            "Apple M5 Max",
            "Apple M4 Max ",
            "",
        ] {
            assert!(!measured_adapter(wgpu::Backend::Metal, name));
        }
    }
}
