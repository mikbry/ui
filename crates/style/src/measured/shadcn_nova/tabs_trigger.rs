//! Generated from the measured tabs-trigger of shadcn-nova; do not edit.
//! Source: shadcn-nova/tabs-trigger.json, sha256 356b62026750348a9cba2ad2d1d86d8fbe817e4a27237fda2241434c27e2e12f

use crate::element::{Edges, Paint, PartialEdges, Radius, Shadow};
use crate::motion::Transition;
use crate::recipe::{Color, Token};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    InlineEnd,
    InlineStart,
    None,
    Plain,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    Default,
    Line,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Orientation {
    Horizontal,
    Vertical,
}

pub const fn root_padding(right_to_left: bool, icon: Icon) -> Edges {
    match (right_to_left, icon) {
        (false, Icon::InlineEnd) => Edges {
            top: 2.0,
            right: 4.0,
            bottom: 2.0,
            left: 6.0,
        },
        (false, Icon::InlineStart) => Edges {
            top: 2.0,
            right: 6.0,
            bottom: 2.0,
            left: 4.0,
        },
        (false, Icon::None) => Edges {
            top: 2.0,
            right: 6.0,
            bottom: 2.0,
            left: 6.0,
        },
        (false, Icon::Plain) => Edges {
            top: 2.0,
            right: 6.0,
            bottom: 2.0,
            left: 6.0,
        },
        (true, Icon::InlineEnd) => Edges {
            top: 2.0,
            right: 6.0,
            bottom: 2.0,
            left: 4.0,
        },
        (true, Icon::InlineStart) => Edges {
            top: 2.0,
            right: 4.0,
            bottom: 2.0,
            left: 6.0,
        },
        (true, Icon::None) => Edges {
            top: 2.0,
            right: 6.0,
            bottom: 2.0,
            left: 6.0,
        },
        (true, Icon::Plain) => Edges {
            top: 2.0,
            right: 6.0,
            bottom: 2.0,
            left: 6.0,
        },
    }
}

pub const ROOT_GAP: f32 = 6.0;

pub const ROOT_FONT_SIZE: f32 = 14.0;

pub const ROOT_LINE_HEIGHT: f32 = 20.0;

pub const ROOT_FONT_WEIGHT: f32 = 500.0;

pub const fn root_text_color(selected: bool, hover: bool) -> Paint {
    match (selected, hover) {
        (false, false) => Paint::Themed {
            light: Color::Tint(Token::Foreground, 0.6),
            dark: Color::Token(Token::MutedForeground),
        },
        (false, true) => Paint::Themed {
            light: Color::Token(Token::Foreground),
            dark: Color::Token(Token::Foreground),
        },
        (true, false) => Paint::Themed {
            light: Color::Token(Token::Foreground),
            dark: Color::Token(Token::Foreground),
        },
        (true, true) => Paint::Themed {
            light: Color::Token(Token::Foreground),
            dark: Color::Token(Token::Foreground),
        },
    }
}

pub const ROOT_BORDER_WIDTH: f32 = 1.0;

pub const fn root_border_color(variant: Variant, selected: bool, focus: bool) -> Paint {
    match (variant, selected, focus) {
        (Variant::Default, false, false) => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
        (Variant::Default, false, true) => Paint::Themed {
            light: Color::Token(Token::Ring),
            dark: Color::Token(Token::Ring),
        },
        (Variant::Default, true, false) => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Token(Token::Input),
        },
        (Variant::Default, true, true) => Paint::Themed {
            light: Color::Token(Token::Ring),
            dark: Color::Token(Token::Input),
        },
        (Variant::Line, false, false) => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
        (Variant::Line, false, true) => Paint::Themed {
            light: Color::Token(Token::Ring),
            dark: Color::Token(Token::Ring),
        },
        (Variant::Line, true, false) => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
        (Variant::Line, true, true) => Paint::Themed {
            light: Color::Token(Token::Ring),
            dark: Color::Transparent,
        },
    }
}

pub const ROOT_RADIUS: Radius = Radius::Px(8.0);

pub const fn root_fill(variant: Variant, selected: bool) -> Paint {
    match (variant, selected) {
        (Variant::Default, false) => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
        (Variant::Default, true) => Paint::Themed {
            light: Color::Token(Token::Background),
            dark: Color::Tint(Token::Input, 0.3),
        },
        (Variant::Line, false) => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
        (Variant::Line, true) => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
    }
}

pub const fn root_shadows(variant: Variant, selected: bool, focus: bool) -> &'static [Shadow] {
    match (variant, selected, focus) {
        (Variant::Default, false, false) => &[],
        (Variant::Default, false, true) => &[Shadow {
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
        (Variant::Default, true, false) => &[
            Shadow {
                x: 0.0,
                y: 1.0,
                blur: 3.0,
                spread: 0.0,
                inset: false,
                color: Paint::Themed {
                    light: Color::Srgba([0, 0, 0], 0.1),
                    dark: Color::Srgba([0, 0, 0], 0.1),
                },
            },
            Shadow {
                x: 0.0,
                y: 1.0,
                blur: 2.0,
                spread: -1.0,
                inset: false,
                color: Paint::Themed {
                    light: Color::Srgba([0, 0, 0], 0.1),
                    dark: Color::Srgba([0, 0, 0], 0.1),
                },
            },
        ],
        (Variant::Default, true, true) => &[
            Shadow {
                x: 0.0,
                y: 0.0,
                blur: 0.0,
                spread: 3.0,
                inset: false,
                color: Paint::Themed {
                    light: Color::Tint(Token::Ring, 0.5),
                    dark: Color::Tint(Token::Ring, 0.5),
                },
            },
            Shadow {
                x: 0.0,
                y: 1.0,
                blur: 3.0,
                spread: 0.0,
                inset: false,
                color: Paint::Themed {
                    light: Color::Srgba([0, 0, 0], 0.1),
                    dark: Color::Srgba([0, 0, 0], 0.1),
                },
            },
            Shadow {
                x: 0.0,
                y: 1.0,
                blur: 2.0,
                spread: -1.0,
                inset: false,
                color: Paint::Themed {
                    light: Color::Srgba([0, 0, 0], 0.1),
                    dark: Color::Srgba([0, 0, 0], 0.1),
                },
            },
        ],
        (Variant::Line, false, false) => &[],
        (Variant::Line, false, true) => &[Shadow {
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
        (Variant::Line, true, false) => &[],
        (Variant::Line, true, true) => &[Shadow {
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

pub const fn root_opacity(disabled: bool) -> f32 {
    match disabled {
        false => 1.0,
        true => 0.5,
    }
}

pub const fn root_outline_style(focus: bool) -> &'static str {
    match focus {
        false => "none",
        true => "solid",
    }
}

pub const fn root_outline_width(focus: bool) -> f32 {
    match focus {
        false => 3.0,
        true => 1.0,
    }
}

pub const fn root_outline_color(focus: bool) -> Paint {
    match focus {
        false => Paint::Themed {
            light: Color::Tint(Token::Ring, 0.5),
            dark: Color::Tint(Token::Ring, 0.5),
        },
        true => Paint::Themed {
            light: Color::Token(Token::Ring),
            dark: Color::Token(Token::Ring),
        },
    }
}

pub const ROOT_TRANSITION: Transition = Transition {
    properties: &["all"],
    duration: Duration::from_millis(150),
    delay: Duration::from_millis(0),
    easing: [0.4, 0.0, 0.2, 1.0],
};

pub const fn underline_width(orientation: Orientation) -> Option<f32> {
    match orientation {
        Orientation::Horizontal => None,
        Orientation::Vertical => Some(2.0),
    }
}

pub const fn underline_height(orientation: Orientation) -> Option<f32> {
    match orientation {
        Orientation::Horizontal => Some(2.0),
        Orientation::Vertical => None,
    }
}

pub const fn underline_inset(right_to_left: bool, orientation: Orientation) -> PartialEdges {
    match (right_to_left, orientation) {
        (false, Orientation::Horizontal) => PartialEdges {
            top: None,
            right: Some(0.0),
            bottom: Some(-5.0),
            left: Some(0.0),
        },
        (false, Orientation::Vertical) => PartialEdges {
            top: Some(0.0),
            right: Some(-4.0),
            bottom: Some(0.0),
            left: None,
        },
        (true, Orientation::Horizontal) => PartialEdges {
            top: None,
            right: Some(0.0),
            bottom: Some(-5.0),
            left: Some(0.0),
        },
        (true, Orientation::Vertical) => PartialEdges {
            top: Some(0.0),
            right: None,
            bottom: Some(0.0),
            left: Some(-4.0),
        },
    }
}

pub const UNDERLINE_FILL: Paint = Paint::Themed {
    light: Color::Token(Token::Foreground),
    dark: Color::Token(Token::Foreground),
};

pub const fn underline_opacity(variant: Variant, selected: bool) -> f32 {
    match (variant, selected) {
        (Variant::Default, false) => 0.0,
        (Variant::Default, true) => 0.0,
        (Variant::Line, false) => 0.0,
        (Variant::Line, true) => 1.0,
    }
}

pub const UNDERLINE_TRANSITION: Transition = Transition {
    properties: &["opacity"],
    duration: Duration::from_millis(150),
    delay: Duration::from_millis(0),
    easing: [0.4, 0.0, 0.2, 1.0],
};
