//! Generated from the measured select-motion of shadcn-nova; do not edit.
//! Source: shadcn-nova/select-motion.json, sha256 48d2abcbfc67178b0fdd40731af206236ee97e562d2acdc332bbc15e290adc46

use crate::motion::{Animation, Iterations, Keyframe};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Bottom,
    InlineEnd,
    InlineStart,
    Left,
    Right,
    Top,
}

pub const fn panel_enter_opacity(align: bool) -> Option<Animation> {
    match align {
        false => Some(Animation {
            duration: Duration::from_millis(100),
            iterations: Iterations::Count(1.0),
            keyframes: &[
                Keyframe {
                    offset: 0.0,
                    value: Some(0.0),
                    easing: [0.25, 0.1, 0.25, 1.0],
                },
                Keyframe {
                    offset: 1.0,
                    value: None,
                    easing: [0.25, 0.1, 0.25, 1.0],
                },
            ],
        }),
        true => None,
    }
}

pub const fn panel_enter_scale(align: bool) -> Option<Animation> {
    match align {
        false => Some(Animation {
            duration: Duration::from_millis(100),
            iterations: Iterations::Count(1.0),
            keyframes: &[
                Keyframe {
                    offset: 0.0,
                    value: Some(0.95),
                    easing: [0.25, 0.1, 0.25, 1.0],
                },
                Keyframe {
                    offset: 1.0,
                    value: None,
                    easing: [0.25, 0.1, 0.25, 1.0],
                },
            ],
        }),
        true => None,
    }
}

pub const fn panel_enter_translate_x(align: bool, side: Side) -> Option<Animation> {
    match (align, side) {
        (false, Side::Bottom) => None,
        (false, Side::InlineEnd) => Some(Animation {
            duration: Duration::from_millis(100),
            iterations: Iterations::Count(1.0),
            keyframes: &[
                Keyframe {
                    offset: 0.0,
                    value: Some(-8.0),
                    easing: [0.25, 0.1, 0.25, 1.0],
                },
                Keyframe {
                    offset: 1.0,
                    value: None,
                    easing: [0.25, 0.1, 0.25, 1.0],
                },
            ],
        }),
        (false, Side::InlineStart) => Some(Animation {
            duration: Duration::from_millis(100),
            iterations: Iterations::Count(1.0),
            keyframes: &[
                Keyframe {
                    offset: 0.0,
                    value: Some(8.0),
                    easing: [0.25, 0.1, 0.25, 1.0],
                },
                Keyframe {
                    offset: 1.0,
                    value: None,
                    easing: [0.25, 0.1, 0.25, 1.0],
                },
            ],
        }),
        (false, Side::Left) => Some(Animation {
            duration: Duration::from_millis(100),
            iterations: Iterations::Count(1.0),
            keyframes: &[
                Keyframe {
                    offset: 0.0,
                    value: Some(8.0),
                    easing: [0.25, 0.1, 0.25, 1.0],
                },
                Keyframe {
                    offset: 1.0,
                    value: None,
                    easing: [0.25, 0.1, 0.25, 1.0],
                },
            ],
        }),
        (false, Side::Right) => Some(Animation {
            duration: Duration::from_millis(100),
            iterations: Iterations::Count(1.0),
            keyframes: &[
                Keyframe {
                    offset: 0.0,
                    value: Some(-8.0),
                    easing: [0.25, 0.1, 0.25, 1.0],
                },
                Keyframe {
                    offset: 1.0,
                    value: None,
                    easing: [0.25, 0.1, 0.25, 1.0],
                },
            ],
        }),
        (false, Side::Top) => None,
        (true, Side::Bottom) => None,
        (true, Side::InlineEnd) => None,
        (true, Side::InlineStart) => None,
        (true, Side::Left) => None,
        (true, Side::Right) => None,
        (true, Side::Top) => None,
    }
}

pub const fn panel_enter_translate_y(align: bool, side: Side) -> Option<Animation> {
    match (align, side) {
        (false, Side::Bottom) => Some(Animation {
            duration: Duration::from_millis(100),
            iterations: Iterations::Count(1.0),
            keyframes: &[
                Keyframe {
                    offset: 0.0,
                    value: Some(-8.0),
                    easing: [0.25, 0.1, 0.25, 1.0],
                },
                Keyframe {
                    offset: 1.0,
                    value: None,
                    easing: [0.25, 0.1, 0.25, 1.0],
                },
            ],
        }),
        (false, Side::InlineEnd) => None,
        (false, Side::InlineStart) => None,
        (false, Side::Left) => None,
        (false, Side::Right) => None,
        (false, Side::Top) => Some(Animation {
            duration: Duration::from_millis(100),
            iterations: Iterations::Count(1.0),
            keyframes: &[
                Keyframe {
                    offset: 0.0,
                    value: Some(8.0),
                    easing: [0.25, 0.1, 0.25, 1.0],
                },
                Keyframe {
                    offset: 1.0,
                    value: None,
                    easing: [0.25, 0.1, 0.25, 1.0],
                },
            ],
        }),
        (true, Side::Bottom) => None,
        (true, Side::InlineEnd) => None,
        (true, Side::InlineStart) => None,
        (true, Side::Left) => None,
        (true, Side::Right) => None,
        (true, Side::Top) => None,
    }
}

pub const fn panel_leave_opacity(align: bool) -> Option<Animation> {
    match align {
        false => Some(Animation {
            duration: Duration::from_millis(100),
            iterations: Iterations::Count(1.0),
            keyframes: &[
                Keyframe {
                    offset: 0.0,
                    value: None,
                    easing: [0.25, 0.1, 0.25, 1.0],
                },
                Keyframe {
                    offset: 1.0,
                    value: Some(0.0),
                    easing: [0.25, 0.1, 0.25, 1.0],
                },
            ],
        }),
        true => None,
    }
}

pub const fn panel_leave_scale(align: bool) -> Option<Animation> {
    match align {
        false => Some(Animation {
            duration: Duration::from_millis(100),
            iterations: Iterations::Count(1.0),
            keyframes: &[
                Keyframe {
                    offset: 0.0,
                    value: None,
                    easing: [0.25, 0.1, 0.25, 1.0],
                },
                Keyframe {
                    offset: 1.0,
                    value: Some(0.95),
                    easing: [0.25, 0.1, 0.25, 1.0],
                },
            ],
        }),
        true => None,
    }
}
