use crate::theme::{elevation_shadow_color, CardStyle, ShadowStyle, WgpuTheme};

/// A card with two shadow layers of its own, so the shadow renderer is
/// covered whatever the theme's Card looks like.
pub(super) fn shadowed_card(theme: &WgpuTheme) -> CardStyle {
    let layer = |blur_radius, spread| ShadowStyle {
        color: elevation_shadow_color(theme.tokens.surface, 0.1),
        blur_radius,
        spread,
        offset_x: 0.0,
        offset_y: 1.0,
    };
    CardStyle {
        fill: theme.tokens.card_fill,
        stroke: theme.tokens.card_border,
        stroke_width: theme.tokens.spacing.stroke_width_hairline,
        corner_radius: 14.0,
        shadow: Some([layer(3.0, 0.0), layer(2.0, -1.0)]),
    }
}

#[test]
fn the_shadowed_card_equals_card_elevated() {
    for theme in [WgpuTheme::light(), WgpuTheme::dark()] {
        assert_eq!(shadowed_card(&theme), theme.card_elevated());
    }
}
