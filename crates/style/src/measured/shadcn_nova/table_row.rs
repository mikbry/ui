//! Generated from the measured table-row of shadcn-nova; do not edit.
//! Source: shadcn-nova/table-row.json, sha256 7ca227281cd4476c5c882a205f03772e85c6eb4bf3253079280716163dd7349c

use crate::element::{Edges, Paint};
use crate::motion::Transition;
use crate::recipe::{Color, Token};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Body,
    Footer,
    Header,
}

pub const FOOTER_FONT_WEIGHT: f32 = 500.0;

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

pub const FOOTER_FILL: Paint = Paint::Themed {
    light: Color::Tint(Token::Muted, 0.5),
    dark: Color::Tint(Token::Muted, 0.5),
};

pub const fn row_border_width(section: Section, last: bool) -> Edges {
    match (section, last) {
        (Section::Body, false) => Edges {
            top: 0.0,
            right: 0.0,
            bottom: 1.0,
            left: 0.0,
        },
        (Section::Body, true) => Edges {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        },
        (Section::Footer, false) => Edges {
            top: 0.0,
            right: 0.0,
            bottom: 1.0,
            left: 0.0,
        },
        (Section::Footer, true) => Edges {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        },
        (Section::Header, false) => Edges {
            top: 0.0,
            right: 0.0,
            bottom: 1.0,
            left: 0.0,
        },
        (Section::Header, true) => Edges {
            top: 0.0,
            right: 0.0,
            bottom: 1.0,
            left: 0.0,
        },
    }
}

pub const ROW_BORDER_COLOR: Paint = Paint::Themed {
    light: Color::Token(Token::Border),
    dark: Color::Token(Token::Border),
};

pub const fn row_fill(selected: bool, open: bool, hover: bool) -> Paint {
    match (selected, open, hover) {
        (false, false, false) => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
        (false, false, true) => Paint::Themed {
            light: Color::Tint(Token::Muted, 0.5),
            dark: Color::Tint(Token::Muted, 0.5),
        },
        (false, true, false) => Paint::Themed {
            light: Color::Tint(Token::Muted, 0.5),
            dark: Color::Tint(Token::Muted, 0.5),
        },
        (false, true, true) => Paint::Themed {
            light: Color::Tint(Token::Muted, 0.5),
            dark: Color::Tint(Token::Muted, 0.5),
        },
        (true, false, false) => Paint::Themed {
            light: Color::Token(Token::Muted),
            dark: Color::Token(Token::Muted),
        },
        (true, false, true) => Paint::Themed {
            light: Color::Token(Token::Muted),
            dark: Color::Token(Token::Muted),
        },
        (true, true, false) => Paint::Themed {
            light: Color::Token(Token::Muted),
            dark: Color::Token(Token::Muted),
        },
        (true, true, true) => Paint::Themed {
            light: Color::Token(Token::Muted),
            dark: Color::Token(Token::Muted),
        },
    }
}

pub const ROW_TRANSITION: Transition = Transition {
    properties: &[
        "color",
        "background-color",
        "border-color",
        "outline-color",
        "text-decoration-color",
        "fill",
        "stroke",
        "--tw-gradient-from",
        "--tw-gradient-via",
        "--tw-gradient-to",
    ],
    duration: Duration::from_millis(150),
    delay: Duration::from_millis(0),
    easing: [0.4, 0.0, 0.2, 1.0],
};
