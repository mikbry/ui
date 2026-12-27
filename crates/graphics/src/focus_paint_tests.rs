//! The focus ring as the browser draws it: the halo mixed in sRGB over what
//! is outside the control, and the border that goes with it.

use crate::components::{BlendSpace, WgpuResizable};
use crate::theme::WgpuTheme;
use crate::types::{Color, Primitive, Quad, Rect, Scene, Size};
use crate::{walk_app_tree, WalkOptions, WgpuRendererRegistry};
use mikui_core::components::{
    Accordion, AccordionItem, AlertDialog, AlertDialogSize, Breadcrumb, Button, Checkbox, Item,
    ItemVariant, MenuEntry, MessageScroller, Mikui, PaginationLink, PaginationLinks, RadioGroup,
    RadioItem, ScrollArea, TextField, ToggleGroup, ToggleGroupItem, View,
};
use mikui_runtime::view_geometry::ElementAttributes;
use mikui_runtime::{ButtonSize, ButtonVariant, NodeId, NodeKind};
use mikui_text::BitmapTextSystem;
use std::collections::HashMap;

const SPACES: [BlendSpace; 2] = [BlendSpace::Linear, BlendSpace::SrgbDirect];

fn themes() -> [WgpuTheme; 2] {
    [WgpuTheme::light(), WgpuTheme::dark()]
}

fn walk(
    core: &Mikui,
    theme: WgpuTheme,
    space: BlendSpace,
    focused_node: Option<NodeId>,
) -> crate::walker::WalkOutput {
    let options = WalkOptions {
        viewport: Size::new(800.0, 600.0),
        theme,
        text_system: &BitmapTextSystem::new(),
        slug_font_id: None,
        slug_font_id_bold: None,
        slug_font_id_medium: None,
        caret_visible: true,
        focus_ring_fade_delta: 1.0,
        scroll_offsets: &HashMap::new(),
        hovered_node: None,
        armed_node: None,
        focused_node,
        root_backdrop: None,
        blend_space: space,
    };
    walk_app_tree(
        core.tree(),
        &WgpuRendererRegistry::with_defaults(),
        &options,
    )
    .expect("walk")
}

/// Focus the first thing the pointer can hit; returns its rect and the scene.
fn focus_first(core: &Mikui, theme: WgpuTheme, space: BlendSpace) -> (Rect, Scene) {
    let hit = walk(core, theme, space, None).hit_tests[0].clone();
    let scene = walk(core, theme, space, Some(hit.node)).scene;
    (hit.rect, scene)
}

fn strokes(scene: &Scene, width: f32) -> Vec<Quad> {
    scene
        .primitives
        .iter()
        .filter_map(|primitive| match primitive {
            Primitive::Quad(quad) if quad.stroke.is_some_and(|s| s.width == width) => Some(*quad),
            _ => None,
        })
        .collect()
}

/// The halo: the 3 px stroke outside `rect`.
fn halo(scene: &Scene, rect: Rect) -> Color {
    strokes(scene, 3.0)
        .into_iter()
        .find(|quad| quad.rect == rect.expand(3.0))
        .and_then(|quad| quad.stroke)
        .expect("a halo")
        .color
}

fn border(scene: &Scene, rect: Rect) -> (Color, f32) {
    let quad = strokes(scene, 1.0)
        .into_iter()
        .rfind(|quad| quad.rect == rect)
        .expect("a border");
    (quad.stroke.unwrap().color, quad.corner_radii.top_left)
}

/// What a browser shows for `ring` at `alpha` over `under`: a mix of the
/// encoded sRGB channels.
fn css(ring: Color, alpha: f32, under: Color) -> [f32; 3] {
    let mix = |top: f32, below: f32| 255.0 * (top * alpha + below * (1.0 - alpha));
    [
        mix(ring.r, under.r),
        mix(ring.g, under.g),
        mix(ring.b, under.b),
    ]
}

/// What the target shows for `paint` over `under`.
fn shown(paint: Color, under: Color, space: BlendSpace) -> [f32; 3] {
    let channel = |top: f32, below: f32| {
        let linear = |v: f32| match space {
            BlendSpace::SrgbDirect => v,
            BlendSpace::Linear if v <= 0.04045 => v / 12.92,
            BlendSpace::Linear => ((v + 0.055) / 1.055).powf(2.4),
        };
        let mixed = linear(top) * paint.a + linear(below) * (1.0 - paint.a);
        255.0
            * match space {
                BlendSpace::SrgbDirect => mixed,
                BlendSpace::Linear if mixed <= 0.003_130_8 => mixed * 12.92,
                BlendSpace::Linear => 1.055 * mixed.powf(1.0 / 2.4) - 0.055,
            }
    };
    [
        channel(paint.r, under.r),
        channel(paint.g, under.g),
        channel(paint.b, under.b),
    ]
}

#[track_caller]
fn assert_pixel(actual: [f32; 3], expected: [f32; 3]) {
    assert!(
        actual
            .iter()
            .zip(expected)
            .all(|(a, b)| (a - b).abs() <= 1.0),
        "shown {actual:?}, the browser shows {expected:?}"
    );
}

#[test]
fn a_dark_outline_button_keeps_its_idle_border_on_focus() {
    let core = Mikui::new().child(
        Button::new("Save")
            .variant(ButtonVariant::Outline)
            .size(ButtonSize::Default),
    );
    for theme in themes() {
        for space in SPACES {
            let idle = walk(&core, theme, space, None);
            let rect = idle.hit_tests[0].rect;
            let focused = focus_first(&core, theme, space).1;
            if theme == WgpuTheme::dark() {
                assert_eq!(border(&focused, rect).0, border(&idle.scene, rect).0);
            } else {
                assert_eq!(border(&focused, rect).0, theme.tokens.primary_ring);
            }
            halo(&focused, rect);
        }
    }
}

#[test]
fn the_halo_is_mixed_as_css_mixes_it() {
    let button = Mikui::new().child(Button::new("Save"));
    let sized = Mikui::new().child(Button::new("Save").size(ButtonSize::Default));
    for theme in themes() {
        let page = theme.tokens.surface.with_alpha(1.0);
        let ring = theme.tokens.primary_ring;
        let expected = css(ring, 0.5, page);
        // ring/50 over the page: #d0 in light, #3e in dark.
        let grey = if theme == WgpuTheme::dark() {
            62.0
        } else {
            208.0
        };
        assert_pixel(expected, [grey; 3]);
        for space in SPACES {
            for core in [&button, &sized] {
                let (rect, scene) = focus_first(core, theme, space);
                assert_pixel(shown(halo(&scene, rect), page, space), expected);
            }
        }
    }
}

#[test]
fn both_text_field_halos_are_mixed_as_css_mixes_them() {
    for theme in themes() {
        let page = theme.tokens.surface.with_alpha(1.0);
        let tokens = theme.tokens;
        for (invalid, ring, alpha) in [
            (false, tokens.primary_ring, 0.5),
            (
                true,
                tokens.destructive,
                tokens.destructive.a * tokens.input_invalid_focus_ring_alpha,
            ),
        ] {
            let mut core = Mikui::new().child(TextField::new("hi").invalid(invalid));
            let rect = walk(&core, theme, BlendSpace::Linear, None).hit_tests[0].rect;
            let field = walk(&core, theme, BlendSpace::Linear, None).hit_tests[0].node;
            core.tree_mut().focus_text_field(field);
            for space in SPACES {
                let scene = walk(&core, theme, space, None).scene;
                assert_pixel(
                    shown(halo(&scene, rect), page, space),
                    css(ring, alpha, page),
                );
            }
        }
    }
}

#[test]
fn the_accordion_trigger_takes_a_ring_border_inside_its_halo() {
    let core = Mikui::new().child(Accordion::new().item(AccordionItem::new("One")));
    for theme in themes() {
        for space in SPACES {
            let (rect, scene) = focus_first(&core, theme, space);
            assert_eq!(border(&scene, rect), (theme.tokens.primary_ring, 10.0));
            assert_pixel(
                shown(
                    halo(&scene, rect),
                    theme.tokens.surface.with_alpha(1.0),
                    space,
                ),
                css(
                    theme.tokens.primary_ring,
                    0.5,
                    theme.tokens.surface.with_alpha(1.0),
                ),
            );
        }
    }
}

#[test]
fn only_an_unchecked_valid_checkbox_takes_the_ring_as_its_border() {
    for theme in themes() {
        let box_border = |checkbox: Checkbox| {
            let core = Mikui::new().child(checkbox);
            let scene = focus_first(&core, theme, BlendSpace::Linear).1;
            strokes(&scene, 1.0)[0].stroke.unwrap().color
        };
        let tokens = theme.tokens;
        assert_eq!(box_border(Checkbox::new().nova()), tokens.primary_ring);
        assert_eq!(box_border(Checkbox::new()), tokens.primary_ring);
        assert_eq!(
            box_border(Checkbox::new().nova().checked(true)),
            tokens.primary
        );
        assert_eq!(
            box_border(Checkbox::new().nova().invalid(true)),
            tokens.destructive
        );
    }
}

#[test]
fn a_toggle_has_a_ring_border_and_a_halo_of_half_the_ring() {
    let core = Mikui::new().child(ToggleGroup::single("Style").item(ToggleGroupItem::new("B")));
    for theme in themes() {
        for space in SPACES {
            let (rect, scene) = focus_first(&core, theme, space);
            assert_eq!(border(&scene, rect).0, theme.tokens.primary_ring);
            assert_pixel(
                shown(
                    halo(&scene, rect),
                    theme.tokens.surface.with_alpha(1.0),
                    space,
                ),
                css(
                    theme.tokens.primary_ring,
                    0.5,
                    theme.tokens.surface.with_alpha(1.0),
                ),
            );
        }
    }
}

#[test]
fn a_resizable_handle_is_ringed_at_half_strength() {
    use mikui_core::headless::{PanelLimits, Resizable, ResizableOrientation};
    let limits = PanelLimits {
        min: 20.0,
        max: 75.0,
    };
    let mut split = WgpuResizable::<u8>::new(
        Resizable::new(ResizableOrientation::Horizontal, 40.0, limits, limits).unwrap(),
        false,
    );
    let bounds = Rect::new(crate::Point::new(0.0, 0.0), Size::new(300.0, 100.0));
    split.set_bounds(bounds, bounds);
    split.set_focused(true);
    for theme in themes() {
        for space in SPACES {
            let page = theme.tokens.surface.with_alpha(1.0);
            let mut scene = Scene::new(Size::new(300.0, 100.0));
            split.paint_for_blend_space(&mut scene, &theme, space, page, |_, _, _| {});
            let ring = strokes(&scene, 3.0)[0].stroke.unwrap().color;
            assert_pixel(
                shown(ring, page, space),
                css(theme.tokens.primary_ring, 0.5, page),
            );
        }
    }
}

#[test]
fn a_link_in_a_text_takes_the_outline_of_a_browser() {
    let mut core = Mikui::new().child(
        AlertDialog::new("Delete chat")
            .size(AlertDialogSize::Sm)
            .title("Delete chat?")
            .description_link("View ", "Settings", "#", " to manage chat history."),
    );
    let trigger = walk(&core, WgpuTheme::light(), BlendSpace::Linear, None).hit_tests[0].node;
    assert!(mikui_core::components::alert_dialog::open_alert_dialog(
        core.tree_mut(),
        trigger
    ));
    let link = core
        .tree()
        .nodes()
        .find(|node| matches!(&node.kind, NodeKind::Button(props) if props.label == "Settings"))
        .unwrap()
        .id;
    for theme in themes() {
        for space in SPACES {
            let output = walk(&core, theme, space, Some(link));
            let rect = output
                .hit_tests
                .iter()
                .find(|h| h.node == link)
                .unwrap()
                .rect;
            let ring = strokes(&output.scene, 2.0)
                .into_iter()
                .find(|quad| quad.rect == rect.expand(2.0))
                .expect("a 2 px outline round the link")
                .stroke
                .unwrap()
                .color;
            // The dialog panel, under the link.
            let panel = theme
                .tokens
                .popover_colors
                .map_or(theme.tokens.card_fill.with_alpha(1.0), |colors| colors.0);
            assert_pixel(
                shown(ring, panel, space),
                css(theme.tokens.primary_ring, 0.5, panel),
            );
        }
    }
}

/// The first part of `core` with the slot `slot`, focused: its rect and the scene.
fn focus_slot(core: &Mikui, slot: &str, theme: WgpuTheme, space: BlendSpace) -> (Rect, Scene) {
    let item = core
        .tree()
        .nodes()
        .find(|node| {
            core.tree()
                .presentation::<ElementAttributes>(node.id)
                .is_some_and(|attributes| {
                    attributes
                        .0
                        .iter()
                        .any(|(key, value)| *key == "data-slot" && value == slot)
                })
        })
        .expect("a part with that slot")
        .id;
    let output = walk(core, theme, space, Some(item));
    let layouts = &output.layouts;
    let rect = layouts.iter().find(|l| l.node == item).unwrap().rect;
    (rect, output.scene)
}

#[test]
fn a_linked_item_takes_a_ring_border_and_an_outer_halo() {
    let core = Mikui::new().child(Item::new("Docs").link("#docs"));
    for theme in themes() {
        for space in SPACES {
            let page = theme.tokens.surface.with_alpha(1.0);
            let (rect, scene) = focus_slot(&core, "item", theme, space);
            assert_eq!(border(&scene, rect).0, theme.tokens.primary_ring);
            assert_pixel(
                shown(halo(&scene, rect), page, space),
                css(theme.tokens.primary_ring, 0.5, page),
            );
            assert!(strokes(&scene, 2.0).is_empty(), "no inset line as well");
        }
    }
}

/// At a fractional position two borders on one another would both cover a part
/// of the same pixels, so the ring's line takes the place of the idle one.
#[test]
fn an_outlined_linked_item_has_no_idle_border_under_its_ring() {
    let core = Mikui::new().child(
        Item::new("Docs")
            .variant(ItemVariant::Outline)
            .link("#docs"),
    );
    for theme in themes() {
        let (rect, scene) = focus_slot(&core, "item", theme, BlendSpace::Linear);
        let lines = strokes(&scene, 1.0);
        let on_the_item: Vec<_> = lines.iter().filter(|quad| quad.rect == rect).collect();
        assert_eq!(on_the_item.len(), 1);
        assert_eq!(
            on_the_item[0].stroke.unwrap().color,
            theme.tokens.primary_ring
        );
    }
}

#[test]
fn a_linked_item_that_fills_a_scroll_area_keeps_an_inset_line() {
    let core = Mikui::new().child(ScrollArea::new().child(Item::new("Docs").link("#docs")));
    for theme in themes() {
        for space in SPACES {
            let page = theme.tokens.surface.with_alpha(1.0);
            let scene = focus_slot(&core, "item", theme, space).1;
            assert!(strokes(&scene, 3.0).is_empty(), "the halo would be cut");
            let line = strokes(&scene, 2.0)[0].stroke.unwrap().color;
            assert_pixel(
                shown(line, page, space),
                css(theme.tokens.primary_ring, 0.5, page),
            );
        }
    }
}

#[test]
fn a_linked_item_with_room_in_a_scroll_area_keeps_the_outer_halo() {
    let core = Mikui::new().child(
        ScrollArea::new().child(
            View::new()
                .class("p-2")
                .child(Item::new("Docs").link("#docs")),
        ),
    );
    for theme in themes() {
        let (rect, scene) = focus_slot(&core, "item", theme, BlendSpace::Linear);
        halo(&scene, rect);
        assert!(strokes(&scene, 2.0).is_empty(), "no inset line");
    }
}

#[test]
fn a_dark_outline_dialog_trigger_keeps_its_border_and_takes_the_ring() {
    let core = Mikui::new().child(AlertDialog::new("Delete").size(AlertDialogSize::Sm));
    for space in SPACES {
        let theme = WgpuTheme::dark();
        let page = theme.tokens.surface.with_alpha(1.0);
        let idle = walk(&core, theme, space, None);
        let rect = idle.hit_tests[0].rect;
        let scene = focus_first(&core, theme, space).1;
        assert_eq!(border(&scene, rect).0, border(&idle.scene, rect).0);
        assert_pixel(
            shown(halo(&scene, rect), page, space),
            css(theme.tokens.primary_ring, 0.5, page),
        );
    }
}

#[test]
fn a_scroll_area_s_inset_ring_is_mixed_as_css_mixes_it() {
    let core = Mikui::new().child(ScrollArea::new().class("h-16").child(View::new()));
    for theme in themes() {
        for space in SPACES {
            let page = theme.tokens.surface.with_alpha(1.0);
            let area = core.tree().get(core.tree().root()).unwrap().children[0];
            let scene = walk(&core, theme, space, Some(area)).scene;
            let line = strokes(&scene, 2.0)[0].stroke.unwrap().color;
            let fill = theme.scroll_area_container().fill;
            let under = crate::theme::srgb_over(fill, page);
            assert_pixel(
                shown(line, under, space),
                css(theme.tokens.primary_ring, 0.5, under),
            );
        }
    }
}

#[test]
fn a_destructive_button_s_focus_border_lies_over_the_page() {
    for (theme, alpha) in [(WgpuTheme::light(), 0.2), (WgpuTheme::dark(), 0.4)] {
        let page = theme.tokens.surface.with_alpha(1.0);
        for space in SPACES {
            let core = Mikui::new().child(
                Button::new("Delete")
                    .variant(ButtonVariant::Destructive)
                    .size(ButtonSize::Default),
            );
            let (rect, scene) = focus_first(&core, theme, space);
            let destructive = theme.tokens.destructive;
            // Opaque, so that the button's fill does not show through it.
            let line = border(&scene, rect).0;
            assert_eq!(line.a, 1.0);
            assert_pixel(shown(line, page, space), css(destructive, 0.4, page));
            assert_pixel(
                shown(halo(&scene, rect), page, space),
                css(destructive, alpha, page),
            );
        }
    }
}

#[test]
fn a_pagination_link_takes_a_ring_border_and_an_outer_halo() {
    let core = Mikui::new().child(PaginationLinks::new().link(PaginationLink::new("2", "#2")));
    for theme in themes() {
        let page = theme.tokens.surface.with_alpha(1.0);
        for space in SPACES {
            let (rect, scene) = focus_slot(&core, "pagination-link", theme, space);
            assert_eq!(border(&scene, rect).0, theme.tokens.primary_ring);
            assert_pixel(
                shown(halo(&scene, rect), page, space),
                css(theme.tokens.primary_ring, 0.5, page),
            );
            assert!(strokes(&scene, 2.0).is_empty(), "no inset line");
        }
    }
}

/// The filled boxes of 22 px: the halo an invalid radio has without focus too.
fn error_halos(scene: &Scene) -> usize {
    let halo = Size::new(22.0, 22.0);
    let filled = |quad: &Quad| quad.rect.size == halo && quad.fill.a > 0.0;
    scene
        .primitives
        .iter()
        .filter(|primitive| matches!(primitive, Primitive::Quad(quad) if filled(quad)))
        .count()
}

#[test]
fn a_radio_item_is_ringed_round_its_circle() {
    let core = Mikui::new().child(RadioGroup::fields("Plan").item(RadioItem::new("a", "Monthly")));
    for theme in themes() {
        let page = theme.tokens.surface.with_alpha(1.0);
        let colour = theme.tokens.primary_ring;
        for space in SPACES {
            let scene = focus_first(&core, theme, space).1;
            let [ring] = strokes(&scene, 3.0)[..] else {
                panic!("one halo")
            };
            // A circle of 16 px and 3 px on each side.
            assert_eq!(ring.rect.size, Size::new(22.0, 22.0));
            assert_eq!(ring.corner_radii.top_left, 11.0);
            assert_eq!(border(&scene, ring.rect.expand(-3.0)).0, colour);
            assert_pixel(
                shown(ring.stroke.unwrap().color, page, space),
                css(colour, 0.5, page),
            );
            assert_eq!(error_halos(&scene), 0);
        }
    }
}

#[test]
fn an_invalid_radio_keeps_its_one_halo_and_a_checked_one_its_line() {
    for checked in [false, true] {
        let mut fields = RadioGroup::fields("Plan")
            .item(RadioItem::new("a", "Monthly"))
            .invalid(true);
        if checked {
            fields = fields.default_value("a");
        }
        let core = Mikui::new().child(fields);
        for theme in themes() {
            let scene = focus_first(&core, theme, BlendSpace::Linear).1;
            assert!(strokes(&scene, 3.0).is_empty(), "no second halo");
            assert_eq!(error_halos(&scene), 1);
            let line = strokes(&scene, 1.0).last().unwrap().stroke.unwrap().color;
            let tokens = theme.tokens;
            assert_eq!(
                line,
                if checked {
                    tokens.primary
                } else {
                    tokens.destructive
                }
            );
        }
    }
}

/// Its circle looks the same with and without focus, so the row has the cue.
#[test]
fn an_invalid_radio_shows_the_focus_round_its_row() {
    for cards in [false, true] {
        for checked in [false, true] {
            let mut fields = RadioGroup::fields("Plan")
                .item(RadioItem::new("a", "Monthly"))
                .choice_cards(cards)
                .invalid(true);
            if checked {
                fields = fields.default_value("a");
            }
            let core = Mikui::new().child(View::new().class("p-4").child(fields));
            for theme in themes() {
                let idle = walk(&core, theme, BlendSpace::Linear, None);
                assert!(strokes(&idle.scene, 2.0).is_empty(), "no cue at rest");
                let (rect, scene) = focus_first(&core, theme, BlendSpace::Linear);
                let [line] = strokes(&scene, 2.0)[..] else {
                    panic!("one line round the row")
                };
                // Clear of the 3 px error halo.
                assert_eq!(line.rect, rect.expand(5.0));
                assert_eq!(line.stroke.unwrap().color, theme.tokens.primary_ring);
                assert_eq!(error_halos(&scene), 1, "the error halo is not stacked");
            }
        }
    }
}

#[test]
fn an_invalid_radio_that_fills_a_scroll_area_shows_its_focus_inside() {
    let fields = RadioGroup::fields("Plan")
        .item(RadioItem::new("a", "Monthly"))
        .default_value("a")
        .invalid(true);
    let core = Mikui::new().child(ScrollArea::new().child(fields));
    for theme in themes() {
        let (rect, scene) = focus_slot(&core, "radio-group-item", theme, BlendSpace::Linear);
        assert!(strokes(&scene, 2.0).iter().any(|line| {
            line.stroke.unwrap().color == theme.tokens.primary_ring
                && line.rect.origin.x >= rect.origin.x
                && line.rect.width_end() <= rect.width_end()
        }));
    }
}

#[test]
fn a_focused_item_leaves_the_border_of_its_parent() {
    let core = Mikui::new().child(
        View::new()
            .class("bg-card border")
            .child(Item::new("Docs").link("#docs")),
    );
    let theme = WgpuTheme::light();
    let bordered = |scene: &Scene| {
        let border = |quad: &Quad| {
            quad.stroke.is_some_and(|stroke| stroke.color.a > 0.0) && quad.fill.a > 0.0
        };
        let quads = scene.primitives.iter();
        quads
            .filter(|primitive| matches!(primitive, Primitive::Quad(quad) if border(quad)))
            .count()
    };
    let idle = bordered(&walk(&core, theme, BlendSpace::Linear, None).scene);
    assert!(idle > 0, "the parent has a border");
    let focused = focus_slot(&core, "item", theme, BlendSpace::Linear).1;
    assert_eq!(bordered(&focused), idle);
}

#[test]
fn a_button_in_a_breadcrumb_keeps_the_button_ring() {
    let toggle = Button::new("Menu")
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Default);
    let core = Mikui::new().child(Breadcrumb::list().control(toggle).page("Now"));
    for theme in themes() {
        let (rect, scene) = focus_first(&core, theme, BlendSpace::Linear);
        assert_eq!(border(&scene, rect).0, theme.tokens.primary_ring);
        halo(&scene, rect);
    }
}

#[test]
fn a_breadcrumb_link_takes_the_outline_of_a_browser() {
    let core = Mikui::new().child(Breadcrumb::list().link("Home", "#").page("Now"));
    for theme in themes() {
        let page = theme.tokens.surface.with_alpha(1.0);
        for space in SPACES {
            let (_, scene) = focus_first(&core, theme, space);
            assert!(strokes(&scene, 3.0).is_empty(), "no Button halo");
            let [ring] = strokes(&scene, 2.0)[..] else {
                panic!("one outline")
            };
            assert_pixel(
                shown(ring.stroke.unwrap().color, page, space),
                css(theme.tokens.primary_ring, 0.5, page),
            );
        }
    }
}

#[test]
fn a_transparent_border_shows_the_page_round_the_fill() {
    let core = Mikui::new().child(
        Button::new("Delete")
            .variant(ButtonVariant::Destructive)
            .size(ButtonSize::Default),
    );
    for theme in themes() {
        let idle = walk(&core, theme, BlendSpace::Linear, None);
        let rect = idle.hit_tests[0].rect;
        assert!(idle.scene.primitives.iter().any(|primitive| matches!(
            primitive,
            Primitive::Quad(quad) if quad.rect == rect.expand(-1.0) && quad.fill.a > 0.0
        )));
        // The focus border lies over the page, not over the fill.
        let focused = focus_first(&core, theme, BlendSpace::Linear).1;
        assert!(border(&focused, rect).0.a > 0.0);
        assert!(!focused.primitives.iter().any(|primitive| matches!(
            primitive,
            Primitive::Quad(quad) if quad.rect == rect && quad.fill.a > 0.0
        )));
    }
}

#[test]
fn the_chat_menu_takes_a_ring_border_in_dark_too() {
    let core = Mikui::new().child(
        MessageScroller::new("Chat", "Messages")
            .scripted_chat("Reset", "No messages", false, 20)
            .chat_menu("Add files", [MenuEntry::new("Add a photo")])
            .exchange("a", "Hello", "Hi"),
    );
    for theme in themes() {
        let (rect, scene) = focus_slot(&core, "dropdown-menu-trigger", theme, BlendSpace::Linear);
        assert_eq!(border(&scene, rect).0, theme.tokens.primary_ring);
    }
}

/// The fill reaches under a painted line only at an edge between two pixels.
#[test]
fn a_clipped_fill_meets_its_border_without_a_gap() {
    let fill_of = |rect: Rect, alpha: f32| {
        let mut scene = Scene::new(Size::new(200.0, 100.0));
        let border = crate::types::Stroke {
            color: WgpuTheme::light().tokens.primary_ring.with_alpha(alpha),
            width: 1.0,
        };
        let radii = crate::types::CornerRadii::all(8.0);
        crate::components::clipped_button_box(
            &mut scene,
            rect,
            radii,
            WgpuTheme::light().tokens.primary,
            border,
        );
        match scene.primitives[0] {
            Primitive::Quad(quad) => (quad.rect, quad.corner_radii.top_left),
            _ => panic!("the fill comes first"),
        }
    };
    let whole = Rect::new(crate::types::Point::new(10.0, 20.0), Size::new(80.0, 32.0));
    assert_eq!(fill_of(whole, 1.0), (whole.expand(-1.0), 7.0));
    let between = Rect::new(crate::types::Point::new(10.0, 20.3), Size::new(80.0, 32.0));
    let (fill, _) = fill_of(between, 1.0);
    assert_eq!((fill.origin.x, fill.width_end()), (11.0, 89.0));
    assert!((fill.origin.y - 21.1).abs() < 1e-3);
    assert!((fill.height_end() - 51.5).abs() < 1e-3);
    // Without a line there is nothing to reach under.
    assert_eq!(fill_of(between, 0.0).0, between.expand(-1.0));
}
