use mikui_runtime::{AppTree, ClassParseError, ImageProps, NodeId, StyleClass};

// Re-exported so a caller building an `Image` (e.g. `Image::new().fit(...)`)
// does not need a direct `mikui-runtime` dependency just to name these
// types — the same "mikui-core re-exports the runtime-level type its
// builder's public API needs" shape `headless::button`/`headless::text`
// already establish for `ButtonVariant`/`TextVariant`.
pub use mikui_runtime::{ImageFit, ImageSource, TextureHandle};

use crate::image::{decode_rgba8, sniff_format, ImageDecodeError};

use super::{Component, LowerToTree, LoweringRegistry};

/// Cross-platform `Image` component — sources from either a GPU texture
/// already in VRAM (a host-supplied [`TextureHandle`]) or encoded PNG/WebP
/// bytes, decoded once at construction time via [`crate::image`]. See
/// ADR 0015 for the promotion process this follows (leaf, not container;
/// corner radius comes from each backend's own theme, same as
/// [`super::Card`]'s chrome, rather than a field here).
pub struct Image {
    class: String,
    source: Option<ImageSource>,
    alt: Option<String>,
    fit: ImageFit,
    width: u32,
    height: u32,
    origin: crate::origin::Origin,
}

impl Image {
    /// Build from already-encoded PNG or WebP bytes (#196): sniffs the
    /// format and decodes it once, up front, to validate the bytes and
    /// recover `width`/`height` — construction fails on bad bytes rather
    /// than surfacing a decode error later at lowering or render time. The
    /// node's source keeps the *original encoded bytes*, not the decoded
    /// pixels, so a backend with its own decoder (a browser's native
    /// `<img>`) never pays for a redundant decode. Native windows and the
    /// browser canvas draw nothing for an image larger than the GPU's largest
    /// texture.
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn from_encoded(bytes: impl Into<Vec<u8>>) -> Result<Self, ImageDecodeError> {
        let bytes = bytes.into();
        let format = sniff_format(&bytes)?;
        let decoded = decode_rgba8(&bytes, format)?;
        Ok(Self {
            origin: crate::origin::Origin::caller(),
            class: String::new(),
            alt: None,
            source: Some(ImageSource::Encoded { format, bytes }),
            fit: ImageFit::Contain,
            width: decoded.width,
            height: decoded.height,
        })
    }

    /// Decode to monochrome with a brightness multiplier (1.0 preserves
    /// luminance). Keep the alpha channel and encode once for all backends.
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn from_monochrome(bytes: &[u8], brightness: f32) -> Result<Self, ImageDecodeError> {
        let mut pixels = decode_rgba8(bytes, sniff_format(bytes)?)?;
        // Slice::as_chunks requires Rust 1.88. The workspace supports 1.87.
        #[allow(unknown_lints, clippy::chunks_exact_to_as_chunks)]
        for rgba in pixels.rgba.chunks_exact_mut(4) {
            let gray = 0.2126 * f32::from(rgba[0])
                + 0.7152 * f32::from(rgba[1])
                + 0.0722 * f32::from(rgba[2]);
            rgba[..3].fill((gray * brightness).round() as u8);
        }
        let mut encoded = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut encoded, pixels.width, pixels.height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.write_header()?.write_image_data(&pixels.rgba)?;
        }
        Ok(Self {
            origin: crate::origin::Origin::caller(),
            class: String::new(),
            source: Some(ImageSource::Encoded {
                format: mikui_runtime::ImageFormat::Png,
                bytes: encoded,
            }),
            alt: None,
            fit: ImageFit::Contain,
            width: pixels.width,
            height: pixels.height,
        })
    }

    /// Build from a GPU texture a host already registered with its own
    /// renderer (e.g. `mikui_graphics::Renderer::register_texture`). `width`/
    /// `height` are the host's own — this crate never touches a real GPU
    /// resource to ask a texture its size.
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn from_texture(handle: TextureHandle, width: u32, height: u32) -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            class: String::new(),
            alt: None,
            source: Some(ImageSource::Texture(handle)),
            fit: ImageFit::Contain,
            width,
            height,
        }
    }

    /// Provide descriptive text to backends with image semantics.
    pub fn alt(mut self, alt: impl Into<String>) -> Self {
        self.alt = Some(alt.into());
        self
    }

    /// The authored alternative text, if the caller supplied one.
    pub fn alternative_text(&self) -> Option<&str> {
        self.alt.as_deref()
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    /// Default is [`ImageFit::Contain`] — never crops, matching this crate's
    /// general bias toward the non-destructive default where CSS itself
    /// defaults to `fill` (distorting the aspect ratio, which this
    /// component does not offer at all).
    pub fn fit(mut self, fit: ImageFit) -> Self {
        self.fit = fit;
        self
    }

    pub fn class_name(&self) -> &str {
        &self.class
    }

    pub fn image_fit(&self) -> ImageFit {
        self.fit
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }
}

impl Component for Image {}

impl LowerToTree for Image {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let class = std::mem::take(&mut self.class);
        let source = self
            .source
            .take()
            .expect("Image: lower_to_tree called more than once");
        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        let props = ImageProps {
            source,
            fit: self.fit,
            width: self.width,
            height: self.height,
            alt: self.alt.take(),
        };
        Ok(tree.push_image_props_unchecked(parent, props, style))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Mikui;
    use mikui_runtime::NodeKind;

    fn tiny_png_bytes() -> Vec<u8> {
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, 2, 1);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&[1, 2, 3, 4, 5, 6, 7, 8]).unwrap();
        }
        bytes
    }

    #[test]
    fn monochrome_preserves_alpha_and_scales_brightness() {
        let image = Image::from_monochrome(&tiny_png_bytes(), 0.5).unwrap();
        let Some(ImageSource::Encoded { bytes, format }) = image.source else {
            panic!("expected encoded image")
        };
        assert_eq!(
            decode_rgba8(&bytes, format).unwrap().rgba,
            [1, 1, 1, 4, 3, 3, 3, 8]
        );
    }

    #[test]
    fn image_from_encoded_recovers_dimensions_from_the_png_header() {
        let image = Image::from_encoded(tiny_png_bytes()).unwrap();
        assert_eq!(image.width(), 2);
        assert_eq!(image.height(), 1);
        assert_eq!(
            image.image_fit(),
            ImageFit::Contain,
            "default fit is Contain"
        );
    }

    #[test]
    fn image_from_encoded_rejects_bytes_that_do_not_decode() {
        assert!(Image::from_encoded(b"not an image".to_vec()).is_err());
    }

    #[test]
    fn image_lowers_to_an_image_node_carrying_its_source_and_fit() {
        let app = Mikui::new().child(
            Image::from_encoded(tiny_png_bytes())
                .unwrap()
                .class("rounded-lg")
                .fit(ImageFit::Cover),
        );
        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Image(img) = &node.kind else {
            panic!("expected Image")
        };
        assert_eq!(img.fit, ImageFit::Cover);
        assert_eq!(img.width, 2);
        assert_eq!(img.height, 1);
        assert!(matches!(
            img.source,
            mikui_runtime::ImageSource::Encoded { .. }
        ));
        assert_eq!(node.class.raw(), "rounded-lg");
    }

    #[test]
    fn image_from_texture_carries_the_host_supplied_handle_and_size() {
        let app = Mikui::new().child(Image::from_texture(TextureHandle(42), 64, 32));
        let root = app.tree().get(app.tree().root()).unwrap();
        let node = app.tree().get(root.children[0]).unwrap();
        let NodeKind::Image(img) = &node.kind else {
            panic!("expected Image")
        };
        assert_eq!(img.width, 64);
        assert_eq!(img.height, 32);
        assert!(matches!(
            img.source,
            mikui_runtime::ImageSource::Texture(TextureHandle(42))
        ));
    }
}
