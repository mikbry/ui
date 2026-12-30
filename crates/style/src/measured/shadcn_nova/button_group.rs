//! Generated from the measured button-group of shadcn-nova; do not edit.
//! Source: shadcn-nova/button-group.json, sha256 3279aa3cf4661c8ef2355db77dae30bdac6f42840bbf30d982772256f5e01020

use crate::element::{Corners, Edges, Radius};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Position {
    First,
    Last,
    Middle,
    Only,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Orientation {
    Horizontal,
    Vertical,
}

pub const fn root_z_index(focus: bool) -> Option<i32> {
    match focus {
        false => None,
        true => Some(10),
    }
}

pub const fn root_border_width(position: Position, orientation: Orientation) -> Edges {
    match (position, orientation) {
        (Position::First, Orientation::Horizontal) => Edges {
            top: 1.0,
            right: 1.0,
            bottom: 1.0,
            left: 1.0,
        },
        (Position::First, Orientation::Vertical) => Edges {
            top: 1.0,
            right: 1.0,
            bottom: 1.0,
            left: 1.0,
        },
        (Position::Last, Orientation::Horizontal) => Edges {
            top: 1.0,
            right: 1.0,
            bottom: 1.0,
            left: 0.0,
        },
        (Position::Last, Orientation::Vertical) => Edges {
            top: 0.0,
            right: 1.0,
            bottom: 1.0,
            left: 1.0,
        },
        (Position::Middle, Orientation::Horizontal) => Edges {
            top: 1.0,
            right: 1.0,
            bottom: 1.0,
            left: 0.0,
        },
        (Position::Middle, Orientation::Vertical) => Edges {
            top: 0.0,
            right: 1.0,
            bottom: 1.0,
            left: 1.0,
        },
        (Position::Only, Orientation::Horizontal) => Edges {
            top: 1.0,
            right: 1.0,
            bottom: 1.0,
            left: 1.0,
        },
        (Position::Only, Orientation::Vertical) => Edges {
            top: 1.0,
            right: 1.0,
            bottom: 1.0,
            left: 1.0,
        },
    }
}

pub const fn root_radius(position: Position, orientation: Orientation) -> Corners {
    match (position, orientation) {
        (Position::First, Orientation::Horizontal) => Corners {
            top_left: Radius::Px(10.0),
            top_right: Radius::Px(0.0),
            bottom_right: Radius::Px(0.0),
            bottom_left: Radius::Px(10.0),
        },
        (Position::First, Orientation::Vertical) => Corners {
            top_left: Radius::Px(10.0),
            top_right: Radius::Px(10.0),
            bottom_right: Radius::Px(0.0),
            bottom_left: Radius::Px(0.0),
        },
        (Position::Last, Orientation::Horizontal) => Corners {
            top_left: Radius::Px(0.0),
            top_right: Radius::Px(10.0),
            bottom_right: Radius::Px(10.0),
            bottom_left: Radius::Px(0.0),
        },
        (Position::Last, Orientation::Vertical) => Corners {
            top_left: Radius::Px(0.0),
            top_right: Radius::Px(0.0),
            bottom_right: Radius::Px(10.0),
            bottom_left: Radius::Px(10.0),
        },
        (Position::Middle, Orientation::Horizontal) => Corners {
            top_left: Radius::Px(0.0),
            top_right: Radius::Px(0.0),
            bottom_right: Radius::Px(0.0),
            bottom_left: Radius::Px(0.0),
        },
        (Position::Middle, Orientation::Vertical) => Corners {
            top_left: Radius::Px(0.0),
            top_right: Radius::Px(0.0),
            bottom_right: Radius::Px(0.0),
            bottom_left: Radius::Px(0.0),
        },
        (Position::Only, Orientation::Horizontal) => Corners {
            top_left: Radius::Px(10.0),
            top_right: Radius::Px(10.0),
            bottom_right: Radius::Px(10.0),
            bottom_left: Radius::Px(10.0),
        },
        (Position::Only, Orientation::Vertical) => Corners {
            top_left: Radius::Px(10.0),
            top_right: Radius::Px(10.0),
            bottom_right: Radius::Px(10.0),
            bottom_left: Radius::Px(10.0),
        },
    }
}
