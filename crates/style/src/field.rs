//! Spacing and typography for ordinary elements in a form field.

use crate::measured::shadcn_nova::choice_card;

/// Maximum inline size for a field or a collection of fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldWidth {
    Xs,
    Sm,
    Md,
    Lg,
}

impl FieldWidth {
    pub fn max_width(self) -> u32 {
        match self {
            Self::Xs => 320,
            Self::Sm => 384,
            Self::Md => 448,
            Self::Lg => 512,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FieldRecipe {
    /// The line of a label, as opposed to a card or slider title.
    pub label_leading: &'static str,
    pub form: &'static str,
    pub field: &'static str,
    pub field_vertical: &'static str,
    pub field_centered: &'static str,
    pub option: &'static str,
    pub option_padding: u32,
    pub content: &'static str,
    pub content_gap: u32,
    /// The gap of `field_vertical`, in pixels.
    pub stacked_gap: u32,
    pub responsive_min_width: u32,
    pub responsive_label_grow: u16,
    pub label_row: &'static str,
    pub label_with_badge: &'static str,
    pub required_indicator: &'static str,
    pub description: &'static str,
    pub description_with_link: &'static str,
    pub title: &'static str,
    /// The reference's `mb-1.5` on a legend, in pixels. A fieldset's legend is
    /// no flex item, so this stands in place of the set's gap.
    pub legend_margin_bottom: u32,
    /// The reference's `nth-last-2:-mt-1` on a description, in pixels.
    pub description_second_last_pull: u32,
    /// Its `-mt-1.5` after a legend that is not compact, in pixels.
    pub description_after_legend_pull: u32,
    pub legend: &'static str,
    pub legend_compact: &'static str,
    pub set: &'static str,
    /// A set whose group is a checkbox or radio group.
    pub set_compact: &'static str,
    pub group: &'static str,
    pub group_nested: &'static str,
    pub group_compact: &'static str,
    pub group_horizontal: &'static str,
    pub group_horizontal_gap: u32,
    pub group_between: &'static str,
    pub group_columns: &'static str,
    pub group_columns_gap: u32,
    pub error: &'static str,
    pub message: &'static str,
    pub disabled_opacity: f32,
}

impl FieldRecipe {
    pub fn label(self, invalid: bool, normal: bool) -> &'static str {
        match (invalid, normal) {
            (false, false) => "text-sm font-medium text-foreground",
            (false, true) => "text-sm text-foreground",
            (true, false) => "text-sm font-medium text-destructive",
            (true, true) => "text-sm text-destructive",
        }
    }
}

pub fn field() -> FieldRecipe {
    FieldRecipe {
        label_leading: "leading-snug",
        form: "flex flex-col",
        field: "flex gap-2",
        field_vertical: "flex flex-col gap-2",
        field_centered: "flex items-center gap-2",
        option: "field-option",
        option_padding: choice_card::ROOT_PADDING.left as u32,
        content: "flex flex-col flex-1",
        content_gap: 2,
        stacked_gap: 8,
        responsive_min_width: 448,
        responsive_label_grow: 2,
        label_row: "flex items-center gap-1",
        label_with_badge: "flex items-center justify-between gap-2",
        required_indicator: "text-sm leading-snug font-medium text-destructive",
        description: "text-sm leading-normal text-muted-foreground",
        description_with_link: "flex flex-wrap items-center gap-1",
        title: "text-sm font-medium",
        legend_margin_bottom: 6,
        description_second_last_pull: 4,
        description_after_legend_pull: 6,
        legend: "text-base font-medium",
        legend_compact: "text-sm font-medium",
        set: "flex flex-col gap-4",
        set_compact: "flex flex-col gap-3",
        group: "flex flex-col gap-5",
        group_nested: "flex flex-col gap-4",
        group_compact: "flex flex-col gap-3",
        group_horizontal: "flex items-center gap-2",
        group_horizontal_gap: 8,
        group_between: "flex items-center justify-between gap-2",
        group_columns: "flex gap-4",
        group_columns_gap: 16,
        error: "flex flex-col gap-1",
        message: "text-sm text-destructive",
        disabled_opacity: 0.5,
    }
}
