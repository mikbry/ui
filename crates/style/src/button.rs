//! The explicitly sized Button recipe. Size selectors come from the element;
//! the dimensions and state colors below are shared spec data.

use crate::recipe::{Color, Token::*};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ButtonMetrics {
    pub height: u32,
    pub font_size: f32,
    pub line_height: f32,
    pub icon: u32,
    pub gap: u32,
    pub padding: u32,
    pub icon_padding: u32,
    pub square: bool,
    pub border: u32,
    pub radius_cap: Option<u32>,
    pub font_weight: u32,
}

impl ButtonMetrics {
    pub fn padding_for(self, adorned: bool) -> u32 {
        if adorned {
            self.icon_padding
        } else {
            self.padding
        }
    }
}

pub fn button(size: &str) -> ButtonMetrics {
    let (height, font_size, icon, gap, padding, icon_padding, square, radius_cap) = match size {
        "inline" => (20, 14.0_f32, 14, 4, 0, 0, false, None),
        "xs" => (24, 12.0, 12, 4, 8, 6, false, Some(10)),
        "sm" => (28, 12.8, 14, 4, 10, 6, false, Some(12)),
        "lg" => (36, 14.0, 16, 6, 10, 8, false, None),
        "icon-xs" => (24, 12.0, 12, 0, 0, 0, true, Some(10)),
        "icon-sm" => (28, 14.0, 16, 0, 0, 0, true, Some(12)),
        "icon" => (32, 14.0, 16, 0, 0, 0, true, None),
        "icon-lg" => (36, 14.0, 16, 0, 0, 0, true, None),
        _ => (32, 14.0, 16, 6, 10, 8, false, None),
    };
    let inline = size == "inline";
    ButtonMetrics {
        height,
        font_size,
        line_height: (font_size * 1.4).ceil(),
        icon,
        gap,
        padding,
        icon_padding,
        square,
        border: if inline { 0 } else { 1 },
        radius_cap,
        font_weight: if inline { 400 } else { 500 },
    }
}

/// A plain button still uses the application's legacy theme metrics.
pub fn sized(size: Option<&str>, adorned: bool) -> Option<ButtonMetrics> {
    (size.is_some() || adorned).then(|| button(size.unwrap_or("default")))
}

/// The line a link button shows where [`ButtonColors::underline_on_hover`]
/// is set: the reference's `underline-offset-4`.
pub const LINK_UNDERLINE: crate::element::Underline = crate::element::Underline::offset(4.);

/// A link inside a description:
/// `underline underline-offset-4 hover:text-primary`.
pub const DESCRIPTION_LINK: (
    crate::element::Underline,
    crate::element::Foreground,
    crate::element::HoverForeground,
) = (
    LINK_UNDERLINE,
    crate::element::Foreground(crate::element::Paint::MutedForeground),
    crate::element::HoverForeground(crate::element::Paint::Primary),
);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ButtonPaint {
    pub fill: Color,
    pub text: Color,
    pub border: Color,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ButtonColors {
    pub idle: ButtonPaint,
    pub hover: ButtonPaint,
    pub focus_border: Color,
    pub focus_ring: Color,
    pub expanded: Option<ButtonPaint>,
    pub underline_on_hover: bool,
}

pub const ACTIVE_OFFSET: u32 = 1;
pub const DISABLED_OPACITY: f32 = 0.5;
pub const FOCUS_WIDTH: u32 = 3;
pub const UNDERLINE_OFFSET: u32 = 4;

pub fn colors(variant: &str, dark: bool, inline: bool) -> ButtonColors {
    use Color::{Mix, Tint, Transparent};

    let (fill, text, border, hover_fill, hover_text) = match variant {
        "outline" if dark => (
            Tint(Input, 0.3),
            Foreground,
            Input.into(),
            Tint(Input, 0.5),
            Foreground,
        ),
        "outline" => (
            Background.into(),
            Foreground,
            Border.into(),
            Muted.into(),
            Foreground,
        ),
        "ghost" => (
            Transparent,
            Foreground,
            Transparent,
            if dark { Tint(Muted, 0.5) } else { Muted.into() },
            Foreground,
        ),
        "destructive" => (
            Tint(Destructive, if dark { 0.2 } else { 0.1 }),
            Destructive,
            Transparent,
            Tint(Destructive, if dark { 0.3 } else { 0.2 }),
            Destructive,
        ),
        "secondary" => (
            Secondary.into(),
            SecondaryForeground,
            Transparent,
            Mix(Secondary, Foreground, 0.05),
            SecondaryForeground,
        ),
        "link" if inline => (
            Transparent,
            MutedForeground,
            Transparent,
            Transparent,
            Foreground,
        ),
        "link" => (Transparent, Primary, Transparent, Transparent, Primary),
        _ => (
            Primary.into(),
            PrimaryForeground,
            Transparent,
            Tint(Primary, 0.8),
            PrimaryForeground,
        ),
    };
    let destructive = variant == "destructive";
    ButtonColors {
        idle: ButtonPaint {
            fill,
            text: text.into(),
            border,
        },
        hover: ButtonPaint {
            fill: hover_fill,
            text: hover_text.into(),
            border,
        },
        focus_border: if destructive {
            Tint(Destructive, 0.4)
        } else if variant == "outline" && dark {
            // The dark border rule wins over the focus border: only the
            // ring is added.
            Input.into()
        } else {
            Ring.into()
        },
        focus_ring: if destructive {
            Tint(Destructive, if dark { 0.4 } else { 0.2 })
        } else {
            Tint(Ring, 0.5)
        },
        underline_on_hover: variant == "link" && !inline,
        expanded: matches!(variant, "outline" | "ghost").then(|| ButtonPaint {
            fill: Muted.into(),
            text: Foreground.into(),
            border,
        }),
    }
}
