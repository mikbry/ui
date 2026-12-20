#![forbid(unsafe_code)]
//! # mikui-style — shared color-token catalog
//!
//! `mikui-core` deliberately stays colorless by design (see
//! `crates/core/src/theme.rs`'s own doc comment): it describes themes as
//! abstract values (`ThemeMode`, `ColorTheme`), leaving the translation into
//! platform-specific colors to each backend. Today that leaves no shared
//! layer between that abstract enum and each color-capable renderer's own
//! from-scratch palette — `mikui-graphics` has its own `WgpuTheme` token table,
//! `mikui-web` has its own CSS variables, and a future `mikui-metal` (or any
//! other GPU backend) would have to invent a third copy, or wrongly depend
//! on `mikui-graphics` just to reuse its numbers.
//!
//! `mikui-style` is that shared layer, sitting conceptually between
//! `mikui-core`'s abstract enums and each color-capable renderer — not a
//! dependency of either, so a future `mikui-metal` can depend on it alone.
//! It owns these shared style values:
//!
//! - [`Oklch`] (defined in `mikui-color`, re-exported here) + [`ColorTokens`] — the literal oklch numbers from shadcn/ui's
//!   pinned `tokens.css` `:root` (light) and `.dark` (dark) blocks, as plain
//!   spec data. **No renderer-specific blend-space correction belongs
//!   here** — that stays at each renderer's own resolve step (the #512/#547
//!   lesson: never bake a backend's blend-space correction into shared
//!   token data).
//! - [`ColorTokensRefinement`] — an optional partial override of
//!   [`ColorTokens`], mirroring Zed's `ThemeColorsRefinement` pattern.
//! - [`HIGH_CONTRAST_COLORS`] — semantic sRGB bytes from the shipped optional
//!   DOM palette, drift-tested against that recipe. Backends retain their
//!   own component-state alpha and compositing.
//! - [`CardRecipe`] / [`card`] — the first per-component recipe (#1270): the
//!   Card's radius and `shadow-sm` layers as plain spec data, read by a
//!   renderer's own resolve step (no blend-space or blur correction here).
//! - [`SurfaceMaterial`] — a reserved, currently-unused extensibility slot
//!   for future platform-adaptive surface work (not wired to anything yet).
//!
//! `mikui-style` itself never converts an [`Oklch`] to sRGB or any other
//! colour space: the conversion (`Oklch::to_srgb`), the transfer functions and
//! contrast live in `mikui-color`; any renderer-specific blend-space correction
//! stays at each backend's own resolve step.
//!
//! ## Non-goals
//!
//! - No CSS custom property emission (live, host-overridable theming) — a
//!   separate, stated gap for `mikui-web`.
//! - No layout/positioning concerns — spec data only.
//! - No platform-specific component identity or render-material work
//!   (Liquid Glass, native `Dialog`/`Menu` chrome) — a separate, later
//!   initiative; [`SurfaceMaterial`] only reserves the slot.

mod card;
mod contrast;
mod material;
mod tokens;

pub use card::{card, CardRecipe, ShadowLayer};
pub use contrast::HIGH_CONTRAST_COLORS;
pub use material::SurfaceMaterial;
pub use mikui_color::Oklch;
pub use tokens::{ColorTokens, ColorTokensRefinement, COLOR_TOKEN_FIELDS};

/// The full style spec handed to a color-capable backend: the color-token
/// catalog plus the reserved [`SurfaceMaterial`] slot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StyleSpec {
    pub colors: ColorTokens,
    pub surface: SurfaceMaterial,
}

impl StyleSpec {
    /// shadcn/ui's pinned "neutral" light-mode palette, with the default
    /// (only) [`SurfaceMaterial`].
    pub fn light() -> Self {
        Self {
            colors: ColorTokens::light(),
            surface: SurfaceMaterial::default(),
        }
    }

    /// shadcn/ui's pinned "neutral" dark-mode palette, with the default
    /// (only) [`SurfaceMaterial`].
    pub fn dark() -> Self {
        Self {
            colors: ColorTokens::dark(),
            surface: SurfaceMaterial::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_and_dark_specs_use_the_default_surface_material() {
        assert_eq!(StyleSpec::light().surface, SurfaceMaterial::default());
        assert_eq!(StyleSpec::dark().surface, SurfaceMaterial::default());
    }

    #[test]
    fn light_and_dark_specs_carry_distinct_palettes() {
        assert_ne!(StyleSpec::light().colors, StyleSpec::dark().colors);
    }
}
