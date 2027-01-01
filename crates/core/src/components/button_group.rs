use mikui_runtime::{view_geometry::ViewGeometry, AppTree, ClassParseError, NodeId, NodeKind};

use super::{
    field::FieldTarget, Button, Component, DropdownMenu, LowerToTree, LoweringRegistry, Separator,
    SeparatorOrientation, TextField,
};

/// Between the members of a group that holds another group.
const NESTED_GAP: u32 = 8;

/// What [`ButtonGroup::child`] takes.
#[non_exhaustive]
pub enum ButtonGroupChild {
    Button(Box<Button>),
    Group(ButtonGroup),
    DropdownMenu(Box<DropdownMenu>),
}

impl From<Button> for ButtonGroupChild {
    fn from(value: Button) -> Self {
        Self::Button(Box::new(value))
    }
}

impl From<ButtonGroup> for ButtonGroupChild {
    fn from(value: ButtonGroup) -> Self {
        Self::Group(value)
    }
}

impl From<DropdownMenu> for ButtonGroupChild {
    fn from(value: DropdownMenu) -> Self {
        Self::DropdownMenu(Box::new(value))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonGroupOrientation {
    #[default]
    Horizontal,
    Vertical,
}

/// Connected, independently actionable buttons. The group itself has no
/// selection, focus stop or action. Use [`super::SegmentedSelect`] for choices.
///
/// ```
/// use mikui_core::prelude::*;
/// let app = Mikui::new().child(
///     ButtonGroup::new().label("Draft")
///         .child(Button::new("Save").on_press(|| println!("saved")))
///         .separator()
///         .child(Button::new("Publish").on_press(|| println!("published"))),
/// );
/// ```
///
/// A group can hold other groups. It then spaces its members apart, and each
/// inner group joins only its own controls.
///
/// ```
/// use mikui_core::prelude::*;
/// let history = ButtonGroup::new().child(Button::new("Back"));
/// let edit = ButtonGroup::new()
///     .child(Button::new("Archive"))
///     .child(Button::new("Report"));
/// let app = Mikui::new().child(ButtonGroup::new().child(history).child(edit));
/// ```
///
/// The trigger of a [`DropdownMenu`] is joined like a Button. The menu's
/// content is not part of the group.
///
/// ```
/// use mikui_core::components::{DropdownMenu, MenuEntry};
/// use mikui_core::prelude::*;
/// let app = Mikui::new().child(
///     ButtonGroup::new().child(Button::new("Snooze")).child(
///         DropdownMenu::new(Button::new("More")).entries([MenuEntry::new("Archive")]),
///     ),
/// );
/// ```
pub struct ButtonGroup {
    label: String,
    class: String,
    orientation: ButtonGroupOrientation,
    members: Vec<(Member, bool)>,
    pending_separator: bool,
    origin: crate::origin::Origin,
}

impl Default for ButtonGroup {
    #[cfg_attr(debug_assertions, track_caller)]
    fn default() -> Self {
        Self {
            label: Default::default(),
            class: Default::default(),
            orientation: Default::default(),
            members: Default::default(),
            pending_separator: Default::default(),
            origin: crate::origin::Origin::caller(),
        }
    }
}

enum Member {
    Button(Box<Button>),
    Group(Box<ButtonGroup>),
    Menu(Box<DropdownMenu>),
    Input(TextField),
    Tooltip(Box<super::tooltip::ShortcutTooltip>),
}

/// A connected Button Group with one text input and independent actions.
pub struct InputButtonGroup(ButtonGroup);

impl InputButtonGroup {
    pub fn child(mut self, child: impl Into<ButtonGroupChild>) -> Self {
        self.0 = self.0.child(child);
        self
    }

    pub fn separator(mut self) -> Self {
        self.0 = self.0.separator();
        self
    }
}

impl Component for InputButtonGroup {
    fn id(&self) -> Option<&str> {
        self.0.members.iter().find_map(|(member, _)| match member {
            Member::Input(input) => input.id(),
            _ => None,
        })
    }
}

impl LowerToTree for InputButtonGroup {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.0.origin.enter();
        self.0.lower_to_tree(tree, parent, registry)
    }
}

impl ButtonGroup {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    pub fn orientation(mut self, orientation: ButtonGroupOrientation) -> Self {
        self.orientation = orientation;
        self
    }

    /// Join the tooltip's trigger to its adjacent actions.
    pub fn tooltip(mut self, tooltip: super::tooltip::ShortcutTooltip) -> Self {
        self.members
            .push((Member::Tooltip(Box::new(tooltip)), self.pending_separator));
        self.pending_separator = false;
        self
    }

    /// Append a [`Button`], a [`DropdownMenu`] or an inner [`ButtonGroup`].
    pub fn child(mut self, child: impl Into<ButtonGroupChild>) -> Self {
        let member = match child.into() {
            ButtonGroupChild::Button(button) => Member::Button(button),
            ButtonGroupChild::Group(group) => Member::Group(Box::new(group)),
            ButtonGroupChild::DropdownMenu(menu) => Member::Menu(menu),
        };
        self.members.push((member, self.pending_separator));
        self.pending_separator = false;
        self
    }

    /// Append the group's one text input at its current position.
    pub fn input(mut self, input: TextField) -> InputButtonGroup {
        self.members
            .push((Member::Input(input), self.pending_separator));
        self.pending_separator = false;
        InputButtonGroup(self)
    }

    /// Insert one decorative divider before the next member, perpendicular
    /// to the group. Leading, repeated and trailing dividers are ignored.
    pub fn separator(mut self) -> Self {
        self.pending_separator = !self.members.is_empty();
        self
    }
}

impl Component for ButtonGroup {}

impl LowerToTree for ButtonGroup {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let (axis, divider) = match self.orientation {
            ButtonGroupOrientation::Horizontal => ("flex", SeparatorOrientation::Vertical),
            ButtonGroupOrientation::Vertical => ("flex flex-col", SeparatorOrientation::Horizontal),
        };
        let class = if self.class.is_empty() {
            axis.to_owned()
        } else {
            format!("{axis} {}", self.class)
        };
        let group = tree.push_view(parent, class)?;
        let NodeKind::View(props) = &mut tree.get_mut(group).unwrap().kind else {
            unreachable!("push_view creates a View")
        };
        props.button_group = Some(std::mem::take(&mut self.label));
        if self
            .members
            .iter()
            .any(|(member, _)| matches!(member, Member::Group(_)))
        {
            tree.set_presentation(
                group,
                ViewGeometry {
                    gap: Some(NESTED_GAP),
                    ..Default::default()
                },
            );
        }
        for (member, separated) in self.members.drain(..) {
            if separated {
                Separator::new()
                    .orientation(divider)
                    .lower_to_tree(tree, group, registry)?;
            }
            match member {
                Member::Button(mut button) => {
                    button.lower_to_tree(tree, group, registry)?;
                }
                Member::Group(mut inner) => {
                    inner.lower_to_tree(tree, group, registry)?;
                }
                Member::Menu(mut menu) => {
                    menu.lower_to_tree(tree, group, registry)?;
                }
                Member::Tooltip(mut tooltip) => {
                    tooltip.lower_to_tree(tree, group, registry)?;
                }
                Member::Input(mut input) => {
                    let editor = input.lower_to_tree(tree, group, registry)?;
                    tree.set_binding(group, FieldTarget(editor));
                    tree.declare_ids::<FieldTarget>(group);
                    tree.set_presentation(
                        editor,
                        ViewGeometry {
                            fill: true,
                            ..Default::default()
                        },
                    );
                }
            }
        }
        Ok(group)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prelude::{ButtonVariant, Mikui};
    use mikui_runtime::{access_semantics, AccessRole};
    use std::{cell::Cell, rc::Rc};

    #[test]
    fn grouped_buttons_retain_their_own_actions_style_and_semantics() {
        let calls = Rc::new(Cell::new(0));
        let button = |n| {
            let calls = calls.clone();
            Button::new(format!("Action {n}")).on_press(move || calls.set(calls.get() + n))
        };
        let app = Mikui::new().child(
            ButtonGroup::new()
                .label("Edit")
                .class("mt-2")
                .child(
                    button(1)
                        .class("text-accent")
                        .variant(ButtonVariant::Outline),
                )
                .child(button(2).disabled(true))
                .child(button(4)),
        );
        let tree = app.tree();
        let group = tree
            .get(tree.get(tree.root()).unwrap().children[0])
            .unwrap();
        assert!(group.resolved.flex && !group.resolved.flex_column);
        assert_eq!(group.resolved.margin_top, Some(2));
        let semantics = access_semantics(group);
        assert_eq!(semantics.role, AccessRole::Group);
        assert_eq!(semantics.name.as_deref(), Some("Edit"));
        assert!(!semantics.focusable && semantics.actions.is_empty());
        assert_eq!(group.children.len(), 3);
        for (i, &id) in group.children.iter().enumerate() {
            let node = tree.get(id).unwrap();
            let NodeKind::Button(b) = &node.kind else {
                panic!("button")
            };
            let semantics = access_semantics(node);
            assert_eq!(semantics.role, AccessRole::Button);
            assert_eq!(semantics.focusable, i != 1);
            assert_eq!(semantics.disabled, i == 1);
            if i == 0 {
                assert_eq!(b.variant, ButtonVariant::Outline);
                assert_eq!(node.class.raw(), "text-accent");
            }
            let action = b.on_press.unwrap();
            if !b.disabled {
                assert!(tree.actions().fire(action).is_dirty());
                assert_eq!(calls.get(), if i == 0 { 1 } else { 5 });
            }
        }
    }

    #[test]
    fn a_group_of_groups_is_spaced_and_keeps_each_group() {
        let pair = || {
            ButtonGroup::new()
                .label("Inner")
                .child(Button::new("A"))
                .child(Button::new("B"))
        };
        let app = Mikui::new().child(
            ButtonGroup::new()
                .child(Button::new("Back"))
                .child(pair())
                .child(ButtonGroup::new().child(pair())),
        );
        let tree = app.tree();
        let gap = |id| tree.presentation::<ViewGeometry>(id).and_then(|g| g.gap);
        let outer = tree.get(tree.root()).unwrap().children[0];
        let [back, second, third] = tree.get(outer).unwrap().children[..] else {
            panic!("three members")
        };
        assert_eq!(gap(outer), Some(8));
        assert!(matches!(tree.get(back).unwrap().kind, NodeKind::Button(_)));
        // Only the group that directly holds a group is spaced.
        assert_eq!(gap(second), None);
        assert_eq!(gap(third), Some(8));
        let inner = tree.get(second).unwrap();
        assert_eq!(access_semantics(inner).role, AccessRole::Group);
        assert_eq!(access_semantics(inner).name.as_deref(), Some("Inner"));
        assert_eq!(inner.children.len(), 2);
    }

    #[test]
    fn divider_is_decorative_and_follows_the_final_axis() {
        for (axis, expected) in [
            (ButtonGroupOrientation::Horizontal, "vertical"),
            (ButtonGroupOrientation::Vertical, "horizontal"),
        ] {
            let app = Mikui::new().child(
                ButtonGroup::new()
                    .separator()
                    .child(Button::new("A"))
                    .separator()
                    .separator()
                    .child(Button::new("B"))
                    .separator()
                    .orientation(axis),
            );
            let tree = app.tree();
            let group = tree
                .get(tree.get(tree.root()).unwrap().children[0])
                .unwrap();
            assert_eq!(
                group.resolved.flex_column,
                axis == ButtonGroupOrientation::Vertical
            );
            assert_eq!(group.children.len(), 3);
            let line = tree.get(group.children[1]).unwrap();
            let NodeKind::Custom { type_name, props } = &line.kind else {
                panic!("divider")
            };
            assert_eq!(type_name, "separator");
            assert_eq!(props["orientation"], expected);
            assert_eq!(props["decorative"], true);
            assert!(!access_semantics(line).focusable);
        }
    }

    #[test]
    fn a_menu_is_one_member_with_its_trigger_directly_inside() {
        use crate::components::{overlay, MenuEntry};

        let menu = || DropdownMenu::new(Button::new("More")).entries([MenuEntry::new("Archive")]);
        let app = Mikui::new().child(
            ButtonGroup::new()
                .child(Button::new("Snooze"))
                .separator()
                .child(menu()),
        );
        let tree = app.tree();
        let group = tree.get(tree.root()).unwrap().children[0];
        let [_, _, root] = tree.get(group).unwrap().children[..] else {
            panic!("a Button, a divider and a menu")
        };
        let (trigger, panel) = overlay::parts(tree, root).expect("a menu");
        assert_eq!(tree.get(trigger).unwrap().parent, Some(root));
        assert!(matches!(
            tree.get(trigger).unwrap().kind,
            NodeKind::Button(_)
        ));
        assert!(overlay::is_panel(tree, panel));
        // A menu is no inner group, so the group adds no space.
        assert!(tree.presentation::<ViewGeometry>(group).is_none());
    }
}
