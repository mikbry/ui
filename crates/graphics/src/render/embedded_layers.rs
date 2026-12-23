//! Explicit, bounded native linear-target group composition (#464).

use super::{EmbeddedColorSpace, EmbeddedRenderer};
use crate::{Primitive, Scene};
use mikui_text::TextSystem;

/// A checked embedded call was refused before preparing or recording draws.
/// Device identity and destroyed resources remain wgpu validation errors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmbeddedLayerError {
    /// Linear group composition needs a readable texture, not an arbitrary view.
    ReadableTargetRequired,
    /// The texture entry point requires `EmbeddedColorSpace::Linear`.
    UnsupportedColorSpace,
    /// Only RGBA8 linear UNORM and sRGB stores are supported.
    UnsupportedFormat,
    DestinationFormatMismatch,
    /// Resolve host MSAA first; use a single-sample D2 texture with one mip/layer.
    UnsupportedShape,
    /// The live destination requires both RENDER_ATTACHMENT and COPY_SRC.
    MissingUsage,
    InvalidViewport,
    /// Scopes must be flat, balanced and backdrop-free, as in the native renderer.
    InvalidLayerScopes,
    /// Marker geometry must be finite/nonnegative; opacity must be in [0, 1].
    InvalidLayerParameters,
    /// The texture path does not implement blur; choose a solid fallback.
    UnsupportedBackdrop,
}

impl std::fmt::Display for EmbeddedLayerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "embedded layer input refused: {self:?}")
    }
}

impl std::error::Error for EmbeddedLayerError {}

fn validate_scene(scene: &Scene) -> Result<bool, EmbeddedLayerError> {
    use EmbeddedLayerError as E;
    if ![scene.viewport.width, scene.viewport.height]
        .into_iter()
        .all(|v| v.is_finite() && v >= 1.0)
    {
        return Err(E::InvalidViewport);
    }
    super::validate_layer_primitives(&scene.primitives).map_err(|_| E::InvalidLayerScopes)?;
    let mut has_layers = false;
    for primitive in &scene.primitives {
        if let Primitive::PushLayer(marker) = primitive {
            has_layers = true;
            let r = marker.rect;
            if ![
                r.origin.x,
                r.origin.y,
                r.size.width,
                r.size.height,
                marker.opacity,
            ]
            .into_iter()
            .all(f32::is_finite)
                || r.size.width < 0.0
                || r.size.height < 0.0
                || !(0.0..=1.0).contains(&marker.opacity)
            {
                return Err(E::InvalidLayerParameters);
            }
        }
    }
    Ok(has_layers)
}

impl EmbeddedRenderer {
    /// Checked direct-view drawing. Linear layer scopes return
    /// [`EmbeddedLayerError::ReadableTargetRequired`] before any encoder or
    /// renderer state changes. On native, opt into `render_into_with_layers`
    /// with a copyable host texture, or walk without disabled-layer capability
    /// to select the existing component color-bake fallback. Encoded targets
    /// retain their existing compositor. Invalid/nested scopes are refused.
    ///
    /// View format, size, sample count and device remain host responsibilities,
    /// exactly as for [`Self::render_into`]. Legacy entry points keep their
    /// behavior; use this call when scopes must never be silently ignored.
    #[allow(clippy::too_many_arguments)]
    pub fn try_render_into(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        target_size: (u32, u32),
        scene: &Scene,
        text_system: &dyn TextSystem,
    ) -> Result<(), EmbeddedLayerError> {
        if validate_scene(scene)? && self.color_space == EmbeddedColorSpace::Linear {
            return Err(EmbeddedLayerError::ReadableTargetRequired);
        }
        self.render_into(
            device,
            queue,
            encoder,
            view,
            target_size,
            scene,
            text_system,
        );
        Ok(())
    }

    /// Native opt-in group opacity over the live host texture. Supports the
    /// native renderer's flat, balanced, backdrop-free scopes, including walked
    /// disabled chrome. Draws use linear light; final group interpolation uses
    /// the existing native compositor's premultiplied CSS sRGB policy.
    ///
    /// `target` must be a live single-sample D2 RGBA8 UNORM or sRGB texture
    /// with one mip/layer, the renderer's format, and RENDER_ATTACHMENT|COPY_SRC.
    /// Plain UNORM bytes must represent linear light. The renderer must declare
    /// Linear. The host resolves MSAA before calling and owns device identity,
    /// synchronization and lifetime. Whole-texture views are created here.
    ///
    /// The target is loaded, never cleared. Before each group composite, only
    /// its scissor is copied from the live target, including preceding UI.
    /// One full-size layer and one snapshot are retained lazily and reused.
    /// No submission, resolve, presentation or format negotiation occurs here.
    /// Unsupported inputs (including nesting and blur) return a typed error
    /// before recording or changing counters/resources. This bounded native
    /// seam does not change legacy view drawing or production target formats.
    #[cfg(not(target_arch = "wasm32"))]
    #[allow(clippy::too_many_arguments)]
    pub fn render_into_with_layers(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::Texture,
        scene: &Scene,
        text_system: &dyn TextSystem,
    ) -> Result<(), EmbeddedLayerError> {
        use EmbeddedLayerError as E;
        validate_scene(scene)?;
        if self.color_space != EmbeddedColorSpace::Linear {
            return Err(E::UnsupportedColorSpace);
        }
        if !matches!(
            target.format(),
            wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb
        ) {
            return Err(E::UnsupportedFormat);
        }
        if target.format() != self.target_format {
            return Err(E::DestinationFormatMismatch);
        }
        if target.dimension() != wgpu::TextureDimension::D2
            || target.sample_count() != 1
            || target.mip_level_count() != 1
            || target.depth_or_array_layers() != 1
        {
            return Err(E::UnsupportedShape);
        }
        if !target
            .usage()
            .contains(wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC)
        {
            return Err(E::MissingUsage);
        }
        if scene.primitives.iter().any(|p| {
            matches!(
                p,
                Primitive::Backdrop(_) | Primitive::BackdropWithShadow { .. }
            )
        }) {
            return Err(E::UnsupportedBackdrop);
        }
        let view = target.create_view(&Default::default());
        self.render_into_internal(
            device,
            queue,
            encoder,
            &view,
            (target.width(), target.height()),
            scene,
            text_system,
            None,
            None,
            Some(target),
            false,
        );
        Ok(())
    }

    /// Release the native linear layer and snapshot scratch. In-flight command
    /// buffers retain the resources they reference through wgpu.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn release_layer_resources(&mut self) {
        self.linear_layer = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Color, Point, Quad, Rect, Size};

    #[test]
    fn checked_scope_policy_rejects_malformed_and_nonfinite_inputs() {
        let bounds = Rect::new(Point::new(0.0, 0.0), Size::new(10.0, 10.0));
        let mut scene = Scene::new(Size::new(20.0, 20.0));
        assert_eq!(validate_scene(&scene), Ok(false));
        scene.push_layer_with_opacity(bounds, 0.5);
        assert_eq!(
            validate_scene(&scene),
            Err(EmbeddedLayerError::InvalidLayerScopes)
        );
        scene.pop_layer();
        assert_eq!(validate_scene(&scene), Ok(true));
        for opacity in [f32::NAN, f32::INFINITY, -0.1, 1.1] {
            let mut bad = Scene::new(scene.viewport);
            bad.push_layer_with_opacity(bounds, opacity);
            bad.pop_layer();
            assert_eq!(
                validate_scene(&bad),
                Err(EmbeddedLayerError::InvalidLayerParameters)
            );
        }
        let mut bad = scene.clone();
        bad.primitives.insert(1, scene.primitives[0].clone());
        assert_eq!(
            validate_scene(&bad),
            Err(EmbeddedLayerError::InvalidLayerScopes)
        );
        scene.viewport.height = f32::NAN;
        assert_eq!(
            validate_scene(&scene),
            Err(EmbeddedLayerError::InvalidViewport)
        );
        // Unscoped geometry is unaffected by layer validation.
        let mut plain = Scene::new(Size::new(20.0, 20.0));
        plain.quad(Quad {
            rect: bounds,
            fill: Color::rgb(0.5, 0.5, 0.5),
            corner_radii: crate::CornerRadii::all(0.0),
            stroke: None,
        });
        assert_eq!(validate_scene(&plain), Ok(false));
    }
}
