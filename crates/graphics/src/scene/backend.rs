//! The contract between a scene and what draws it.

use mikui_text::TextSystem;

use super::Scene;

/// Something that draws a [`Scene`]: a GPU renderer, a CPU rasterizer, later a
/// file writer. A backend crate depends on this crate and implements the
/// trait; this crate never names a backend.
///
/// A backend draws into a frame that its caller owns and lends for one call.
/// It does not create windows, run an event loop, read input, submit or
/// present: the owner of the frame does. For a GPU that is the embedding
/// contract: the host's device, encoder and target are borrowed, and the
/// host submits once per frame.
pub trait Backend {
    /// What one call borrows from the owner of the frame. For a GPU backend
    /// the device, the command encoder and the target view; for a CPU
    /// backend a buffer of pixels.
    type Frame<'frame>;

    /// Why a frame could not be drawn. A backend that cannot fail uses
    /// [`std::convert::Infallible`].
    type Error;

    /// Draw the primitives of `scene` into `frame`, in their order. `text`
    /// is the text system the scene was measured with.
    fn draw(
        &mut self,
        scene: &Scene,
        text: &dyn TextSystem,
        frame: Self::Frame<'_>,
    ) -> Result<(), Self::Error>;
}
