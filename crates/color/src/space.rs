//! The colour space a surface stores, and the space alpha blending is done in.

/// The space an alpha blend is carried out in.
///
/// Two paint pipelines disagree on this, and baking or predicting a blend
/// with the wrong one gives a visibly different result: a 50%-opaque white
/// layer over black is `128/255` when blended on the encoded channels
/// ([`SrgbDirect`](Self::SrgbDirect)) but `~188/255` when blended in linear
/// light and then encoded ([`Linear`](Self::Linear)).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlendSpace {
    /// Physically-correct linear-light blending: the channels are decoded to
    /// linear light, blended with the raw alpha, and re-encoded for display.
    Linear,
    /// Direct blending on the sRGB-encoded channels, never linearized: the
    /// CSS / browser alpha-compositing convention.
    SrgbDirect,
}

/// How a target surface stores colour, which decides whether a renderer must
/// encode sRGB itself before writing to it.
///
/// The surface's pixel format alone cannot say: a plain 8-bit UNORM store
/// holds sRGB-encoded bytes with no hardware transform, while a linear float
/// store holds linear values and must not be encoded. The host declares which
/// it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceColorSpace {
    /// The surface encodes sRGB itself on write, or is a linear store (for
    /// example a half-float HDR intermediate) that expects already-linear
    /// values and no encoding at all.
    Linear,
    /// The surface is a plain UNORM store holding sRGB-encoded values
    /// directly, with no hardware transform on write: the renderer must
    /// encode before writing.
    EncodedUnorm,
}

impl From<SurfaceColorSpace> for BlendSpace {
    /// A surface that needs the renderer to encode sRGB itself
    /// ([`EncodedUnorm`](SurfaceColorSpace::EncodedUnorm)) is blended
    /// directly on the encoded channels, so a prediction of what it shows
    /// must use [`BlendSpace::SrgbDirect`]. A [`Linear`](SurfaceColorSpace::Linear)
    /// surface blends in linear light: [`BlendSpace::Linear`].
    fn from(space: SurfaceColorSpace) -> Self {
        match space {
            SurfaceColorSpace::Linear => BlendSpace::Linear,
            SurfaceColorSpace::EncodedUnorm => BlendSpace::SrgbDirect,
        }
    }
}
