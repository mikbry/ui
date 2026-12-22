//! Appearance of a labelled range and its ordinary track and thumb views.
use crate::element::{Paint, Surface};

pub const DISABLED_OPACITY: f32 = 0.5;
pub const GROUP: &str = "flex flex-col gap-3 w-full max-w-80";
pub const TITLE: &str = "text-sm font-medium";
pub const DESCRIPTION: &str = "text-sm text-muted-foreground";
pub const TRACK: &str = "flex items-center w-full h-6";
pub const BAR: &str = "h-1";
pub const THUMB: &str = "w-3 h-3 shrink-0";
pub fn bar(active: bool) -> Surface {
    Surface {
        fill: if active { Paint::Primary } else { Paint::Muted },
        radius: 2.,
        stroke: None,
    }
}
pub fn thumb() -> Surface {
    Surface {
        fill: Paint::Background,
        radius: 6.,
        stroke: Some((Paint::ForegroundTint(0.4), 1.)),
    }
}

/// A single-thumb slider paired with its current value on the same line.
pub const INLINE_GROUP: &str = "flex items-center gap-2 w-28 shrink-0";
// Reserve room for three digits and the unit. Updating the readout during
// a drag must not change the rail's origin or available travel.
pub const INLINE_READOUT: &str = "w-10 shrink-0";
pub const INLINE_VALUE: &str = "text-xs text-muted-foreground";
pub const INLINE_TRACK: &str = "flex items-center h-4";
pub const INLINE_THUMB: &str = "w-4 h-4 shrink-0";

pub fn inline_bar(active: bool) -> Surface {
    Surface {
        fill: if active {
            Paint::Primary
        } else {
            Paint::InputTint(0.9)
        },
        ..bar(active)
    }
}

pub fn inline_thumb() -> Surface {
    let white = [255; 3];
    let edge = [230; 3];
    Surface {
        fill: Paint::Srgb {
            light: white,
            dark: white,
        },
        radius: 8.,
        stroke: Some((
            Paint::Srgb {
                light: edge,
                dark: edge,
            },
            1.,
        )),
    }
}
