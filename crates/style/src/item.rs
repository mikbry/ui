//! Recipes for informational rows and groups.

use crate::element::{CornerRadius, HoverFill, LineClamp, Paint, Surface};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ItemVariant {
    #[default]
    Default,
    Outline,
    Muted,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ItemSize {
    #[default]
    Default,
    Sm,
}

/// The size selected by the component when resolving its recipe.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ItemRecipeSize {
    #[default]
    Default,
    Sm,
    Xs,
}

impl From<ItemSize> for ItemRecipeSize {
    fn from(size: ItemSize) -> Self {
        match size {
            ItemSize::Default => Self::Default,
            ItemSize::Sm => Self::Sm,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemWidth {
    Sm,
    Md,
    Lg,
    Xl,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemSpacing {
    Sm,
    Md,
    Lg,
}

pub struct ItemRecipe {
    pub root: &'static str,
    pub framed: &'static str,
    pub row: &'static str,
    pub appearance: &'static str,
    pub fallback_spacing: &'static str,
    pub padding: u32,
    pub padding_inline: u32,
    pub inset: f32,
    pub gap: u32,
    pub radius: CornerRadius,
    pub link_surface: Surface,
    pub hover: HoverFill,
    pub content: &'static str,
    pub content_gap: u32,
    pub description_lines: LineClamp,
    pub title: &'static str,
    pub title_line: &'static str,
    pub title_detail: &'static str,
    pub title_joiner: &'static str,
    pub description: &'static str,
    pub secondary: &'static str,
    pub actions: &'static str,
    pub media: &'static str,
    pub glyph: &'static str,
    pub glyph_media: &'static str,
    pub icon_size: u32,
    pub media_icon_size: u32,
    pub image_size: &'static str,
    pub image_radius: CornerRadius,
    pub header: &'static str,
    pub header_media: &'static str,
    pub header_image: &'static str,
    pub footer: &'static str,
}

pub fn item(variant: ItemVariant, size: ItemRecipeSize, compact: bool, flush: bool) -> ItemRecipe {
    let (fallback_spacing, padding, padding_inline, gap, image_size) = match size {
        ItemRecipeSize::Default => ("p-4 gap-4", 10, 12, 10, "w-10 h-10"),
        ItemRecipeSize::Sm => ("mikui-item-sm px-4 py-3 gap-2.5", 10, 12, 10, "w-8 h-8"),
        ItemRecipeSize::Xs => ("px-2 py-2 gap-2", 8, 10, 8, "w-6 h-6"),
    };
    ItemRecipe {
        root: "mikui-item rounded-lg",
        framed: "flex flex-col",
        row: "flex flex-wrap items-center",
        appearance: match variant {
            ItemVariant::Default => "",
            ItemVariant::Outline => "mikui-item-outline border bg-transparent",
            ItemVariant::Muted => "mikui-item-muted bg-muted/50",
        },
        fallback_spacing: if flush { "" } else { fallback_spacing },
        padding: if flush { 0 } else { padding },
        padding_inline: if flush { 0 } else { padding_inline },
        inset: if flush { 0.0 } else { 1.0 },
        gap,
        radius: CornerRadius(8.0),
        link_surface: Surface {
            fill: if variant == ItemVariant::Muted { Paint::MutedTint(0.5) } else { Paint::ForegroundTint(0.0) },
            radius: 8.0,
            stroke: (variant == ItemVariant::Outline).then_some((Paint::Border, 1.0)),
        },
        hover: HoverFill(Paint::Muted),
        content: "mikui-item-content flex flex-1 flex-col gap-1",
        description_lines: LineClamp(std::num::NonZeroU16::new(2).unwrap()),
        content_gap: if compact || size == ItemRecipeSize::Xs { 0 } else { 4 },
        title: "mikui-item-title text-sm leading-snug font-medium",
        title_line: "flex items-center gap-1",
        title_detail: "text-sm leading-snug text-muted-foreground",
        title_joiner: " - ",
        description: match (size, compact) {
            (ItemRecipeSize::Xs, true) => "mikui-item-description text-xs leading-none text-muted-foreground",
            (ItemRecipeSize::Xs, false) => "mikui-item-description text-xs leading-normal text-muted-foreground",
            (_, true) => "mikui-item-description text-sm leading-none text-muted-foreground",
            (_, false) => "mikui-item-description text-sm leading-normal text-muted-foreground",
        },
        secondary: "mikui-item-description text-sm leading-normal text-muted-foreground text-center",
        actions: "mikui-item-actions flex flex-wrap items-center gap-2",
        media: "mikui-item-media flex items-center justify-center shrink-0",
        glyph: "mikui-item-art",
        glyph_media: "mikui-item-media mikui-item-icon flex items-center justify-center w-8 h-8 border bg-muted rounded-lg shrink-0",
        icon_size: 16,
        media_icon_size: 20,
        image_size,
        image_radius: CornerRadius(4.0),
        header: "mikui-item-header text-sm",
        header_media: "flex flex-col w-full",
        header_image: "w-full rounded-lg",
        footer: "mikui-item-footer text-sm",
    }
}

pub struct ItemGroupRecipe {
    pub root: &'static str,
    pub row: &'static str,
    pub linked_item: &'static str,
    pub separator: &'static str,
    pub max_width: Option<u32>,
    pub gap: Option<u32>,
}

pub fn group(width: Option<ItemWidth>, spacing: Option<ItemSpacing>) -> ItemGroupRecipe {
    ItemGroupRecipe {
        root: "mikui-item-group flex flex-col",
        row: "flex",
        linked_item: "flex flex-col",
        separator: "mikui-item-separator",
        max_width: width.map(|width| match width {
            ItemWidth::Sm => 384,
            ItemWidth::Md => 448,
            ItemWidth::Lg => 512,
            ItemWidth::Xl => 576,
        }),
        gap: spacing.map(|spacing| match spacing {
            ItemSpacing::Sm => 12,
            ItemSpacing::Md => 16,
            ItemSpacing::Lg => 24,
        }),
    }
}

pub fn adjacent_gap(size: ItemRecipeSize) -> u32 {
    match size {
        ItemRecipeSize::Default => 16,
        ItemRecipeSize::Sm => 10,
        ItemRecipeSize::Xs => 8,
    }
}
