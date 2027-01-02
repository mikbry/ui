//! Labeled single-choice fields. All sizes are logical pixels.
use crate::element::{Outline, Paint, PaintMotion, Paragraph, Surface};
use crate::recipe::{Color, Token};

pub const STACK: &str = "flex flex-col gap-2";
pub const FIELDSET: &str = "w-full flex flex-col gap-3";
pub const CAPTION: &str = "w-full flex flex-col";
/// A compact legend's 6 px, less the 4 px by which a description that is last
/// but one stands nearer, as in a Field set.
pub const CAPTION_GAP: u32 = 2;
pub const FIELDSET_WIDTH: u32 = 320;
pub const CARD_WIDTH: u32 = 384;
pub const CARD_PADDING: u32 = 11;
pub const ROW: &str = "flex items-center gap-2 shrink-0";
pub const SIMPLE: &str = "flex items-center gap-3 shrink-0";
pub const DESCRIBED: &str = "flex items-start gap-2 shrink-0";
pub const LABELS: &str = "flex flex-col";
pub const TITLE: &str = "text-sm font-medium";
pub const DESCRIPTION_GAP: u32 = 2;
pub fn label(simple: bool, medium: bool, invalid: bool) -> &'static str {
    if simple {
        return if invalid {
            "text-sm leading-none font-medium text-destructive"
        } else {
            crate::label::label().class
        };
    }
    match (medium, invalid) {
        (true, true) => "text-sm font-medium text-destructive",
        (false, true) => "text-sm text-destructive",
        (true, false) => TITLE,
        (false, false) => "text-sm",
    }
}
pub const DESCRIPTION: &str = "text-sm text-muted-foreground";
pub const INDICATOR: &str = "flex items-center justify-center w-4 h-4 shrink-0";
pub const MARK: &str = "w-2 h-2 shrink-0";
pub const DISABLED_OPACITY: f32 = 0.5;
pub const fn rhythm(line_height_em: f32) -> Paragraph {
    Paragraph {
        line_height_em,
        balance: false,
    }
}
pub const LEGEND: Paragraph = rhythm(20. / 14.);
pub fn label_rhythm(simple: bool, card: bool) -> Paragraph {
    if simple {
        SHORT
    } else if card {
        LEGEND
    } else {
        NORMAL
    }
}
pub const SHORT: Paragraph = rhythm(1.);
pub const NORMAL: Paragraph = rhythm(1.375);
pub const BODY: Paragraph = rhythm(1.5);
pub const DOT: Surface = Surface {
    fill: Paint::PrimaryForeground,
    radius: 4.,
    stroke: None,
};
pub const ERROR: Outline = Outline {
    width: 3.,
    color: Paint::DestructiveTint {
        light: 0.2,
        dark: 0.4,
    },
};
pub fn disabled() -> PaintMotion {
    PaintMotion {
        opacity: DISABLED_OPACITY,
        ..Default::default()
    }
}
pub fn indicator(checked: bool, invalid: bool) -> Surface {
    let border = if checked {
        Paint::Primary
    } else if invalid {
        Paint::DestructiveTint {
            light: 1.,
            dark: 0.5,
        }
    } else {
        Paint::InputTint(1.)
    };
    Surface {
        fill: if checked {
            Paint::Primary
        } else {
            Paint::Themed {
                light: Color::Transparent,
                dark: Color::Tint(Token::Input, 0.3),
            }
        },
        radius: 8.,
        stroke: Some((border, 1.)),
    }
}
pub fn card(checked: bool) -> Surface {
    Surface {
        radius: 10.,
        fill: if checked {
            Paint::Themed {
                light: Color::Tint(Token::Primary, 0.05),
                dark: Color::Tint(Token::Primary, 0.1),
            }
        } else {
            Paint::ForegroundTint(0.)
        },
        stroke: Some((
            if checked {
                Paint::Themed {
                    light: Color::Tint(Token::Primary, 0.3),
                    dark: Color::Tint(Token::Primary, 0.2),
                }
            } else {
                Paint::Border
            },
            1.,
        )),
    }
}
