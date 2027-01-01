//! The focus ring as the browser draws it: the halo mixed in sRGB over what
//! is outside the control, and the border that goes with it.

use crate::components::{BlendSpace, WgpuResizable};
use crate::scene::{Primitive, Quad, Scene};
use crate::theme::WgpuTheme;
use crate::types::{Color, Rect, Size};
use crate::{
    walk_app_tree, walk_app_tree_cached, WalkCache, WalkOptions, WalkStats, WgpuRendererRegistry,
};
use mikui_core::components::{
    Accordion, AccordionItem, AlertDialog, AlertDialogSize, Breadcrumb, Bubble, BubbleVariant,
    Button, Checkbox, Item, ItemVariant, MenuEntry, MessageScroller, Mikui, PaginationLink,
    PaginationLinks, RadioGroup, RadioItem, ScrollArea, TextField, ToggleGroup, ToggleGroupItem,
    View,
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

/// The halo: the 3 px outside `rect`, 1 px more where it lies under the border.
fn halo(scene: &Scene, rect: Rect) -> Color {
    strokes(scene, 3.0)
        .into_iter()
        .chain(strokes(scene, 4.0))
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

fn slot_node(core: &Mikui, slot: &str) -> NodeId {
    core.tree()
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
        .id
}

/// The first part of `core` with the slot `slot`, focused: its rect and the scene.
fn focus_slot(core: &Mikui, slot: &str, theme: WgpuTheme, space: BlendSpace) -> (Rect, Scene) {
    let item = slot_node(core, slot);
    let output = walk(core, theme, space, Some(item));
    let layouts = &output.layouts;
    let rect = layouts.iter().find(|l| l.node == item).unwrap().rect;
    (rect, output.scene)
}

#[test]
fn a_linked_item_takes_a_ring_border_and_an_outer_halo() {
    let core = Mikui::new().child(
        View::new()
            .class("p-4")
            .child(Item::new("Docs").link("#docs")),
    );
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
        View::new().class("p-4").child(
            Item::new("Docs")
                .variant(ItemVariant::Outline)
                .link("#docs"),
        ),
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
    let core = Mikui::new().child(ScrollArea::new().class("h-14").child(View::new()));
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
    let core = Mikui::new().child(
        View::new()
            .class("p-4")
            .child(PaginationLinks::new().link(PaginationLink::new("2", "#2"))),
    );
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
    let core = Mikui::new().child(
        View::new()
            .class("p-4")
            .child(RadioGroup::fields("Plan").item(RadioItem::new("a", "Monthly"))),
    );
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
        let core = Mikui::new().child(View::new().class("p-4").child(fields));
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
        let border = crate::scene::Stroke {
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

/// One walk with the things a test changes between frames.
fn walk_state(
    core: &Mikui,
    viewport: Size,
    theme: WgpuTheme,
    space: BlendSpace,
    [focused_node, hovered_node, armed_node]: [Option<NodeId>; 3],
    cache: Option<&mut WalkCache>,
) -> (crate::walker::WalkOutput, WalkStats) {
    let text_system = BitmapTextSystem::new();
    let offsets = HashMap::new();
    let options = WalkOptions {
        viewport,
        theme,
        text_system: &text_system,
        slug_font_id: None,
        slug_font_id_bold: None,
        slug_font_id_medium: None,
        caret_visible: true,
        focus_ring_fade_delta: 1.0,
        scroll_offsets: &offsets,
        hovered_node,
        armed_node,
        focused_node,
        root_backdrop: None,
        blend_space: space,
    };
    let registry = WgpuRendererRegistry::with_defaults();
    match cache {
        Some(cache) => walk_app_tree_cached(core.tree(), &registry, &options, cache).expect("walk"),
        None => (
            walk_app_tree(core.tree(), &registry, &options).expect("walk"),
            WalkStats::default(),
        ),
    }
}

const WINDOW: Size = Size {
    width: 800.0,
    height: 600.0,
};

#[test]
fn an_invalid_radio_that_fills_the_window_shows_its_focus_inside() {
    let fields = RadioGroup::fields("Plan")
        .item(RadioItem::new("a", "Monthly"))
        .default_value("a")
        .invalid(true);
    let core = Mikui::new().child(fields);
    for theme in themes() {
        let (row, _) = focus_slot(&core, "radio-group-item", theme, BlendSpace::Linear);
        let window = Size::new(row.width_end(), row.height_end());
        let focus = [Some(slot_node(&core, "radio-group-item")), None, None];
        let scene = walk_state(&core, window, theme, BlendSpace::Linear, focus, None)
            .0
            .scene;
        let lines = strokes(&scene, 2.0);
        for line in &lines {
            assert!(
                line.rect.origin.x >= 0.0
                    && line.rect.origin.y >= 0.0
                    && line.rect.width_end() <= window.width
                    && line.rect.height_end() <= window.height,
                "{:?} leaves the window of {window:?}",
                line.rect
            );
        }
        assert!(
            lines.iter().any(|line| line.rect == row.expand(-2.0)
                && line.stroke.unwrap().color == theme.tokens.primary_ring),
            "a line inside the row"
        );
    }
}

fn scrolled_item() -> (Mikui, NodeId, NodeId) {
    let core = Mikui::new().child(
        ScrollArea::new()
            .class("h-14 p-4")
            .child(Item::new("Docs").link("#")),
    );
    let output = walk(&core, WgpuTheme::light(), BlendSpace::Linear, None);
    let area = *output
        .scroll_viewports
        .keys()
        .next()
        .expect("a scroll area");
    let item = slot_node(&core, "item");
    (core, area, item)
}

fn resize(core: &mut Mikui, node: NodeId, from: &str, to: &str) {
    let class = core.tree().get(node).unwrap().class.raw().replace(from, to);
    assert!(core.tree_mut().set_class(node, &class).unwrap());
}

/// The ring depends on the clips round the control, which change without the
/// control's own box or revision.
#[test]
fn a_cached_ring_follows_the_clip_of_an_ancestor() {
    let theme = WgpuTheme::light();
    let space = BlendSpace::Linear;
    for (from, to) in [("h-14", "h-64"), ("h-64", "h-14")] {
        let (mut core, area, item) = scrolled_item();
        if from == "h-64" {
            resize(&mut core, area, "h-14", "h-64");
        }
        let focus = [Some(item), None, None];
        let mut cache = WalkCache::new();
        let before = walk_state(&core, WINDOW, theme, space, focus, Some(&mut cache)).0;
        let revision = core.tree().subtree_revision(item);
        resize(&mut core, area, from, to);
        assert_eq!(core.tree().subtree_revision(item), revision);
        let cached = walk_state(&core, WINDOW, theme, space, focus, Some(&mut cache)).0;
        let fresh = walk_state(&core, WINDOW, theme, space, focus, None).0;
        let rect = |output: &crate::walker::WalkOutput| {
            let layout = output.layouts.iter().find(|layout| layout.node == item);
            layout.unwrap().rect
        };
        assert_eq!(rect(&before), rect(&fresh));
        assert_ne!(
            strokes(&before.scene, 3.0).len(),
            strokes(&fresh.scene, 3.0).len(),
            "the ring changes its form"
        );
        assert_eq!(cached.scene.primitives, fresh.scene.primitives, "{from}");
    }
}

#[test]
fn a_clip_does_not_miss_the_cache_of_an_unfocused_tree() {
    let theme = WgpuTheme::light();
    let space = BlendSpace::Linear;
    let (mut core, area, _) = scrolled_item();
    let mut cache = WalkCache::new();
    walk_state(&core, WINDOW, theme, space, [None; 3], Some(&mut cache));
    resize(&mut core, area, "h-14", "h-64");
    let stats = walk_state(&core, WINDOW, theme, space, [None; 3], Some(&mut cache)).1;
    assert_eq!(stats.reused, 1, "the item is replayed");
}

/// What shows on the left edge of `rect`, from the page up through the fills
/// that reach it and the border.
fn border_pixel(scene: &Scene, rect: Rect, page: Color, space: BlendSpace) -> [f32; 3] {
    let x = rect.origin.x + 0.5;
    let y = rect.origin.y + rect.size.height * 0.5;
    let mut under = page;
    for primitive in &scene.primitives {
        let Primitive::Quad(quad) = primitive else {
            continue;
        };
        let inside = quad.rect.origin.x <= x
            && x < quad.rect.width_end()
            && quad.rect.origin.y <= y
            && y < quad.rect.height_end();
        let paints = [
            (inside && quad.fill.a > 0.0).then_some(quad.fill),
            quad.stroke
                .filter(|stroke| quad.rect == rect && stroke.width == 1.0)
                .map(|stroke| stroke.color),
        ];
        for paint in paints.into_iter().flatten() {
            let [r, g, b] = shown(paint, under, space).map(|channel| channel / 255.0);
            under = Color { r, g, b, a: 1.0 };
        }
    }
    [under.r * 255.0, under.g * 255.0, under.b * 255.0]
}

/// The quads that make the box of a button at `rect`: with their fill to its
/// edge, or with the fill inside the border.
fn box_quads(scene: &Scene, rect: Rect) -> Vec<Quad> {
    scene
        .primitives
        .iter()
        .filter_map(|primitive| match primitive {
            Primitive::Quad(quad) if quad.rect == rect || quad.rect == rect.expand(-1.0) => {
                Some(*quad)
            }
            _ => None,
        })
        .collect()
}

fn outline_buttons() -> [Mikui; 2] {
    [
        Mikui::new().child(
            View::new().class("p-4").child(
                Button::new("Save")
                    .variant(ButtonVariant::Outline)
                    .size(ButtonSize::Default),
            ),
        ),
        Mikui::new().child(
            View::new().class("p-4").child(
                AlertDialog::new("Delete")
                    .size(AlertDialogSize::Sm)
                    .trigger_variant(ButtonVariant::Outline),
            ),
        ),
    ]
}

/// `background-clip: padding-box`: the translucent border of a dark outline
/// button lies over the page, not over the fill.
#[test]
fn the_border_of_a_focused_dark_outline_button_lies_over_the_page() {
    let theme = WgpuTheme::dark();
    let page = theme.tokens.surface.with_alpha(1.0);
    let input = theme.tokens.input;
    let expected = css(input, input.a, page);
    for (index, core) in outline_buttons().iter().enumerate() {
        for space in SPACES {
            let (rect, scene) = focus_first(core, theme, space);
            let actual = border_pixel(&scene, rect, page, space);
            assert!(
                actual
                    .iter()
                    .zip(expected)
                    .all(|(a, b)| (a - b).abs() <= 1.0),
                "button {index} {space:?}: shown {actual:?}, the browser shows {expected:?}"
            );
        }
    }
}

/// The fill and border the outline recipe gives a resting button on the page.
fn resting_colours(
    core: &Mikui,
    node: NodeId,
    theme: WgpuTheme,
    space: BlendSpace,
) -> (Color, Color) {
    let input = crate::walker::ButtonColorInput {
        resolved: &core.tree().get(node).unwrap().resolved,
        disabled: false,
        hovered: false,
        armed: false,
        highlighted: false,
        backdrop: theme.tokens.surface.with_alpha(1.0),
        blend_space: space,
    };
    let variant = crate::walker::map_button_variant(ButtonVariant::Outline);
    let colours = crate::walker::button_colors(
        &theme,
        variant,
        crate::theme::ButtonSize::Default,
        input,
        false,
        Some((false, theme.tokens.surface_foreground)),
        false,
        false,
    );
    (colours.1, colours.2)
}

/// Without focus, only a translucent border moves the fill inside it.
#[test]
fn an_outline_button_without_focus_keeps_one_quad_under_an_opaque_border() {
    let disabled = Mikui::new().child(
        Button::new("Save")
            .variant(ButtonVariant::Outline)
            .size(ButtonSize::Default)
            .disabled(true),
    );
    let disabled_trigger = Mikui::new().child(
        AlertDialog::new("Delete")
            .size(AlertDialogSize::Sm)
            .trigger_variant(ButtonVariant::Outline)
            .disabled(true),
    );
    let [button, trigger] = outline_buttons();
    for theme in themes() {
        for space in SPACES {
            for core in [&button, &trigger, &disabled, &disabled_trigger] {
                let hit = walk(core, theme, space, None).hit_tests[0].clone();
                let node = Some(hit.node);
                let mut states = vec![[None; 3], [None, node, None], [None, node, node]];
                if hit.disabled {
                    states.push([node, None, None]);
                }
                for state in states {
                    let scene = walk_state(core, WINDOW, theme, space, state, None).0.scene;
                    // A held button moves down.
                    let quads = scene.primitives.iter().filter_map(|p| match p {
                        Primitive::Quad(quad) if quad.rect.size == hit.rect.size => Some(*quad),
                        _ => None,
                    });
                    let [quad] = quads.collect::<Vec<_>>()[..] else {
                        panic!("one box")
                    };
                    assert_eq!(quad.stroke.unwrap().width, 1.0);
                    assert!(box_quads(&scene, quad.rect).len() == 1);
                    let border = quad.stroke.unwrap().color;
                    // The trigger has no size and keeps its one quad.
                    let sized = std::ptr::eq(core, &button) || std::ptr::eq(core, &disabled);
                    let fill = if sized && border.a < 1.0 {
                        assert_eq!(quad.fill.a, 0.0);
                        let inside = scene.primitives.iter().find_map(|p| match p {
                            Primitive::Quad(q) if q.stroke.is_none() => Some(q.fill),
                            _ => None,
                        });
                        inside.expect("the fill inside")
                    } else {
                        quad.fill
                    };
                    if state == [None; 3] && !hit.disabled {
                        let resting = resting_colours(core, hit.node, theme, space);
                        assert_eq!((fill, border), resting);
                    }
                }
            }
        }
    }
}

#[test]
fn an_outline_or_ghost_link_in_a_breadcrumb_keeps_the_button_ring() {
    for variant in [ButtonVariant::Outline, ButtonVariant::Ghost] {
        let link = Button::new("Menu")
            .variant(variant)
            .size(ButtonSize::Default)
            .link("#");
        let core = Mikui::new().child(Breadcrumb::list().control(link).page("Now"));
        for theme in themes() {
            let (rect, scene) = focus_first(&core, theme, BlendSpace::Linear);
            assert!(strokes(&scene, 2.0).is_empty(), "{variant:?}: no outline");
            halo(&scene, rect);
        }
    }
}

#[test]
fn a_link_bubble_has_its_fill_to_its_edge() {
    for variant in [BubbleVariant::Default, BubbleVariant::Outline] {
        let button = Button::new("Open").size(ButtonSize::Default).link("#");
        let core = Mikui::new().child(
            View::new()
                .class("p-4")
                .child(Bubble::new("").variant(variant).content_button(button)),
        );
        for theme in themes() {
            let idle = walk(&core, theme, BlendSpace::Linear, None);
            let rect = idle.hit_tests[0].rect;
            let focused = focus_first(&core, theme, BlendSpace::Linear).1;
            for scene in [&idle.scene, &focused] {
                let filled: Vec<_> = box_quads(scene, rect)
                    .into_iter()
                    .filter(|quad| quad.fill.a > 0.0)
                    .collect();
                assert_eq!(filled.len(), 1, "{variant:?}");
                assert_eq!(filled[0].rect, rect, "{variant:?}");
            }
        }
    }
}

#[test]
fn font_normal_writes_a_button_s_label_in_the_regular_weight() {
    for class in ["", "font-normal"] {
        let core = Mikui::new().child(Button::new("Pick a date").class(class));
        let output = walk(&core, WgpuTheme::light(), BlendSpace::Linear, None);
        let weights: Vec<_> = output
            .scene
            .primitives
            .iter()
            .filter_map(|primitive| match primitive {
                Primitive::Text(text) => Some(text.style.weight),
                _ => None,
            })
            .collect();
        assert_eq!(weights.len(), 1);
        assert_eq!(
            weights[0] == crate::types::FontWeight::Regular,
            class == "font-normal"
        );
    }
}

#[test]
fn a_command_item_s_label_has_the_regular_weight() {
    use mikui_core::components::{Command, CommandGroup, CommandItem};
    let group = CommandGroup::new("Settings").item(CommandItem::new("Profile"));
    let core = Mikui::new().child(Command::new().nova().group(group));
    let output = walk(&core, WgpuTheme::light(), BlendSpace::Linear, None);
    let weights: Vec<_> = output
        .scene
        .primitives
        .iter()
        .filter_map(|primitive| match primitive {
            Primitive::Text(text) if text.content == "Profile" => Some(text.style.weight),
            _ => None,
        })
        .collect();
    assert_eq!(weights, [crate::types::FontWeight::Regular]);
}
