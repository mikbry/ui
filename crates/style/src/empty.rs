//! Recipe for the Empty composition.

use crate::element::{DashedBorder, Paint, Paragraph, Surface};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EmptyRecipe {
    pub stretch: &'static str,
    pub root: &'static str,
    pub header: &'static str,
    pub media: &'static str,
    pub icon_surface: Surface,
    pub icon: &'static str,
    pub title: &'static str,
    pub paragraph: Paragraph,
    pub description: &'static str,
    pub content: &'static str,
    pub content_gap: u32,
    pub actions: &'static str,
    pub footer: &'static str,
    pub footer_link: &'static str,
    pub support: &'static str,
    pub muted_header: &'static str,
    pub muted: Surface,
    pub outline: DashedBorder,
}

/// The shared Empty layout, palette, and outline treatment.
pub fn empty() -> EmptyRecipe {
    let radius = 14.0;
    EmptyRecipe {
        stretch: "w-full",
        root: "flex flex-1 flex-col items-center justify-center gap-4 rounded-lg p-6 text-center",
        header: "flex flex-col items-center gap-2 max-w-96",
        media: "flex items-center justify-center shrink-0 mb-2",
        icon_surface: Surface {
            fill: Paint::Muted,
            radius: 10.,
            stroke: None,
        },
        icon: "flex items-center justify-center shrink-0 mb-2 w-8 h-8 text-foreground",
        title: "text-sm font-medium tracking-tight text-center text-foreground",
        paragraph: Paragraph {
            line_height_em: 1.625,
            balance: true,
        },
        description: "text-sm text-center text-muted-foreground",
        content: "flex flex-col max-w-96",
        content_gap: 10,
        actions: "flex flex-wrap items-center justify-center gap-2",
        footer: "flex items-center justify-center",
        footer_link: "text-muted-foreground",
        support: "flex flex-wrap items-center justify-center gap-1",
        muted_header: "max-w-80",
        muted: Surface {
            fill: Paint::MutedTint(0.3),
            radius,
            stroke: None,
        },
        outline: DashedBorder {
            color: Paint::Border,
            width: 1.0,
            radius,
        },
    }
}
