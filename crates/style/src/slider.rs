//! Appearance of a labelled range and its ordinary track and thumb views.
use crate::element::{Outline, Paint, Surface};
use crate::recipe::{Color, Token};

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

/// Keep the action row width stable across ranges. A long readout sits
/// above the track so the rail and adjacent controls stay usable.
pub struct InlineSlider {
    pub group: &'static str,
    pub readout: &'static str,
    pub track: &'static str,
    pub fill_track: bool,
}

pub fn inline_slider(largest: u32) -> InlineSlider {
    if largest > 999 {
        InlineSlider {
            group: "flex flex-col items-center w-28 shrink-0",
            readout: "w-full h-4 shrink-0",
            track: "flex items-center w-full h-4 shrink-0",
            fill_track: false,
        }
    } else {
        InlineSlider {
            group: "flex items-center gap-2 w-28 shrink-0",
            readout: "w-10 shrink-0",
            track: "flex items-center h-4",
            fill_track: true,
        }
    }
}

pub const INLINE_VALUE: &str = "text-xs text-muted-foreground";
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

/// Ordinary horizontal control with a single edge-aligned thumb.
#[derive(Clone, Copy)]
pub struct Rail {
    pub track: &'static str,
    pub fill: bool,
    pub bar: fn(bool) -> Surface,
    pub thumb: &'static str,
    pub surface: Surface,
    /// The thumb's ring under the pointer.
    pub hover_ring: Option<Outline>,
}

/// `hover:ring-3 hover:ring-ring/50`.
pub const THUMB_RING: Outline = Outline {
    color: Paint::Themed {
        light: Color::Tint(Token::Ring, 0.5),
        dark: Color::Tint(Token::Ring, 0.5),
    },
    width: 3.,
};

pub fn inline_rail(recipe: &InlineSlider) -> Rail {
    Rail {
        track: recipe.track,
        fill: recipe.fill_track,
        bar: inline_bar,
        thumb: INLINE_THUMB,
        surface: inline_thumb(),
        hover_ring: Some(Outline {
            width: 4.,
            ..THUMB_RING
        }),
    }
}

pub const ROOT: &str = "w-full flex flex-col";

pub fn rail() -> Rail {
    Rail {
        track: "flex items-center w-full h-1 shrink-0",
        fill: false,
        bar,
        thumb: THUMB,
        surface: Surface {
            fill: Paint::Srgb {
                light: [255; 3],
                dark: [255; 3],
            },
            ..thumb()
        },
        hover_ring: Some(THUMB_RING),
    }
}

#[cfg(test)]
mod hover_tests {
    use super::*;

    #[test]
    fn the_thumb_ring_is_three_pixels_of_half_the_ring_colour() {
        let half = Color::Tint(Token::Ring, 0.5);
        assert_eq!(THUMB_RING.width, 3.0);
        assert_eq!(
            THUMB_RING.color,
            Paint::Themed {
                light: half,
                dark: half
            }
        );
    }
}
