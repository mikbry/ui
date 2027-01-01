//! Generated from the measured button-link-size of shadcn-nova; do not edit.
//! Source: shadcn-nova/button-link-size.json, sha256 4953510e3b84059e3ff626654acc5bcca92e5838eb9618e1367ee0afa693d745

use crate::element::{Edges, Radius, ScaledRadius};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    Default,
    Icon,
    IconLg,
    IconSm,
    IconXs,
    Lg,
    Sm,
    Xs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    End,
    None,
    Start,
}

pub const ICON_WIDTH: f32 = 16.0;

pub const ICON_HEIGHT: f32 = 16.0;

pub const fn root_width(size: Size) -> Option<f32> {
    match size {
        Size::Default => None,
        Size::Icon => Some(32.0),
        Size::IconLg => Some(36.0),
        Size::IconSm => Some(28.0),
        Size::IconXs => Some(24.0),
        Size::Lg => None,
        Size::Sm => None,
        Size::Xs => None,
    }
}

pub const fn root_height(size: Size) -> f32 {
    match size {
        Size::Default => 32.0,
        Size::Icon => 32.0,
        Size::IconLg => 36.0,
        Size::IconSm => 28.0,
        Size::IconXs => 24.0,
        Size::Lg => 36.0,
        Size::Sm => 28.0,
        Size::Xs => 24.0,
    }
}

pub const fn root_padding(right_to_left: bool, size: Size, icon: Icon) -> Edges {
    match (right_to_left, size, icon) {
        (false, Size::Default, Icon::End) => Edges {
            top: 0.0,
            right: 8.0,
            bottom: 0.0,
            left: 10.0,
        },
        (false, Size::Default, Icon::None) => Edges {
            top: 0.0,
            right: 10.0,
            bottom: 0.0,
            left: 10.0,
        },
        (false, Size::Default, Icon::Start) => Edges {
            top: 0.0,
            right: 10.0,
            bottom: 0.0,
            left: 8.0,
        },
        (false, Size::Icon, Icon::End) => Edges {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        },
        (false, Size::Icon, Icon::None) => Edges {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        },
        (false, Size::Icon, Icon::Start) => Edges {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        },
        (false, Size::IconLg, Icon::End) => Edges {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        },
        (false, Size::IconLg, Icon::None) => Edges {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        },
        (false, Size::IconLg, Icon::Start) => Edges {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        },
        (false, Size::IconSm, Icon::End) => Edges {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        },
        (false, Size::IconSm, Icon::None) => Edges {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        },
        (false, Size::IconSm, Icon::Start) => Edges {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        },
        (false, Size::IconXs, Icon::End) => Edges {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        },
        (false, Size::IconXs, Icon::None) => Edges {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        },
        (false, Size::IconXs, Icon::Start) => Edges {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        },
        (false, Size::Lg, Icon::End) => Edges {
            top: 0.0,
            right: 8.0,
            bottom: 0.0,
            left: 10.0,
        },
        (false, Size::Lg, Icon::None) => Edges {
            top: 0.0,
            right: 10.0,
            bottom: 0.0,
            left: 10.0,
        },
        (false, Size::Lg, Icon::Start) => Edges {
            top: 0.0,
            right: 10.0,
            bottom: 0.0,
            left: 8.0,
        },
        (false, Size::Sm, Icon::End) => Edges {
            top: 0.0,
            right: 6.0,
            bottom: 0.0,
            left: 10.0,
        },
        (false, Size::Sm, Icon::None) => Edges {
            top: 0.0,
            right: 10.0,
            bottom: 0.0,
            left: 10.0,
        },
        (false, Size::Sm, Icon::Start) => Edges {
            top: 0.0,
            right: 10.0,
            bottom: 0.0,
            left: 6.0,
        },
        (false, Size::Xs, Icon::End) => Edges {
            top: 0.0,
            right: 6.0,
            bottom: 0.0,
            left: 8.0,
        },
        (false, Size::Xs, Icon::None) => Edges {
            top: 0.0,
            right: 8.0,
            bottom: 0.0,
            left: 8.0,
        },
        (false, Size::Xs, Icon::Start) => Edges {
            top: 0.0,
            right: 8.0,
            bottom: 0.0,
            left: 6.0,
        },
        (true, Size::Default, Icon::End) => Edges {
            top: 0.0,
            right: 10.0,
            bottom: 0.0,
            left: 8.0,
        },
        (true, Size::Default, Icon::None) => Edges {
            top: 0.0,
            right: 10.0,
            bottom: 0.0,
            left: 10.0,
        },
        (true, Size::Default, Icon::Start) => Edges {
            top: 0.0,
            right: 8.0,
            bottom: 0.0,
            left: 10.0,
        },
        (true, Size::Icon, Icon::End) => Edges {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        },
        (true, Size::Icon, Icon::None) => Edges {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        },
        (true, Size::Icon, Icon::Start) => Edges {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        },
        (true, Size::IconLg, Icon::End) => Edges {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        },
        (true, Size::IconLg, Icon::None) => Edges {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        },
        (true, Size::IconLg, Icon::Start) => Edges {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        },
        (true, Size::IconSm, Icon::End) => Edges {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        },
        (true, Size::IconSm, Icon::None) => Edges {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        },
        (true, Size::IconSm, Icon::Start) => Edges {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        },
        (true, Size::IconXs, Icon::End) => Edges {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        },
        (true, Size::IconXs, Icon::None) => Edges {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        },
        (true, Size::IconXs, Icon::Start) => Edges {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        },
        (true, Size::Lg, Icon::End) => Edges {
            top: 0.0,
            right: 10.0,
            bottom: 0.0,
            left: 8.0,
        },
        (true, Size::Lg, Icon::None) => Edges {
            top: 0.0,
            right: 10.0,
            bottom: 0.0,
            left: 10.0,
        },
        (true, Size::Lg, Icon::Start) => Edges {
            top: 0.0,
            right: 8.0,
            bottom: 0.0,
            left: 10.0,
        },
        (true, Size::Sm, Icon::End) => Edges {
            top: 0.0,
            right: 10.0,
            bottom: 0.0,
            left: 6.0,
        },
        (true, Size::Sm, Icon::None) => Edges {
            top: 0.0,
            right: 10.0,
            bottom: 0.0,
            left: 10.0,
        },
        (true, Size::Sm, Icon::Start) => Edges {
            top: 0.0,
            right: 6.0,
            bottom: 0.0,
            left: 10.0,
        },
        (true, Size::Xs, Icon::End) => Edges {
            top: 0.0,
            right: 8.0,
            bottom: 0.0,
            left: 6.0,
        },
        (true, Size::Xs, Icon::None) => Edges {
            top: 0.0,
            right: 8.0,
            bottom: 0.0,
            left: 8.0,
        },
        (true, Size::Xs, Icon::Start) => Edges {
            top: 0.0,
            right: 6.0,
            bottom: 0.0,
            left: 8.0,
        },
    }
}

pub const fn root_gap(size: Size) -> f32 {
    match size {
        Size::Default => 6.0,
        Size::Icon => 0.0,
        Size::IconLg => 0.0,
        Size::IconSm => 0.0,
        Size::IconXs => 0.0,
        Size::Lg => 6.0,
        Size::Sm => 4.0,
        Size::Xs => 4.0,
    }
}

pub const fn root_font_size(size: Size) -> f32 {
    match size {
        Size::Default => 14.0,
        Size::Icon => 14.0,
        Size::IconLg => 14.0,
        Size::IconSm => 14.0,
        Size::IconXs => 14.0,
        Size::Lg => 14.0,
        Size::Sm => 12.8,
        Size::Xs => 12.0,
    }
}

pub const fn root_line_height(size: Size) -> f32 {
    match size {
        Size::Default => 20.0,
        Size::Icon => 20.0,
        Size::IconLg => 20.0,
        Size::IconSm => 20.0,
        Size::IconXs => 20.0,
        Size::Lg => 20.0,
        Size::Sm => 18.29,
        Size::Xs => 16.0,
    }
}

pub const ROOT_FONT_WEIGHT: f32 = 500.0;

pub const ROOT_BORDER_WIDTH: f32 = 1.0;

pub const ROOT_RADIUS: Radius = Radius::Px(10.0);

pub const ROOT_RADIUS_SOURCE: Option<ScaledRadius> = Some(ScaledRadius {
    factor: 1.0,
    max: None,
});
