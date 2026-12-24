//! Presentation for timeline markers and their separators.

use crate::element::{Foreground, HoverForeground, Paint, Surface, Underline};

pub struct MarkerRecipe {
    pub row: &'static str,
    pub stacked: &'static str,
    pub separator: &'static str,
    pub frame: &'static str,
    pub icon: &'static str,
    pub caption: &'static str,
    pub content: &'static str,
    pub centered_content: &'static str,
    pub link: &'static str,
    pub interactive: &'static str,
    pub foreground: Foreground,
    pub hover_foreground: HoverForeground,
    pub underline: Underline,
    pub line: Surface,
    pub line_height: u32,
    pub icon_height: u32,
    pub gap: u32,
    pub separator_gap: u32,
    pub border_gap: u32,
}

pub fn marker() -> MarkerRecipe {
    MarkerRecipe {
        row: "flex items-center gap-2",
        stacked: "flex flex-col items-center gap-2",
        separator: "flex items-center gap-3",
        frame: "flex flex-col gap-2",
        icon: "flex items-center justify-center shrink-0 w-4 h-4",
        caption: "flex flex-col min-w-0 wrap-anywhere",
        content: "text-sm",
        centered_content: "text-sm text-center",
        // Only the caption is underlined, not the whole anchor.
        link: "no-underline hover:text-foreground",
        interactive: "hover:text-foreground",
        foreground: Foreground(Paint::MutedForeground),
        hover_foreground: HoverForeground(Paint::Foreground),
        underline: Underline::offset(3.),
        line: Surface {
            fill: Paint::Border,
            radius: 0.0,
            stroke: None,
        },
        line_height: 1,
        icon_height: 16,
        gap: 8,
        separator_gap: 12,
        border_gap: 8,
    }
}

#[derive(Clone, Copy, Default)]
pub enum MarkerSpacing {
    Compact,
    #[default]
    Default,
    Spacious,
}

pub struct MarkerGroupRecipe {
    pub class: &'static str,
    pub max_width: u32,
    pub gap: u32,
}

pub fn marker_group(spacing: MarkerSpacing) -> MarkerGroupRecipe {
    let (class, gap) = match spacing {
        MarkerSpacing::Compact => ("flex flex-col gap-3", 12),
        MarkerSpacing::Default => ("flex flex-col gap-8", 32),
        MarkerSpacing::Spacious => ("flex flex-col gap-12", 48),
    };
    MarkerGroupRecipe {
        class,
        max_width: 384,
        gap,
    }
}
