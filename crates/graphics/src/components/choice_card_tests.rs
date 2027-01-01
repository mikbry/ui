//! What the walker paints for a choice card in every state, against the
//! generated module. No value is typed here.

use mikui_core::components::{field::field_part, field::FieldControl, Checkbox, Field, Mikui};
use mikui_core::components::{Switch, View};
use mikui_core::layout::Direction;
use mikui_runtime::{FieldSlot, NodeId};
use mikui_style::element::Radius;
use mikui_style::measured::shadcn_nova::choice_card as measured;
use mikui_text::BitmapTextSystem;

use super::translucent;
use crate::bridge::WgpuRendererRegistry;
use crate::components::BlendSpace;
use crate::scene::Primitive;
use crate::theme::{srgb_over, WgpuTheme};
use crate::types::{Color, Rect, Size};
use crate::walker::{preformatted, walk_app_tree, WalkOptions, WalkOutput};

struct Card {
    app: Mikui,
    card: NodeId,
    control: NodeId,
}

fn card(control: FieldControl, disabled: bool, rtl: bool) -> Card {
    let field = Field::new("Title", control)
        .description("Description")
        .disabled(disabled)
        .choice_card();
    let direction = if rtl { Direction::Rtl } else { Direction::Ltr };
    let app = Mikui::new().child(View::new().direction(direction).child(field));
    let tree = app.tree();
    let around = tree.get(tree.root()).unwrap().children[0];
    let card = tree.get(around).unwrap().children[0];
    let control = field_part(tree, card, FieldSlot::Control).unwrap();
    Card { app, card, control }
}

fn controls(checked: bool) -> [FieldControl; 2] {
    [
        Switch::new().checked(checked).into(),
        Checkbox::new().checked(checked).into(),
    ]
}

fn walk(
    app: &Mikui,
    theme: WgpuTheme,
    hovered: Option<NodeId>,
    focused: Option<NodeId>,
) -> WalkOutput {
    let text_system = BitmapTextSystem::new();
    let options = WalkOptions {
        viewport: Size::new(320.0, 240.0),
        theme,
        text_system: &text_system,
        slug_font_id: None,
        slug_font_id_bold: None,
        slug_font_id_medium: None,
        caret_visible: true,
        focus_ring_fade_delta: 1.0,
        scroll_offsets: &Default::default(),
        hovered_node: hovered,
        armed_node: None,
        focused_node: focused,
        root_backdrop: None,
        blend_space: BlendSpace::SrgbDirect,
    };
    walk_app_tree(app.tree(), &WgpuRendererRegistry::with_defaults(), &options).unwrap()
}

fn rect_of(output: &WalkOutput, id: NodeId) -> Rect {
    output
        .layouts
        .iter()
        .find(|layout| layout.node == id)
        .unwrap()
        .rect
}

/// The colours painted with this box, in paint order. A clear fill paints
/// nothing.
fn painted(output: &WalkOutput, rect: Rect) -> Vec<Color> {
    #[cfg(feature = "slug")]
    let origin = [rect.origin.x, rect.origin.y];
    let mut colors = Vec::new();
    for primitive in &output.scene.primitives {
        match primitive {
            Primitive::Quad(quad) if quad.rect == rect => {
                colors.push(quad.fill);
                colors.extend(quad.stroke.map(|stroke| stroke.color));
            }
            #[cfg(feature = "slug")]
            Primitive::VectorPath(path) if path.origin_px == origin => {
                colors.extend(path.fill_color);
            }
            #[cfg(feature = "slug")]
            Primitive::VectorPathWithBorder {
                fill, border_color, ..
            } if fill.origin_px == origin => {
                colors.extend(fill.fill_color);
                colors.push(*border_color);
            }
            _ => {}
        }
    }
    colors.retain(|color| color.a > 0.0);
    colors
}

#[test]
fn every_state_is_drawn_from_the_generated_values() {
    for bits in 0..64u32 {
        let bit = |i: u32| bits & (1 << i) != 0;
        let [checked, disabled, hover, focus, rtl, dark] = std::array::from_fn(|i| bit(i as u32));
        for control in controls(checked) {
            let at = format!(
                "checked={checked} disabled={disabled} hover={hover} focus={focus} rtl={rtl} dark={dark}"
            );
            let theme = if dark {
                WgpuTheme::dark()
            } else {
                WgpuTheme::light()
            };
            let paint = |paint| preformatted::color(paint, &theme);
            let page = theme.tokens.surface;
            let case = card(control, disabled, rtl);
            let output = walk(
                &case.app,
                theme,
                hover.then_some(case.control),
                focus.then_some(case.control),
            );
            let rect = rect_of(&output, case.card);
            let focused = focus && !disabled;
            let fill = paint(measured::root_fill(checked, disabled, hover && !disabled));
            let under = srgb_over(fill, page);
            let mut border = paint(measured::root_border_color(checked, focused));
            if border.a < 1.0 {
                border = srgb_over(border, under);
            }
            let mut expected = vec![translucent(fill, page, BlendSpace::SrgbDirect), border];
            expected.retain(|color| color.a > 0.0);
            assert_eq!(painted(&output, rect), expected, "{at}");

            let rings = measured::root_shadows(focused);
            for ring in rings {
                let found = painted(&output, rect.expand(ring.spread));
                assert_eq!(found, [paint(ring.color)], "{at}");
            }
            let spread = measured::root_shadows(true)[0].spread;
            assert_eq!(
                painted(&output, rect.expand(spread)).len(),
                rings.len(),
                "{at}"
            );

            // All of the card is the control's, as round as it is painted.
            let whole = output
                .hit_tests
                .iter()
                .find(|hit| hit.node == case.control && hit.rect == rect)
                .unwrap_or_else(|| panic!("{at}: no hit for the card"));
            assert_eq!(whole.disabled, disabled, "{at}");
            let Radius::Px(radius) = measured::ROOT_RADIUS else {
                panic!("a round card")
            };
            assert_eq!(whole.corner_radii.top_left, radius, "{at}");
        }
    }
}

#[test]
fn the_control_lies_inside_the_border_and_padding_on_its_own_side() {
    let inset = measured::ROOT_PADDING.left + measured::ROOT_BORDER_WIDTH;
    for rtl in [false, true] {
        for control in controls(false) {
            let switch = matches!(control, FieldControl::Switch(_));
            let case = card(control, false, rtl);
            let output = walk(&case.app, WgpuTheme::light(), None, None);
            let card = rect_of(&output, case.card);
            let control = rect_of(&output, case.control);
            assert_eq!(control.origin.y, card.origin.y + inset);
            // A Switch is at the end of its row, a Checkbox at the start.
            if switch == rtl {
                assert_eq!(control.origin.x, card.origin.x + inset);
            } else {
                assert_eq!(control.width_end(), card.width_end() - inset);
            }
        }
    }
}

#[test]
fn hover_reaches_the_card_from_anything_in_it() {
    let case = card(Switch::new().into(), false, false);
    let part = |slot| field_part(case.app.tree(), case.card, slot).unwrap();
    let theme = WgpuTheme::light();
    let fill = preformatted::color(measured::root_fill(false, false, true), &theme);
    for over in [case.card, part(FieldSlot::Label), case.control] {
        let output = walk(&case.app, theme, Some(over), None);
        let found = painted(&output, rect_of(&output, case.card));
        assert_eq!(found[0], fill);
    }
}

#[test]
fn what_lies_in_a_card_is_blended_against_the_card() {
    let theme = WgpuTheme::light();
    let case = card(Switch::new().checked(true).into(), false, false);
    let under = srgb_over(
        preformatted::color(measured::root_fill(true, false, false), &theme),
        theme.tokens.surface,
    );
    let style = theme.toggle();
    let ring = |backdrop| style.painted(true, backdrop, BlendSpace::SrgbDirect);
    let output = walk(&case.app, theme, None, Some(case.control));
    let track = rect_of(&output, case.control);
    let outline =
        Rect::new(track.origin, Size::new(style.width, style.height)).expand(style.ring_width);
    assert_eq!(painted(&output, outline), [ring(under).focus_ring]);
}
