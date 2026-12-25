//! Retained views for a transcript with an append action and optional role selector.
use super::{
    controls::{binding, Controller},
    flag, glyph, part, recipe, rule, AnchorRole, AppTree, Button, ButtonIconPosition, ButtonSize,
    ButtonVariant, ClassParseError, ElementAttributes, Glyph, LowerToTree, LoweringRegistry,
    NodeId, TextVariant, ViewGeometry,
};
use crate::{
    components::{
        view::set_visible,
        view_input::{ViewEvent, ViewInput},
        Empty, Icon, IconLabel,
    },
    headless::message_scroller::TurnSequence,
};
use mikui_runtime::Direction;

#[derive(Default, Clone, PartialEq)]
pub(super) struct Options {
    pub empty: Option<(String, String)>,
    pub labels: Option<(String, String)>,
    pub hints: Option<(String, String)>,
}

pub(super) fn empty(
    tree: &mut AppTree,
    card: NodeId,
    registry: &LoweringRegistry,
    title: String,
    description: String,
) -> Result<NodeId, ClassParseError> {
    let id = Empty::with_recipe(title, recipe::empty_state())
        .description(description)
        .icon(
            Icon::from_document(glyph(Glyph::Chat), IconLabel::Decorative)
                .size(recipe::EMPTY_ICON_SIZE),
        )
        .lower_to_tree(tree, card, registry)?;
    tree.set_presentation(
        id,
        ViewGeometry {
            fill: true,
            full_width: true,
            ..Default::default()
        },
    );
    Ok(id)
}

#[derive(Clone, PartialEq)]
struct Parts {
    state: TurnSequence,
    controller: Controller,
    options: Options,
    reset: NodeId,
    button: NodeId,
    tail: NodeId,
    send: NodeId,
    hint: Option<NodeId>,
    viewport: NodeId,
    empty: Option<NodeId>,
    toggles: Vec<(NodeId, AnchorRole)>,
    rows: Vec<(NodeId, Option<AnchorRole>)>,
}

pub(super) fn visible(tree: &AppTree, root: NodeId) -> Option<(usize, AnchorRole)> {
    tree.binding::<Parts>(root)
        .map(|p| (p.state.visible_count(), p.state.role()))
}

pub(super) struct Mount<'a> {
    pub initial: usize,
    pub controller: Controller,
    pub options: Options,
    pub reset: NodeId,
    pub button: NodeId,
    pub tail: NodeId,
    pub empty: Option<NodeId>,
    pub viewport: NodeId,
    pub items: &'a [NodeId],
    pub roles: &'a [Option<AnchorRole>],
}

impl Mount<'_> {
    pub fn lower(
        self,
        tree: &mut AppTree,
        root: NodeId,
        card: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<(), ClassParseError> {
        let mut toggles = Vec::new();
        let mut hint = None;
        let send = if let Some((label, _)) = &self.options.labels {
            let line = rule(tree, card, recipe::RULE_HEIGHT)?;
            tree.set_presentation(line, recipe::RULE);
            let footer = tree.push_view(card, recipe::HISTORY_FOOTER)?;
            tree.set_presentation(
                footer,
                ViewGeometry {
                    padding: Some(recipe::PADDING),
                    ..Default::default()
                },
            );
            let send = Button::new(label)
                .size(ButtonSize::Default)
                .variant(ButtonVariant::Secondary)
                .rounded(true)
                .full_width(true)
                .on_press(|| {})
                .lower_to_tree(tree, footer, registry)?;
            if let Some((text, _)) = &self.options.hints {
                hint = Some(tree.push_text(footer, text, TextVariant::Body, recipe::HINT)?);
            }
            send
        } else {
            let footer = tree.push_view(card, recipe::TURN_FOOTER)?;
            tree.set_presentation(
                footer,
                ViewGeometry {
                    padding: Some(recipe::PADDING),
                    ..Default::default()
                },
            );
            let group = tree.push_view(footer, recipe::ROLE_GROUP)?;
            tree.set_presentation(
                group,
                ElementAttributes(vec![
                    ("data-slot", "toggle-group".into()),
                    ("role", "group".into()),
                    ("aria-label", "Select scroll anchor role".into()),
                ]),
            );
            for (role, label) in [
                (AnchorRole::User, "User"),
                (AnchorRole::Assistant, "Assistant"),
            ] {
                let toggle = tree.push_view(group, recipe::ROLE_BUTTON)?;
                tree.set_presentation(
                    toggle,
                    ViewGeometry {
                        height: Some(recipe::TURN_CONTROL_HEIGHT),
                        ..Default::default()
                    },
                );
                tree.set_presentation(toggle, recipe::ROLE_HOVER);
                tree.push_text(toggle, label, TextVariant::Body, recipe::ROLE_LABEL)?;
                toggles.push((toggle, role));
            }
            let spacer = tree.push_view(footer, "")?;
            tree.set_presentation(
                spacer,
                ViewGeometry {
                    fill: true,
                    ..Default::default()
                },
            );
            Button::new("")
                .accessible_name("Send Message")
                .icon(ButtonIconPosition::Start, glyph(Glyph::Up))
                .size(ButtonSize::Icon)
                .rounded(true)
                .on_press(|| {})
                .lower_to_tree(tree, footer, registry)?
        };
        part(tree, send, "message-scroller-send");
        crate::components::input_group::action_hover(tree, send);
        let mut controls = vec![self.reset, send];
        controls.extend(toggles.iter().map(|&(id, _)| id));
        let mut outputs = controls.clone();
        outputs.extend(self.items);
        outputs.extend(self.empty);
        outputs.extend(hint);
        outputs.extend([self.viewport, self.button, self.tail]);
        let mut input = binding(root, controls, outputs, handle);
        input.interactive = toggles.iter().map(|&(id, _)| id).collect();
        let parts = Parts {
            state: TurnSequence::new(self.items.len(), self.initial),
            controller: self.controller,
            options: self.options,
            reset: self.reset,
            button: self.button,
            tail: self.tail,
            send,
            hint,
            viewport: self.viewport,
            empty: self.empty,
            toggles,
            rows: self
                .items
                .iter()
                .copied()
                .zip(self.roles.iter().copied())
                .collect(),
        };
        parts.clear_scroll(tree);
        parts.project(tree, &mut input);
        tree.set_binding(root, input);
        tree.declare_ids::<ViewInput>(root);
        tree.set_binding(root, parts);
        Ok(())
    }
}

impl Parts {
    fn clear_scroll(&self, tree: &mut AppTree) {
        // The empty state removes the viewport from layout. Hide the
        // floating control immediately, even before a new measurement.
        flag(tree, self.button, "data-active", false);
        set_visible(tree, self.button, false);
        tree.set_button_state(self.button, "", true);
        tree.set_presentation(
            self.tail,
            ViewGeometry {
                height: Some(0),
                ..Default::default()
            },
        );
    }

    fn project(&self, tree: &mut AppTree, input: &mut ViewInput) {
        let count = self.state.visible_count();
        if let Some(empty) = self.empty {
            set_visible(tree, empty, count == 0);
            set_visible(tree, self.viewport, count != 0);
        }
        let advanced = self.state.can_reset();
        tree.set_button_state(self.reset, "", !advanced);
        let choose = |(first, next): &(String, String)| {
            if advanced {
                next.clone()
            } else {
                first.clone()
            }
        };
        let label = self.options.labels.as_ref().map(choose).unwrap_or_default();
        tree.set_button_state(self.send, &label, !self.state.can_append());
        if let (Some(hint), Some(copy)) = (self.hint, &self.options.hints) {
            tree.set_text(hint, &choose(copy));
        }
        for (index, &(id, role)) in self.rows.iter().enumerate() {
            set_visible(tree, id, index < count);
            if let Some(role) = role {
                flag(tree, id, "data-scroll-anchor", role == self.state.role());
            }
            if index >= count {
                flag(tree, id, "data-current", false);
            }
        }
        for &(id, role) in &self.toggles {
            let selected = role == self.state.role();
            let focused = role == self.state.focused_role();
            if focused {
                input.focus = Some(id);
            }
            let semantics = role.semantics(selected);
            tree.set_presentation(
                id,
                ElementAttributes(vec![
                    ("data-slot", "toggle-group-item".into()),
                    ("role", "button".into()),
                    ("aria-label", semantics.name.clone().unwrap_or_default()),
                    ("aria-pressed", selected.to_string()),
                    ("tabindex", if focused { "0" } else { "-1" }.into()),
                ]),
            );
            tree.set_presentation(id, semantics);
            tree.set_presentation(id, recipe::role_surface(selected));
        }
    }
}

fn handle(tree: &mut AppTree, root: NodeId, event: ViewEvent<'_>, _: f32) -> bool {
    let Some(mut parts) = tree.binding::<Parts>(root).cloned() else {
        return false;
    };
    let previous = parts.state.role();
    let reset = match event {
        ViewEvent::Activate(id) if id == parts.reset && parts.state.reset() => true,
        ViewEvent::Activate(id) if id == parts.send && parts.state.append() => false,
        ViewEvent::Activate(id) | ViewEvent::Key(id, _) => {
            let Some(&(_, role)) = parts.toggles.iter().find(|&&(toggle, _)| toggle == id) else {
                return false;
            };
            if let ViewEvent::Key(_, key) = event {
                parts.state.focus_role(role);
                if !parts
                    .state
                    .role_key(key, tree.direction(root) == Direction::Rtl)
                {
                    return false;
                }
            } else {
                parts.state.select_role(role);
            }
            previous != parts.state.role()
        }
        _ => return false,
    };
    if reset {
        let mut model = parts.controller.model.borrow_mut();
        model.reset();
        model.scroll_to_start();
        parts.clear_scroll(tree);
    }
    let mut input = tree.binding::<ViewInput>(root).unwrap().clone();
    parts.project(tree, &mut input);
    parts.controller.wake.request();
    tree.set_binding(root, input);
    tree.set_binding(root, parts);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{
        scroll_projection::{ScrollProjection, ScrollSample},
        MessageScroller, Mikui, Text,
    };

    #[test]
    fn measured_tail_is_excluded_from_the_next_measurement_and_cleared_on_reset() {
        let mut app = Mikui::new().child(
            MessageScroller::new("Thread", "")
                .sequence(1, "Join", "Reply")
                .item("before", Text::new("Before"))
                .anchor("join", "Join", Text::new("Joined"))
                .item("reply", Text::new("Reply")),
        );
        let tree = app.tree_mut();
        let root = tree
            .nodes()
            .find(|node| tree.binding::<Parts>(node.id).is_some())
            .unwrap()
            .id;
        let parts = tree.binding::<Parts>(root).unwrap().clone();
        let projection = tree.binding::<ScrollProjection>(root).unwrap().clone();
        let click =
            |tree: &mut AppTree, id| ViewInput::dispatch(tree, root, ViewEvent::Activate(id), 320.);
        let measure = |tree: &mut AppTree, offset, extent, reply| {
            let bounds = vec![(20., 220.), (272., 20.), (324., reply)];
            projection
                .observe(
                    tree,
                    ScrollSample {
                        width: 320.,
                        viewport: 300.,
                        offset,
                        extent,
                        bounds,
                    },
                )
                .target
        };
        let height = |tree: &AppTree| {
            tree.presentation::<ViewGeometry>(parts.tail)
                .unwrap()
                .height
                .unwrap()
        };
        for (toggle, _) in &parts.toggles {
            assert_eq!(tree.presentation(*toggle), Some(&recipe::ROLE_HOVER));
        }
        assert_eq!(measure(tree, 0., 300., 0.), None);
        assert!(click(tree, parts.send));
        assert_eq!(measure(tree, 0., 312., 0.), Some(188.));
        assert_eq!(height(tree), 176);
        assert_eq!(measure(tree, 188., 488., 0.), None);
        assert_eq!(height(tree), 176);
        assert!(click(tree, parts.send));
        assert!(!click(tree, parts.send));
        assert_eq!(measure(tree, 188., 640., 120.), None);
        assert_eq!(height(tree), 24);
        assert!(click(tree, parts.reset));
        assert_eq!(height(tree), 0);
        assert_eq!(visible(tree, root), Some((1, AnchorRole::User)));
        assert!(tree.get(parts.rows[1].0).unwrap().resolved.hidden);
    }

    #[test]
    fn unlabeled_turn_does_not_claim_a_later_outline_entry() {
        let mut app = Mikui::new().child(
            MessageScroller::new("Thread", "")
                .anchoring()
                .outline()
                .turn("one", true, Text::new("One"))
                .anchor("two", "Second", Text::new("Two")),
        );
        let tree = app.tree_mut();
        let root = tree
            .nodes()
            .find(|node| tree.binding::<Parts>(node.id).is_some())
            .unwrap()
            .id;
        let parts = tree.binding::<Parts>(root).unwrap().clone();
        let projection = tree.binding::<ScrollProjection>(root).unwrap().clone();
        let attr = |tree: &AppTree, id, key, value| {
            tree.presentation::<ElementAttributes>(id)
                .is_some_and(|attrs| attrs.0.iter().any(|(k, v)| *k == key && v == value))
        };
        let link = projection
            .outputs
            .iter()
            .copied()
            .find(|&id| attr(tree, id, "data-slot", "message-scroller-outline-link"))
            .unwrap();
        // Scroll until each turn has crossed the 64 px reading line.
        for (i, offset) in [0., 188.].into_iter().enumerate() {
            assert!(ViewInput::dispatch(
                tree,
                root,
                ViewEvent::Activate(parts.send),
                320.
            ));
            let sample = |offset| ScrollSample {
                width: 320.,
                viewport: 300.,
                offset,
                extent: 500.,
                bounds: vec![(20., 200.), (252., if i == 0 { 0. } else { 228. })],
            };
            projection.observe(tree, sample(0.));
            projection.observe(tree, sample(offset));
            assert!(
                attr(tree, parts.rows[i].0, "data-current", "true"),
                "turn {i}"
            );
            assert!(attr(
                tree,
                link,
                "aria-current",
                if i == 0 { "false" } else { "true" }
            ));
        }
    }

    #[test]
    fn role_selection_retains_focus_while_native_send_keeps_its_own() {
        let mut app = Mikui::new().child(
            MessageScroller::new("Thread", "")
                .anchoring()
                .empty_state("Empty", "Send")
                .turn("one", true, Text::new("One")),
        );
        let tree = app.tree_mut();
        let root = tree
            .nodes()
            .find(|node| tree.binding::<Parts>(node.id).is_some())
            .unwrap()
            .id;
        let parts = tree.binding::<Parts>(root).unwrap().clone();
        let user = parts.toggles[0].0;
        let assistant = parts.toggles[1].0;
        assert!(tree.get(parts.viewport).unwrap().resolved.hidden);
        assert_eq!(ViewInput::focus_target(tree, parts.send), None);
        assert!(ViewInput::dispatch(
            tree,
            root,
            ViewEvent::Activate(parts.send),
            320.
        ));
        assert!(!tree.get(parts.viewport).unwrap().resolved.hidden);
        assert!(ViewInput::dispatch(
            tree,
            root,
            ViewEvent::Key(user, "ArrowRight"),
            320.
        ));
        assert_eq!(ViewInput::focus_target(tree, user), Some(assistant));
        assert_eq!(visible(tree, root), Some((1, AnchorRole::User)));
        assert!(ViewInput::dispatch(
            tree,
            root,
            ViewEvent::Key(assistant, "Enter"),
            320.
        ));
        assert_eq!(visible(tree, root), Some((0, AnchorRole::Assistant)));
        assert!(tree.get(parts.viewport).unwrap().resolved.hidden);
    }
}
