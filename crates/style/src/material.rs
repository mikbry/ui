//! Reserved platform-adaptive extensibility slot (issue #548).
//!
//! Not read by any resolver yet, in this crate or any backend. It exists so
//! future platform-adaptive surface work (e.g. macOS/iOS Liquid Glass
//! materials, discussed separately from this issue) doesn't need a breaking
//! redesign of [`crate::StyleSpec`] later — adding a real variant to this
//! enum, or wiring it into a backend's resolve step, is explicitly out of
//! this issue's scope.

/// A platform-rendering hint for how a surface should be painted, kept
/// deliberately minimal: today every mikui backend paints every surface the
/// same (opaque) way, so there is exactly one variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum SurfaceMaterial {
    /// Plain opaque fill — every mikui backend's behavior today.
    #[default]
    Flat,
}
