//! Inverse surface for an anchored caption and keyboard hints.
use crate::element::{Foreground, Paint, Surface};

pub struct TooltipRecipe {
    pub root: &'static str,
    pub panel: &'static str,
    pub caption: &'static str,
    pub surface: Surface,
    pub foreground: Foreground,
    pub max_width: f32,
    pub offset: f32,
    pub inset: f32,
    pub padding: u32,
    /// Inline padding of a caption's edge; an edge with keys keeps `padding`.
    pub caption_padding: u32,
    pub gap: u32,
}

pub fn tooltip() -> TooltipRecipe {
    TooltipRecipe {
        root: "flex flex-col items-center",
        panel: "flex items-center",
        caption: "text-xs",
        surface: Surface {
            fill: Paint::Foreground,
            radius: 6.0,
            stroke: None,
        },
        foreground: Foreground(Paint::Background),
        max_width: 320.0,
        offset: 4.0,
        inset: 4.0,
        padding: 6,
        caption_padding: 12,
        gap: 6,
    }
}
