#![forbid(unsafe_code)]
//! # mikui-style — shared tokens and component recipes
//!
//! Component lowering uses recipes here. Headless logic stays independent
//! of them. A recipe resolves a component's appearance into plain data for
//! its elements. Renderers translate these values into their own primitives
//! or platform properties. This crate has no dependency on core, the runtime
//! or a renderer.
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

pub mod accordion;
pub mod alert;
pub mod avatar;
pub mod badge;
pub mod button;
mod card;
pub mod carousel;
pub mod choice;
pub mod code_block;
pub mod collapsible;
mod contrast;
pub mod data_table;
pub mod dialog;
pub mod drawer;
pub mod dropdown_menu;
pub mod element;
pub mod empty;
pub mod field;
pub mod hover_card;
pub mod input_group;
pub mod input_otp;
pub mod item;
pub mod kbd;
pub mod label;
pub mod marker;
mod material;
pub mod menubar;
pub mod message;
pub mod message_content;
pub mod message_scroller;
pub mod modal;
pub mod native_select;
pub mod navigation_menu;
pub mod pagination;
pub mod popover;
pub mod popover_layout;
pub mod progress;
pub mod questionnaire;
pub mod radio_group;
pub mod recipe;
pub mod slider;
pub mod textarea;
mod tokens;
pub mod tooltip;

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
