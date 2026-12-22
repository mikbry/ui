//! Shared appearance of a native select trigger. Lengths use logical pixels.
use crate::element::{Outline, Paint};

use crate::element::ChoiceField;

pub fn native_select(small: bool, invalid: bool) -> ChoiceField {
    let focus_ring_width = 3.;
    let font_size = 14.;
    ChoiceField {
        row_height: 28.,
        height: if small { 28. } else { 32. },
        radius: if small { 8. } else { 10. },
        padding_start: 10.,
        padding_end: 32.,
        border_width: 1.,
        border: if invalid {
            Paint::DestructiveTint {
                light: 1.,
                dark: 0.5,
            }
        } else {
            Paint::InputTint(1.)
        },
        dark_fill: Paint::InputTint(0.3),
        dark_hover_fill: Paint::InputTint(0.5),
        text: Paint::Foreground,
        font_size,
        line_height: 20.,
        icon: Paint::MutedForeground,
        icon_size: 16.,
        icon_inset: 10.,
        group_indent: font_size,
        focus_ring_width,
        focus_ring_opacity: 0.5,
        invalid_ring: invalid.then_some(Outline {
            width: focus_ring_width,
            color: Paint::DestructiveTint {
                light: 0.2,
                dark: 0.4,
            },
        }),
        disabled_opacity: 0.5,
    }
}
