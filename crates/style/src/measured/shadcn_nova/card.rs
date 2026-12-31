//! Generated from the measured card of shadcn-nova; do not edit.
//! Source: shadcn-nova/card.json, sha256 5b6237c4a94194b1589b325b7030b8ab06bedba8cba50e5e663e1e33b18a935b

use crate::element::{Corners, Edges, Paint, Radius, Shadow};
use crate::recipe::{Color, Token};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    Default,
    Sm,
}

/// Multiples of [`root_card_spacing_length`].
pub const CONTENT_PADDING_SCALE: Edges = Edges {
    top: 0.0,
    right: 1.0,
    bottom: 0.0,
    left: 1.0,
};

pub const COVER_RADIUS: Corners = Corners {
    top_left: Radius::Px(14.0),
    top_right: Radius::Px(14.0),
    bottom_right: Radius::Px(0.0),
    bottom_left: Radius::Px(0.0),
};

pub const DESCRIPTION_FONT_SIZE: f32 = 14.0;

pub const DESCRIPTION_LINE_HEIGHT: f32 = 20.0;

pub const DESCRIPTION_TEXT_COLOR: Paint = Paint::Themed {
    light: Color::Token(Token::MutedForeground),
    dark: Color::Token(Token::MutedForeground),
};

/// Multiples of [`root_card_spacing_length`].
pub const FOOTER_PADDING_SCALE: Edges = Edges {
    top: 1.0,
    right: 1.0,
    bottom: 1.0,
    left: 1.0,
};

pub const FOOTER_BORDER_WIDTH: Edges = Edges {
    top: 1.0,
    right: 0.0,
    bottom: 0.0,
    left: 0.0,
};

pub const FOOTER_BORDER_COLOR: Paint = Paint::Themed {
    light: Color::Token(Token::Border),
    dark: Color::Token(Token::Border),
};

pub const FOOTER_RADIUS: Corners = Corners {
    top_left: Radius::Px(0.0),
    top_right: Radius::Px(0.0),
    bottom_right: Radius::Px(14.0),
    bottom_left: Radius::Px(14.0),
};

pub const FOOTER_FILL: Paint = Paint::Themed {
    light: Color::Tint(Token::Muted, 0.5),
    dark: Color::Tint(Token::Muted, 0.5),
};

/// Multiples of [`root_card_spacing_length`].
pub const HEADER_PADDING_SCALE: Edges = Edges {
    top: 0.0,
    right: 1.0,
    bottom: 0.0,
    left: 1.0,
};

pub const HEADER_GAP: f32 = 4.0;

pub const HEADER_RADIUS: Corners = Corners {
    top_left: Radius::Px(14.0),
    top_right: Radius::Px(14.0),
    bottom_right: Radius::Px(0.0),
    bottom_left: Radius::Px(0.0),
};

/// Multiples of [`root_card_spacing_length`].
pub const fn root_padding_scale(footer: bool, cover: bool) -> Edges {
    match (footer, cover) {
        (false, false) => Edges {
            top: 1.0,
            right: 0.0,
            bottom: 1.0,
            left: 0.0,
        },
        (false, true) => Edges {
            top: 0.0,
            right: 0.0,
            bottom: 1.0,
            left: 0.0,
        },
        (true, false) => Edges {
            top: 1.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        },
        (true, true) => Edges {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        },
    }
}

/// Multiples of [`root_card_spacing_length`].
pub const ROOT_GAP_SCALE: f32 = 1.0;

pub const ROOT_FONT_SIZE: f32 = 14.0;

pub const ROOT_LINE_HEIGHT: f32 = 20.0;

pub const ROOT_TEXT_COLOR: Paint = Paint::Themed {
    light: Color::Token(Token::CardForeground),
    dark: Color::Token(Token::CardForeground),
};

pub const ROOT_RADIUS: Radius = Radius::Px(14.0);

pub const ROOT_FILL: Paint = Paint::Themed {
    light: Color::Token(Token::Card),
    dark: Color::Token(Token::Card),
};

pub const ROOT_SHADOWS: &[Shadow] = &[Shadow {
    x: 0.0,
    y: 0.0,
    blur: 0.0,
    spread: 1.0,
    inset: false,
    color: Paint::Themed {
        light: Color::Tint(Token::Foreground, 0.1),
        dark: Color::Tint(Token::Foreground, 0.1),
    },
}];

pub const fn root_card_spacing_length(size: Size) -> f32 {
    match size {
        Size::Default => 16.0,
        Size::Sm => 12.0,
    }
}

pub const fn title_font_size(size: Size) -> f32 {
    match size {
        Size::Default => 16.0,
        Size::Sm => 14.0,
    }
}

pub const fn title_line_height(size: Size) -> f32 {
    match size {
        Size::Default => 22.0,
        Size::Sm => 19.25,
    }
}

pub const TITLE_FONT_WEIGHT: f32 = 500.0;
