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
