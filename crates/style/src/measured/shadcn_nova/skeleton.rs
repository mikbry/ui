//! Generated from the measured skeleton of shadcn-nova; do not edit.
//! Source: shadcn-nova/skeleton.json, sha256 77514d7b25ac7155ef07a7568c205f1f75123639e603fce81a88dfc68a4e29f7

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
            value: None,
            easing: [0.4, 0.0, 0.6, 1.0],
        },
        Keyframe {
            offset: 0.5,
            value: Some(0.5),
            easing: [0.4, 0.0, 0.6, 1.0],
        },
        Keyframe {
            offset: 1.0,
            value: None,
            easing: [0.4, 0.0, 0.6, 1.0],
        },
    ],
};
