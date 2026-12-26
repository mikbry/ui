//! Generated from the measured switch of shadcn-nova; do not edit.
//! Source: shadcn-nova/switch.json, sha256 1780647efe9ddb672c343697937e35611665d0e044fce0ace3a8b53dd9f0afae

use crate::element::{Edges, Offset, Paint, Radius, Shadow, Translation};
use crate::motion::Transition;
use crate::recipe::{Color, Token};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    Default,
    Sm,
}

pub const HIT_AREA_INSET: Edges = Edges {
    top: -8.0,
    right: -12.0,
    bottom: -8.0,
    left: -12.0,
};

pub const fn root_width(size: Size) -> f32 {
    match size {
        Size::Default => 32.0,
        Size::Sm => 24.0,
    }
}

pub const fn root_height(size: Size) -> f32 {
    match size {
        Size::Default => 18.4,
        Size::Sm => 14.0,
    }
}

pub const ROOT_BORDER_WIDTH: f32 = 1.0;

pub const fn root_border_color(invalid: bool, focus: bool) -> Paint {
    match (invalid, focus) {
        (false, false) => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
        (false, true) => Paint::Themed {
            light: Color::Token(Token::Ring),
            dark: Color::Token(Token::Ring),
        },
        (true, false) => Paint::Themed {
            light: Color::Token(Token::Destructive),
            dark: Color::Tint(Token::Destructive, 0.5),
        },
        (true, true) => Paint::Themed {
            light: Color::Token(Token::Destructive),
            dark: Color::Tint(Token::Destructive, 0.5),
        },
    }
}

pub const ROOT_RADIUS: Radius = Radius::Full;

pub const fn root_fill(checked: bool) -> Paint {
    match checked {
        false => Paint::Themed {
            light: Color::Token(Token::Input),
            dark: Color::Tint(Token::Input, 0.8),
        },
        true => Paint::Themed {
            light: Color::Token(Token::Primary),
            dark: Color::Token(Token::Primary),
        },
    }
}

pub const fn root_shadows(invalid: bool, focus: bool) -> &'static [Shadow] {
    match (invalid, focus) {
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
                light: Color::Tint(Token::Destructive, 0.2),
                dark: Color::Tint(Token::Destructive, 0.4),
            },
        }],
        (true, true) => &[Shadow {
            x: 0.0,
            y: 0.0,
            blur: 0.0,
            spread: 3.0,
            inset: false,
            color: Paint::Themed {
                light: Color::Tint(Token::Destructive, 0.2),
                dark: Color::Tint(Token::Destructive, 0.4),
            },
        }],
    }
}

pub const fn root_opacity(disabled: bool) -> f32 {
    match disabled {
        false => 1.0,
        true => 0.5,
    }
}

pub const ROOT_TRANSITION: Transition = Transition {
    properties: &["all"],
    duration: Duration::from_millis(150),
    delay: Duration::from_millis(0),
    easing: [0.4, 0.0, 0.2, 1.0],
};

pub const fn thumb_width(size: Size) -> f32 {
    match size {
        Size::Default => 16.0,
        Size::Sm => 12.0,
    }
}

pub const fn thumb_height(size: Size) -> f32 {
    match size {
        Size::Default => 16.0,
        Size::Sm => 12.0,
    }
}

pub const THUMB_RADIUS: Radius = Radius::Full;

pub const fn thumb_fill(checked: bool) -> Paint {
    match checked {
        false => Paint::Themed {
            light: Color::Token(Token::Background),
            dark: Color::Token(Token::Foreground),
        },
        true => Paint::Themed {
            light: Color::Token(Token::Background),
            dark: Color::Token(Token::PrimaryForeground),
        },
    }
}

pub const THUMB_SHADOWS: &[Shadow] = &[];

pub const fn thumb_translation(right_to_left: bool, checked: bool) -> Translation {
    match (right_to_left, checked) {
        (false, false) => Translation {
            x: Offset {
                fraction: 0.0,
                px: 0.0,
            },
            y: Offset {
                fraction: 0.0,
                px: 0.0,
            },
        },
        (false, true) => Translation {
            x: Offset {
                fraction: 1.0,
                px: -2.0,
            },
            y: Offset {
                fraction: 0.0,
                px: 0.0,
            },
        },
        (true, false) => Translation {
            x: Offset {
                fraction: 0.0,
                px: 0.0,
            },
            y: Offset {
                fraction: 0.0,
                px: 0.0,
            },
        },
        (true, true) => Translation {
            x: Offset {
                fraction: -1.0,
                px: 2.0,
            },
            y: Offset {
                fraction: 0.0,
                px: 0.0,
            },
        },
    }
}

pub const THUMB_TRANSITION: Transition = Transition {
    properties: &["transform", "translate", "scale", "rotate"],
    duration: Duration::from_millis(150),
    delay: Duration::from_millis(0),
    easing: [0.4, 0.0, 0.2, 1.0],
};
