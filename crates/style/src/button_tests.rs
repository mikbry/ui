use super::*;

const VARIANTS: [(&str, Variant); 6] = [
    ("primary", Variant::Default),
    ("secondary", Variant::Secondary),
    ("destructive", Variant::Destructive),
    ("outline", Variant::Outline),
    ("ghost", Variant::Ghost),
    ("link", Variant::Link),
];

const SIZES: [(&str, Size); 8] = [
    ("default", Size::Default),
    ("xs", Size::Xs),
    ("sm", Size::Sm),
    ("lg", Size::Lg),
    ("icon", Size::Icon),
    ("icon-xs", Size::IconXs),
    ("icon-sm", Size::IconSm),
    ("icon-lg", Size::IconLg),
];

#[test]
fn every_size_is_the_measured_one() {
    for (name, size) in SIZES {
        let got = button(name, false);
        assert_eq!(
            got.height as f32,
            measured_size::root_height(size),
            "{name}"
        );
        assert_eq!(got.font_size, measured_size::root_font_size(size), "{name}");
        assert_eq!(
            got.line_height,
            measured_size::root_line_height(size),
            "{name}"
        );
        assert_eq!(got.icon as f32, measured_size::icon_width(size), "{name}");
        assert_eq!(got.icon as f32, measured_size::icon_height(size), "{name}");
        assert_eq!(got.gap as f32, measured_size::root_gap(size), "{name}");
        assert_eq!(
            got.border as f32,
            measured_size::ROOT_BORDER_WIDTH,
            "{name}"
        );
        assert_eq!(
            got.font_weight as f32,
            measured_size::ROOT_FONT_WEIGHT,
            "{name}"
        );
        assert_eq!(
            got.square,
            measured_size::root_width(size).is_some(),
            "{name}"
        );
        if let Some(width) = measured_size::root_width(size) {
            assert_eq!(got.height as f32, width, "{name}");
        }
        for (adorned, icon) in [(false, Icon::None), (true, Icon::Start)] {
            let edges = measured_size::root_padding(false, size, icon);
            assert_eq!(got.padding_for(adorned) as f32, edges.left, "{name}");
        }
        // One icon padding serves either edge.
        let start = measured_size::root_padding(false, size, Icon::Start);
        let end = measured_size::root_padding(false, size, Icon::End);
        assert_eq!((start.left, start.right), (end.right, end.left), "{name}");
        assert_eq!(
            Some(got.radius),
            measured_size::root_radius_source(size, false),
            "{name}"
        );
        assert_eq!(
            Radius::Px(got.radius_px(MEASURED_RADIUS)),
            measured_size::root_radius(size, false),
            "{name}"
        );
    }
}

#[test]
fn every_state_colour_is_the_measured_one() {
    for (name, variant) in VARIANTS {
        for dark in [false, true] {
            let got = colors(name, dark, false, false);
            for (paint, expanded, hover) in [
                (got.idle, false, false),
                (got.hover, false, true),
                (got.expanded, true, false),
                (got.expanded_hover, true, true),
            ] {
                let at = format!("{name} dark={dark} expanded={expanded} hover={hover}");
                assert_eq!(
                    paint.fill,
                    themed(measured::root_fill(variant, expanded, hover), dark),
                    "{at}"
                );
                let ink = match measured::root_text_color(variant, expanded, hover) {
                    Inheritable::Own(paint) => Inheritable::Own(themed(paint, dark)),
                    Inheritable::Inherited => Inheritable::Inherited,
                };
                assert_eq!(paint.text, ink, "{at}");
                assert_eq!(
                    paint.border,
                    themed(measured::root_border_color(variant, false, false), dark),
                    "{at}"
                );
            }
            assert_eq!(
                got.focus_border,
                themed(measured::root_border_color(variant, false, true), dark),
                "{name} {dark}"
            );
            let [ring] = measured::root_shadows(variant, false, true) else {
                panic!("the focus of {name} is one ring");
            };
            assert_eq!(got.focus_ring, themed(ring.color, dark), "{name} {dark}");
            assert_eq!(ring.spread as u32, FOCUS_WIDTH, "{name}");
            assert_eq!(
                got.underline_on_hover,
                measured::root_underline(variant, true),
                "{name}"
            );
        }
    }
}

#[test]
fn the_constants_are_the_measured_ones() {
    assert_eq!(
        ACTIVE_OFFSET as f32,
        measured::root_translation(false, true).y.px
    );
    assert_eq!(DISABLED_OPACITY, measured::root_opacity(true));
    let offset = measured::root_underline_offset(Variant::Link);
    assert_eq!(Some(UNDERLINE_OFFSET as f32), offset);
    assert_eq!(
        Some(LINK_UNDERLINE),
        offset.map(crate::element::Underline::offset)
    );
}

#[test]
fn unknown_names_take_the_default() {
    assert_eq!(button("huge", false), button("default", false));
    for dark in [false, true] {
        assert_eq!(
            colors("loud", dark, false, false),
            colors("default", dark, false, false)
        );
    }
}

#[test]
fn the_inline_values_are_kept_by_hand() {
    assert_eq!(
        button("inline", false),
        ButtonMetrics {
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
                max: None
            },
            group_radius: ScaledRadius {
                factor: 1.0,
                max: None
            },
            font_weight: 400,
        }
    );
    for dark in [false, true] {
        let inline = colors("link", dark, true, false);
        assert_eq!(inline.idle.text, Inheritable::Own(MutedForeground.into()));
        assert_eq!(inline.hover.text, Inheritable::Own(Foreground.into()));
        assert_eq!(inline.idle.fill, Color::Transparent);
        assert_eq!(inline.hover.fill, Color::Transparent);
        assert!(!inline.underline_on_hover);
        // Only a link differs in a line of text.
        assert_eq!(
            colors("ghost", dark, true, false),
            colors("ghost", dark, false, false)
        );
    }
}

#[test]
fn every_link_size_is_the_measured_one() {
    use measured_link_size::{Icon as LinkIcon, Size as LinkSize};
    for (name, size) in [
        ("default", LinkSize::Default),
        ("xs", LinkSize::Xs),
        ("sm", LinkSize::Sm),
        ("lg", LinkSize::Lg),
        ("icon", LinkSize::Icon),
        ("icon-xs", LinkSize::IconXs),
        ("icon-sm", LinkSize::IconSm),
        ("icon-lg", LinkSize::IconLg),
    ] {
        let got = button(name, true);
        assert_eq!(
            got.height as f32,
            measured_link_size::root_height(size),
            "{name}"
        );
        assert_eq!(
            got.font_size,
            measured_link_size::root_font_size(size),
            "{name}"
        );
        assert_eq!(
            got.line_height,
            Inheritable::Own(measured_link_size::root_line_height(size)),
            "{name}"
        );
        assert_eq!(got.icon as f32, measured_link_size::ICON_WIDTH, "{name}");
        assert_eq!(got.icon as f32, measured_link_size::ICON_HEIGHT, "{name}");
        assert_eq!(got.gap as f32, measured_link_size::root_gap(size), "{name}");
        assert_eq!(
            got.border as f32,
            measured_link_size::ROOT_BORDER_WIDTH,
            "{name}"
        );
        assert_eq!(
            got.font_weight as f32,
            measured_link_size::ROOT_FONT_WEIGHT,
            "{name}"
        );
        assert_eq!(
            got.square,
            measured_link_size::root_width(size).is_some(),
            "{name}"
        );
        if let Some(width) = measured_link_size::root_width(size) {
            assert_eq!(got.height as f32, width, "{name}");
        }
        for (adorned, icon) in [(false, LinkIcon::None), (true, LinkIcon::Start)] {
            let edges = measured_link_size::root_padding(false, size, icon);
            assert_eq!(got.padding_for(adorned) as f32, edges.left, "{name}");
        }
        let start = measured_link_size::root_padding(false, size, LinkIcon::Start);
        let end = measured_link_size::root_padding(false, size, LinkIcon::End);
        assert_eq!((start.left, start.right), (end.right, end.left), "{name}");
        assert_eq!(
            Some(got.radius),
            measured_link_size::ROOT_RADIUS_SOURCE,
            "{name}"
        );
        assert_eq!(
            Radius::Px(got.radius_px(MEASURED_RADIUS)),
            measured_link_size::ROOT_RADIUS,
            "{name}"
        );
    }
}

#[test]
fn every_link_state_colour_is_the_measured_one() {
    use measured_link::Variant as LinkVariant;
    for (name, variant) in [
        ("primary", LinkVariant::Default),
        ("secondary", LinkVariant::Secondary),
        ("destructive", LinkVariant::Destructive),
        ("outline", LinkVariant::Outline),
        ("ghost", LinkVariant::Ghost),
        ("link", LinkVariant::Link),
    ] {
        for dark in [false, true] {
            let got = colors(name, dark, false, true);
            for (paint, expanded, hover) in [
                (got.idle, false, false),
                (got.hover, false, true),
                (got.expanded, true, false),
                (got.expanded_hover, true, true),
            ] {
                let at = format!("{name} dark={dark} expanded={expanded} hover={hover}");
                assert_eq!(
                    paint.fill,
                    themed(measured_link::root_fill(variant, expanded, hover), dark),
                    "{at}"
                );
                let ink = match measured_link::root_text_color(variant, expanded, hover) {
                    Inheritable::Own(paint) => Inheritable::Own(themed(paint, dark)),
                    Inheritable::Inherited => Inheritable::Inherited,
                };
                assert_eq!(paint.text, ink, "{at}");
                assert_eq!(
                    paint.border,
                    themed(
                        measured_link::root_border_color(variant, false, false),
                        dark
                    ),
                    "{at}"
                );
            }
            assert_eq!(
                got.focus_border,
                themed(measured_link::root_border_color(variant, false, true), dark),
                "{name} {dark}"
            );
            let [ring] = measured_link::root_shadows(variant, false, true) else {
                panic!("the focus of {name} is one ring");
            };
            assert_eq!(got.focus_ring, themed(ring.color, dark), "{name} {dark}");
            assert_eq!(ring.spread as u32, FOCUS_WIDTH, "{name}");
            assert_eq!(
                got.underline_on_hover,
                measured_link::root_underline(variant, true),
                "{name}"
            );
        }
    }
    assert_eq!(
        Some(UNDERLINE_OFFSET as f32),
        measured_link::root_underline_offset(LinkVariant::Link)
    );
}

#[test]
fn a_pagination_link_keeps_the_values_of_a_button() {
    for size in ["icon", "default", "sm"] {
        let got = crate::pagination::link(size, true, false);
        let metrics = button(size, false);
        assert_eq!(got.height, metrics.height, "{size}");
        assert_eq!(got.icon, metrics.icon, "{size}");
        assert_eq!(
            got.surface.radius,
            metrics.radius_px(MEASURED_RADIUS),
            "{size}"
        );
        let light = colors("outline", false, false, false).idle.border;
        let dark = colors("outline", true, false, false).idle.border;
        assert_eq!(
            got.surface.stroke.map(|(paint, _)| paint),
            Some(Paint::Themed { light, dark }),
            "{size}"
        );
    }
}

/// The canvas draws one invalid look, focused or not.
#[test]
fn focus_leaves_the_measured_invalid_look_alone() {
    use crate::measured::shadcn_nova::{button, button_link};
    macro_rules! same {
        ($spec:ident) => {
            for variant in [
                $spec::Variant::Default,
                $spec::Variant::Outline,
                $spec::Variant::Ghost,
                $spec::Variant::Destructive,
                $spec::Variant::Secondary,
                $spec::Variant::Link,
            ] {
                assert_eq!(
                    $spec::root_border_color(variant, true, false),
                    $spec::root_border_color(variant, true, true)
                );
                assert_eq!(
                    $spec::root_shadows(variant, true, false),
                    $spec::root_shadows(variant, true, true)
                );
            }
        };
    }
    same!(button);
    same!(button_link);
}
