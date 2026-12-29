//! Ordinary anchored Popover parts and trigger routing.
use crate::{
    components::{
        overlay::{self, AnchorPlacement, AnchorSide, AnchorSpec, Bounds, Input},
        view_input::{EditorProjection, Passive},
        Button, Component, LowerToTree, LoweringRegistry,
    },
    headless::popover,
};
use mikui_runtime::{
    tree::Retired,
    view_geometry::{DisabledScope, ElementAttributes, Frameless, Unbordered, ViewGeometry},
    ActionId, AppTree, ClassParseError, Direction, NodeId, NodeKind, TextVariant,
};
use mikui_style::popover::{self as style, PopoverRecipe};

pub use crate::components::overlay::AnchorAlign as PopoverAlign;

/// An anchored, non-modal panel with retained, ordinary component content.
pub struct PopoverContent {
    trigger: Button,
    title: Option<String>,
    description: Option<String>,
    accessible_name: Option<String>,
    children: Vec<Child>,
    direction: Option<Direction>,
    width: Option<u32>,
    side: AnchorSide,
    align: PopoverAlign,
    side_offset: Option<f32>,
    align_offset: Option<f32>,
    spacious: bool,
    disabled: bool,
    reset_fields: bool,
    retired: Retired,
    origin: crate::origin::Origin,
}

enum Child {
    Text(String),
    Component(Box<dyn Component>),
}

impl PopoverContent {
    #[cfg_attr(debug_assertions, track_caller)]
    pub(super) fn new(trigger: Button) -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            trigger,
            title: None,
            description: None,
            accessible_name: None,
            children: Vec::new(),
            direction: None,
            width: None,
            side: AnchorSide::Bottom,
            align: PopoverAlign::Center,
            side_offset: None,
            align_offset: None,
            spacious: false,
            disabled: false,
            reset_fields: false,
            retired: Retired::default(),
        }
    }

    pub fn title(mut self, text: impl Into<String>) -> Self {
        self.title = Some(text.into());
        self
    }

    pub fn description(mut self, text: impl Into<String>) -> Self {
        self.description = Some(text.into());
        self
    }

    /// Name the panel when its visible heading is missing or insufficient.
    pub fn accessible_name(mut self, name: impl Into<String>) -> Self {
        self.accessible_name = Some(name.into());
        self
    }

    pub fn child(mut self, child: impl Component + 'static) -> Self {
        self.children.push(Child::Component(Box::new(child)));
        self
    }

    /// Append ordinary body text in source order.
    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.children.push(Child::Text(text.into()));
        self
    }

    pub fn width(mut self, width: u32) -> Self {
        self.width = Some(width.max(1));
        self
    }

    pub fn side(mut self, side: AnchorSide) -> Self {
        self.side = side;
        self
    }

    pub fn align(mut self, align: PopoverAlign) -> Self {
        self.align = align;
        self
    }

    /// Set the distance, in logical pixels, between the trigger and the panel.
    pub fn side_offset(mut self, offset: f32) -> Self {
        self.side_offset = offset.is_finite().then_some(offset);
        self
    }

    /// Move the panel along the alignment axis, in logical pixels.
    pub fn align_offset(mut self, offset: f32) -> Self {
        self.align_offset = offset.is_finite().then_some(offset);
        self
    }

    pub fn direction(mut self, direction: Direction) -> Self {
        self.direction = Some(direction);
        self
    }

    /// Increase heading emphasis and the spacing between sections.
    pub fn spacious(mut self) -> Self {
        self.spacious = true;
        self
    }

    /// Restore ordinary text fields to their initial values when opening.
    pub fn reset_fields_on_open(mut self) -> Self {
        self.reset_fields = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl Component for PopoverContent {}

impl LowerToTree for PopoverContent {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let recipe = style::popover(self.spacious);
        let mut trigger = std::mem::replace(&mut self.trigger, Button::new(""));
        if self.disabled
            || tree.inherits_disabled(parent)
            || tree.presentation::<DisabledScope>(parent).is_some()
        {
            trigger = trigger.disabled(true);
        }
        if trigger.on_press_handler().is_none() {
            trigger = trigger.on_press(|| {});
        }
        let title = self
            .title
            .as_deref()
            .filter(|title| !title.trim().is_empty());
        let description = self
            .description
            .as_deref()
            .filter(|text| !text.trim().is_empty());
        let accessible_name = self
            .accessible_name
            .as_deref()
            .filter(|name| !name.trim().is_empty());
        let children = std::mem::take(&mut self.children);
        let direction = self.direction;
        let align = self.align;
        let reset_fields = self.reset_fields;
        let mut spec = AnchorSpec {
            nested: false,
            end: false,
            rtl: false,
            width: self.width.unwrap_or(recipe.width) as f32,
            height: f32::INFINITY,
            gap: self.side_offset.unwrap_or(recipe.side_offset),
            inset: recipe.inset,
            radius: recipe.radius,
            outputs: vec![],
            focus: None,
            placement: Some(AnchorPlacement {
                side: self.side,
                align_offset: self.align_offset.unwrap_or(recipe.align_offset),
                auto_height: true,
                auto_width: false,
            }),
        };
        self.retired.edit(tree, |draft| {
            let root = draft.push_view(parent, recipe.root)?;
            draft.set_direction(root, direction);
            part(draft, root, "popover");
            let trigger = trigger.lower_to_tree(draft, root, registry)?;
            let mut attributes = draft
                .presentation::<ElementAttributes>(trigger)
                .cloned()
                .unwrap_or_default();
            attributes
                .0
                .retain(|(name, _)| !matches!(*name, "data-slot" | "aria-haspopup"));
            attributes.0.extend([
                ("data-slot", "popover-trigger".into()),
                ("aria-haspopup", "dialog".into()),
            ]);
            draft.set_presentation(trigger, attributes);
            let name = accessible_name
                .or(title)
                .map(str::to_owned)
                .or_else(|| {
                    draft
                        .get(trigger)
                        .and_then(|node| mikui_runtime::tree_access_semantics(draft, node).name)
                        .filter(|name| !name.trim().is_empty())
                })
                .unwrap_or_else(|| "Popover".into());
            let panel = draft.push_view(root, recipe.panel)?;
            draft.set_presentation(panel, align);
            draft.set_presentation(panel, overlay::CollisionRule::Popup);
            draft.set_presentation(panel, overlay::CloseOnFocusExit);
            draft.set_presentation(panel, recipe.elevation);
            draft.set_presentation(panel, ViewGeometry::default());
            draft.set_presentation(
                panel,
                ElementAttributes(vec![
                    ("data-slot", "popover-content".into()),
                    ("role", "dialog".into()),
                    ("aria-label", name.clone()),
                    ("tabindex", "-1".into()),
                ]),
            );
            draft.set_presentation(panel, popover::semantics(&name, description));
            let viewport = draft.push_scroll_area(panel, recipe.viewport)?;
            draft.set_presentation(viewport, Frameless);
            // The panel has a ring, not a border: the scroll area adds no pixel.
            draft.set_presentation(viewport, Unbordered);
            // The scroll container groups the panel controls. Reverse Tab from
            // the first editor must reach the trigger in one step.
            draft.set_presentation(viewport, Passive);
            draft.set_presentation(
                viewport,
                ElementAttributes(vec![
                    ("data-slot", "popover-viewport".into()),
                    ("tabindex", "-1".into()),
                ]),
            );
            let body = draft.push_view(viewport, recipe.body)?;
            draft.set_presentation(
                body,
                ViewGeometry {
                    padding: Some(recipe.padding),
                    gap: Some(recipe.gap),
                    ..Default::default()
                },
            );
            part(draft, body, "popover-body");
            lower_heading(
                draft,
                body,
                &recipe,
                title,
                description,
                accessible_name.is_none(),
            )?;
            for child in children {
                match child {
                    Child::Text(text) => {
                        let id = draft.push_text(body, text, TextVariant::Body, recipe.text)?;
                        draft.set_presentation(id, recipe.text_rhythm);
                    }
                    Child::Component(child) => {
                        registry.lower_boxed(child, draft, body)?;
                    }
                }
            }
            if reset_fields {
                let fields = popover::descendants(draft, panel, None)
                    .filter(|&id| draft.binding::<EditorProjection>(id).is_none());
                let defaults = popover::EditorDefaults::capture(draft, fields);
                spec.outputs.extend(defaults.ids());
                draft.set_binding(panel, defaults);
            }
            overlay::bind_anchor(draft, root, trigger, panel, spec);
            overlay::bind_route(draft, trigger, root, trigger_input);
            Ok(root)
        })
    }
}

fn lower_heading(
    tree: &mut AppTree,
    parent: NodeId,
    recipe: &PopoverRecipe,
    title: Option<&str>,
    description: Option<&str>,
    use_title: bool,
) -> Result<(), ClassParseError> {
    if title.is_none() && description.is_none() {
        return Ok(());
    }
    let header = tree.push_view(parent, recipe.heading)?;
    tree.set_presentation(
        header,
        ViewGeometry {
            gap: Some(recipe.header_gap),
            ..Default::default()
        },
    );
    part(tree, header, "popover-header");
    if let Some(title) = title {
        let id = tree.push_text(header, title, TextVariant::Heading3, recipe.title)?;
        tree.set_presentation(id, recipe.title_rhythm);
        let mut attrs = vec![("data-slot", "popover-title".into())];
        if use_title {
            attrs.push(("data-mikui-overlay-title", String::new()));
        }
        tree.set_presentation(id, ElementAttributes(attrs));
    }
    if let Some(description) = description {
        let id = tree.push_text(header, description, TextVariant::Body, recipe.description)?;
        tree.set_presentation(id, recipe.text_rhythm);
        tree.set_presentation(
            id,
            ElementAttributes(vec![
                ("data-slot", "popover-description".into()),
                ("data-mikui-overlay-description", String::new()),
            ]),
        );
    }
    Ok(())
}

fn part(tree: &mut AppTree, id: NodeId, name: &'static str) {
    tree.set_presentation(id, Passive);
    tree.set_presentation(id, ElementAttributes(vec![("data-slot", name.into())]));
}

fn trigger_input(
    tree: &mut AppTree,
    root: NodeId,
    id: NodeId,
    input: Input<'_>,
    viewport: Bounds,
    actions: &mut Vec<ActionId>,
) -> Option<NodeId> {
    let key = match input {
        Input::Activate => None,
        Input::Key(key) => Some(key),
        _ => return None,
    };
    let (trigger, panel) = overlay::parts(tree, root)?;
    let NodeKind::Button(button) = &tree.get(id)?.kind else {
        return None;
    };
    if id != trigger {
        return None;
    }
    let disabled = button.disabled || tree.inherits_disabled(id);
    let action = button.on_press;
    let focus = match popover::toggle(key, overlay::expanded(tree, trigger), disabled)? {
        popover::Toggle::Close => overlay::close_anchor(tree, root),
        popover::Toggle::Open => {
            // Resolve each composite once per open. The next open observes
            // live child removals and any change in the roving Tab stop.
            let mut stops = std::collections::HashMap::new();
            let target = popover::initial_focus(tree, panel, viewport.width, |id| {
                use crate::components::{calendar, toggle_group};
                if let Some(group) = toggle_group::group(tree, id) {
                    let stop = stops
                        .entry(group)
                        .or_insert_with(|| toggle_group::tab_stop(tree, group));
                    return *stop == Some(id);
                }
                tree.get(id).is_some_and(calendar::is_tab_stop)
            });
            overlay::set_anchor_focus(tree, panel, target);
            let focus = overlay::open_control(tree, trigger, viewport);
            if focus.is_some() {
                if let Some(defaults) = tree.binding::<popover::EditorDefaults>(panel).cloned() {
                    defaults.restore(tree, panel);
                }
            }
            focus
        }
    };
    // Native click dispatch already calls the Button action. A handled key
    // bypasses it and must forward the same action once.
    if focus.is_some() && key.is_some() {
        actions.extend(action.filter(|&action| tree.actions().contains(action)));
    }
    focus
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{Popover, TextField};
    use std::{cell::Cell, rc::Rc};

    const WIDE: Bounds = Bounds {
        x: 0.,
        y: 0.,
        width: 500.,
        height: 600.,
    };
    const NARROW: Bounds = Bounds {
        width: 320.,
        height: 310.,
        ..WIDE
    };

    fn mount(mut popup: PopoverContent) -> (AppTree, NodeId, NodeId, NodeId) {
        let mut tree = AppTree::new();
        let parent = tree.root();
        let root = popup
            .lower_to_tree(&mut tree, parent, &LoweringRegistry::with_defaults())
            .unwrap();
        let (trigger, panel) = overlay::parts(&tree, root).unwrap();
        (tree, root, trigger, panel)
    }

    fn attr<'a>(tree: &'a AppTree, node: NodeId, name: &str) -> Option<&'a str> {
        tree.presentation::<ElementAttributes>(node)?
            .0
            .iter()
            .find_map(|(key, value)| (*key == name).then_some(value.as_str()))
    }

    fn place(popup: PopoverContent, viewport: Bounds, trigger: Bounds) -> Bounds {
        let (mut tree, _, button, _) = mount(popup);
        assert!(overlay::activate(&mut tree, button, viewport).is_some());
        let mut layer = overlay::layers(&tree, viewport)[0];
        layer.rect.height = 60.;
        overlay::place(&tree, &mut layer, viewport, trigger);
        layer.rect
    }

    #[test]
    fn alignment_offsets_follow_direction_and_the_aligned_edge() {
        let trigger = Bounds {
            x: 160.,
            y: 200.,
            width: 70.,
            height: 30.,
        };
        for (align, ltr, rtl) in [
            (PopoverAlign::Start, 165., 65.),
            (PopoverAlign::Center, 120., 110.),
            (PopoverAlign::End, 65., 165.),
        ] {
            for (direction, expected) in [(Direction::Ltr, ltr), (Direction::Rtl, rtl)] {
                let rect = place(
                    Popover::with_trigger(Button::new("Open"))
                        .width(160)
                        .align(align)
                        .direction(direction)
                        .side_offset(7.)
                        .align_offset(5.),
                    WIDE,
                    trigger,
                );
                assert_eq!((rect.x, rect.y, rect.width), (expected, 237., 160.));
            }
        }
    }

    #[test]
    fn a_constrained_inline_anchor_can_flip_to_the_block_axis() {
        let trigger = Bounds {
            x: 130.,
            y: 260.,
            width: 70.,
            height: 30.,
        };
        let popup = || {
            Popover::with_trigger(Button::new("Open"))
                .width(160)
                .side(AnchorSide::InlineStart)
                .direction(Direction::Rtl)
                .side_offset(7.)
        };
        let rect = place(popup(), WIDE, trigger);
        assert_eq!((rect.x, rect.y, rect.width), (207., 245., 160.));
        let rect = place(popup(), NARROW, trigger);
        assert_eq!((rect.x, rect.y, rect.width), (85., 193., 160.));
    }

    #[test]
    fn trigger_toggles_and_resets_the_same_first_available_editor() {
        let callbacks = Rc::new(Cell::new(0));
        let observed = callbacks.clone();
        let (mut tree, root, trigger, panel) = mount(
            Popover::with_trigger(
                Button::new("Dimensions").on_press(move || observed.set(observed.get() + 1)),
            )
            .title("Edit dimensions")
            .description("Choose a width")
            .child(TextField::new("hidden").class("hidden md:block"))
            .child(TextField::new("disabled").disabled(true))
            .child(TextField::new("100%").id("width"))
            .reset_fields_on_open(),
        );
        let field = popover::descendants(&tree, panel, None)
            .find(|&id| matches!(&tree.get(id).unwrap().kind, NodeKind::TextField(field) if field.value == "100%"))
            .unwrap();
        assert!(overlay::outputs(&tree, root).contains(&field));
        assert_eq!(
            overlay::route(&mut tree, trigger, Input::Key("Enter"), NARROW),
            Some(field)
        );
        assert_eq!(callbacks.get(), 1);
        assert!(overlay::expanded(&tree, trigger));
        assert_eq!(overlay::layers(&tree, NARROW)[0].focus, Some(field));
        assert!(tree.set_text_field_value(field, "120%", 4, None));
        assert_eq!(
            overlay::route(&mut tree, trigger, Input::Key(" "), NARROW),
            Some(trigger)
        );
        assert_eq!(callbacks.get(), 2);
        assert!(!overlay::expanded(&tree, trigger));
        assert_eq!(overlay::activate(&mut tree, trigger, NARROW), Some(field));
        assert!(
            matches!(&tree.get(field).unwrap().kind, NodeKind::TextField(field) if field.value == "100%")
        );
        assert_eq!(callbacks.get(), 2);
    }

    #[test]
    fn preserves_trigger_title_and_focuses_first_enabled_action_before_an_editor() {
        let (mut tree, _, trigger, panel) = mount(
            Popover::with_trigger(Button::new("Open").title("More options"))
                .child(Button::new("Disabled").disabled(true).on_press(|| {}))
                .child(Button::new("Apply").on_press(|| {}))
                .child(TextField::new("Value")),
        );
        assert_eq!(attr(&tree, trigger, "title"), Some("More options"));
        let apply = popover::descendants(&tree, panel, None)
            .find(|&id| matches!(&tree.get(id).unwrap().kind, NodeKind::Button(b) if b.label == "Apply"))
            .unwrap();
        assert_eq!(overlay::activate(&mut tree, trigger, WIDE), Some(apply));
    }

    #[test]
    fn calendar_tab_order_applies_only_to_buttons() {
        let (mut tree, _, trigger, panel) = mount(
            Popover::with_trigger(Button::new("Open"))
                .child(Button::new("Apply").class("calendar-day").on_press(|| {}))
                .child(TextField::new("First").class("calendar-day"))
                .child(TextField::new("Second")),
        );
        let first = popover::descendants(&tree, panel, None)
            .find(|&id| matches!(&tree.get(id).unwrap().kind, NodeKind::TextField(_)))
            .unwrap();
        assert_eq!(overlay::activate(&mut tree, trigger, WIDE), Some(first));
    }

    #[test]
    fn native_link_is_not_a_calendar_action() {
        let (mut tree, _, trigger, panel) = mount(
            Popover::with_trigger(Button::new("Open"))
                .child(
                    Button::new("Details")
                        .link("#details")
                        .class("calendar-day"),
                )
                .child(TextField::new("Label")),
        );
        let link = popover::descendants(&tree, panel, None)
            .find(|&id| matches!(&tree.get(id).unwrap().kind, NodeKind::Button(_)))
            .unwrap();
        assert_eq!(overlay::activate(&mut tree, trigger, WIDE), Some(link));
    }

    #[test]
    fn opening_respects_the_current_roving_tab_stop() {
        use crate::components::{toggle_group, ToggleGroup, ToggleGroupItem};
        let (mut tree, _, trigger, panel) = mount(
            Popover::with_trigger(Button::new("Open"))
                .child(
                    ToggleGroup::single("Style")
                        .item(ToggleGroupItem::new("Plain"))
                        .item(ToggleGroupItem::new("Bold").pressed(true)),
                )
                .child(TextField::new("Label")),
        );
        let group = popover::descendants(&tree, panel, None)
            .find(|&id| toggle_group::tab_stop(&tree, id).is_some())
            .unwrap();
        let selected = tree.get(group).unwrap().children[1];
        assert_eq!(toggle_group::tab_stop(&tree, group), Some(selected));
        assert_eq!(overlay::activate(&mut tree, trigger, WIDE), Some(selected));
        overlay::dismiss(&mut tree, false);
        tree.remove_node(selected).unwrap();
        let remaining = tree.get(group).unwrap().children[0];
        assert_eq!(overlay::activate(&mut tree, trigger, WIDE), Some(remaining));
    }

    #[test]
    fn focus_exit_only_dismisses_its_own_popup_branch() {
        let (mut tree, first_root, first, _) = mount(Popover::with_trigger(Button::new("First")));
        let parent = tree.root();
        let second_root = Popover::with_trigger(Button::new("Second"))
            .lower_to_tree(&mut tree, parent, &LoweringRegistry::with_defaults())
            .unwrap();
        let (second, _) = overlay::parts(&tree, second_root).unwrap();
        assert_eq!(overlay::focus_scope(&tree, first), Some(first_root));
        assert!(overlay::activate(&mut tree, first, WIDE).is_some());
        assert!(overlay::activate(&mut tree, second, WIDE).is_some());
        assert!(overlay::dismiss_on_focus_exit(&mut tree, first));
        assert!(!overlay::expanded(&tree, first));
        assert!(overlay::expanded(&tree, second));
        assert_eq!(overlay::layers(&tree, WIDE)[0].root, second_root);
    }

    #[test]
    fn empty_focus_order_uses_the_named_panel_and_disabled_trigger_stays_closed() {
        let (mut tree, _, trigger, panel) = mount(
            Popover::with_trigger(Button::new("Open"))
                .title("Dimensions")
                .description("Extra settings")
                .accessible_name("Custom name"),
        );
        assert_eq!(overlay::activate(&mut tree, trigger, WIDE), Some(panel));
        assert_eq!(attr(&tree, panel, "role"), Some("dialog"));
        assert_eq!(attr(&tree, panel, "aria-label"), Some("Custom name"));
        let heading = popover::descendants(&tree, panel, None)
            .find(|&id| attr(&tree, id, "data-slot") == Some("popover-title"))
            .unwrap();
        assert_eq!(attr(&tree, heading, "data-mikui-overlay-title"), None);
        let (mut tree, _, trigger, _) =
            mount(Popover::with_trigger(Button::new("Unavailable").disabled(true)).text("Details"));
        assert_eq!(overlay::activate(&mut tree, trigger, WIDE), None);
        assert!(overlay::layers(&tree, WIDE).is_empty());
    }
}
