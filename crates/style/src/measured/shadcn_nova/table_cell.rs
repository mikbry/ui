//! Generated from the measured table-cell of shadcn-nova; do not edit.
//! Source: shadcn-nova/table-cell.json, sha256 d9efd6f608d12ac0e4f7054e51420996ec9d621b48098bd87ba3ac0e5873decc

use crate::element::{Edges, Paint};
use crate::recipe::{Color, Token};

pub const CAPTION_MARGIN: Edges = Edges {
    top: 16.0,
    right: 0.0,
    bottom: 0.0,
    left: 0.0,
};

pub const CAPTION_FONT_SIZE: f32 = 14.0;

pub const CAPTION_LINE_HEIGHT: f32 = 20.0;

pub const CAPTION_TEXT_COLOR: Paint = Paint::Themed {
    light: Color::Token(Token::MutedForeground),
    dark: Color::Token(Token::MutedForeground),
};

pub const fn cell_padding(checkbox: bool) -> Edges {
    match checkbox {
        false => Edges {
            top: 8.0,
            right: 8.0,
            bottom: 8.0,
            left: 8.0,
        },
        true => Edges {
            top: 8.0,
            right: 0.0,
            bottom: 8.0,
            left: 8.0,
        },
    }
}

pub const HEAD_HEIGHT: f32 = 40.0;

pub const fn head_padding(checkbox: bool) -> Edges {
    match checkbox {
        false => Edges {
            top: 0.0,
            right: 8.0,
            bottom: 0.0,
            left: 8.0,
        },
        true => Edges {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 8.0,
        },
    }
}

pub const HEAD_FONT_WEIGHT: f32 = 500.0;

pub const HEAD_TEXT_COLOR: Paint = Paint::Themed {
    light: Color::Token(Token::Foreground),
    dark: Color::Token(Token::Foreground),
};

pub const TABLE_FONT_SIZE: f32 = 14.0;

pub const TABLE_LINE_HEIGHT: f32 = 20.0;
