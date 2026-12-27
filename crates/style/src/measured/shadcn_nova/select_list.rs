//! Generated from the measured select-list of shadcn-nova; do not edit.
//! Source: shadcn-nova/select-list.json, sha256 117b99956d211da6026c626a800c7cb655a0a03bbb8f020a16b1be8095f82929

use crate::element::{Edges, Paint, PartialEdges, Radius, Shadow};
use crate::motion::Transition;
use crate::recipe::{Color, Token};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Chosen,
    Disabled,
    Other,
}

pub const GROUP_PADDING: Edges = Edges {
    top: 4.0,
    right: 4.0,
    bottom: 4.0,
    left: 4.0,
};

pub const GROUP_SCROLL_MARGIN: Edges = Edges {
    top: 4.0,
    right: 0.0,
    bottom: 4.0,
    left: 0.0,
};

pub const HEADING_PADDING: Edges = Edges {
    top: 4.0,
    right: 6.0,
    bottom: 4.0,
    left: 6.0,
};

pub const HEADING_FONT_SIZE: f32 = 12.0;

pub const HEADING_LINE_HEIGHT: f32 = 16.0;

pub const HEADING_TEXT_COLOR: Paint = Paint::Themed {
    light: Color::Token(Token::MutedForeground),
    dark: Color::Token(Token::MutedForeground),
};

pub const fn item_padding(right_to_left: bool) -> Edges {
    match right_to_left {
        false => Edges {
            top: 4.0,
            right: 32.0,
            bottom: 4.0,
            left: 6.0,
        },
        true => Edges {
            top: 4.0,
            right: 6.0,
            bottom: 4.0,
            left: 32.0,
        },
    }
}

pub const ITEM_GAP: f32 = 6.0;

pub const ITEM_FONT_SIZE: f32 = 14.0;

pub const ITEM_LINE_HEIGHT: f32 = 20.0;

pub const fn item_text_color(highlighted: bool) -> Paint {
    match highlighted {
        false => Paint::Themed {
            light: Color::Token(Token::PopoverForeground),
            dark: Color::Token(Token::PopoverForeground),
        },
        true => Paint::Themed {
            light: Color::Token(Token::AccentForeground),
            dark: Color::Token(Token::AccentForeground),
        },
    }
}

pub const ITEM_RADIUS: Radius = Radius::Px(8.0);

pub const fn item_fill(highlighted: bool) -> Paint {
    match highlighted {
        false => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
        true => Paint::Themed {
            light: Color::Token(Token::Accent),
            dark: Color::Token(Token::Accent),
        },
    }
}

pub const fn item_opacity(item: Item) -> f32 {
    match item {
        Item::Chosen => 1.0,
        Item::Disabled => 0.5,
        Item::Other => 1.0,
    }
}

pub const ITEM_CHECK_WIDTH: f32 = 16.0;

pub const ITEM_CHECK_HEIGHT: f32 = 16.0;

pub const fn item_check_inset(right_to_left: bool) -> PartialEdges {
    match right_to_left {
        false => PartialEdges {
            top: None,
            right: Some(8.0),
            bottom: None,
            left: None,
        },
        true => PartialEdges {
            top: None,
            right: None,
            bottom: None,
            left: Some(8.0),
        },
    }
}

pub const ITEM_TEXT_GAP: f32 = 8.0;

pub const PANEL_MIN_WIDTH: f32 = 144.0;

pub const PANEL_TEXT_COLOR: Paint = Paint::Themed {
    light: Color::Token(Token::PopoverForeground),
    dark: Color::Token(Token::PopoverForeground),
};

pub const PANEL_RADIUS: Radius = Radius::Px(10.0);

pub const PANEL_FILL: Paint = Paint::Themed {
    light: Color::Token(Token::Popover),
    dark: Color::Token(Token::Popover),
};

pub const PANEL_SHADOWS: &[Shadow] = &[
    Shadow {
        x: 0.0,
        y: 0.0,
        blur: 0.0,
        spread: 1.0,
        inset: false,
        color: Paint::Themed {
            light: Color::Tint(Token::Foreground, 0.1),
            dark: Color::Tint(Token::Foreground, 0.1),
        },
    },
    Shadow {
        x: 0.0,
        y: 4.0,
        blur: 6.0,
        spread: -1.0,
        inset: false,
        color: Paint::Themed {
            light: Color::Srgba([0, 0, 0], 0.1),
            dark: Color::Srgba([0, 0, 0], 0.1),
        },
    },
    Shadow {
        x: 0.0,
        y: 2.0,
        blur: 4.0,
        spread: -2.0,
        inset: false,
        color: Paint::Themed {
            light: Color::Srgba([0, 0, 0], 0.1),
            dark: Color::Srgba([0, 0, 0], 0.1),
        },
    },
];

pub const PANEL_TRANSITION: Transition = Transition {
    properties: &["all"],
    duration: Duration::from_millis(100),
    delay: Duration::from_millis(0),
    easing: [0.25, 0.1, 0.25, 1.0],
};

pub const SCROLL_DOWN_INSET: PartialEdges = PartialEdges {
    top: None,
    right: None,
    bottom: Some(0.0),
    left: None,
};

pub const SCROLL_DOWN_PADDING: Edges = Edges {
    top: 4.0,
    right: 0.0,
    bottom: 4.0,
    left: 0.0,
};

pub const SCROLL_DOWN_FILL: Paint = Paint::Themed {
    light: Color::Token(Token::Popover),
    dark: Color::Token(Token::Popover),
};

pub const SCROLL_UP_INSET: PartialEdges = PartialEdges {
    top: Some(0.0),
    right: None,
    bottom: None,
    left: None,
};

pub const SCROLL_UP_PADDING: Edges = Edges {
    top: 4.0,
    right: 0.0,
    bottom: 4.0,
    left: 0.0,
};

pub const SCROLL_UP_FILL: Paint = Paint::Themed {
    light: Color::Token(Token::Popover),
    dark: Color::Token(Token::Popover),
};

pub const SEPARATOR_HEIGHT: f32 = 1.0;

pub const SEPARATOR_MARGIN: Edges = Edges {
    top: 4.0,
    right: -4.0,
    bottom: 4.0,
    left: -4.0,
};

pub const SEPARATOR_FILL: Paint = Paint::Themed {
    light: Color::Token(Token::Border),
    dark: Color::Token(Token::Border),
};
