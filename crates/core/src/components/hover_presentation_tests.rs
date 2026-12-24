//! The controls that change under the pointer carry the shared style's
//! description of it.

use mikui_runtime::{AppTree, NodeId, NodeKind};
use mikui_style::element::{ActionHover, Foreground, HoverFill, HoverForeground, HoverRing};

use super::combobox::ComboboxAppearance;
use super::{Attachment, Button, CodeBlock, Collapsible, Combobox, Mikui, RangeSlider};

fn all<T: Copy + 'static>(tree: &AppTree) -> Vec<(NodeId, T)> {
    tree.nodes()
        .filter_map(|node| Some((node.id, *tree.presentation::<T>(node.id)?)))
        .collect()
}

#[test]
fn code_block_actions_carry_the_ghost_hover_colours() {
    let core = Mikui::new().child(CodeBlock::new("a").show_more(64, None));
    let fills = all::<HoverFill>(core.tree());
    assert!(!fills.is_empty());
    for (id, _) in fills {
        assert!(core.tree().presentation::<Foreground>(id).is_some());
        assert!(core.tree().presentation::<HoverForeground>(id).is_some());
    }
}

#[test]
fn a_quiet_trigger_brightens_and_has_no_fill() {
    let core = Mikui::new().child(Collapsible::new("Ran").quiet_trigger());
    let fills = all::<HoverFill>(core.tree());
    assert_eq!(fills.len(), 1);
    assert_eq!(fills[0].1, mikui_style::collapsible::QUIET_TRIGGER.2);
}

#[test]
fn an_attachment_card_hovers_when_its_trigger_is_enabled() {
    for (disabled, expected) in [(false, 1), (true, 0)] {
        let core = Mikui::new()
            .child(Attachment::new("a.pdf").trigger(Button::new("Open").disabled(disabled)));
        let cards = all::<HoverFill>(core.tree());
        assert_eq!(cards.len(), expected);
        for (id, fill) in cards {
            assert!(matches!(
                core.tree().get(id).unwrap().kind,
                NodeKind::View(_)
            ));
            assert_eq!(fill.0, mikui_style::message_content::CARD_HOVER_FILL);
        }
    }
}

#[test]
fn a_nova_combobox_describes_its_built_in_actions() {
    for (multiple, rest_opacity) in [(false, 1.0), (true, 0.5)] {
        let core = Mikui::new().child(Combobox::new("Fruit").item("Apple").appearance(
            ComboboxAppearance {
                nova: true,
                multiple,
                ..Default::default()
            },
        ));
        let actions = all::<ActionHover>(core.tree());
        assert_eq!(actions.len(), 1);
        assert_eq!(actions[0].1.rest_opacity, rest_opacity);
    }
}

#[test]
fn slider_thumbs_carry_the_hover_ring() {
    let core = Mikui::new().child(RangeSlider::new("Price", [20.0, 80.0]));
    let rings = all::<HoverRing>(core.tree());
    assert_eq!(rings.len(), 2);
    assert!(rings
        .iter()
        .all(|(_, ring)| ring.0 == mikui_style::slider::THUMB_RING));
}

#[test]
fn a_code_block_action_of_another_variant_keeps_its_own_colours() {
    use super::code_block::CodeAction;
    use mikui_runtime::ButtonVariant;
    for (variant, expected) in [
        (ButtonVariant::Ghost, 1),
        (ButtonVariant::Outline, 0),
        (ButtonVariant::Destructive, 0),
        (ButtonVariant::Primary, 0),
    ] {
        let core = Mikui::new().child(
            CodeBlock::new("a").action(CodeAction::Replay, Button::new("Run").variant(variant)),
        );
        assert_eq!(
            all::<Foreground>(core.tree()).len(),
            expected,
            "{variant:?}"
        );
        assert_eq!(all::<HoverForeground>(core.tree()).len(), expected);
        assert_eq!(all::<HoverFill>(core.tree()).len(), expected);
    }
}
