//! The explicitly sized Button recipe. Size selectors come from the element;
//! the dimensions and state colors are the measured reference's.

use crate::element::{Inheritable, Paint, Radius, ScaledRadius};
use crate::measured::shadcn_nova::{
    button as measured, button_link as measured_link, button_link_size as measured_link_size,
    button_size as measured_size,
};
use crate::recipe::{Color, Token::*};
use measured::Variant;
use measured_size::{Icon, Size};

#[cfg(test)]
#[path = "button_tests.rs"]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ButtonMetrics {
    pub height: u32,
    pub font_size: f32,
    pub line_height: Inheritable<f32>,
    pub icon: u32,
    pub gap: u32,
    pub padding: u32,
    pub icon_padding: u32,
    pub square: bool,
    pub border: u32,
    /// The corner radius, as it follows the theme's.
    pub radius: ScaledRadius,
    /// The same inside a Button Group.
    pub group_radius: ScaledRadius,
    pub font_weight: u32,
}

impl ButtonMetrics {
    pub fn padding_for(self, adorned: bool) -> u32 {
        if adorned {
            self.icon_padding
        } else {
            self.padding
        }
    }

    /// The line's height for a renderer that has no line to inherit.
    pub fn line_height_px(self) -> f32 {
        match self.line_height {
            Inheritable::Own(height) => height,
            Inheritable::Inherited => self.font_size * PAGE_LINE_HEIGHT,
        }
    }

    /// The corner radius under a theme whose radius is `theme`.
    pub fn radius_px(self, theme: f32) -> f32 {
        let radius = theme * self.radius.factor;
        self.radius.max.map_or(radius, |max| radius.min(max))
    }
}

/// An ordinary page's `line-height`, in font sizes: not a measured Button value.
const PAGE_LINE_HEIGHT: f32 = 1.5;

/// The theme radius at which the reference was measured.
pub const MEASURED_RADIUS: f32 = match measured_size::root_radius(Size::Default, false) {
    Radius::Px(radius) => radius,
    Radius::Full => panic!("the measured radius is a length"),
};

// The `inline` size is no measured thing: its values are kept here by hand.
const INLINE: ButtonMetrics = ButtonMetrics {
    height: 20,
    font_size: 14.0,
    line_height: Inheritable::Own(20.0),
    icon: 14,
    gap: 4,
    padding: 0,
    icon_padding: 0,
    square: false,
    border: 0,
    radius: ScaledRadius {
        factor: 1.0,
        max: None,
    },
    group_radius: ScaledRadius {
        factor: 1.0,
        max: None,
    },
    font_weight: 400,
};

/// The measures of a sized button. `link` says it has a link target: the
/// reference draws that as an `<a>` whose classes are not merged.
pub fn button(size: &str, link: bool) -> ButtonMetrics {
    match size {
        "inline" => INLINE,
        _ if link => link_metrics(size),
        _ => button_metrics(size),
    }
}

fn button_metrics(size: &str) -> ButtonMetrics {
    let size = match size {
        "xs" => Size::Xs,
        "sm" => Size::Sm,
        "lg" => Size::Lg,
        "icon-xs" => Size::IconXs,
        "icon-sm" => Size::IconSm,
        "icon" => Size::Icon,
        "icon-lg" => Size::IconLg,
        _ => Size::Default,
    };
    ButtonMetrics {
        height: measured_size::root_height(size) as u32,
        font_size: measured_size::root_font_size(size),
        line_height: measured_size::root_line_height(size),
        icon: measured_size::icon_width(size) as u32,
        gap: measured_size::root_gap(size) as u32,
        padding: measured_size::root_padding(false, size, Icon::None).left as u32,
        icon_padding: measured_size::root_padding(false, size, Icon::Start).left as u32,
        square: measured_size::root_width(size).is_some(),
        border: measured_size::ROOT_BORDER_WIDTH as u32,
        radius: match measured_size::root_radius_source(size, false) {
            Some(radius) => radius,
            None => unreachable!("every measured radius follows the theme's"),
        },
        group_radius: match measured_size::root_radius_source(size, true) {
            Some(radius) => radius,
            None => unreachable!("every measured radius follows the theme's"),
        },
        font_weight: measured_size::ROOT_FONT_WEIGHT as u32,
    }
}

fn link_metrics(size: &str) -> ButtonMetrics {
    use measured_link_size::{Icon, Size};
    let size = match size {
        "xs" => Size::Xs,
        "sm" => Size::Sm,
        "lg" => Size::Lg,
        "icon-xs" => Size::IconXs,
        "icon-sm" => Size::IconSm,
        "icon" => Size::Icon,
        "icon-lg" => Size::IconLg,
        _ => Size::Default,
    };
    ButtonMetrics {
        height: measured_link_size::root_height(size) as u32,
        font_size: measured_link_size::root_font_size(size),
        line_height: Inheritable::Own(measured_link_size::root_line_height(size)),
        icon: measured_link_size::ICON_WIDTH as u32,
        gap: measured_link_size::root_gap(size) as u32,
        padding: measured_link_size::root_padding(false, size, Icon::None).left as u32,
        icon_padding: measured_link_size::root_padding(false, size, Icon::Start).left as u32,
        square: measured_link_size::root_width(size).is_some(),
        border: measured_link_size::ROOT_BORDER_WIDTH as u32,
        radius: match measured_link_size::ROOT_RADIUS_SOURCE {
            Some(radius) => radius,
            None => unreachable!("every measured radius follows the theme's"),
        },
        // A link's sizes were not measured in a group.
        group_radius: match measured_link_size::ROOT_RADIUS_SOURCE {
            Some(radius) => radius,
            None => unreachable!("every measured radius follows the theme's"),
        },
        font_weight: measured_link_size::ROOT_FONT_WEIGHT as u32,
    }
}

/// A plain button still uses the application's legacy theme metrics.
pub fn sized(size: Option<&str>, adorned: bool, link: bool) -> Option<ButtonMetrics> {
    (size.is_some() || adorned).then(|| button(size.unwrap_or("default"), link))
}

/// The width and height of a loading Button's Spinner, which an icon's size
/// does not set. `None` for `inline`, which is not measured.
pub fn spinner_size(size: Option<&str>) -> Option<(f32, f32)> {
    use crate::measured::shadcn_nova::spinner::{root_height, root_width, Place};
    let place = match size.unwrap_or("default") {
        "inline" => return None,
        "xs" => Place::Xs,
        "sm" => Place::Sm,
        "lg" => Place::Lg,
        "icon-xs" => Place::IconXs,
        "icon-sm" => Place::IconSm,
        "icon" => Place::Icon,
        "icon-lg" => Place::IconLg,
        _ => Place::Default,
    };
    Some((root_width(place)?, root_height(place)))
}

/// The line a link button shows where [`ButtonColors::underline_on_hover`]
/// is set: the reference's `underline-offset-4`.
pub const LINK_UNDERLINE: crate::element::Underline =
    crate::element::Underline::offset(match measured::root_underline_offset(Variant::Link) {
        Some(offset) => offset,
        None => panic!("the measured link has an underline offset"),
    });

/// A link inside a description:
/// `underline underline-offset-4 hover:text-primary`. No measured thing: the
/// colours are kept here by hand.
pub const DESCRIPTION_LINK: (
    crate::element::Underline,
    crate::element::Foreground,
    crate::element::HoverForeground,
) = (
    LINK_UNDERLINE,
    crate::element::Foreground(crate::element::Paint::MutedForeground),
    crate::element::HoverForeground(crate::element::Paint::Primary),
);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ButtonPaint {
    pub fill: Color,
    /// `Inherited`: the text colour around the button.
    pub text: Inheritable<Color>,
    pub border: Color,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ButtonColors {
    pub idle: ButtonPaint,
    pub hover: ButtonPaint,
    pub focus_border: Color,
    pub focus_ring: Color,
    /// Of a button that is invalid, focused or not.
    pub invalid_border: Color,
    pub invalid_ring: Color,
    /// While the button's popup or content is open.
    pub expanded: ButtonPaint,
    pub expanded_hover: ButtonPaint,
    pub underline_on_hover: bool,
}

pub const ACTIVE_OFFSET: u32 = measured::root_translation(false, true).y.px as u32;
/// How far a pressed button moves down. One with a popup does not.
pub const fn press_offset(popup: bool, link: bool) -> f32 {
    if link {
        measured_link::root_translation(popup, true).y.px
    } else {
        measured::root_translation(popup, true).y.px
    }
}

pub const DISABLED_OPACITY: f32 = measured::root_opacity(true);
pub const FOCUS_WIDTH: u32 = measured::root_shadows(Variant::Default, false, true)[0].spread as u32;
pub const UNDERLINE_OFFSET: u32 = match measured::root_underline_offset(Variant::Link) {
    Some(offset) => offset as u32,
    None => panic!("the measured link has an underline offset"),
};

fn themed(paint: Paint, dark: bool) -> Color {
    match paint {
        Paint::Themed { light, dark: night } => {
            if dark {
                night
            } else {
                light
            }
        }
        _ => unreachable!("measured paints are themed"),
    }
}

fn text(paint: Inheritable<Paint>, dark: bool) -> Inheritable<Color> {
    match paint {
        Inheritable::Own(paint) => Inheritable::Own(themed(paint, dark)),
        Inheritable::Inherited => Inheritable::Inherited,
    }
}

/// The measured colours of one of the two elements a button can be.
macro_rules! measured_colors {
    ($measured:ident, $name:expr, $dark:expr) => {{
        use $measured::Variant;
        let (dark, variant) = (
            $dark,
            match $name {
                "outline" => Variant::Outline,
                "ghost" => Variant::Ghost,
                "destructive" => Variant::Destructive,
                "secondary" => Variant::Secondary,
                "link" => Variant::Link,
                _ => Variant::Default,
            },
        );
        let border = themed($measured::root_border_color(variant, false, false), dark);
        let paint = |expanded, hover| ButtonPaint {
            fill: themed($measured::root_fill(variant, expanded, hover), dark),
            text: text($measured::root_text_color(variant, expanded, hover), dark),
            border,
        };
        ButtonColors {
            idle: paint(false, false),
            hover: paint(false, true),
            focus_border: themed($measured::root_border_color(variant, false, true), dark),
            focus_ring: themed($measured::root_shadows(variant, false, true)[0].color, dark),
            invalid_border: themed($measured::root_border_color(variant, true, false), dark),
            invalid_ring: themed($measured::root_shadows(variant, true, false)[0].color, dark),
            expanded: paint(true, false),
            expanded_hover: paint(true, true),
            underline_on_hover: $measured::root_underline(variant, true),
        }
    }};
}

/// The colours of a button, or with `link` of a link drawn as one.
pub fn colors(variant: &str, dark: bool, inline: bool, link: bool) -> ButtonColors {
    let mut colors = if link {
        measured_colors!(measured_link, variant, dark)
    } else {
        measured_colors!(measured, variant, dark)
    };
    // A link in a line of text is no measured thing: its text colours are
    // kept here by hand.
    if inline && variant == "link" {
        colors.idle.text = Inheritable::Own(MutedForeground.into());
        colors.hover.text = Inheritable::Own(Foreground.into());
        colors.expanded.text = Inheritable::Own(MutedForeground.into());
        colors.expanded_hover.text = Inheritable::Own(Foreground.into());
        colors.underline_on_hover = false;
    }
    colors
}
