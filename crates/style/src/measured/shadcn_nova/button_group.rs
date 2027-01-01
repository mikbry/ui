//! Generated from the measured button-group of shadcn-nova; do not edit.
//! Source: shadcn-nova/button-group.json, sha256 4b5b226ffe35f0b0e9ea852e3f1ea13adf047ca34f7d2427c106a4d8dbf78719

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

pub const fn root_border_width(
    right_to_left: bool,
    position: Position,
    orientation: Orientation,
) -> Edges {
    match (right_to_left, position, orientation) {
        (false, Position::First, Orientation::Horizontal) => Edges {
            top: 1.0,
            right: 1.0,
            bottom: 1.0,
            left: 1.0,
        },
        (false, Position::First, Orientation::Vertical) => Edges {
            top: 1.0,
            right: 1.0,
            bottom: 1.0,
            left: 1.0,
        },
        (false, Position::Last, Orientation::Horizontal) => Edges {
            top: 1.0,
            right: 1.0,
            bottom: 1.0,
            left: 0.0,
        },
        (false, Position::Last, Orientation::Vertical) => Edges {
            top: 0.0,
            right: 1.0,
            bottom: 1.0,
            left: 1.0,
        },
        (false, Position::Middle, Orientation::Horizontal) => Edges {
            top: 1.0,
            right: 1.0,
            bottom: 1.0,
            left: 0.0,
        },
        (false, Position::Middle, Orientation::Vertical) => Edges {
            top: 0.0,
            right: 1.0,
            bottom: 1.0,
            left: 1.0,
        },
        (false, Position::Only, Orientation::Horizontal) => Edges {
            top: 1.0,
            right: 1.0,
            bottom: 1.0,
            left: 1.0,
        },
        (false, Position::Only, Orientation::Vertical) => Edges {
            top: 1.0,
            right: 1.0,
            bottom: 1.0,
            left: 1.0,
        },
        (true, Position::First, Orientation::Horizontal) => Edges {
            top: 1.0,
            right: 1.0,
            bottom: 1.0,
            left: 1.0,
        },
        (true, Position::First, Orientation::Vertical) => Edges {
            top: 1.0,
            right: 1.0,
            bottom: 1.0,
            left: 1.0,
        },
        (true, Position::Last, Orientation::Horizontal) => Edges {
            top: 1.0,
            right: 0.0,
            bottom: 1.0,
            left: 1.0,
        },
        (true, Position::Last, Orientation::Vertical) => Edges {
            top: 0.0,
            right: 1.0,
            bottom: 1.0,
            left: 1.0,
        },
        (true, Position::Middle, Orientation::Horizontal) => Edges {
            top: 1.0,
            right: 0.0,
            bottom: 1.0,
            left: 1.0,
        },
        (true, Position::Middle, Orientation::Vertical) => Edges {
            top: 0.0,
            right: 1.0,
            bottom: 1.0,
            left: 1.0,
        },
        (true, Position::Only, Orientation::Horizontal) => Edges {
            top: 1.0,
            right: 1.0,
            bottom: 1.0,
            left: 1.0,
        },
        (true, Position::Only, Orientation::Vertical) => Edges {
            top: 1.0,
            right: 1.0,
            bottom: 1.0,
            left: 1.0,
        },
    }
}

pub const fn root_radius(
    right_to_left: bool,
    position: Position,
    orientation: Orientation,
) -> Corners {
    match (right_to_left, position, orientation) {
        (false, Position::First, Orientation::Horizontal) => Corners {
            top_left: Radius::Px(10.0),
            top_right: Radius::Px(0.0),
            bottom_right: Radius::Px(0.0),
            bottom_left: Radius::Px(10.0),
        },
        (false, Position::First, Orientation::Vertical) => Corners {
            top_left: Radius::Px(10.0),
            top_right: Radius::Px(10.0),
            bottom_right: Radius::Px(0.0),
            bottom_left: Radius::Px(0.0),
        },
        (false, Position::Last, Orientation::Horizontal) => Corners {
            top_left: Radius::Px(0.0),
            top_right: Radius::Px(10.0),
            bottom_right: Radius::Px(10.0),
            bottom_left: Radius::Px(0.0),
        },
        (false, Position::Last, Orientation::Vertical) => Corners {
            top_left: Radius::Px(0.0),
            top_right: Radius::Px(0.0),
            bottom_right: Radius::Px(10.0),
            bottom_left: Radius::Px(10.0),
        },
        (false, Position::Middle, Orientation::Horizontal) => Corners {
            top_left: Radius::Px(0.0),
            top_right: Radius::Px(0.0),
            bottom_right: Radius::Px(0.0),
            bottom_left: Radius::Px(0.0),
        },
        (false, Position::Middle, Orientation::Vertical) => Corners {
            top_left: Radius::Px(0.0),
            top_right: Radius::Px(0.0),
            bottom_right: Radius::Px(0.0),
            bottom_left: Radius::Px(0.0),
        },
        (false, Position::Only, Orientation::Horizontal) => Corners {
            top_left: Radius::Px(10.0),
            top_right: Radius::Px(10.0),
            bottom_right: Radius::Px(10.0),
            bottom_left: Radius::Px(10.0),
        },
        (false, Position::Only, Orientation::Vertical) => Corners {
            top_left: Radius::Px(10.0),
            top_right: Radius::Px(10.0),
            bottom_right: Radius::Px(10.0),
            bottom_left: Radius::Px(10.0),
        },
        (true, Position::First, Orientation::Horizontal) => Corners {
            top_left: Radius::Px(0.0),
            top_right: Radius::Px(10.0),
            bottom_right: Radius::Px(10.0),
            bottom_left: Radius::Px(0.0),
        },
        (true, Position::First, Orientation::Vertical) => Corners {
            top_left: Radius::Px(10.0),
            top_right: Radius::Px(10.0),
            bottom_right: Radius::Px(0.0),
            bottom_left: Radius::Px(0.0),
        },
        (true, Position::Last, Orientation::Horizontal) => Corners {
            top_left: Radius::Px(10.0),
            top_right: Radius::Px(0.0),
            bottom_right: Radius::Px(0.0),
            bottom_left: Radius::Px(10.0),
        },
        (true, Position::Last, Orientation::Vertical) => Corners {
            top_left: Radius::Px(0.0),
            top_right: Radius::Px(0.0),
            bottom_right: Radius::Px(10.0),
            bottom_left: Radius::Px(10.0),
        },
        (true, Position::Middle, Orientation::Horizontal) => Corners {
            top_left: Radius::Px(0.0),
            top_right: Radius::Px(0.0),
            bottom_right: Radius::Px(0.0),
            bottom_left: Radius::Px(0.0),
        },
        (true, Position::Middle, Orientation::Vertical) => Corners {
            top_left: Radius::Px(0.0),
            top_right: Radius::Px(0.0),
            bottom_right: Radius::Px(0.0),
            bottom_left: Radius::Px(0.0),
        },
        (true, Position::Only, Orientation::Horizontal) => Corners {
            top_left: Radius::Px(10.0),
            top_right: Radius::Px(10.0),
            bottom_right: Radius::Px(10.0),
            bottom_left: Radius::Px(10.0),
        },
        (true, Position::Only, Orientation::Vertical) => Corners {
            top_left: Radius::Px(10.0),
            top_right: Radius::Px(10.0),
            bottom_right: Radius::Px(10.0),
            bottom_left: Radius::Px(10.0),
        },
    }
}
