//! Generated from the measured select-trigger of shadcn-nova; do not edit.
//! Source: shadcn-nova/select-trigger.json, sha256 2a06860e829e951b638e7cac416211ec77b562f70e6b60c9ef486554a2a61a55

use crate::element::{Edges, Paint, Radius, Shadow};
use crate::motion::Transition;
use crate::recipe::{Color, Token};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    Default,
    Sm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value {
    Chosen,
    Placeholder,
}

pub const ICON_TEXT_COLOR: Paint = Paint::Themed {
    light: Color::Token(Token::MutedForeground),
    dark: Color::Token(Token::MutedForeground),
};

pub const fn root_height(size: Size) -> f32 {
    match size {
        Size::Default => 32.0,
        Size::Sm => 28.0,
    }
}

pub const fn root_padding(right_to_left: bool) -> Edges {
    match right_to_left {
        false => Edges {
            top: 8.0,
            right: 8.0,
            bottom: 8.0,
            left: 10.0,
        },
        true => Edges {
            top: 8.0,
            right: 10.0,
            bottom: 8.0,
            left: 8.0,
        },
    }
}

pub const ROOT_GAP: f32 = 6.0;

pub const ROOT_LINE_HEIGHT: f32 = 20.0;

pub const fn root_text_color(value: Value, field: bool) -> Paint {
    match (value, field) {
        (Value::Chosen, false) => Paint::Themed {
            light: Color::Token(Token::Foreground),
            dark: Color::Token(Token::Foreground),
        },
        (Value::Chosen, true) => Paint::Themed {
            light: Color::Token(Token::Destructive),
            dark: Color::Token(Token::Destructive),
        },
        (Value::Placeholder, false) => Paint::Themed {
            light: Color::Token(Token::MutedForeground),
            dark: Color::Token(Token::MutedForeground),
        },
        (Value::Placeholder, true) => Paint::Themed {
            light: Color::Token(Token::MutedForeground),
            dark: Color::Token(Token::MutedForeground),
        },
    }
}

pub const ROOT_BORDER_WIDTH: f32 = 1.0;

pub const fn root_border_color(invalid: bool, focus: bool) -> Paint {
    match (invalid, focus) {
        (false, false) => Paint::Themed {
            light: Color::Token(Token::Input),
            dark: Color::Token(Token::Input),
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

pub const fn root_radius(size: Size) -> Radius {
    match size {
        Size::Default => Radius::Px(10.0),
        Size::Sm => Radius::Px(8.0),
    }
}

pub const fn root_fill(hover: bool) -> Paint {
    match hover {
        false => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Tint(Token::Input, 0.3),
        },
        true => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Tint(Token::Input, 0.5),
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

pub const VALUE_GAP: f32 = 6.0;
