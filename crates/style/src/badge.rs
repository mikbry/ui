//! The Nova Badge recipe and optional light/dark palette overrides. The
//! dimensions and state colours are the measured reference's.

use serde::{Deserialize, Serialize};

use crate::element::{Inheritable, Paint};
use crate::measured::shadcn_nova::{badge as measured, badge_size as measured_size};
use crate::recipe::Color;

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
    /// The browser's own ring of a focused link, over the shadow ring.
    pub outline_width: u32,
    pub outline_offset: u32,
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

    /// The corner radius under a theme whose radius is `theme`, no rounder
    /// than a pill.
    pub fn radius_px(self, theme: f32) -> f32 {
        let Some(radius) = measured_size::ROOT_RADIUS_SOURCE else {
            unreachable!("the measured radius follows the theme's")
        };
        (theme * radius.factor).min(self.height as f32 / 2.0)
    }

    pub fn inset(self, adorned: bool) -> u32 {
        self.border + self.padding_for(adorned) + if adorned { self.icon + self.gap } else { 0 }
    }
}

pub const fn badge() -> BadgeRecipe {
    use measured::Variant;
    BadgeRecipe {
        height: measured_size::ROOT_HEIGHT as u32,
        font_size: measured_size::ROOT_FONT_SIZE as u32,
        line_height: measured_size::ROOT_LINE_HEIGHT as u32,
        icon: measured_size::ICON_START_WIDTH as u32,
        gap: measured_size::ROOT_GAP as u32,
        border: measured_size::ROOT_BORDER_WIDTH as u32,
        padding: measured_size::root_padding(false, false, false).left as u32,
        icon_padding: measured_size::root_padding(false, true, false).left as u32,
        focus_width: measured::link_shadows(Variant::Default, false, true)[0].spread as u32,
        outline_width: measured::link_outline_width(true) as u32,
        outline_offset: measured::link_outline_offset(true) as u32,
        underline_offset: match measured::root_underline_offset(Variant::Link) {
            Some(offset) => offset as u32,
            None => panic!("the measured link has an underline offset"),
        },
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BadgePaint {
    pub fill: Color,
    /// `Inherited`: the text colour around the badge.
    pub text: Inheritable<Color>,
    pub border: Color,
    /// Transparent and 0 wide without one.
    pub ring: Color,
    pub ring_width: f32,
    pub underline: bool,
}

/// What a Badge is doing. Only a link is hovered or takes the focus.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct BadgeState {
    pub linked: bool,
    pub hovered: bool,
    pub invalid: bool,
    pub focused: bool,
}

fn themed(paint: Paint, dark: bool) -> Color {
    match paint {
        Paint::Themed { light, dark: night } => {
            if dark {
                night
            } else {
                light
            }
        }
        _ => unreachable!("measured paints are themed"),
    }
}

impl BadgeRecipe {
    pub fn paint(
        self,
        variant: &str,
        dark: bool,
        state: BadgeState,
        palette: Option<BadgePalette>,
    ) -> BadgePaint {
        use measured::Variant;
        let BadgeState {
            linked,
            hovered,
            invalid,
            focused,
        } = state;
        let variant = match variant {
            "secondary" => Variant::Secondary,
            "destructive" => Variant::Destructive,
            "outline" => Variant::Outline,
            "ghost" => Variant::Ghost,
            "link" => Variant::Link,
            _ => Variant::Default,
        };
        let (fill, text, border, underline) = if linked {
            (
                measured::link_fill(variant, hovered),
                measured::link_text_color(variant, hovered),
                measured::link_border_color(variant, invalid, focused),
                measured::link_underline(variant, hovered),
            )
        } else {
            (
                measured::root_fill(variant, hovered),
                measured::root_text_color(variant, hovered),
                measured::root_border_color(variant, invalid),
                measured::root_underline(variant, hovered),
            )
        };
        let shadow = if linked {
            measured::link_shadows(variant, invalid, focused).first()
        } else {
            None
        };
        let mut fill = themed(fill, dark);
        let text = if let Some(palette) = palette {
            let colors = if dark { palette.dark } else { palette.light };
            fill = Color::Srgb(colors.background);
            Inheritable::Own(Color::Srgb(colors.foreground))
        } else {
            match text {
                Inheritable::Own(paint) => Inheritable::Own(themed(paint, dark)),
                Inheritable::Inherited => Inheritable::Inherited,
            }
        };
        BadgePaint {
            fill,
            text,
            border: themed(border, dark),
            ring: shadow.map_or(Color::Transparent, |shadow| themed(shadow.color, dark)),
            ring_width: shadow.map_or(0.0, |shadow| shadow.spread),
            underline,
        }
    }
}
