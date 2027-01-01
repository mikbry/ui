//! Generated from the measured badge of shadcn-nova; do not edit.
//! Source: shadcn-nova/badge.json, sha256 4a163274031789f6f50f7edc2804c5400b5621f52b0ba377f6b626fcd649c12e

use crate::element::{Inheritable, Paint, Shadow};
use crate::motion::Transition;
use crate::recipe::{Color, Token};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    Default,
    Destructive,
    Ghost,
    Link,
    Outline,
    Secondary,
}

pub const fn link_underline(variant: Variant, hover: bool) -> bool {
    match (variant, hover) {
        (Variant::Default, false) => false,
        (Variant::Default, true) => false,
        (Variant::Destructive, false) => false,
        (Variant::Destructive, true) => false,
        (Variant::Ghost, false) => false,
        (Variant::Ghost, true) => false,
        (Variant::Link, false) => false,
        (Variant::Link, true) => true,
        (Variant::Outline, false) => false,
        (Variant::Outline, true) => false,
        (Variant::Secondary, false) => false,
        (Variant::Secondary, true) => false,
    }
}

pub const fn link_underline_offset(variant: Variant) -> Option<f32> {
    match variant {
        Variant::Default => None,
        Variant::Destructive => None,
        Variant::Ghost => None,
        Variant::Link => Some(4.0),
        Variant::Outline => None,
        Variant::Secondary => None,
    }
}

pub const fn link_outline_width(focus: bool) -> f32 {
    match focus {
        false => 3.0,
        true => 1.0,
    }
}

pub const fn link_outline_offset(focus: bool) -> f32 {
    match focus {
        false => 0.0,
        true => 1.0,
    }
}

pub const fn link_text_color(variant: Variant, hover: bool) -> Inheritable<Paint> {
    match (variant, hover) {
        (Variant::Default, false) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::PrimaryForeground),
            dark: Color::Token(Token::PrimaryForeground),
        }),
        (Variant::Default, true) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::PrimaryForeground),
            dark: Color::Token(Token::PrimaryForeground),
        }),
        (Variant::Destructive, false) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::Destructive),
            dark: Color::Token(Token::Destructive),
        }),
        (Variant::Destructive, true) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::Destructive),
            dark: Color::Token(Token::Destructive),
        }),
        (Variant::Ghost, false) => Inheritable::Inherited,
        (Variant::Ghost, true) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::MutedForeground),
            dark: Color::Token(Token::MutedForeground),
        }),
        (Variant::Link, false) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::Primary),
            dark: Color::Token(Token::Primary),
        }),
        (Variant::Link, true) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::Primary),
            dark: Color::Token(Token::Primary),
        }),
        (Variant::Outline, false) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::Foreground),
            dark: Color::Token(Token::Foreground),
        }),
        (Variant::Outline, true) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::MutedForeground),
            dark: Color::Token(Token::MutedForeground),
        }),
        (Variant::Secondary, false) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::SecondaryForeground),
            dark: Color::Token(Token::SecondaryForeground),
        }),
        (Variant::Secondary, true) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::SecondaryForeground),
            dark: Color::Token(Token::SecondaryForeground),
        }),
    }
}

pub const fn link_border_color(variant: Variant, invalid: bool, focus: bool) -> Paint {
    match (variant, invalid, focus) {
        (Variant::Default, false, false) => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
        (Variant::Default, false, true) => Paint::Themed {
            light: Color::Token(Token::Ring),
            dark: Color::Token(Token::Ring),
        },
        (Variant::Default, true, false) => Paint::Themed {
            light: Color::Token(Token::Destructive),
            dark: Color::Token(Token::Destructive),
        },
        (Variant::Default, true, true) => Paint::Themed {
            light: Color::Token(Token::Destructive),
            dark: Color::Token(Token::Destructive),
        },
        (Variant::Destructive, false, false) => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
        (Variant::Destructive, false, true) => Paint::Themed {
            light: Color::Token(Token::Ring),
            dark: Color::Token(Token::Ring),
        },
        (Variant::Destructive, true, false) => Paint::Themed {
            light: Color::Token(Token::Destructive),
            dark: Color::Token(Token::Destructive),
        },
        (Variant::Destructive, true, true) => Paint::Themed {
            light: Color::Token(Token::Destructive),
            dark: Color::Token(Token::Destructive),
        },
        (Variant::Ghost, false, false) => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
        (Variant::Ghost, false, true) => Paint::Themed {
            light: Color::Token(Token::Ring),
            dark: Color::Token(Token::Ring),
        },
        (Variant::Ghost, true, false) => Paint::Themed {
            light: Color::Token(Token::Destructive),
            dark: Color::Token(Token::Destructive),
        },
        (Variant::Ghost, true, true) => Paint::Themed {
            light: Color::Token(Token::Destructive),
            dark: Color::Token(Token::Destructive),
        },
        (Variant::Link, false, false) => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
        (Variant::Link, false, true) => Paint::Themed {
            light: Color::Token(Token::Ring),
            dark: Color::Token(Token::Ring),
        },
        (Variant::Link, true, false) => Paint::Themed {
            light: Color::Token(Token::Destructive),
            dark: Color::Token(Token::Destructive),
        },
        (Variant::Link, true, true) => Paint::Themed {
            light: Color::Token(Token::Destructive),
            dark: Color::Token(Token::Destructive),
        },
        (Variant::Outline, false, false) => Paint::Themed {
            light: Color::Token(Token::Border),
            dark: Color::Token(Token::Border),
        },
        (Variant::Outline, false, true) => Paint::Themed {
            light: Color::Token(Token::Ring),
            dark: Color::Token(Token::Ring),
        },
        (Variant::Outline, true, false) => Paint::Themed {
            light: Color::Token(Token::Destructive),
            dark: Color::Token(Token::Destructive),
        },
        (Variant::Outline, true, true) => Paint::Themed {
            light: Color::Token(Token::Destructive),
            dark: Color::Token(Token::Destructive),
        },
        (Variant::Secondary, false, false) => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
        (Variant::Secondary, false, true) => Paint::Themed {
            light: Color::Token(Token::Ring),
            dark: Color::Token(Token::Ring),
        },
        (Variant::Secondary, true, false) => Paint::Themed {
            light: Color::Token(Token::Destructive),
            dark: Color::Token(Token::Destructive),
        },
        (Variant::Secondary, true, true) => Paint::Themed {
            light: Color::Token(Token::Destructive),
            dark: Color::Token(Token::Destructive),
        },
    }
}

pub const fn link_fill(variant: Variant, hover: bool) -> Paint {
    match (variant, hover) {
        (Variant::Default, false) => Paint::Themed {
            light: Color::Token(Token::Primary),
            dark: Color::Token(Token::Primary),
        },
        (Variant::Default, true) => Paint::Themed {
            light: Color::Tint(Token::Primary, 0.8),
            dark: Color::Tint(Token::Primary, 0.8),
        },
        (Variant::Destructive, false) => Paint::Themed {
            light: Color::Tint(Token::Destructive, 0.1),
            dark: Color::Tint(Token::Destructive, 0.2),
        },
        (Variant::Destructive, true) => Paint::Themed {
            light: Color::Tint(Token::Destructive, 0.2),
            dark: Color::Tint(Token::Destructive, 0.2),
        },
        (Variant::Ghost, false) => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
        (Variant::Ghost, true) => Paint::Themed {
            light: Color::Token(Token::Muted),
            dark: Color::Tint(Token::Muted, 0.5),
        },
        (Variant::Link, false) => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
        (Variant::Link, true) => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
        (Variant::Outline, false) => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
        (Variant::Outline, true) => Paint::Themed {
            light: Color::Token(Token::Muted),
            dark: Color::Token(Token::Muted),
        },
        (Variant::Secondary, false) => Paint::Themed {
            light: Color::Token(Token::Secondary),
            dark: Color::Token(Token::Secondary),
        },
        (Variant::Secondary, true) => Paint::Themed {
            light: Color::Tint(Token::Secondary, 0.8),
            dark: Color::Tint(Token::Secondary, 0.8),
        },
    }
}

pub const fn link_shadows(variant: Variant, invalid: bool, focus: bool) -> &'static [Shadow] {
    match (variant, invalid, focus) {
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
        (Variant::Default, true, false) => &[],
        (Variant::Default, true, true) => &[Shadow {
            x: 0.0,
            y: 0.0,
            blur: 0.0,
            spread: 3.0,
            inset: false,
            color: Paint::Themed {
                light: Color::Tint(Token::Destructive, 0.2),
                dark: Color::Tint(Token::Destructive, 0.4),
            },
        }],
        (Variant::Destructive, false, false) => &[],
        (Variant::Destructive, false, true) => &[Shadow {
            x: 0.0,
            y: 0.0,
            blur: 0.0,
            spread: 3.0,
            inset: false,
            color: Paint::Themed {
                light: Color::Tint(Token::Destructive, 0.2),
                dark: Color::Tint(Token::Destructive, 0.4),
            },
        }],
        (Variant::Destructive, true, false) => &[],
        (Variant::Destructive, true, true) => &[Shadow {
            x: 0.0,
            y: 0.0,
            blur: 0.0,
            spread: 3.0,
            inset: false,
            color: Paint::Themed {
                light: Color::Tint(Token::Destructive, 0.2),
                dark: Color::Tint(Token::Destructive, 0.4),
            },
        }],
        (Variant::Ghost, false, false) => &[],
        (Variant::Ghost, false, true) => &[Shadow {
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
        (Variant::Ghost, true, false) => &[],
        (Variant::Ghost, true, true) => &[Shadow {
            x: 0.0,
            y: 0.0,
            blur: 0.0,
            spread: 3.0,
            inset: false,
            color: Paint::Themed {
                light: Color::Tint(Token::Destructive, 0.2),
                dark: Color::Tint(Token::Destructive, 0.4),
            },
        }],
        (Variant::Link, false, false) => &[],
        (Variant::Link, false, true) => &[Shadow {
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
        (Variant::Link, true, false) => &[],
        (Variant::Link, true, true) => &[Shadow {
            x: 0.0,
            y: 0.0,
            blur: 0.0,
            spread: 3.0,
            inset: false,
            color: Paint::Themed {
                light: Color::Tint(Token::Destructive, 0.2),
                dark: Color::Tint(Token::Destructive, 0.4),
            },
        }],
        (Variant::Outline, false, false) => &[],
        (Variant::Outline, false, true) => &[Shadow {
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
        (Variant::Outline, true, false) => &[],
        (Variant::Outline, true, true) => &[Shadow {
            x: 0.0,
            y: 0.0,
            blur: 0.0,
            spread: 3.0,
            inset: false,
            color: Paint::Themed {
                light: Color::Tint(Token::Destructive, 0.2),
                dark: Color::Tint(Token::Destructive, 0.4),
            },
        }],
        (Variant::Secondary, false, false) => &[],
        (Variant::Secondary, false, true) => &[Shadow {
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
        (Variant::Secondary, true, false) => &[],
        (Variant::Secondary, true, true) => &[Shadow {
            x: 0.0,
            y: 0.0,
            blur: 0.0,
            spread: 3.0,
            inset: false,
            color: Paint::Themed {
                light: Color::Tint(Token::Destructive, 0.2),
                dark: Color::Tint(Token::Destructive, 0.4),
            },
        }],
    }
}

pub const LINK_TRANSITION: Transition = Transition {
    properties: &["all"],
    duration: Duration::from_millis(150),
    delay: Duration::from_millis(0),
    easing: [0.4, 0.0, 0.2, 1.0],
};

pub const fn root_underline(variant: Variant, hover: bool) -> bool {
    match (variant, hover) {
        (Variant::Default, false) => false,
        (Variant::Default, true) => false,
        (Variant::Destructive, false) => false,
        (Variant::Destructive, true) => false,
        (Variant::Ghost, false) => false,
        (Variant::Ghost, true) => false,
        (Variant::Link, false) => false,
        (Variant::Link, true) => true,
        (Variant::Outline, false) => false,
        (Variant::Outline, true) => false,
        (Variant::Secondary, false) => false,
        (Variant::Secondary, true) => false,
    }
}

pub const fn root_underline_offset(variant: Variant) -> Option<f32> {
    match variant {
        Variant::Default => None,
        Variant::Destructive => None,
        Variant::Ghost => None,
        Variant::Link => Some(4.0),
        Variant::Outline => None,
        Variant::Secondary => None,
    }
}

pub const fn root_text_color(variant: Variant, hover: bool) -> Inheritable<Paint> {
    match (variant, hover) {
        (Variant::Default, false) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::PrimaryForeground),
            dark: Color::Token(Token::PrimaryForeground),
        }),
        (Variant::Default, true) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::PrimaryForeground),
            dark: Color::Token(Token::PrimaryForeground),
        }),
        (Variant::Destructive, false) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::Destructive),
            dark: Color::Token(Token::Destructive),
        }),
        (Variant::Destructive, true) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::Destructive),
            dark: Color::Token(Token::Destructive),
        }),
        (Variant::Ghost, false) => Inheritable::Inherited,
        (Variant::Ghost, true) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::MutedForeground),
            dark: Color::Token(Token::MutedForeground),
        }),
        (Variant::Link, false) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::Primary),
            dark: Color::Token(Token::Primary),
        }),
        (Variant::Link, true) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::Primary),
            dark: Color::Token(Token::Primary),
        }),
        (Variant::Outline, false) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::Foreground),
            dark: Color::Token(Token::Foreground),
        }),
        (Variant::Outline, true) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::Foreground),
            dark: Color::Token(Token::Foreground),
        }),
        (Variant::Secondary, false) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::SecondaryForeground),
            dark: Color::Token(Token::SecondaryForeground),
        }),
        (Variant::Secondary, true) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::SecondaryForeground),
            dark: Color::Token(Token::SecondaryForeground),
        }),
    }
}

pub const fn root_border_color(variant: Variant, invalid: bool) -> Paint {
    match (variant, invalid) {
        (Variant::Default, false) => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
        (Variant::Default, true) => Paint::Themed {
            light: Color::Token(Token::Destructive),
            dark: Color::Token(Token::Destructive),
        },
        (Variant::Destructive, false) => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
        (Variant::Destructive, true) => Paint::Themed {
            light: Color::Token(Token::Destructive),
            dark: Color::Token(Token::Destructive),
        },
        (Variant::Ghost, false) => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
        (Variant::Ghost, true) => Paint::Themed {
            light: Color::Token(Token::Destructive),
            dark: Color::Token(Token::Destructive),
        },
        (Variant::Link, false) => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
        (Variant::Link, true) => Paint::Themed {
            light: Color::Token(Token::Destructive),
            dark: Color::Token(Token::Destructive),
        },
        (Variant::Outline, false) => Paint::Themed {
            light: Color::Token(Token::Border),
            dark: Color::Token(Token::Border),
        },
        (Variant::Outline, true) => Paint::Themed {
            light: Color::Token(Token::Destructive),
            dark: Color::Token(Token::Destructive),
        },
        (Variant::Secondary, false) => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
        (Variant::Secondary, true) => Paint::Themed {
            light: Color::Token(Token::Destructive),
            dark: Color::Token(Token::Destructive),
        },
    }
}

pub const fn root_fill(variant: Variant, hover: bool) -> Paint {
    match (variant, hover) {
        (Variant::Default, false) => Paint::Themed {
            light: Color::Token(Token::Primary),
            dark: Color::Token(Token::Primary),
        },
        (Variant::Default, true) => Paint::Themed {
            light: Color::Token(Token::Primary),
            dark: Color::Token(Token::Primary),
        },
        (Variant::Destructive, false) => Paint::Themed {
            light: Color::Tint(Token::Destructive, 0.1),
            dark: Color::Tint(Token::Destructive, 0.2),
        },
        (Variant::Destructive, true) => Paint::Themed {
            light: Color::Tint(Token::Destructive, 0.1),
            dark: Color::Tint(Token::Destructive, 0.2),
        },
        (Variant::Ghost, false) => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
        (Variant::Ghost, true) => Paint::Themed {
            light: Color::Token(Token::Muted),
            dark: Color::Tint(Token::Muted, 0.5),
        },
        (Variant::Link, false) => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
        (Variant::Link, true) => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
        (Variant::Outline, false) => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
        (Variant::Outline, true) => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
        (Variant::Secondary, false) => Paint::Themed {
            light: Color::Token(Token::Secondary),
            dark: Color::Token(Token::Secondary),
        },
        (Variant::Secondary, true) => Paint::Themed {
            light: Color::Token(Token::Secondary),
            dark: Color::Token(Token::Secondary),
        },
    }
}

pub const ROOT_TRANSITION: Transition = Transition {
    properties: &["all"],
    duration: Duration::from_millis(150),
    delay: Duration::from_millis(0),
    easing: [0.4, 0.0, 0.2, 1.0],
};
