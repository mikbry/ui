//! Content recipes for a conversation thread.
use crate::element::{Outline, Paint, Paragraph, Surface};
use crate::recipe::{Color, Token};

#[derive(Clone, Copy)]
pub enum Tone {
    Primary,
    Secondary,
    Muted,
    Tinted,
    Outline,
    Ghost,
    Destructive,
}

pub struct BubbleRecipe {
    pub root: &'static str,
    pub content: &'static str,
    pub text: &'static str,
    pub max_percent: u8,
    pub surface: Surface,
    pub ink: Paint,
    pub padding: u32,
    pub inline_padding: u32,
    pub paragraph: Paragraph,
    pub paragraph_gap: u32,
    pub badge: &'static str,
    pub badge_surface: Surface,
    pub badge_outline: Outline,
    pub badge_padding: u32,
    pub badge_inline_padding: u32,
    pub badge_inset: f32,
    pub badge_outside: f32,
}

pub fn bubble(tone: Tone) -> BubbleRecipe {
    use Tone::*;
    let (fill, ink) = match tone {
        Primary => (Paint::Primary, Paint::PrimaryForeground),
        Secondary => (Paint::Secondary, Paint::SecondaryForeground),
        Muted => (Paint::Muted, Paint::Foreground),
        Tinted => (
            Paint::PrimaryTone {
                light: 0.93,
                dark: 0.30,
                chroma_scale: 0.4,
            },
            Paint::Foreground,
        ),
        Outline => (Paint::Background, Paint::Foreground),
        Ghost => (Paint::ForegroundTint(0.), Paint::Foreground),
        Destructive => (
            Paint::DestructiveTint {
                light: 0.1,
                dark: 0.2,
            },
            Paint::Destructive,
        ),
    };
    let ghost = matches!(tone, Ghost);
    BubbleRecipe {
        root: "flex flex-col min-w-0",
        content: "flex flex-col min-w-0 wrap-anywhere",
        text: "text-sm",
        max_percent: if ghost { 100 } else { 80 },
        surface: Surface {
            fill,
            radius: if ghost { 0. } else { 24. },
            stroke: matches!(tone, Outline).then_some((Paint::Border, 1.)),
        },
        ink,
        padding: if ghost { 0 } else { 11 },
        inline_padding: if ghost { 0 } else { 13 },
        paragraph_gap: 8,
        paragraph: Paragraph {
            line_height_em: 1.625,
            balance: false,
        },
        badge: "flex items-center justify-center shrink-0",
        badge_surface: Surface {
            fill: Paint::Muted,
            radius: 999.,
            stroke: None,
        },
        badge_outline: crate::element::Outline {
            color: Paint::Background,
            width: 3.,
        },
        badge_padding: 2,
        badge_inline_padding: 6,
        badge_inset: 12.,
        badge_outside: 0.75,
    }
}

/// An attachment card with a trigger, under the pointer.
pub const CARD_HOVER_FILL: Paint = Paint::Themed {
    light: Color::Tint(Token::Muted, 0.5),
    dark: Color::Tint(Token::Muted, 0.5),
};

/// A tinted bubble that is a button, under the pointer.
pub const TINTED_HOVER_FILL: Paint = Paint::PrimaryTone {
    light: 0.88,
    dark: 0.35,
    chroma_scale: 0.5,
};

pub struct AttachmentRecipe {
    pub preview_padding: u32,
    pub preview: &'static str,
    pub image: &'static str,
    pub row: &'static str,
    pub media: &'static str,
    pub column: &'static str,
    pub actions: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub surface: Surface,
    pub tile: Surface,
    pub padding: u32,
    pub gap: u32,
    pub icon_size: u32,
    pub max_percent: u8,
}

pub fn attachment() -> AttachmentRecipe {
    AttachmentRecipe {
        preview_padding: 8,
        preview: "flex flex-col shrink-0 w-24",
        image: "w-20 h-20",
        row: "flex items-center min-w-0",
        media: "flex items-center justify-center shrink-0 w-10 h-10",
        column: "flex flex-col min-w-0 wrap-anywhere",
        actions: "flex items-center shrink-0",
        title: "text-sm leading-tight font-medium",
        description: "text-xs text-muted-foreground",
        surface: Surface {
            fill: Paint::Background,
            radius: 16.,
            stroke: Some((Paint::Border, 1.)),
        },
        tile: Surface {
            fill: Paint::Muted,
            radius: 8.,
            stroke: None,
        },
        padding: 9,
        gap: 8,
        icon_size: 16,
        max_percent: 100,
    }
}

#[cfg(test)]
mod hover_tests {
    use super::*;

    #[test]
    fn a_card_hover_is_half_the_muted_token_in_both_themes() {
        let half = Color::Tint(Token::Muted, 0.5);
        assert_eq!(
            CARD_HOVER_FILL,
            Paint::Themed {
                light: half,
                dark: half
            }
        );
    }
}
