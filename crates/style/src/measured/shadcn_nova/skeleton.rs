//! Generated from the measured skeleton of shadcn-nova; do not edit.
//! Source: shadcn-nova/skeleton.json, sha256 5983a4aa58a291906a76eb1a49546f287479cb0e30db2a14b2da12a3352a9613

use crate::element::{Paint, Surface};
use crate::motion::{Animation, Iterations, Keyframe};
use crate::recipe::{Color, Token};
use std::time::Duration;

pub const ROOT_SURFACE: Surface = Surface {
    fill: Paint::Themed {
        light: Color::Token(Token::Muted),
        dark: Color::Token(Token::Muted),
    },
    radius: 8.0,
    stroke: None,
};

pub const ROOT_OPACITY: Animation = Animation {
    duration: Duration::from_millis(2000),
    iterations: Iterations::Infinite,
    keyframes: &[
        Keyframe {
            offset: 0.0,
            value: 1.0,
            easing: [0.4, 0.0, 0.6, 1.0],
        },
        Keyframe {
            offset: 0.5,
            value: 0.5,
            easing: [0.4, 0.0, 0.6, 1.0],
        },
        Keyframe {
            offset: 1.0,
            value: 1.0,
            easing: [0.4, 0.0, 0.6, 1.0],
        },
    ],
};
