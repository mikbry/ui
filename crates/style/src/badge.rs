//! The Nova Badge recipe and optional light/dark palette overrides.

use serde::{Deserialize, Serialize};

use crate::recipe::{Color, Token::*};

/// Opaque sRGB background and text colors for a Badge.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BadgeColors {
    pub background: [u8; 3],
    pub foreground: [u8; 3],
}

/// Custom Badge colors for light and dark themes.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BadgePalette {
    pub light: BadgeColors,
    pub dark: BadgeColors,
}

impl BadgePalette {
    /// Tailwind sRGB palette equivalents (50/700 in light, 950/300 in dark).
    pub const BLUE: Self = Self::new(
        [239, 246, 255],
        [20, 71, 230],
        [22, 36, 86],
        [142, 197, 255],
    );
    pub const GREEN: Self = Self::new([240, 253, 244], [0, 130, 54], [3, 46, 21], [123, 241, 168]);
    pub const SKY: Self = Self::new([240, 249, 255], [0, 105, 168], [5, 47, 74], [116, 212, 255]);
    pub const PURPLE: Self = Self::new(
        [250, 245, 255],
        [130, 0, 219],
        [60, 3, 102],
        [218, 178, 255],
    );
    pub const RED: Self = Self::new([254, 242, 242], [193, 0, 7], [70, 8, 9], [255, 162, 162]);

    pub const fn new(
        light_background: [u8; 3],
        light_foreground: [u8; 3],
        dark_background: [u8; 3],
        dark_foreground: [u8; 3],
    ) -> Self {
        Self {
            light: BadgeColors {
                background: light_background,
                foreground: light_foreground,
            },
            dark: BadgeColors {
                background: dark_background,
                foreground: dark_foreground,
            },
        }
    }
}

/// Badge measurements, including the space reserved around an adornment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BadgeRecipe {
    pub height: u32,
    pub font_size: u32,
    pub line_height: u32,
    pub icon: u32,
    pub gap: u32,
    pub border: u32,
    pub padding: u32,
    pub icon_padding: u32,
    pub focus_width: u32,
    pub underline_offset: u32,
}

impl BadgeRecipe {
    pub fn padding_for(self, adorned: bool) -> u32 {
        if adorned {
            self.icon_padding
        } else {
            self.padding
        }
    }

    pub fn inset(self, adorned: bool) -> u32 {
        self.border + self.padding_for(adorned) + if adorned { self.icon + self.gap } else { 0 }
    }
}

pub const fn badge() -> BadgeRecipe {
    BadgeRecipe {
        height: 20,
        font_size: 12,
        line_height: 16,
        icon: 12,
        gap: 4,
        border: 1,
        padding: 8,
        icon_padding: 6,
        focus_width: 3,
        underline_offset: 4,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BadgePaint {
    pub fill: Color,
    pub text: Color,
    pub border: Color,
    pub ring: Color,
    pub underline: bool,
}

impl BadgeRecipe {
    pub fn paint(
        self,
        variant: &str,
        dark: bool,
        linked: bool,
        hovered: bool,
        palette: Option<BadgePalette>,
    ) -> BadgePaint {
        use Color::{Tint, Transparent};

        let (mut fill, mut text, border) = match variant {
            "secondary" => (Secondary.into(), SecondaryForeground, Transparent),
            "destructive" => (
                Tint(
                    Destructive,
                    if dark || linked && hovered { 0.2 } else { 0.1 },
                ),
                Destructive,
                Transparent,
            ),
            "outline" => (Transparent, Foreground, Border.into()),
            "ghost" => (Transparent, Foreground, Transparent),
            "link" => (Transparent, Primary, Transparent),
            _ => (Primary.into(), PrimaryForeground, Transparent),
        };
        if hovered {
            match variant {
                "ghost" | "outline" if variant == "ghost" || linked => {
                    fill = if dark && variant == "ghost" {
                        Tint(Muted, 0.5)
                    } else {
                        Muted.into()
                    };
                    text = MutedForeground;
                }
                "default" if linked => fill = Tint(Primary, 0.8),
                "secondary" if linked => fill = Tint(Secondary, 0.8),
                _ => {}
            }
        }
        let text = if let Some(palette) = palette {
            let colors = if dark { palette.dark } else { palette.light };
            fill = Color::Srgb(colors.background);
            Color::Srgb(colors.foreground)
        } else {
            text.into()
        };
        BadgePaint {
            fill,
            text,
            border,
            ring: if variant == "destructive" {
                Tint(Destructive, if dark { 0.4 } else { 0.2 })
            } else {
                Tint(Ring, 0.5)
            },
            underline: hovered && variant == "link",
        }
    }
}
