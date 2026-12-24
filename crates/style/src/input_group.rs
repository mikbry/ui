//! Presentation of an editor and its accompanying content.

use crate::element::{CornerRadius, Paint};
use crate::recipe::{Color, Token};

/// A primary action under the pointer: `hover:bg-primary/80`.
pub const PRIMARY_ACTION_HOVER_FILL: Paint = Paint::Themed {
    light: Color::Tint(Token::Primary, 0.8),
    dark: Color::Tint(Token::Primary, 0.8),
};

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
