//! Generated from the measured slider of shadcn-nova; do not edit.
//! Source: shadcn-nova/slider.json, sha256 8724e223c5aeb9bdfb339bd2b23b9a372bd50bd71b0e61c03f378e4253bab35d

use crate::element::{Edges, Paint, Radius, Shadow};
use crate::motion::Transition;
use crate::recipe::{Color, Token};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Orientation {
    Horizontal,
    Vertical,
}

pub const fn control_min_height(orientation: Orientation) -> Option<f32> {
    match orientation {
        Orientation::Horizontal => None,
        Orientation::Vertical => Some(160.0),
    }
}

pub const fn control_opacity(disabled: bool) -> f32 {
    match disabled {
        false => 1.0,
        true => 0.5,
    }
}

pub const HIT_AREA_INSET: Edges = Edges {
    top: -8.0,
    right: -8.0,
    bottom: -8.0,
    left: -8.0,
};

pub const fn range_width(orientation: Orientation) -> Option<f32> {
    match orientation {
        Orientation::Horizontal => None,
        Orientation::Vertical => Some(4.0),
    }
}

pub const fn range_height(orientation: Orientation) -> Option<f32> {
    match orientation {
        Orientation::Horizontal => Some(4.0),
        Orientation::Vertical => None,
    }
}

pub const RANGE_FILL: Paint = Paint::Themed {
    light: Color::Token(Token::Primary),
    dark: Color::Token(Token::Primary),
};

pub const THUMB_WIDTH: f32 = 12.0;

pub const THUMB_HEIGHT: f32 = 12.0;

pub const THUMB_BORDER_WIDTH: f32 = 1.0;

pub const THUMB_BORDER_COLOR: Paint = Paint::Themed {
    light: Color::Token(Token::Ring),
    dark: Color::Token(Token::Ring),
};

pub const THUMB_RADIUS: Radius = Radius::Full;

pub const THUMB_FILL: Paint = Paint::Themed {
    light: Color::Srgba([255, 255, 255], 1.0),
    dark: Color::Srgba([255, 255, 255], 1.0),
};

pub const fn thumb_shadows(hover: bool, pressed: bool) -> &'static [Shadow] {
    match (hover, pressed) {
        (false, false) => &[],
        (false, true) => &[Shadow {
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
        (true, false) => &[Shadow {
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
        (true, true) => &[Shadow {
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

pub const THUMB_TRANSITION: Transition = Transition {
    properties: &["color", "box-shadow"],
    duration: Duration::from_millis(150),
    delay: Duration::from_millis(0),
    easing: [0.4, 0.0, 0.2, 1.0],
};

pub const fn track_width(orientation: Orientation) -> Option<f32> {
    match orientation {
        Orientation::Horizontal => None,
        Orientation::Vertical => Some(4.0),
    }
}

pub const fn track_height(orientation: Orientation) -> Option<f32> {
    match orientation {
        Orientation::Horizontal => Some(4.0),
        Orientation::Vertical => None,
    }
}

pub const TRACK_RADIUS: Radius = Radius::Full;

pub const TRACK_FILL: Paint = Paint::Themed {
    light: Color::Token(Token::Muted),
    dark: Color::Token(Token::Muted),
};
