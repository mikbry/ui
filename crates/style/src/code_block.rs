//! Code display recipe. Syntax parsing and interaction live in mikui-core.
use crate::element::{Paint, Surface};
use crate::recipe::{Color, Token};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CodeBlockRecipe {
    pub root: &'static str,
    pub title: &'static str,
    pub actions: &'static str,
    pub surface: Surface,
    pub text: Paint,
    pub muted: Paint,
    pub error: Paint,
    pub keyword: Paint,
    pub string: Paint,
    pub number: Paint,
    pub function: Paint,
    pub highlight: Paint,
    pub removed: Paint,
    /// The header's actions: ghost buttons tinted with the foreground,
    /// `hover:bg-foreground/5 dark:hover:bg-foreground/10`.
    pub action: Paint,
    pub action_hover: Paint,
    pub action_hover_fill: Paint,
    pub font_size: f32,
    pub padding: u32,
    pub action_padding_top: u32,
    pub line_height: f32,
    pub cell: f32,
}

pub fn code_block(small: bool, destructive: bool) -> CodeBlockRecipe {
    let font_size = if small { 12.0 } else { 14.0 };
    CodeBlockRecipe {
        root: "w-full flex flex-col",
        title: if small { "text-xs" } else { "text-sm" },
        actions: "flex flex-row items-center gap-1 shrink-0",
        surface: Surface {
            stroke: None,
            fill: if destructive {
                Paint::DestructiveTint {
                    light: 0.05,
                    dark: 0.10,
                }
            } else {
                Paint::Muted
            },
            radius: 16.0,
        },
        text: if destructive {
            Paint::Destructive
        } else {
            Paint::Foreground
        },
        muted: Paint::MutedForeground,
        error: Paint::Destructive,
        keyword: Paint::Srgb {
            light: [207, 34, 46],
            dark: [255, 123, 114],
        },
        string: Paint::Srgb {
            light: [10, 48, 105],
            dark: [165, 214, 255],
        },
        number: Paint::Srgb {
            light: [5, 80, 174],
            dark: [121, 192, 255],
        },
        function: Paint::Srgb {
            light: [130, 80, 223],
            dark: [210, 168, 255],
        },
        highlight: Paint::ForegroundTint(0.05),
        removed: Paint::DestructiveTint {
            light: 0.10,
            dark: 0.10,
        },
        action: if destructive {
            Paint::Destructive
        } else {
            Paint::MutedForeground
        },
        action_hover: Paint::Foreground,
        action_hover_fill: Paint::Themed {
            light: Color::Tint(Token::Foreground, 0.05),
            dark: Color::Tint(Token::Foreground, 0.10),
        },
        font_size,
        padding: if small { 12 } else { 16 },
        action_padding_top: if small { 4 } else { 8 },
        line_height: font_size * 1.625,
        cell: font_size * 0.60,
    }
}

impl CodeBlockRecipe {
    pub fn header(self, titled: bool) -> String {
        let pad = self.padding / 4;
        let top = if titled {
            pad
        } else {
            self.action_padding_top / 4
        };
        format!("flex flex-row w-full items-center justify-between px-{pad} pt-{top}")
    }

    pub fn footer(self) -> String {
        format!(
            "flex flex-row w-full justify-center pb-{}",
            self.padding / 4
        )
    }

    pub fn body_padding(self, titled: bool, has_actions: bool, expandable: bool) -> (f32, f32) {
        let padding = self.padding as f32;
        let top = if titled {
            padding / 2.0
        } else if has_actions {
            0.0
        } else {
            padding
        };
        let bottom = if expandable { padding / 2.0 } else { padding };
        (top, bottom)
    }
}

#[cfg(test)]
mod hover_tests {
    use super::*;

    #[test]
    fn a_header_action_brightens_over_a_tint_of_the_foreground() {
        let recipe = code_block(false, false);
        assert_eq!(recipe.action, Paint::MutedForeground);
        assert_eq!(recipe.action_hover, Paint::Foreground);
        assert_eq!(
            recipe.action_hover_fill,
            Paint::Themed {
                light: Color::Tint(Token::Foreground, 0.05),
                dark: Color::Tint(Token::Foreground, 0.10),
            }
        );
    }
}
