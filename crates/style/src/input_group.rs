//! Presentation of an editor and its accompanying content.

use crate::element::{CornerRadius, Paint};
use crate::recipe::{Color, Token};

/// A primary action under the pointer: `hover:bg-primary/80`.
pub const PRIMARY_ACTION_HOVER_FILL: Paint = Paint::Themed {
    light: Color::Tint(Token::Primary, 0.8),
    dark: Color::Tint(Token::Primary, 0.8),
};

/// Marks a group that follows the Nova recipe.
pub const NOVA_CLASS: &str = "input-group-nova";

/// An `icon-xs` button in a group keeps the icon of the default size.
pub const ICON_ACTION_ICON: u32 = 16;

/// The geometry of an inline row, read by layout and canvas painting. The web
/// stylesheet carries the same values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InputGroupMetrics {
    /// The group's height, border included.
    pub height: f32,
    /// The height of a one-line editor in a group with a block add-on.
    pub stacked_height: f32,
    /// From the group's outer edge to a button at either end.
    pub button_inset: f32,
    /// The editor's inline padding at an edge of the group.
    pub editor_pad: f32,
    /// The editor's inline padding on a side with an add-on.
    pub editor_pad_beside: f32,
}

/// The metrics for a group with this class list.
pub fn metrics(class: &str) -> InputGroupMetrics {
    if class.split_whitespace().any(|token| token == NOVA_CLASS) {
        // `h-8`, `pe-2 me-[-0.3rem]` inside the border, `px-2.5`, `pe-1.5`.
        InputGroupMetrics {
            height: 32.0,
            stacked_height: 32.0,
            button_inset: 4.2,
            editor_pad: 10.0,
            editor_pad_beside: 6.0,
        }
    } else {
        InputGroupMetrics {
            height: 36.0,
            stacked_height: 35.0,
            button_inset: 5.8,
            editor_pad: 12.0,
            editor_pad_beside: 8.0,
        }
    }
}

pub struct InputGroupRecipe {
    pub group: &'static str,
    pub disabled: &'static str,
    pub row: &'static str,
    pub block_start: &'static str,
    pub block_end: &'static str,
    pub text: &'static str,
    pub icon: &'static str,
    pub content: &'static str,
    pub shortcut: &'static str,
    pub action: &'static str,
    pub editor: &'static str,
    pub rounded_radius: CornerRadius,
}

pub fn input_group() -> InputGroupRecipe {
    InputGroupRecipe {
        group: "input-group flex flex-col",
        disabled: "input-group-disabled",
        row: "input-group-row flex items-center",
        block_start: "input-group-start flex items-center gap-2",
        block_end: "input-group-end flex items-center gap-2",
        text: "text-sm font-medium text-muted-foreground shrink-0",
        icon: "input-group-addon-icon shrink-0",
        content: "shrink-0",
        shortcut: "shrink-0",
        action: "text-sm font-medium shrink-0",
        editor: "flex-1",
        rounded_radius: CornerRadius(9999.0),
    }
}
