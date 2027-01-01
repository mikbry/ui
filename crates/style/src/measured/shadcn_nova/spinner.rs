//! Generated from the measured spinner of shadcn-nova; do not edit.
//! Source: shadcn-nova/spinner.json, sha256 66e31833efb2cd7c508ec443272aaac9eeb6a445e267ad1a1512e3e0cf28e3cf

use crate::motion::{Animation, Iterations, Keyframe};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Alone,
    Badge,
    Default,
    Field,
    Group,
    Icon,
    IconLg,
    IconSm,
    IconXs,
    Lg,
    Sm,
    Xs,
}

pub const fn root_width(place: Place) -> Option<f32> {
    match place {
        Place::Alone => Some(16.0),
        Place::Badge => Some(12.0),
        Place::Default => Some(16.0),
        Place::Field => None,
        Place::Group => Some(16.0),
        Place::Icon => Some(16.0),
        Place::IconLg => Some(16.0),
        Place::IconSm => Some(16.0),
        Place::IconXs => Some(16.0),
        Place::Lg => Some(16.0),
        Place::Sm => Some(16.0),
        Place::Xs => Some(16.0),
    }
}

pub const fn root_height(place: Place) -> f32 {
    match place {
        Place::Alone => 16.0,
        Place::Badge => 12.0,
        Place::Default => 16.0,
        Place::Field => 16.0,
        Place::Group => 16.0,
        Place::Icon => 16.0,
        Place::IconLg => 16.0,
        Place::IconSm => 16.0,
        Place::IconXs => 16.0,
        Place::Lg => 16.0,
        Place::Sm => 16.0,
        Place::Xs => 16.0,
    }
}

/// The angle in degrees, clockwise. `None` is the element's own: no turn.
pub const ROOT_ANGLE: Animation = Animation {
    duration: Duration::from_millis(1000),
    iterations: Iterations::Infinite,
    keyframes: &[
        Keyframe {
            offset: 0.0,
            value: None,
            easing: [0.0, 0.0, 1.0, 1.0],
        },
        Keyframe {
            offset: 1.0,
            value: Some(360.0),
            easing: [0.0, 0.0, 1.0, 1.0],
        },
    ],
};
