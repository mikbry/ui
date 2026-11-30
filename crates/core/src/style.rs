//! Style-class re-exports.
//!
//! The canonical `StyleClass` + parser live in `mikui-runtime` (ADR 0005) so
//! every binding sees the same parse without depending on `mikui-core`. This
//! module preserves the historical `mikui_core::style::StyleClass` path for
//! downstream callers while the canonical type itself moved one crate
//! deeper.

pub use mikui_runtime::{ClassParseError, ColorRole, ResolvedStyle, StyleClass};

/// Builder helper retained for source compatibility with v0.4.x callers
/// that wrote `Style::class("flex")`.
pub struct Style;

impl Style {
    pub fn class(class: &str) -> StyleClass {
        StyleClass::from_str(class)
    }
}
