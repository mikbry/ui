//! Generated from the measured badge-size of shadcn-nova; do not edit.
//! Source: shadcn-nova/badge-size.json, sha256 793b236ec67a130bd7932709752e3de73ff93f06941ea2c8724f7b3765dde364

use crate::element::{Edges, Radius, ScaledRadius};

pub const ICON_END_WIDTH: f32 = 12.0;

pub const ICON_END_HEIGHT: f32 = 12.0;

pub const ICON_START_WIDTH: f32 = 12.0;

pub const ICON_START_HEIGHT: f32 = 12.0;

pub const ROOT_HEIGHT: f32 = 20.0;

pub const fn root_padding(right_to_left: bool, start: bool, end: bool) -> Edges {
    match (right_to_left, start, end) {
        (false, false, false) => Edges {
            top: 2.0,
            right: 8.0,
            bottom: 2.0,
            left: 8.0,
        },
        (false, false, true) => Edges {
            top: 2.0,
            right: 6.0,
            bottom: 2.0,
            left: 8.0,
        },
        (false, true, false) => Edges {
            top: 2.0,
            right: 8.0,
            bottom: 2.0,
            left: 6.0,
        },
        (false, true, true) => Edges {
            top: 2.0,
            right: 6.0,
            bottom: 2.0,
            left: 6.0,
        },
        (true, false, false) => Edges {
            top: 2.0,
            right: 8.0,
            bottom: 2.0,
            left: 8.0,
        },
        (true, false, true) => Edges {
            top: 2.0,
            right: 8.0,
            bottom: 2.0,
            left: 6.0,
        },
        (true, true, false) => Edges {
            top: 2.0,
            right: 6.0,
            bottom: 2.0,
            left: 8.0,
        },
        (true, true, true) => Edges {
            top: 2.0,
            right: 6.0,
            bottom: 2.0,
            left: 6.0,
        },
    }
}

pub const ROOT_GAP: f32 = 4.0;

pub const ROOT_FONT_SIZE: f32 = 12.0;

pub const ROOT_LINE_HEIGHT: f32 = 16.0;

pub const ROOT_FONT_WEIGHT: f32 = 500.0;

pub const ROOT_BORDER_WIDTH: f32 = 1.0;

pub const ROOT_RADIUS: Radius = Radius::Px(26.0);

pub const ROOT_RADIUS_SOURCE: Option<ScaledRadius> = Some(ScaledRadius {
    factor: 2.6,
    max: None,
});
