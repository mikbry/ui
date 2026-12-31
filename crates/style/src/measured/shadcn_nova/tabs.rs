//! Generated from the measured tabs of shadcn-nova; do not edit.
//! Source: shadcn-nova/tabs.json, sha256 2e8fcb7d9f052c0c8de69dbe58b6a6b319a3da20d212a4ef94086b5526581637

use crate::element::{Edges, Paint, Radius};
use crate::recipe::{Color, Token};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Orientation {
    Horizontal,
    Vertical,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    Default,
    Line,
}

pub const fn list_height(orientation: Orientation) -> Option<f32> {
    match orientation {
        Orientation::Horizontal => Some(32.0),
        Orientation::Vertical => None,
    }
}

pub const LIST_PADDING: Edges = Edges {
    top: 3.0,
    right: 3.0,
    bottom: 3.0,
    left: 3.0,
};

pub const fn list_gap(variant: Variant) -> f32 {
    match variant {
        Variant::Default => 0.0,
        Variant::Line => 4.0,
    }
}

pub const LIST_TEXT_COLOR: Paint = Paint::Themed {
    light: Color::Token(Token::MutedForeground),
    dark: Color::Token(Token::MutedForeground),
};

pub const fn list_radius(variant: Variant) -> Radius {
    match variant {
        Variant::Default => Radius::Px(10.0),
        Variant::Line => Radius::Px(0.0),
    }
}

pub const fn list_fill(variant: Variant) -> Paint {
    match variant {
        Variant::Default => Paint::Themed {
            light: Color::Token(Token::Muted),
            dark: Color::Token(Token::Muted),
        },
        Variant::Line => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
    }
}

pub const PANEL_FONT_SIZE: f32 = 14.0;

pub const PANEL_LINE_HEIGHT: f32 = 20.0;

pub const PANEL_OUTLINE_STYLE: &str = "none";

pub const ROOT_GAP: f32 = 8.0;
