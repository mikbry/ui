//! Generated from the measured button of shadcn-nova; do not edit.
//! Source: shadcn-nova/button.json, sha256 7ab9a48726f7709f6c4e0f3d5ecda9d717d888c0a231bfa5a3f6324cb8c323c0

use crate::element::{Inheritable, Offset, Paint, Shadow, Translation};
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

pub const ROOT_BACKGROUND_CLIP: &str = "padding-box";

pub const fn root_text_color(variant: Variant, expanded: bool, hover: bool) -> Inheritable<Paint> {
    match (variant, expanded, hover) {
        (Variant::Default, false, false) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::PrimaryForeground),
            dark: Color::Token(Token::PrimaryForeground),
        }),
        (Variant::Default, false, true) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::PrimaryForeground),
            dark: Color::Token(Token::PrimaryForeground),
        }),
        (Variant::Default, true, false) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::PrimaryForeground),
            dark: Color::Token(Token::PrimaryForeground),
        }),
        (Variant::Default, true, true) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::PrimaryForeground),
            dark: Color::Token(Token::PrimaryForeground),
        }),
        (Variant::Destructive, false, false) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::Destructive),
            dark: Color::Token(Token::Destructive),
        }),
        (Variant::Destructive, false, true) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::Destructive),
            dark: Color::Token(Token::Destructive),
        }),
        (Variant::Destructive, true, false) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::Destructive),
            dark: Color::Token(Token::Destructive),
        }),
        (Variant::Destructive, true, true) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::Destructive),
            dark: Color::Token(Token::Destructive),
        }),
        (Variant::Ghost, false, false) => Inheritable::Inherited,
        (Variant::Ghost, false, true) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::Foreground),
            dark: Color::Token(Token::Foreground),
        }),
        (Variant::Ghost, true, false) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::Foreground),
            dark: Color::Token(Token::Foreground),
        }),
        (Variant::Ghost, true, true) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::Foreground),
            dark: Color::Token(Token::Foreground),
        }),
        (Variant::Link, false, false) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::Primary),
            dark: Color::Token(Token::Primary),
        }),
        (Variant::Link, false, true) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::Primary),
            dark: Color::Token(Token::Primary),
        }),
        (Variant::Link, true, false) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::Primary),
            dark: Color::Token(Token::Primary),
        }),
        (Variant::Link, true, true) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::Primary),
            dark: Color::Token(Token::Primary),
        }),
        (Variant::Outline, false, false) => Inheritable::Inherited,
        (Variant::Outline, false, true) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::Foreground),
            dark: Color::Token(Token::Foreground),
        }),
        (Variant::Outline, true, false) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::Foreground),
            dark: Color::Token(Token::Foreground),
        }),
        (Variant::Outline, true, true) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::Foreground),
            dark: Color::Token(Token::Foreground),
        }),
        (Variant::Secondary, false, false) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::SecondaryForeground),
            dark: Color::Token(Token::SecondaryForeground),
        }),
        (Variant::Secondary, false, true) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::SecondaryForeground),
            dark: Color::Token(Token::SecondaryForeground),
        }),
        (Variant::Secondary, true, false) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::SecondaryForeground),
            dark: Color::Token(Token::SecondaryForeground),
        }),
        (Variant::Secondary, true, true) => Inheritable::Own(Paint::Themed {
            light: Color::Token(Token::SecondaryForeground),
            dark: Color::Token(Token::SecondaryForeground),
        }),
    }
}

pub const fn root_border_color(variant: Variant, invalid: bool, focus: bool) -> Paint {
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
            dark: Color::Tint(Token::Destructive, 0.5),
        },
        (Variant::Default, true, true) => Paint::Themed {
            light: Color::Token(Token::Destructive),
            dark: Color::Tint(Token::Destructive, 0.5),
        },
        (Variant::Destructive, false, false) => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
        (Variant::Destructive, false, true) => Paint::Themed {
            light: Color::Tint(Token::Destructive, 0.4),
            dark: Color::Tint(Token::Destructive, 0.4),
        },
        (Variant::Destructive, true, false) => Paint::Themed {
            light: Color::Token(Token::Destructive),
            dark: Color::Tint(Token::Destructive, 0.5),
        },
        (Variant::Destructive, true, true) => Paint::Themed {
            light: Color::Token(Token::Destructive),
            dark: Color::Tint(Token::Destructive, 0.5),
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
            dark: Color::Tint(Token::Destructive, 0.5),
        },
        (Variant::Ghost, true, true) => Paint::Themed {
            light: Color::Token(Token::Destructive),
            dark: Color::Tint(Token::Destructive, 0.5),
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
            dark: Color::Tint(Token::Destructive, 0.5),
        },
        (Variant::Link, true, true) => Paint::Themed {
            light: Color::Token(Token::Destructive),
            dark: Color::Tint(Token::Destructive, 0.5),
        },
        (Variant::Outline, false, false) => Paint::Themed {
            light: Color::Token(Token::Border),
            dark: Color::Token(Token::Input),
        },
        (Variant::Outline, false, true) => Paint::Themed {
            light: Color::Token(Token::Ring),
            dark: Color::Token(Token::Input),
        },
        (Variant::Outline, true, false) => Paint::Themed {
            light: Color::Token(Token::Destructive),
            dark: Color::Tint(Token::Destructive, 0.5),
        },
        (Variant::Outline, true, true) => Paint::Themed {
            light: Color::Token(Token::Destructive),
            dark: Color::Tint(Token::Destructive, 0.5),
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
            dark: Color::Tint(Token::Destructive, 0.5),
        },
        (Variant::Secondary, true, true) => Paint::Themed {
            light: Color::Token(Token::Destructive),
            dark: Color::Tint(Token::Destructive, 0.5),
        },
    }
}

pub const fn root_fill(variant: Variant, expanded: bool, hover: bool) -> Paint {
    match (variant, expanded, hover) {
        (Variant::Default, false, false) => Paint::Themed {
            light: Color::Token(Token::Primary),
            dark: Color::Token(Token::Primary),
        },
        (Variant::Default, false, true) => Paint::Themed {
            light: Color::Tint(Token::Primary, 0.8),
            dark: Color::Tint(Token::Primary, 0.8),
        },
        (Variant::Default, true, false) => Paint::Themed {
            light: Color::Token(Token::Primary),
            dark: Color::Token(Token::Primary),
        },
        (Variant::Default, true, true) => Paint::Themed {
            light: Color::Tint(Token::Primary, 0.8),
            dark: Color::Tint(Token::Primary, 0.8),
        },
        (Variant::Destructive, false, false) => Paint::Themed {
            light: Color::Tint(Token::Destructive, 0.1),
            dark: Color::Tint(Token::Destructive, 0.2),
        },
        (Variant::Destructive, false, true) => Paint::Themed {
            light: Color::Tint(Token::Destructive, 0.2),
            dark: Color::Tint(Token::Destructive, 0.3),
        },
        (Variant::Destructive, true, false) => Paint::Themed {
            light: Color::Tint(Token::Destructive, 0.1),
            dark: Color::Tint(Token::Destructive, 0.2),
        },
        (Variant::Destructive, true, true) => Paint::Themed {
            light: Color::Tint(Token::Destructive, 0.2),
            dark: Color::Tint(Token::Destructive, 0.3),
        },
        (Variant::Ghost, false, false) => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
        (Variant::Ghost, false, true) => Paint::Themed {
            light: Color::Token(Token::Muted),
            dark: Color::Tint(Token::Muted, 0.5),
        },
        (Variant::Ghost, true, false) => Paint::Themed {
            light: Color::Token(Token::Muted),
            dark: Color::Token(Token::Muted),
        },
        (Variant::Ghost, true, true) => Paint::Themed {
            light: Color::Token(Token::Muted),
            dark: Color::Tint(Token::Muted, 0.5),
        },
        (Variant::Link, false, false) => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
        (Variant::Link, false, true) => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
        (Variant::Link, true, false) => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
        (Variant::Link, true, true) => Paint::Themed {
            light: Color::Transparent,
            dark: Color::Transparent,
        },
        (Variant::Outline, false, false) => Paint::Themed {
            light: Color::Token(Token::Background),
            dark: Color::Tint(Token::Input, 0.3),
        },
        (Variant::Outline, false, true) => Paint::Themed {
            light: Color::Token(Token::Muted),
            dark: Color::Tint(Token::Input, 0.5),
        },
        (Variant::Outline, true, false) => Paint::Themed {
            light: Color::Token(Token::Muted),
            dark: Color::Tint(Token::Input, 0.3),
        },
        (Variant::Outline, true, true) => Paint::Themed {
            light: Color::Token(Token::Muted),
            dark: Color::Tint(Token::Input, 0.5),
        },
        (Variant::Secondary, false, false) => Paint::Themed {
            light: Color::Token(Token::Secondary),
            dark: Color::Token(Token::Secondary),
        },
        (Variant::Secondary, false, true) => Paint::Themed {
            light: Color::Mix(Token::Secondary, Token::Foreground, 0.05),
            dark: Color::Mix(Token::Secondary, Token::Foreground, 0.05),
        },
        (Variant::Secondary, true, false) => Paint::Themed {
            light: Color::Token(Token::Secondary),
            dark: Color::Token(Token::Secondary),
        },
        (Variant::Secondary, true, true) => Paint::Themed {
            light: Color::Token(Token::Secondary),
            dark: Color::Token(Token::Secondary),
        },
    }
}

pub const fn root_shadows(variant: Variant, invalid: bool, focus: bool) -> &'static [Shadow] {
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
        (Variant::Default, true, false) => &[Shadow {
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
        (Variant::Destructive, true, false) => &[Shadow {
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
        (Variant::Ghost, true, false) => &[Shadow {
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
        (Variant::Link, true, false) => &[Shadow {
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
        (Variant::Outline, true, false) => &[Shadow {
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
        (Variant::Secondary, true, false) => &[Shadow {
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

pub const fn root_opacity(disabled: bool) -> f32 {
    match disabled {
        false => 1.0,
        true => 0.5,
    }
}

pub const fn root_translation(popup: bool, pressed: bool) -> Translation {
    match (popup, pressed) {
        (false, false) => Translation {
            x: Offset {
                fraction: 0.0,
                px: 0.0,
            },
            y: Offset {
                fraction: 0.0,
                px: 0.0,
            },
        },
        (false, true) => Translation {
            x: Offset {
                fraction: 0.0,
                px: 0.0,
            },
            y: Offset {
                fraction: 0.0,
                px: 1.0,
            },
        },
        (true, false) => Translation {
            x: Offset {
                fraction: 0.0,
                px: 0.0,
            },
            y: Offset {
                fraction: 0.0,
                px: 0.0,
            },
        },
        (true, true) => Translation {
            x: Offset {
                fraction: 0.0,
                px: 0.0,
            },
            y: Offset {
                fraction: 0.0,
                px: 0.0,
            },
        },
    }
}

pub const ROOT_TRANSITION: Transition = Transition {
    properties: &["all"],
    duration: Duration::from_millis(150),
    delay: Duration::from_millis(0),
    easing: [0.4, 0.0, 0.2, 1.0],
};
