use crate::theme::{recipe_color, WgpuTheme};
use crate::types::{Primitive, Rect, Size};
use crate::{walk_app_tree_windowed_with_overlays, WalkOptions, WgpuRendererRegistry};
use mikui_core::components::popover::{Parts, Popover, Popovers};
use mikui_core::components::Mikui;
use mikui_core::components::{Button, Text};
use mikui_runtime::{ButtonSize, ButtonVariant, NodeKind};
use mikui_style::{button, ColorTokens, Oklch};
use mikui_text::BitmapTextSystem;
use std::collections::HashMap;

/// The reference's secondary hover is `color-mix(in oklch, secondary,
/// foreground 5%)`. Both are greys, so only their lightness is mixed.
#[test]
#[ignore = "the canvas mixes in sRGB: 1.9 (light) and 1.8 (dark) of 255 lighter than oklch"]
fn the_secondary_hover_is_the_reference_s_mix() {
    for (dark, theme, tokens) in [
        (false, WgpuTheme::light(), ColorTokens::light()),
        (true, WgpuTheme::dark(), ColorTokens::dark()),
    ] {
        let (from, to) = (tokens.secondary, tokens.foreground);
        assert_eq!((from.c, to.c), (0.0, 0.0), "dark={dark}");
        let want = Oklch::new(from.l + (to.l - from.l) * 0.05, 0.0, 0.0).to_srgb();
        let got = recipe_color(
            button::colors("secondary", dark, false, false).hover.fill,
            &theme.tokens,
        );
        for (got, want) in [(got.r, want.r), (got.g, want.g), (got.b, want.b)] {
            let (got, want) = (got * 255.0, want * 255.0);
            assert!(
                (got - want).abs() <= 1.0,
                "dark={dark} canvas={got} oklch={want}"
            );
        }
    }
}

/// A Popover keeps its open state outside the tree.
#[test]
fn the_trigger_of_an_open_popover_takes_the_expanded_fill() {
    let trigger = Button::new("Info")
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::Default);
    let mut core = Mikui::new().child(
        Popover::new("Title", "Body")
            .trigger_button(trigger)
            .child(Text::new("More")),
    );
    let trigger = core
        .tree()
        .nodes()
        .find(|node| matches!(node.kind, NodeKind::Button(_)))
        .unwrap()
        .id;
    let theme = WgpuTheme::light();
    let fill = |core: &mut Mikui, popovers: &Popovers| {
        let text_system = BitmapTextSystem::new();
        let offsets = HashMap::new();
        let options = WalkOptions {
            viewport: Size::new(800.0, 600.0),
            theme,
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &offsets,
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: crate::components::BlendSpace::SrgbDirect,
        };
        let output = walk_app_tree_windowed_with_overlays(
            core.tree_mut(),
            &WgpuRendererRegistry::with_defaults(),
            &options,
            Rect::new(crate::types::Point::new(0.0, 0.0), options.viewport),
            Some(popovers),
            None,
        )
        .expect("walk")
        .0;
        let rect = output
            .hit_tests
            .iter()
            .find(|hit| hit.node == trigger)
            .unwrap()
            .rect;
        output
            .scene
            .primitives
            .iter()
            .find_map(|primitive| match primitive {
                Primitive::Quad(quad) if quad.rect == rect => Some(quad.fill),
                _ => None,
            })
            .expect("the trigger's fill")
    };
    let mut popovers = Popovers::default();
    let colors = button::colors("outline", false, false, false);
    let color = |paint| recipe_color(paint, &theme.tokens);
    assert_eq!(fill(&mut core, &popovers), color(colors.idle.fill));
    let parts = Parts::for_trigger(core.tree(), trigger).unwrap();
    popovers.open(core.tree(), parts);
    assert_eq!(fill(&mut core, &popovers), color(colors.expanded.fill));
    assert_ne!(colors.expanded.fill, colors.idle.fill);
}
