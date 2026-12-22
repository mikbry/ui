//! Bind an ordinary single-choice menu to the next outgoing message.
use super::{
    recipe, AppTree, Button, ButtonVariant, ClassParseError, DropdownMenu, LowerToTree,
    LoweringRegistry, MenuEntry, MenuWidth, NodeId,
};
use crate::headless::message_scroller::motion::{Entrance, Preset};
use mikui_style::element::PaintMotion;

pub(super) fn picker(
    tree: &mut AppTree,
    actions: NodeId,
    registry: &LoweringRegistry,
    label: String,
) -> Result<NodeId, ClassParseError> {
    let trigger = Button::new(Preset::OPTIONS[0].2)
        .variant(ButtonVariant::Secondary)
        .size(super::ButtonSize::Default)
        .rounded(true)
        .icon(
            super::ButtonIconPosition::End,
            super::glyph(super::Glyph::Chevron),
        )
        .accessible_name(label);
    DropdownMenu::new(trigger)
        .entries(
            Preset::OPTIONS
                .into_iter()
                .enumerate()
                .map(|(i, (_, _, label))| {
                    MenuEntry::new(label)
                        .radio("preset", i == 0)
                        .close_on_click(true)
                }),
        )
        .reflect_choice()
        .prefer_above(true)
        .width(MenuWidth::Medium)
        .lower_to_tree(tree, actions, registry)
}

fn entry(preset: Preset) -> recipe::Entry {
    match preset {
        Preset::Fade => recipe::fade(),
        Preset::SlideUp => recipe::slide_up(),
        Preset::SlideSide => recipe::slide_side(),
        Preset::Pop => recipe::pop(),
        Preset::SpringBounce => recipe::spring_bounce(),
        Preset::BlurFade => recipe::blur_fade(),
        Preset::ScaleFade => recipe::scale_fade(),
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Active {
    node: NodeId,
    state: Entrance,
}

impl Active {
    pub fn start(tree: &mut AppTree, row: NodeId, picker: Option<NodeId>) -> Option<Self> {
        if mikui_runtime::animation::reduced_motion() {
            return None;
        }
        let preset = picker
            .and_then(|id| DropdownMenu::selected_index(tree, id))
            .and_then(|i| Preset::OPTIONS.get(i))
            .map_or(Preset::SlideUp, |v| v.0);
        // Keep the measured row at its final position. Only paint its contents in motion.
        let node = *tree.get(row)?.children.first()?;
        let state = Entrance::start(preset);
        tree.set_presentation(node, entry(preset).sample(0));
        tree.set_presentation(row, preset);
        Some(Self { node, state })
    }

    pub fn tick(&mut self, tree: &mut AppTree, elapsed_ms: u32) -> bool {
        let recipe = entry(self.state.preset);
        let running = !mikui_runtime::animation::reduced_motion()
            && self.state.advance(elapsed_ms, recipe.duration_ms);
        let frame = if running {
            recipe.sample(self.state.elapsed_ms)
        } else {
            PaintMotion::default()
        };
        tree.set_presentation(self.node, frame);
        running
    }
}
