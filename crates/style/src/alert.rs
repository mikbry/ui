//! The composed Alert recipe and optional light/dark palette overrides.

use serde::{Deserialize, Serialize};

use crate::recipe::{Color, Token::*};

/// Opaque sRGB colors for an inline Alert.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AlertColors {
    pub background: [u8; 3],
    pub foreground: [u8; 3],
    pub border: [u8; 3],
}

/// Light and dark colors for a custom Alert tone.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AlertPalette {
    pub light: AlertColors,
    pub dark: AlertColors,
}

impl AlertPalette {
    /// An amber tone for warnings that need attention without implying an error.
    pub const WARNING: Self = Self {
        light: AlertColors {
            background: [255, 251, 235],
            foreground: [120, 53, 15],
            border: [253, 230, 138],
        },
        dark: AlertColors {
            background: [69, 26, 3],
            foreground: [255, 251, 235],
            border: [120, 53, 15],
        },
    };
}

/// Styles for the Alert container and its content, in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AlertRecipe {
    pub padding_x: u32,
    pub padding_y: u32,
    pub border: u32,
    pub row_gap: u32,
    pub copy_gap: u32,
    pub font_size: u32,
    pub line_height: u32,
    pub title_weight: u32,
    pub icon_size: u32,
    pub icon_offset_y: u32,
    pub title_class: &'static str,
    pub description_class: &'static str,
    pub row_class: &'static str,
    pub copy_class: &'static str,
    pub description_opacity: f32,
    pub description_color: Option<Color>,
    pub fill: Color,
    pub text: Color,
    pub stroke: Color,
}

pub fn default_palette(variant: &str) -> Option<AlertPalette> {
    (variant == "warning").then_some(AlertPalette::WARNING)
}

pub fn alert(variant: &str, dark: bool, palette: Option<AlertPalette>) -> AlertRecipe {
    let destructive = variant == "destructive";
    let palette = palette.or_else(|| default_palette(variant));
    let (fill, text, stroke) = if let Some(palette) = palette {
        let colors = if dark { palette.dark } else { palette.light };
        (
            Color::Srgb(colors.background),
            Color::Srgb(colors.foreground),
            Color::Srgb(colors.border),
        )
    } else {
        (
            Card.into(),
            if destructive {
                Destructive
            } else {
                CardForeground
            }
            .into(),
            Border.into(),
        )
    };
    AlertRecipe {
        padding_x: 10,
        padding_y: 8,
        border: 1,
        row_gap: 8,
        copy_gap: 2,
        font_size: 14,
        line_height: 20,
        title_weight: 500,
        icon_size: 16,
        icon_offset_y: 2,
        title_class: "text-sm font-medium",
        description_class: if destructive {
            "text-sm"
        } else {
            "text-sm text-muted-foreground"
        },
        row_class: "flex gap-2",
        copy_class: "flex-1 flex flex-col gap-0.5",
        description_opacity: if destructive { 0.9 } else { 1.0 },
        description_color: (!destructive).then(|| MutedForeground.into()),
        fill,
        text,
        stroke,
    }
}
