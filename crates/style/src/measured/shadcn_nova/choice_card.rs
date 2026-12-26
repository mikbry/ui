//! Generated from the measured choice-card of shadcn-nova; do not edit.
//! Source: shadcn-nova/choice-card.json, sha256 ec6a2ac70c33bd6129de52388d94e4294a8ba7a988867defa678f7eb51e9a5df

use crate::element::{Edges, Paint, Radius, Shadow};
use crate::recipe::{Color, Token};

pub const ROOT_PADDING: Edges = Edges {
    top: 10.0,
    right: 10.0,
    bottom: 10.0,
    left: 10.0,
};

pub const ROOT_BORDER_WIDTH: f32 = 1.0;

pub const fn root_border_color(checked: bool, focus: bool) -> Paint {
    match (checked, focus) {
        (false, false) => Paint::Themed {
            light: Color::Token(Token::Border),
            dark: Color::Token(Token::Border),
        },
        (false, true) => Paint::Themed {
            light: Color::Token(Token::Ring),
            dark: Color::Token(Token::Ring),
        },
        (true, false) => Paint::Themed {
            light: Color::Tint(Token::Primary, 0.3),
            dark: Color::Tint(Token::Primary, 0.2),
        },
        (true, true) => Paint::Themed {
            light: Color::Token(Token::Ring),
            dark: Color::Token(Token::Ring),
        },
    }
}

pub const ROOT_RADIUS: Radius = Radius::Px(10.0);

pub const fn root_fill(checked: bool, disabled: bool, hover: bool) -> Paint {
    match (checked, disabled, hover) {
        (false, false, false) => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
        (false, false, true) => Paint::Themed {
            light: Color::Tint(Token::Muted, 0.5),
            dark: Color::Tint(Token::Muted, 0.5),
        },
        (false, true, false) => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
        (false, true, true) => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
        (true, false, false) => Paint::Themed {
            light: Color::Tint(Token::Primary, 0.05),
            dark: Color::Tint(Token::Primary, 0.1),
        },
        (true, false, true) => Paint::Themed {
            light: Color::Tint(Token::Muted, 0.5),
            dark: Color::Tint(Token::Muted, 0.5),
        },
        (true, true, false) => Paint::Themed {
            light: Color::Tint(Token::Primary, 0.05),
            dark: Color::Tint(Token::Primary, 0.1),
        },
        (true, true, true) => Paint::Themed {
            light: Color::Tint(Token::Primary, 0.05),
            dark: Color::Tint(Token::Primary, 0.1),
        },
    }
}

pub const fn root_shadows(focus: bool) -> &'static [Shadow] {
    match focus {
        false => &[],
        true => &[Shadow {
            x: 0.0,
            y: 0.0,
            blur: 0.0,
            spread: 3.0,
            inset: false,
            color: Paint::Themed {
                light: Color::Tint(Token::Ring, 0.5),
                dark: Color::Tint(Token::Ring, 0.5),
            },
        }],
    }
}
