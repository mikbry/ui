//! Form composition over ordinary Views, Labels and controls. Only controls
//! with an accessible label target on all three backends are accepted.

use mikui_runtime::view_geometry::{
    ContentInsets, ElementAttributes, GroupOpacity, ResponsiveRow, ViewGeometry,
};
pub use mikui_runtime::FieldOrientation;
use mikui_runtime::{
    AppTree, ButtonVariant, ClassParseError, FieldSlot, NodeId, NodeKind, TextVariant,
};
use mikui_style::field::field as field_recipe;
pub use mikui_style::field::FieldWidth;
use mikui_style::measured::shadcn_nova::choice_card;

use super::{
    slider, textarea, view_input::ViewInput, Badge, Button, ButtonSize, Checkbox, Component,
    InputButtonGroup, InputGroup, Label, LowerToTree, LoweringRegistry, RadioCards, RadioFields,
    RadioGroup, Select, Separator, Slider, Switch, TextField, Textarea, Toggle,
};

/// A supported control with its original state and callbacks. The renderer
/// associates a caption with the control, never with a radio option.
pub enum FieldControl {
    Input(TextField),
    Checkbox(Checkbox),
    Textarea(Textarea),
    Select(Select),
    RadioGroup(RadioGroup),
    Toggle(Toggle),
    Switch(Switch),
    Slider(Slider),
    InputGroup(InputGroup),
    InputButtonGroup(InputButtonGroup),
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct FieldTarget(pub NodeId);

impl mikui_runtime::reconcile::RemapIds for FieldTarget {
    fn remap_ids(&self, ids: &mikui_runtime::reconcile::Ids) -> Self {
        Self(ids.node(self.0))
    }
}

enum LabelAdornment {
    Required,
    Badge(Box<Badge>),
}

impl From<InputGroup> for FieldControl {
    fn from(value: InputGroup) -> Self {
        Self::InputGroup(value)
    }
}

impl From<InputButtonGroup> for FieldControl {
    fn from(value: InputButtonGroup) -> Self {
        Self::InputButtonGroup(value)
    }
}

impl From<TextField> for FieldControl {
    fn from(value: TextField) -> Self {
        Self::Input(value)
    }
}

impl From<Checkbox> for FieldControl {
    fn from(value: Checkbox) -> Self {
        Self::Checkbox(value)
    }
}

impl From<Textarea> for FieldControl {
    fn from(value: Textarea) -> Self {
        Self::Textarea(value)
    }
}

impl From<Select> for FieldControl {
    fn from(value: Select) -> Self {
        Self::Select(value)
    }
}

impl From<RadioGroup> for FieldControl {
    fn from(value: RadioGroup) -> Self {
        Self::RadioGroup(value)
    }
}

impl From<Toggle> for FieldControl {
    fn from(value: Toggle) -> Self {
        Self::Toggle(value)
    }
}

impl From<Switch> for FieldControl {
    fn from(value: Switch) -> Self {
        Self::Switch(value)
    }
}

impl From<Slider> for FieldControl {
    fn from(value: Slider) -> Self {
        Self::Slider(value)
    }
}

/// A labelled input with optional supporting text and validation messages.
/// A supplied control ID is preserved. Omit it for an automatic association.
///
/// For an on or off setting give it a [`Switch`]: the label names the switch,
/// and in a row the switch follows the text. A pressed [`Toggle`] is a button,
/// not a setting, and takes no [`Self::choice_card`].
///
/// ```
/// use mikui_core::components::{Field, FieldGroup, FieldSet, Mikui, TextField};
/// let fields = FieldGroup::new().child(
///     Field::new("Email", TextField::new("").id("email"))
///         .description("Used for receipts.")
///         .errors(["Enter an email address."]),
/// );
/// let app = Mikui::new().child(FieldSet::new("Billing", fields));
/// ```
pub struct Field {
    label: String,
    control: FieldControl,
    orientation: FieldOrientation,
    description: Description,
    description_before_control: bool,
    errors: Vec<String>,
    invalid: bool,
    required: bool,
    disabled: bool,
    choice_card: bool,
    normal_label: bool,
    label_classes: String,
    label_column: Option<&'static str>,
    label_adornment: Option<LabelAdornment>,
    class: String,
    width: Option<FieldWidth>,
    origin: crate::origin::Origin,
}

impl Field {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(label: impl Into<String>, control: impl Into<FieldControl>) -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            label: label.into(),
            control: control.into(),
            orientation: FieldOrientation::default(),
            description: Description::default(),
            description_before_control: false,
            errors: Vec::new(),
            invalid: false,
            required: false,
            disabled: false,
            choice_card: false,
            normal_label: false,
            label_classes: String::new(),
            label_column: None,
            label_adornment: None,
            class: String::new(),
            width: None,
        }
    }

    pub fn orientation(mut self, orientation: FieldOrientation) -> Self {
        self.orientation = orientation;
        self
    }

    /// Place the complete label, including any adornment, in its own column.
    pub(crate) fn inline_columns(mut self, row: &str, column: &'static str, editor: &str) -> Self {
        self.orientation = FieldOrientation::Horizontal;
        self.class = format!("{row} {}", self.class);
        self.label_column = Some(column);
        if let FieldControl::Input(input) = self.control {
            let class = format!("{editor} {}", input.class_name());
            self.control = FieldControl::Input(input.class(class.trim_end()));
        }
        self
    }

    pub fn label_class(mut self, class: impl Into<String>) -> Self {
        self.label_classes = class.into();
        self
    }

    /// Use normal-weight text for the label.
    pub fn normal_label(mut self) -> Self {
        self.normal_label = true;
        self
    }

    /// Mark the control required and show a visual indicator beside its label.
    pub fn required_indicator(mut self) -> Self {
        self.required = true;
        self.label_adornment = Some(LabelAdornment::Required);
        self
    }

    /// Place supporting metadata at the inline end of the label row.
    pub fn label_badge(mut self, badge: Badge) -> Self {
        self.label_adornment = Some(LabelAdornment::Badge(Box::new(badge)));
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    pub fn width(mut self, width: FieldWidth) -> Self {
        self.width = Some(width);
        self
    }

    /// Make the whole field a padded, clickable option: a Checkbox before its
    /// text, or a Switch after it. A Switch's own [`Switch::label`] is left
    /// out, as the Field's label names it. For any other control, a pressed
    /// [`Toggle`] included, this does nothing.
    pub fn choice_card(mut self) -> Self {
        self.choice_card = true;
        self
    }

    /// The same as [`Self::choice_card`].
    pub fn checkbox_card(self) -> Self {
        self.choice_card()
    }

    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Description::text(description);
        self
    }

    /// Show help before the control in source and reading order.
    pub fn description_before_control(mut self) -> Self {
        self.description_before_control = true;
        self
    }

    /// Display a link alongside the help text.
    pub fn description_link(
        mut self,
        prefix: impl Into<String>,
        label: impl Into<String>,
        href: impl Into<String>,
    ) -> Self {
        self.description = Description::link(prefix, label, href);
        self
    }

    /// Nonblank, distinct messages in source order. Errors imply invalidity.
    pub fn errors(mut self, errors: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.errors = normalize_errors(errors);
        self
    }

    /// Mark invalid even without an error message.
    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }

    /// Mark the control as required. Optional by default, and independent of
    /// validation: a required control is not invalid until it is marked so or
    /// given messages. Exposed as `aria-required` in the DOM, through the
    /// accessibility snapshot, and as a "(required)" label suffix in Console.
    pub fn required(mut self, required: bool) -> Self {
        self.required = required;
        self
    }

    /// Disabling a Field never re-enables an already disabled control.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

#[derive(Default)]
struct Description {
    text: String,
    link: Option<Button>,
}

impl Description {
    fn text(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            link: None,
        }
    }

    fn link(prefix: impl Into<String>, label: impl Into<String>, href: impl Into<String>) -> Self {
        Self {
            text: prefix.into(),
            link: Some(
                Button::new(label)
                    .variant(ButtonVariant::Link)
                    .size(ButtonSize::Inline)
                    .link(href),
            ),
        }
    }

    fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.link.is_none()
    }

    fn lower(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<(), ClassParseError> {
        if self.is_empty() {
            return Ok(());
        }
        let style = field_recipe();
        let text = std::mem::take(&mut self.text);
        if let Some(link) = &mut self.link {
            let row = tree.push_view(parent, style.description_with_link)?;
            let prefix = if text.trim().is_empty() {
                None
            } else {
                Some(tree.push_text(row, text, TextVariant::Body, style.description)?)
            };
            let link = link.lower_to_tree(tree, row, registry)?;
            super::button::description_link(tree, link);
            mark(tree, prefix.unwrap_or(link), FieldSlot::Description);
        } else {
            let id = tree.push_text(parent, text, TextVariant::Body, style.description)?;
            mark(tree, id, FieldSlot::Description);
        }
        Ok(())
    }
}

pub(super) fn field_geometry(width: Option<FieldWidth>, class: &str) -> ViewGeometry {
    ViewGeometry {
        max_width: width.map(FieldWidth::max_width),
        full_width: width.is_some() && !has_width_override(class),
        ..Default::default()
    }
}

pub(super) fn has_width_override(class: &str) -> bool {
    class.split_whitespace().any(|token| {
        token
            .rsplit(':')
            .next()
            .is_some_and(|utility| utility.starts_with("w-"))
    })
}

fn mark(tree: &mut AppTree, id: NodeId, part: FieldSlot) {
    tree.set_field_slot(id, part);
}

fn view(
    tree: &mut AppTree,
    parent: NodeId,
    class: &str,
    part: FieldSlot,
) -> Result<NodeId, ClassParseError> {
    let id = tree.push_view(parent, class)?;
    mark(tree, id, part);
    Ok(id)
}

/// Nonblank, distinct messages in source order.
fn normalize_errors(errors: impl IntoIterator<Item = impl Into<String>>) -> Vec<String> {
    let mut kept: Vec<String> = Vec::new();
    for message in errors {
        let message = message.into();
        if !message.trim().is_empty() && !kept.contains(&message) {
            kept.push(message);
        }
    }
    kept
}

#[derive(Clone, Debug, Default, PartialEq)]
struct LabelStyle {
    normal: bool,
    /// A card or slider title keeps its size's paired line.
    title: bool,
    classes: String,
}

impl LabelStyle {
    fn apply(
        &self,
        tree: &mut AppTree,
        label: NodeId,
        invalid: bool,
    ) -> Result<(), ClassParseError> {
        let recipe = field_recipe();
        // A line height of the caller's replaces the label's own.
        let mut own = self.classes.split_whitespace();
        let leading = if self.title || own.any(|c| c.starts_with("leading-")) {
            ""
        } else {
            recipe.label_leading
        };
        let class = format!(
            "{} {leading} {}",
            recipe.label(invalid, self.normal),
            self.classes
        );
        tree.set_class(label, class.trim_end())?;
        if self.normal {
            tree.set_presentation(
                label,
                ElementAttributes(vec![("data-weight", "normal".into())]),
            );
        }
        Ok(())
    }
}

/// Fill an Error container. Several messages share one list so the alert and
/// each item have the same direct children in the tree and in the DOM.
fn lower_messages(
    tree: &mut AppTree,
    error: NodeId,
    errors: &[String],
) -> Result<(), ClassParseError> {
    let messages = if errors.len() > 1 {
        view(tree, error, field_recipe().error, FieldSlot::ErrorList)?
    } else {
        error
    };
    for message in errors {
        let text = tree.push_text(
            messages,
            message.clone(),
            TextVariant::Body,
            field_recipe().message,
        )?;
        mark(tree, text, FieldSlot::Message);
    }
    Ok(())
}

/// Deterministic within a tree, including slots reused after a live removal.
pub fn field_id(field: NodeId) -> String {
    format!("mikui-field-{}-{}", field.index(), field.generation())
}

impl Component for Field {}

impl LowerToTree for Field {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let style = field_recipe();
        let grouped = matches!(self.control, FieldControl::RadioGroup(_));
        let checkbox = matches!(self.control, FieldControl::Checkbox(_));
        let switch = match &self.control {
            FieldControl::Switch(_) => true,
            FieldControl::Toggle(toggle) => toggle.is_switch(),
            _ => false,
        };
        let card = self.choice_card && (checkbox || switch);
        // A card is always one row, whatever the Field was given.
        let orientation = if card {
            FieldOrientation::Horizontal
        } else {
            self.orientation
        };
        if card {
            // The title names the Switch: a label of its own would nest.
            match &mut self.control {
                FieldControl::Switch(switch) => switch.label.clear(),
                FieldControl::Toggle(toggle) => toggle.label.clear(),
                _ => {}
            }
        }
        let leading = checkbox && orientation != FieldOrientation::Vertical;
        let title = card || matches!(self.control, FieldControl::Slider(_));
        let externally_named = matches!(
            self.control,
            FieldControl::Toggle(_) | FieldControl::Switch(_) | FieldControl::Slider(_)
        );
        let stretches = matches!(
            self.control,
            FieldControl::Input(_)
                | FieldControl::Select(_)
                | FieldControl::Textarea(_)
                | FieldControl::InputGroup(_)
                | FieldControl::InputButtonGroup(_)
        );
        let responsive_columns = stretches && orientation == FieldOrientation::Responsive;
        let control: &mut dyn LowerToTree = match &mut self.control {
            FieldControl::Input(c) => c,
            FieldControl::Checkbox(c) => c,
            FieldControl::Textarea(c) => c,
            FieldControl::Select(c) => c,
            FieldControl::RadioGroup(c) => c,
            FieldControl::Toggle(c) => c,
            FieldControl::Switch(c) => c,
            FieldControl::Slider(c) => c,
            FieldControl::InputGroup(c) => c,
            FieldControl::InputButtonGroup(c) => c,
        };
        let parts = match orientation {
            // As the reference aligns a row with text content.
            _ if card => "flex items-start gap-2",
            FieldOrientation::Vertical => style.field_vertical,
            FieldOrientation::Horizontal if self.description.is_empty() => style.field_centered,
            FieldOrientation::Horizontal | FieldOrientation::Responsive => style.field,
        };
        let option = if card { style.option } else { "" };
        let class = format!("{parts} {option} {}", self.class);
        let field = tree.push_view(parent, class.trim_end())?;
        if orientation == FieldOrientation::Responsive {
            tree.set_presentation(
                field,
                ResponsiveRow {
                    min_width: style.responsive_min_width,
                },
            );
        }
        let mut geometry = field_geometry(self.width, &self.class);
        geometry.padding = card.then_some(style.option_padding);
        if geometry != ViewGeometry::default() {
            tree.set_presentation(field, geometry);
        }
        if card {
            // Room for the border, which the padding lies inside.
            let border = choice_card::ROOT_BORDER_WIDTH;
            tree.set_presentation(
                field,
                ContentInsets {
                    inline: border,
                    top: border,
                    bottom: border,
                },
            );
        }
        let supplied = control.id().filter(|s| !s.trim().is_empty());
        let automatic_id = supplied.is_none();
        let id = supplied
            .map(str::to_owned)
            .unwrap_or_else(|| field_id(field));
        // With no label text there is no label node, and the control keeps its name.
        let named = !self.label.trim().is_empty();
        // A badge still needs its place.
        let labelled = named || matches!(self.label_adornment, Some(LabelAdornment::Badge(_)));
        let accessible_name = (externally_named && named).then(|| self.label.clone());
        let mut text = std::mem::take(&mut self.label);
        // The card is its control's label, so its title is plain text.
        let mut label = (!card && named).then(|| {
            let label = Label::new(std::mem::take(&mut text));
            if grouped {
                label
            } else {
                label.for_id(&id)
            }
        });
        let mut adornment = self.label_adornment.take();
        let mut badge_node = None;
        let mut lower_label = |tree: &mut AppTree,
                               parent|
         -> Result<Option<NodeId>, ClassParseError> {
            if !labelled {
                return Ok(None);
            }
            if !named {
                if let Some(LabelAdornment::Badge(badge)) = &mut adornment {
                    badge_node = Some(badge.lower_to_tree(tree, parent, registry)?);
                }
                return Ok(None);
            }
            let parent = match self.label_column {
                Some(column) => tree.push_view(parent, column)?,
                None => parent,
            };
            let mut caption = |tree: &mut AppTree, parent| match &mut label {
                Some(label) => label.lower_to_tree(tree, parent, registry),
                None => tree.push_text(parent, std::mem::take(&mut text), TextVariant::Body, ""),
            };
            let Some(adornment) = &mut adornment else {
                return caption(tree, parent).map(Some);
            };
            let class = match adornment {
                LabelAdornment::Required => style.label_row,
                LabelAdornment::Badge(_) => style.label_with_badge,
            };
            let row = tree.push_view(parent, class)?;
            let label = caption(tree, row)?;
            match adornment {
                LabelAdornment::Required if self.required => {
                    let indicator =
                        tree.push_text(row, "*", TextVariant::Body, style.required_indicator)?;
                    tree.set_presentation(
                        indicator,
                        ElementAttributes(vec![("aria-hidden", "true".into())]),
                    );
                }
                LabelAdornment::Badge(badge) => {
                    badge_node = Some(badge.lower_to_tree(tree, row, registry)?);
                }
                LabelAdornment::Required => {}
            }
            Ok(Some(label))
        };
        let content_view = |tree: &mut AppTree| -> Result<NodeId, ClassParseError> {
            let content = view(tree, field, style.content, FieldSlot::Content)?;
            tree.set_presentation(
                content,
                ViewGeometry {
                    gap: Some(style.content_gap),
                    fill: responsive_columns,
                    grow: responsive_columns.then_some(style.responsive_label_grow),
                    ..Default::default()
                },
            );
            Ok(content)
        };
        // With nothing beside the control, it goes inside the content, so that
        // no empty box is left to take a gap.
        let beside = labelled || !self.description.is_empty();
        let (content, caption, control_root) = if leading && beside {
            let target = control.lower_to_tree(tree, field, registry)?;
            let content = content_view(tree)?;
            let caption = lower_label(tree, content)?;
            self.description.lower(tree, content, registry)?;
            (content, caption, target)
        } else if beside
            && (card
                || orientation == FieldOrientation::Responsive
                || (orientation == FieldOrientation::Horizontal && !self.description.is_empty()))
        {
            let content = content_view(tree)?;
            let caption = lower_label(tree, content)?;
            self.description.lower(tree, content, registry)?;
            (
                content,
                caption,
                control.lower_to_tree(tree, field, registry)?,
            )
        } else if beside
            && orientation == FieldOrientation::Vertical
            && self.description_before_control
        {
            let caption = lower_label(tree, field)?;
            self.description.lower(tree, field, registry)?;
            let content = content_view(tree)?;
            (
                content,
                caption,
                control.lower_to_tree(tree, content, registry)?,
            )
        } else {
            let caption = lower_label(tree, field)?;
            let content = content_view(tree)?;
            let target = control.lower_to_tree(tree, content, registry)?;
            self.description.lower(tree, content, registry)?;
            (content, caption, target)
        };
        let target = tree
            .binding::<FieldTarget>(control_root)
            .map_or(control_root, |target| target.0);
        // A real Select's classes are on its trigger, inside its wrapper.
        let list = matches!(&tree.get(target).expect("just lowered").kind,
            NodeKind::Custom { props, .. } if super::select::is_list(props));
        let sized = if list { target } else { control_root };
        if stretches && !has_width_override(tree.get(sized).expect("just lowered").class.raw()) {
            let mut geometry = tree
                .presentation::<ViewGeometry>(control_root)
                .copied()
                .unwrap_or_default();
            geometry.full_width = true;
            geometry.fill |= responsive_columns;
            tree.set_presentation(control_root, geometry);
            if list {
                tree.set_presentation(
                    target,
                    ViewGeometry {
                        full_width: true,
                        ..Default::default()
                    },
                );
            }
        }
        // Under a real Select, the text and the errors keep the distance that
        // the reference has between the parts of a stacked field.
        if list && orientation == FieldOrientation::Vertical {
            if let Some(mut geometry) = tree.presentation::<ViewGeometry>(content).copied() {
                geometry.gap = Some(style.stacked_gap);
                tree.set_presentation(content, geometry);
            }
        }
        if self.disabled && target != control_root {
            disable_content(tree, control_root);
        }

        // Store effective flags on the leaf and the inherited constraint on the wrapper.
        // Selection, editing and callback ownership stay with that leaf.
        let mut disabled = self.disabled;
        let mut required = self.required;
        // The control's own flag is caller state: clearing messages restores it.
        let mut declared_invalid = self.invalid;
        let messages = !self.errors.is_empty();
        let invalid;
        // A Slider's first thumb is its control; the slider holds the flags.
        let slider = slider::parts::root_of(tree, target);
        if let Some(root) = slider {
            let (mut named, mut off) = (accessible_name, disabled);
            slider::parts::reconfigure(tree, root, |config| {
                off |= config.disabled;
                declared_invalid |= config.invalid;
                config.disabled = off;
                config.invalid = declared_invalid || messages;
                config.id = Some(id);
                if config.label.is_empty() {
                    config.label = named.take().unwrap_or_default();
                }
            });
            disabled = off;
            invalid = declared_invalid || messages;
        } else {
            match &mut tree.get_mut(target).expect("just lowered").kind {
                NodeKind::TextField(input) => {
                    input.id = Some(id);
                    input.disabled |= disabled;
                    required |= input.required;
                    input.required = required;
                    declared_invalid |= input.invalid;
                    invalid = declared_invalid || messages;
                    input.invalid = invalid;
                    disabled = input.disabled;
                }
                NodeKind::Custom { props, .. } => {
                    disabled |= props["disabled"] == true;
                    declared_invalid |= props["invalid"] == true;
                    invalid = declared_invalid || messages;
                    props["id"] = id.into();
                    props["disabled"] = disabled.into();
                    props["invalid"] = invalid.into();
                    if let Some(name) = accessible_name {
                        props["name"] = name.into();
                        super::switch::describe(tree, target);
                    }
                }
                _ => unreachable!("Field controls lower to a single input or custom leaf"),
            }
        }
        mark(tree, target, FieldSlot::Control);
        mark(
            tree,
            field,
            FieldSlot::Field {
                orientation,
                automatic_id,
                disabled: self.disabled,
                invalid,
                declared_invalid,
                required,
            },
        );
        if list {
            super::select::project(tree, target);
        }
        let label_style = LabelStyle {
            normal: self.normal_label,
            title,
            classes: std::mem::take(&mut self.label_classes),
        };
        if let Some(caption) = caption {
            mark(tree, caption, FieldSlot::Label);
            label_style.apply(tree, caption, invalid)?;
            tree.set_binding(caption, label_style);
            if disabled {
                tree.declare_opacity(caption, style.disabled_opacity);
            }
        }
        // The reference's badge is in the label, and fades with it.
        if let (true, Some(badge)) = (disabled, badge_node) {
            tree.declare_opacity(badge, style.disabled_opacity);
            tree.set_presentation(badge, GroupOpacity);
        }
        if !self.errors.is_empty() {
            let error = view(tree, content, style.error, FieldSlot::Error)?;
            lower_messages(tree, error, &self.errors)?;
        }
        Ok(field)
    }
}

/// A vertical collection. Separators and titles never enter focus order.
pub struct FieldGroup {
    items: Vec<GroupItem>,
    class: String,
    width: Option<FieldWidth>,
    compact: bool,
    orientation: FieldOrientation,
    row: GroupRow,
    retired: mikui_runtime::tree::Retired,
    origin: crate::origin::Origin,
}

impl Default for FieldGroup {
    #[cfg_attr(debug_assertions, track_caller)]
    fn default() -> Self {
        Self {
            items: Default::default(),
            class: Default::default(),
            width: Default::default(),
            compact: Default::default(),
            orientation: Default::default(),
            row: Default::default(),
            retired: Default::default(),
            origin: crate::origin::Origin::caller(),
        }
    }
}

#[derive(Default, PartialEq, Eq)]
enum GroupRow {
    #[default]
    Start,
    Between,
    Columns,
}

enum GroupItem {
    Field(Box<Field>),
    Set(Box<FieldSet>),
    Group(Box<FieldGroup>),
    Editor(TextField),
    Content(Box<dyn Component>),
    Title(String),
    Description(Box<Description>),
    Separator,
}

impl FieldGroup {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    pub fn child(mut self, field: Field) -> Self {
        self.items.push(GroupItem::Field(Box::new(field)));
        self
    }

    /// Add a text editor that takes the available width in the group.
    pub fn editor(mut self, editor: TextField) -> Self {
        self.items.push(GroupItem::Editor(editor));
        self
    }

    /// Append ordinary form content. Controls inherit a disabled FieldSet.
    pub fn content(mut self, component: impl Component + 'static) -> Self {
        self.items.push(GroupItem::Content(Box::new(component)));
        self
    }

    pub fn group(mut self, group: FieldGroup) -> Self {
        self.items.push(GroupItem::Group(Box::new(group)));
        self
    }

    pub fn width(mut self, width: FieldWidth) -> Self {
        self.width = Some(width);
        self
    }

    /// Puts the fields of this group closer together. When all of them are
    /// checkbox fields, a [`FieldSet`] around the group has a gap of 12 px
    /// between its parts in place of 16.
    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }

    pub fn orientation(mut self, orientation: FieldOrientation) -> Self {
        self.orientation = orientation;
        self.row = GroupRow::Start;
        self
    }

    pub fn horizontal(self) -> Self {
        self.orientation(FieldOrientation::Horizontal)
    }

    /// Arrange children horizontally, spreading any extra space between them.
    pub fn between(mut self) -> Self {
        self.orientation = FieldOrientation::Horizontal;
        self.row = GroupRow::Between;
        self
    }

    /// Give the direct children equal inline widths in a row.
    pub fn columns(mut self) -> Self {
        self.orientation = FieldOrientation::Horizontal;
        self.row = GroupRow::Columns;
        self
    }

    pub fn set(mut self, set: FieldSet) -> Self {
        self.items.push(GroupItem::Set(Box::new(set)));
        self
    }

    /// A non-label heading, distinct from a control's clickable caption.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.items.push(GroupItem::Title(title.into()));
        self
    }

    /// Append explanatory copy with an inline link.
    pub fn description_link(
        mut self,
        prefix: impl Into<String>,
        label: impl Into<String>,
        href: impl Into<String>,
    ) -> Self {
        self.items
            .push(GroupItem::Description(Box::new(Description::link(
                prefix, label, href,
            ))));
        self
    }

    pub fn separator(mut self) -> Self {
        self.items.push(GroupItem::Separator);
        self
    }

    /// Whether this group is what the reference marks as a checkbox or radio
    /// group: compact checkbox fields, or radios with nothing beside them.
    fn is_option_group(&self) -> bool {
        if let [GroupItem::Content(content)] = self.items.as_slice() {
            let content: &dyn std::any::Any = &**content;
            return content.is::<RadioGroup>()
                || content.is::<RadioCards>()
                || content.is::<RadioFields>();
        }
        self.compact
            && !self.items.is_empty()
            && self.items.iter().all(|item| {
                matches!(item, GroupItem::Field(field)
                    if matches!(field.control, FieldControl::Checkbox(_)))
            })
    }

    fn lower(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
        disabled: bool,
        nested: bool,
    ) -> Result<NodeId, ClassParseError> {
        let style = field_recipe();
        let class = match self.orientation {
            FieldOrientation::Horizontal if self.row == GroupRow::Columns => style.group_columns,
            FieldOrientation::Horizontal if self.row == GroupRow::Between => style.group_between,
            FieldOrientation::Horizontal | FieldOrientation::Responsive => style.group_horizontal,
            FieldOrientation::Vertical if self.compact => style.group_compact,
            FieldOrientation::Vertical if nested => style.group_nested,
            FieldOrientation::Vertical => style.group,
        };
        let has_gap_override = self
            .class
            .split_whitespace()
            .any(|token| token.starts_with("gap-"));
        let class = if has_gap_override {
            let layout = class
                .split_whitespace()
                .filter(|token| !token.starts_with("gap-"))
                .collect::<Vec<_>>()
                .join(" ");
            format!("{layout} {}", self.class)
        } else {
            format!("{class} {}", self.class)
        };
        let group = view(tree, parent, class.trim_end(), FieldSlot::Group)?;
        let disabled = disabled || tree.inherits_disabled(group);
        if self.orientation == FieldOrientation::Responsive {
            tree.set_presentation(
                group,
                ElementAttributes(vec![("data-orientation", "responsive".into())]),
            );
            tree.set_presentation(
                group,
                ResponsiveRow {
                    min_width: style.responsive_min_width,
                },
            );
        }
        let mut geometry = field_geometry(self.width, &self.class);
        // A bounded group fills the remaining main axis in a horizontal
        // container, even when its children have shorter intrinsic labels.
        geometry.fill = geometry.full_width
            && tree
                .get(parent)
                .is_some_and(|node| node.resolved.flex && !node.resolved.flex_column);
        geometry.equal_children = self.row == GroupRow::Columns;
        if self.orientation == FieldOrientation::Horizontal && !has_gap_override {
            geometry.gap = Some(if self.row == GroupRow::Columns {
                style.group_columns_gap
            } else {
                style.group_horizontal_gap
            });
        }
        if geometry != ViewGeometry::default() {
            tree.set_presentation(group, geometry);
        }
        let tree = &mut *self.retired.scope(tree);
        for item in &mut self.items {
            match item {
                GroupItem::Field(field) => {
                    field.disabled |= disabled;
                    field.lower_to_tree(tree, group, registry)?;
                }
                GroupItem::Set(set) => {
                    set.disabled |= disabled;
                    set.lower_to_tree(tree, group, registry)?;
                }
                GroupItem::Group(items) => {
                    items.lower(tree, group, registry, disabled, true)?;
                }
                GroupItem::Editor(editor) => {
                    let id = editor.lower_to_tree(tree, group, registry)?;
                    if disabled {
                        disable_content(tree, id);
                    }
                    tree.set_presentation(
                        id,
                        ViewGeometry {
                            full_width: self.orientation == FieldOrientation::Vertical,
                            fill: self.orientation != FieldOrientation::Vertical,
                            ..Default::default()
                        },
                    );
                }
                GroupItem::Content(component) => {
                    let content = registry.lower(&mut **component, tree, group)?;
                    if disabled {
                        disable_content(tree, content);
                    }
                }
                GroupItem::Title(title) => {
                    let node = tree.push_text(
                        group,
                        std::mem::take(title),
                        TextVariant::Body,
                        style.title,
                    )?;
                    mark(tree, node, FieldSlot::Title);
                    if disabled {
                        tree.declare_opacity(node, style.disabled_opacity);
                    }
                }
                GroupItem::Description(description) => {
                    if disabled {
                        description.link = description.link.take().map(|link| link.disabled(true));
                    }
                    description.lower(tree, group, registry)?;
                }
                GroupItem::Separator => {
                    let node = Separator::new().lower_to_tree(tree, group, registry)?;
                    mark(tree, node, FieldSlot::Separator);
                    tree.set_presentation(
                        node,
                        ViewGeometry {
                            full_width: true,
                            ..Default::default()
                        },
                    );
                }
            }
        }
        // Resolve labels once, after nested groups and their editors exist.
        // Canvas consumes the same association as native label[for].
        if !nested {
            bind_editor_labels(tree, group);
        }
        tree.retire(std::mem::take(&mut self.items));
        Ok(group)
    }
}

fn bind_editor_labels(tree: &mut AppTree, group: NodeId) {
    use super::view_input::EditorLabel;
    let mut editors = std::collections::HashMap::new();
    let mut labels = Vec::new();
    for id in subtree(tree, group) {
        match tree.get(id).map(|node| &node.kind) {
            Some(NodeKind::TextField(field)) => {
                if let Some(name) = field.id.as_deref().filter(|name| !name.is_empty()) {
                    editors.entry(name).or_insert(id);
                }
            }
            Some(NodeKind::Text(text)) => {
                if let Some(name) = &text.for_id {
                    labels.push((id, name.as_str()));
                }
            }
            _ => {}
        }
    }
    let bindings: Vec<_> = labels
        .into_iter()
        .filter_map(|(id, name)| editors.get(name).map(|&editor| (id, editor)))
        .collect();
    for (id, editor) in bindings {
        tree.set_binding(id, EditorLabel(editor));
        tree.declare_ids::<EditorLabel>(id);
    }
}

impl Component for FieldGroup {}

impl LowerToTree for FieldGroup {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        self.lower(tree, parent, registry, false, false)
    }
}

/// A group named by a legend. Disabled state cascades through nested sets.
pub struct FieldSet {
    legend: String,
    description: Description,
    group: FieldGroup,
    disabled: bool,
    compact: bool,
    class: String,
    width: Option<FieldWidth>,
    origin: crate::origin::Origin,
}

impl FieldSet {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(legend: impl Into<String>, group: FieldGroup) -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            legend: legend.into(),
            description: Description::default(),
            group,
            disabled: false,
            compact: false,
            class: String::new(),
            width: None,
        }
    }

    #[cfg_attr(debug_assertions, track_caller)]
    pub fn without_legend(group: FieldGroup) -> Self {
        Self::new("", group)
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    pub fn width(mut self, width: FieldWidth) -> Self {
        self.width = Some(width);
        self
    }

    pub fn description(mut self, text: impl Into<String>) -> Self {
        self.description = Description::text(text);
        self
    }

    pub fn description_link(
        mut self,
        prefix: impl Into<String>,
        label: impl Into<String>,
        href: impl Into<String>,
    ) -> Self {
        self.description = Description::link(prefix, label, href);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Use the smaller label variant of the legend.
    pub fn compact_legend(mut self, compact: bool) -> Self {
        self.compact = compact;
        self
    }
}

impl Component for FieldSet {}

impl LowerToTree for FieldSet {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let style = field_recipe();
        let class = if self.group.is_option_group() {
            style.set_compact
        } else {
            style.set
        };
        let class = format!("{class} {}", self.class);
        let set = view(
            tree,
            parent,
            class.trim_end(),
            FieldSlot::Set {
                disabled: self.disabled,
            },
        )?;
        let geometry = field_geometry(self.width, &self.class);
        if geometry != ViewGeometry::default() {
            tree.set_presentation(set, geometry);
        }
        if !self.legend.is_empty() {
            let legend = tree.push_text(
                set,
                std::mem::take(&mut self.legend),
                TextVariant::Body,
                if self.compact {
                    style.legend_compact
                } else {
                    style.legend
                },
            )?;
            mark(
                tree,
                legend,
                FieldSlot::Legend {
                    compact: self.compact,
                },
            );
        }
        self.description.lower(tree, set, registry)?;
        self.group
            .lower(tree, set, registry, self.disabled, false)?;
        Ok(set)
    }
}

/// The node passed to [`set_field_errors`] is not a Field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotAField(pub NodeId);

impl std::fmt::Display for NotAField {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "node {:?} is not a Field", self.0)
    }
}

impl std::error::Error for NotAField {}

/// What a validation update changed, for hosts that project the tree
/// elsewhere. The control, Field and Content nodes always survive, and so does
/// the label of a Field that has one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldValidationUpdate {
    pub field: NodeId,
    pub content: NodeId,
    pub control: NodeId,
    /// None for a Field with an empty label.
    pub label: Option<NodeId>,
    /// The Error container after the update. It is reused while messages exist.
    pub error: Option<NodeId>,
    /// Effective invalid state of the Field and its control.
    pub invalid: bool,
    /// Detached subtree roots, in their old order.
    pub removed_roots: Vec<NodeId>,
    /// Every node id retired by the update, roots included.
    pub removed: Vec<NodeId>,
    /// Newly appended subtree roots, in order.
    pub attached: Vec<NodeId>,
    /// Parent that received `attached`.
    pub attached_to: Option<NodeId>,
}

/// The first part of `field` with this slot, not looking inside nested Fields.
pub fn field_part(tree: &AppTree, field: NodeId, want: FieldSlot) -> Option<NodeId> {
    let mut pending = vec![field];
    while let Some(id) = pending.pop() {
        for &child in &tree.get(id)?.children {
            let part = tree.field_slot(child);
            if part == Some(want) {
                return Some(child);
            }
            if !matches!(part, Some(FieldSlot::Field { .. })) {
                pending.push(child);
            }
        }
    }
    None
}

fn subtree(tree: &AppTree, root: NodeId) -> Vec<NodeId> {
    let mut all = Vec::new();
    let mut pending = vec![root];
    while let Some(id) = pending.pop() {
        all.push(id);
        if let Some(node) = tree.get(id) {
            pending.extend(node.children.iter().rev().copied());
        }
    }
    all
}

pub(super) fn disable_content(tree: &mut AppTree, root: NodeId) {
    for id in subtree(tree, root) {
        if let Some(slider) = slider::parts::held_at(tree, id) {
            slider::parts::reconfigure(tree, slider, |config| config.disabled = true);
            if id != slider {
                let mut attributes = tree
                    .presentation::<ElementAttributes>(id)
                    .cloned()
                    .unwrap_or_default();
                attributes.0.retain(|(name, _)| *name != "aria-disabled");
                attributes.0.push(("aria-disabled", "true".into()));
                tree.set_presentation(id, attributes);
            }
            continue;
        }
        match tree.get(id).map(|node| &node.kind) {
            Some(NodeKind::Button(button)) if !button.disabled => {
                let label = button.label.clone();
                tree.set_button_state(id, &label, true);
            }
            Some(NodeKind::TextField(input)) if !input.disabled => {
                let placeholder = input.placeholder.clone();
                tree.set_text_field_presentation(id, &placeholder, true);
            }
            Some(NodeKind::Custom { props, .. }) if props["disabled"] == false => {
                let mut props = props.clone();
                props["disabled"] = true.into();
                if let Some(hint) = props
                    .get_mut("a11y")
                    .and_then(|value| value.as_object_mut())
                {
                    hint.insert("disabled".into(), true.into());
                    hint.insert("focusable".into(), false.into());
                    hint.insert("actions".into(), serde_json::json!([]));
                }
                textarea::leave_text(tree, id, &mut props);
                tree.set_custom_props(id, &props);
            }
            _ => {}
        }
        let Some(input) = tree.binding::<ViewInput>(id) else {
            continue;
        };
        let controls = input.interactive.clone();
        let mut attributes = tree
            .presentation::<ElementAttributes>(id)
            .cloned()
            .unwrap_or_default();
        attributes.0.retain(|(name, _)| *name != "aria-disabled");
        attributes.0.push(("aria-disabled", "true".into()));
        tree.set_presentation(id, attributes);
        for control in controls {
            let mut attributes = tree
                .presentation::<ElementAttributes>(control)
                .cloned()
                .unwrap_or_default();
            attributes
                .0
                .retain(|(name, _)| !matches!(*name, "aria-disabled" | "tabindex"));
            attributes
                .0
                .extend([("aria-disabled", "true".into()), ("tabindex", "-1".into())]);
            tree.set_presentation(control, attributes);
        }
    }
}

/// Whether custom props can hold an `invalid` key: an object, or null (which
/// indexing turns into an object). Any other JSON value would panic on write.
fn accepts_flag(props: &serde_json::Value) -> bool {
    props.is_object() || props.is_null()
}

fn current_messages(tree: &AppTree, error: NodeId) -> Vec<String> {
    let mut messages = Vec::new();
    let mut pending: Vec<_> = tree.get(error).map_or(Vec::new(), |n| n.children.clone());
    pending.reverse();
    while let Some(id) = pending.pop() {
        match tree.get(id).map(|node| &node.kind) {
            Some(NodeKind::Text(text)) if tree.field_slot(id) == Some(FieldSlot::Message) => {
                messages.push(text.content.clone());
            }
            Some(_) if tree.field_slot(id) == Some(FieldSlot::ErrorList) => {
                pending.extend(tree.get(id).unwrap().children.iter().rev().copied());
            }
            _ => {}
        }
    }
    messages
}

/// Replace a mounted Field's validation messages in place, or clear them with
/// an empty list. This is the one tree-level path shared by every backend.
///
/// Messages follow [`Field::errors`]: nonblank, distinct, in source order.
/// The Field, control, label and description keep their identity, so focus,
/// selection, composition and the caller's own associations are untouched.
/// The Error container is reused while any message remains. The control's
/// invalid flag, the label colour and the Field state follow the messages,
/// and invalidity the caller declared on the Field or control is restored
/// when the last message is cleared. Repeating the same call changes nothing
/// and returns `Ok(None)`.
///
/// Hosts that project the tree (the DOM) apply the returned update.
///
/// ```
/// use mikui_core::components::{field::set_field_errors, Field, Mikui, TextField};
/// use mikui_runtime::FieldSlot;
///
/// let mut app = Mikui::new().child(Field::new("Email", TextField::new("").id("email")));
/// let tree = app.tree_mut();
/// let field = tree
///     .nodes()
///     .find(|node| matches!(tree.field_slot(node.id), Some(FieldSlot::Field { .. })))
///     .map(|node| node.id)
///     .unwrap();
/// // Add an alert and mark the control invalid.
/// assert!(set_field_errors(tree, field, ["Enter an email address."]).unwrap().is_some());
/// // The same call again changes nothing. An empty list clears the messages.
/// assert!(set_field_errors(tree, field, ["Enter an email address."]).unwrap().is_none());
/// assert!(set_field_errors(tree, field, Vec::<String>::new()).unwrap().is_some());
/// ```
pub fn set_field_errors(
    tree: &mut AppTree,
    field: NodeId,
    errors: impl IntoIterator<Item = impl Into<String>>,
) -> Result<Option<FieldValidationUpdate>, NotAField> {
    let Some(FieldSlot::Field {
        orientation,
        automatic_id,
        disabled,
        invalid: current,
        declared_invalid,
        required,
    }) = tree.field_slot(field)
    else {
        return Err(NotAField(field));
    };
    let errors = normalize_errors(errors);
    let parts = (
        field_part(tree, field, FieldSlot::Content),
        field_part(tree, field, FieldSlot::Control),
        field_part(tree, field, FieldSlot::Label),
    );
    let (Some(content), Some(control), label) = parts else {
        return Err(NotAField(field));
    };
    let error = field_part(tree, field, FieldSlot::Error);
    let existing = error
        .map(|id| current_messages(tree, id))
        .unwrap_or_default();
    let invalid = declared_invalid || !errors.is_empty();
    // The container, list and messages must match what lowering would build.
    // Messages removed through the supported node API can leave an empty alert
    // or a one-item list that text comparison alone would accept.
    let listed = error.is_some_and(|id| {
        tree.get(id).is_some_and(|node| {
            node.children
                .iter()
                .any(|child| tree.field_slot(*child) == Some(FieldSlot::ErrorList))
        })
    });
    let canonical = match (error, errors.len()) {
        (None, 0) => true,
        (Some(_), count) if count > 0 => existing == errors && listed == (count > 1),
        _ => false,
    };
    // The control can be flipped directly (`set_text_field_invalid`,
    // `set_custom_props`), so its own flag is part of "nothing to do".
    // Custom props that are neither an object nor null carry no flag and
    // cannot take one, so they never count as out of step.
    let control_state = match tree.get(control).map(|node| &node.kind) {
        Some(NodeKind::TextField(input)) => Some(input.invalid),
        Some(NodeKind::Custom { props, .. }) if accepts_flag(props) => {
            Some(props["invalid"] == true)
        }
        _ => slider::parts::root_of(tree, control)
            .and_then(|root| slider::parts::current(tree, root))
            .map(|(config, _)| config.invalid),
    };
    if canonical && current == invalid && control_state.is_none_or(|state| state == invalid) {
        return Ok(None);
    }

    let mut update = FieldValidationUpdate {
        field,
        content,
        control,
        label,
        error,
        invalid,
        removed_roots: Vec::new(),
        removed: Vec::new(),
        attached: Vec::new(),
        attached_to: None,
    };
    if !canonical {
        match (error, errors.is_empty()) {
            (Some(error), true) => {
                update.removed = subtree(tree, error);
                update.removed_roots.push(error);
                tree.remove_node(error);
                update.error = None;
            }
            (Some(error), false) => {
                for child in tree.get(error).unwrap().children.clone() {
                    update.removed.extend(subtree(tree, child));
                    update.removed_roots.push(child);
                    tree.remove_node(child);
                }
                lower_messages(tree, error, &errors).expect("static classes");
                update.attached = tree.get(error).unwrap().children.clone();
                update.attached_to = Some(error);
            }
            (None, false) => {
                let error = view(tree, content, field_recipe().error, FieldSlot::Error)
                    .expect("static class");
                lower_messages(tree, error, &errors).expect("static classes");
                update.error = Some(error);
                update.attached = vec![error];
                update.attached_to = Some(content);
            }
            (None, true) => {}
        }
    }

    match tree.get(control).map(|node| &node.kind) {
        Some(NodeKind::TextField(_)) => {
            tree.set_text_field_invalid(control, invalid);
        }
        Some(NodeKind::Custom { props, .. }) if accepts_flag(props) => {
            let mut next = props.clone();
            next["invalid"] = invalid.into();
            textarea::leave_text(tree, control, &mut next);
            tree.set_custom_props(control, &next);
            super::select::project(tree, control);
        }
        _ => {
            if let Some(root) = slider::parts::root_of(tree, control) {
                slider::parts::reconfigure(tree, root, |config| config.invalid = invalid);
            }
        }
    }
    if let Some(label) = label {
        tree.binding::<LabelStyle>(label)
            .cloned()
            .unwrap_or_default()
            .apply(tree, label, invalid)
            .expect("static class");
    }
    tree.set_field_slot(
        field,
        FieldSlot::Field {
            orientation,
            automatic_id,
            disabled,
            invalid,
            declared_invalid,
            required,
        },
    );
    Ok(Some(update))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{checkbox, Mikui};
    use mikui_runtime::NodeKind;
    use std::{cell::RefCell, rc::Rc};

    #[test]
    fn a_label_class_with_a_line_height_replaces_the_labels_own() {
        let class = |label_class: &str| {
            let app =
                Mikui::new().child(Field::new("Name", TextField::new("")).label_class(label_class));
            let label = parts(app.tree(), FieldSlot::Label)[0];
            app.tree().get(label).unwrap().class.raw().to_owned()
        };
        assert!(class("font-normal").contains("leading-snug"));
        let own = class("leading-none");
        assert!(
            own.ends_with("leading-none") && !own.contains("leading-snug"),
            "{own}"
        );
    }

    #[test]
    fn field_labels_target_grouped_editors_and_keep_their_own_slots() {
        use crate::components::{ButtonGroup, InputGroupAlign};

        let app = Mikui::new()
            .child(
                Field::new(
                    "Notes",
                    InputGroup::textarea(Textarea::new("").id("editor"))
                        .addon(InputGroupAlign::BlockStart, "Draft"),
                )
                .invalid(true),
            )
            .child(
                Field::new(
                    "Search",
                    ButtonGroup::new()
                        .input(TextField::new("").id("search"))
                        .child(Button::new("Go")),
                )
                .required_indicator(),
            );
        let tree = app.tree();
        let targets = parts(tree, FieldSlot::Control);
        assert!(
            matches!(&tree.get(targets[0]).unwrap().kind, NodeKind::Custom { props, .. }
            if props["id"] == "editor" && props["invalid"] == true)
        );
        assert!(
            matches!(&tree.get(targets[1]).unwrap().kind, NodeKind::TextField(input)
            if input.id.as_deref() == Some("search") && input.required)
        );
        for (caption, id) in parts(tree, FieldSlot::Label)
            .into_iter()
            .zip(["editor", "search"])
        {
            assert!(
                matches!(&tree.get(caption).unwrap().kind, NodeKind::Text(text)
                if text.for_id.as_deref() == Some(id))
            );
        }
        let indicator = tree
            .nodes()
            .find(|node| matches!(&node.kind, NodeKind::Text(text) if text.content == "*"))
            .unwrap();
        assert_eq!(
            tree.presentation::<ElementAttributes>(indicator.id)
                .unwrap()
                .0,
            [("aria-hidden", "true".into())],
        );
    }

    /// Only a real Select in a vertical field takes the stacked distance.
    #[test]
    fn a_real_select_in_a_vertical_field_has_the_stacked_gap() {
        let gap = |select: Select, orientation| {
            let app = Mikui::new().child(
                Field::new("Fruit", select.option("Apple"))
                    .orientation(orientation)
                    .errors(["Choose one."]),
            );
            let tree = app.tree();
            let mut id = parts(tree, FieldSlot::Control)[0];
            loop {
                id = tree.get(id).unwrap().parent.expect("a node with a gap");
                let geometry = tree.presentation::<ViewGeometry>(id);
                if let Some(gap) = geometry.and_then(|geometry| geometry.gap) {
                    return gap;
                }
            }
        };
        let style = mikui_style::field::field();
        let vertical = FieldOrientation::Vertical;
        assert_eq!(gap(Select::new(), vertical), style.stacked_gap);
        assert_eq!(gap(Select::native("Fruit"), vertical), style.content_gap);
        assert_ne!(style.stacked_gap, style.content_gap);
    }

    fn parts(tree: &AppTree, slot: FieldSlot) -> Vec<NodeId> {
        fn visit(tree: &AppTree, id: NodeId, slot: FieldSlot, ids: &mut Vec<NodeId>) {
            let node = tree.get(id).unwrap();
            assert_eq!(node.resolved.unknown_count, 0);
            if tree.field_slot(id) == Some(slot) {
                ids.push(id);
            }
            for &child in &node.children {
                visit(tree, child, slot, ids);
            }
        }
        let mut ids = Vec::new();
        visit(tree, tree.root(), slot, &mut ids);
        ids
    }

    fn only_field(tree: &AppTree) -> NodeId {
        let fields: Vec<_> = tree
            .nodes()
            .filter(|node| matches!(tree.field_slot(node.id), Some(FieldSlot::Field { .. })))
            .map(|node| node.id)
            .collect();
        assert_eq!(fields.len(), 1);
        fields[0]
    }

    #[test]
    fn responsive_content_keeps_help_with_the_label_and_a_control_after_it() {
        let app = Mikui::new().child(
            Field::new("Name", TextField::new("").id("name"))
                .orientation(FieldOrientation::Responsive)
                .description("Your full name"),
        );
        let tree = app.tree();
        let root = only_field(tree);
        let content = field_part(tree, root, FieldSlot::Content).unwrap();
        let control = field_part(tree, root, FieldSlot::Control).unwrap();
        let label = field_part(tree, root, FieldSlot::Label).unwrap();
        let help = field_part(tree, root, FieldSlot::Description).unwrap();
        assert_eq!(tree.get(root).unwrap().children, [content, control]);
        assert_eq!(tree.get(content).unwrap().children, [label, help]);
    }

    #[test]
    fn early_help_and_typed_widths_preserve_caller_widths_and_error_targets() {
        let mut app = Mikui::new().child(
            Field::new("Password", TextField::new("").id("password"))
                .class("w-64")
                .width(FieldWidth::Xs)
                .description("At least 8 characters")
                .description_before_control(),
        );
        let tree = app.tree_mut();
        let root = only_field(tree);
        let geometry = tree.presentation::<ViewGeometry>(root).unwrap();
        assert_eq!(geometry.max_width, Some(320));
        assert!(!geometry.full_width);
        assert_eq!(tree.get(root).unwrap().resolved.width, Some(64));
        let [label, help, content] = tree.get(root).unwrap().children.as_slice() else {
            panic!("expected a caption, help, and control container");
        };
        assert_eq!(tree.field_slot(*label), Some(FieldSlot::Label));
        assert_eq!(tree.field_slot(*help), Some(FieldSlot::Description));
        let content = *content;
        let update = set_field_errors(tree, root, ["Enter a password"])
            .unwrap()
            .unwrap();
        assert_eq!(update.attached_to, Some(content));
    }

    #[test]
    fn a_field_switch_keeps_its_caption_and_regular_weight_after_validation() {
        let mut app = Mikui::new().child(
            Field::new("Notifications", Toggle::new().checked(false))
                .orientation(FieldOrientation::Horizontal)
                .normal_label(),
        );
        let tree = app.tree_mut();
        let field = only_field(tree);
        let control = field_part(tree, field, FieldSlot::Control).unwrap();
        let label = field_part(tree, field, FieldSlot::Label).unwrap();
        assert!(!tree.get(label).unwrap().resolved.font_medium);
        let NodeKind::Custom { props, .. } = &tree.get(control).unwrap().kind else {
            panic!("expected a switch");
        };
        let NodeKind::Text(caption) = &tree.get(label).unwrap().kind else {
            panic!("expected a label");
        };
        assert_eq!(props["name"], "Notifications");
        assert_eq!(caption.for_id.as_deref(), props["id"].as_str());
        set_field_errors(tree, field, ["Confirm your choice"]).unwrap();
        assert!(!tree.get(label).unwrap().resolved.font_medium);
        assert!(label_invalid(tree));
        crate::components::toggle::activate(tree, control);
        assert!(matches!(
            &tree.get(control).unwrap().kind,
            NodeKind::Custom { props, .. } if props["checked"] == true
        ));
    }

    #[test]
    fn grouped_columns_and_description_link_lower_to_ordinary_elements() {
        let app = Mikui::new().child(
            FieldSet::new(
                "Profile",
                FieldGroup::new().group(
                    FieldGroup::new()
                        .columns()
                        .child(Field::new("City", TextField::new("")))
                        .child(Field::new("Region", TextField::new(""))),
                ),
            )
            .width(FieldWidth::Sm)
            .description_link("Settings", "Learn more", "/help"),
        );
        let tree = app.tree();
        let set = parts(tree, FieldSlot::Set { disabled: false })[0];
        let geometry = tree.presentation::<ViewGeometry>(set).unwrap();
        assert_eq!(geometry.max_width, Some(384));
        assert!(geometry.full_width);
        let columns = parts(tree, FieldSlot::Group)[1];
        assert!(
            tree.presentation::<ViewGeometry>(columns)
                .unwrap()
                .equal_children
        );
        let description = parts(tree, FieldSlot::Description)[0];
        let row = tree.get(description).unwrap().parent.unwrap();
        let link = tree.get(row).unwrap().children[1];
        assert!(matches!(
            &tree.get(link).unwrap().kind,
            NodeKind::Button(button) if button.details.as_ref()
                .is_some_and(|details| details.href.as_deref() == Some("/help"))
        ));
    }

    fn texts(tree: &AppTree, slot: FieldSlot) -> Vec<String> {
        parts(tree, slot)
            .into_iter()
            .map(|id| match &tree.get(id).unwrap().kind {
                NodeKind::Text(text) => text.content.clone(),
                _ => panic!("expected text"),
            })
            .collect()
    }

    fn control_invalid(tree: &AppTree, id: NodeId) -> bool {
        match &tree.get(id).unwrap().kind {
            NodeKind::TextField(input) => input.invalid,
            NodeKind::Custom { props, .. } => props["invalid"] == true,
            _ => panic!("expected a control"),
        }
    }

    fn label_invalid(tree: &AppTree) -> bool {
        let label = parts(tree, FieldSlot::Label)[0];
        tree.get(label)
            .unwrap()
            .class
            .raw()
            .contains("text-destructive")
    }

    fn field_state(tree: &AppTree, field: NodeId) -> (bool, bool) {
        match tree.field_slot(field) {
            Some(FieldSlot::Field {
                invalid,
                declared_invalid,
                ..
            }) => (invalid, declared_invalid),
            _ => panic!("expected a Field"),
        }
    }

    #[test]
    fn live_errors_update_one_field_in_place_and_repeat_without_duplicates() {
        let mut app = Mikui::new().child(
            Field::new("Email", TextField::new("a@").id("email")).description("For receipts"),
        );
        let tree = app.tree_mut();
        let field = only_field(tree);
        let control = parts(tree, FieldSlot::Control)[0];
        let help = parts(tree, FieldSlot::Description)[0];
        let label = parts(tree, FieldSlot::Label)[0];
        assert!(!control_invalid(tree, control));
        assert!(parts(tree, FieldSlot::Error).is_empty());

        let first = set_field_errors(tree, field, ["Missing domain", " ", "Missing domain"])
            .unwrap()
            .unwrap();
        let error = first.error.unwrap();
        assert_eq!(first.attached_to, Some(first.content));
        assert_eq!(first.attached, [error]);
        assert!(first.removed.is_empty());
        assert_eq!(texts(tree, FieldSlot::Message), ["Missing domain"]);
        assert!(control_invalid(tree, control));
        assert!(label_invalid(tree));
        assert_eq!(field_state(tree, field), (true, false));
        // The error follows the help text inside the same content column.
        let content = tree.get(first.content).unwrap().children.clone();
        assert_eq!(content[content.len() - 2..], [help, error]);

        // The same call is a no-op and does not dirty the tree.
        tree.clear_dirty();
        assert_eq!(
            set_field_errors(tree, field, ["Missing domain"]).unwrap(),
            None
        );
        assert!(!tree.is_dirty());

        // One message becomes two: the container is reused, one list appears.
        let second = set_field_errors(tree, field, ["Missing @", "Missing domain"])
            .unwrap()
            .unwrap();
        assert_eq!(second.error, Some(error));
        assert_eq!(second.attached_to, Some(error));
        assert_eq!(parts(tree, FieldSlot::Error), [error]);
        assert_eq!(parts(tree, FieldSlot::ErrorList).len(), 1);
        assert_eq!(
            texts(tree, FieldSlot::Message),
            ["Missing @", "Missing domain"]
        );
        assert!(!second.removed.is_empty());
        assert!(second.removed.iter().all(|id| tree.get(*id).is_none()));

        // ...and back to one: the list is retired and no message repeats.
        set_field_errors(tree, field, ["Missing domain"])
            .unwrap()
            .unwrap();
        assert_eq!(parts(tree, FieldSlot::Error), [error]);
        assert!(parts(tree, FieldSlot::ErrorList).is_empty());
        assert_eq!(texts(tree, FieldSlot::Message), ["Missing domain"]);

        let cleared = set_field_errors(tree, field, Vec::<String>::new())
            .unwrap()
            .unwrap();
        assert_eq!(cleared.removed_roots, [error]);
        assert_eq!(cleared.error, None);
        assert!(parts(tree, FieldSlot::Error).is_empty());
        assert!(parts(tree, FieldSlot::Message).is_empty());
        assert!(!control_invalid(tree, control));
        assert!(!label_invalid(tree));
        assert_eq!(field_state(tree, field), (false, false));
        // Managed identity survives every update.
        assert_eq!(parts(tree, FieldSlot::Control), [control]);
        assert_eq!(parts(tree, FieldSlot::Description), [help]);
        assert_eq!(parts(tree, FieldSlot::Label), [label]);
        assert_eq!(texts(tree, FieldSlot::Description), ["For receipts"]);
        // A cleared Field accepts messages again without a stale container.
        let again = set_field_errors(tree, field, ["Required"])
            .unwrap()
            .unwrap();
        assert!(again.error.is_some());
        assert_eq!(texts(tree, FieldSlot::Message), ["Required"]);
    }

    #[test]
    fn required_is_optional_by_default_and_independent_of_invalidity() {
        let required = |field: Field| {
            let mut app = Mikui::new().child(field);
            let tree = app.tree_mut();
            let id = only_field(tree);
            match tree.field_slot(id) {
                Some(FieldSlot::Field {
                    required, invalid, ..
                }) => (required, invalid),
                _ => panic!("expected a Field"),
            }
        };
        let base = || Field::new("Email", TextField::new(""));
        assert_eq!(required(base()), (false, false));
        assert_eq!(required(base().required(true)), (true, false));
        assert_eq!(required(base().invalid(true)), (false, true));
        assert_eq!(
            required(base().required(true).errors(["Bad"])),
            (true, true)
        );
        // Live validation never changes whether the control is required.
        let mut app = Mikui::new().child(base().required(true));
        let tree = app.tree_mut();
        let field = only_field(tree);
        set_field_errors(tree, field, ["Bad"]).unwrap();
        set_field_errors(tree, field, Vec::<String>::new()).unwrap();
        assert!(matches!(
            tree.field_slot(field),
            Some(FieldSlot::Field {
                required: true,
                invalid: false,
                ..
            })
        ));
    }

    #[test]
    fn clearing_removes_an_alert_whose_messages_were_removed_through_the_tree() {
        let mut app = Mikui::new().child(
            Field::new("Email", TextField::new("").id("email"))
                .description("For receipts")
                .invalid(true),
        );
        let tree = app.tree_mut();
        let field = only_field(tree);
        set_field_errors(tree, field, ["Missing @"])
            .unwrap()
            .unwrap();
        let error = parts(tree, FieldSlot::Error)[0];
        // A supported removal leaves an empty container behind.
        tree.remove_node(parts(tree, FieldSlot::Message)[0])
            .unwrap();
        assert!(tree.get(error).unwrap().children.is_empty());
        let cleared = set_field_errors(tree, field, Vec::<String>::new())
            .unwrap()
            .unwrap();
        assert_eq!(cleared.removed_roots, [error]);
        assert_eq!(cleared.error, None);
        assert!(parts(tree, FieldSlot::Error).is_empty());
        // Declared invalidity survives, and a repeat is quiet.
        assert_eq!(field_state(tree, field), (true, true));
        assert_eq!(
            set_field_errors(tree, field, Vec::<String>::new()).unwrap(),
            None
        );
    }

    #[test]
    fn a_one_item_list_left_by_a_removal_is_rebuilt_to_the_canonical_shape() {
        let mut app = Mikui::new().child(Field::new("Email", TextField::new("").id("email")));
        let tree = app.tree_mut();
        let field = only_field(tree);
        set_field_errors(tree, field, ["A", "B"]).unwrap().unwrap();
        assert_eq!(parts(tree, FieldSlot::ErrorList).len(), 1);
        tree.remove_node(parts(tree, FieldSlot::Message)[1])
            .unwrap();
        // The text matches the request, but the list no longer belongs.
        let rebuilt = set_field_errors(tree, field, ["A"]).unwrap().unwrap();
        assert!(!rebuilt.removed.is_empty());
        assert!(parts(tree, FieldSlot::ErrorList).is_empty());
        assert_eq!(texts(tree, FieldSlot::Message), ["A"]);
        assert_eq!(set_field_errors(tree, field, ["A"]).unwrap(), None);
    }

    #[test]
    fn clearing_errors_restores_invalidity_the_caller_declared() {
        let mut app = Mikui::new()
            .child(Field::new("Name", TextField::new("").invalid(true)))
            .child(Field::new("Terms", Checkbox::new()).invalid(true));
        let tree = app.tree_mut();
        let fields: Vec<_> = tree
            .nodes()
            .filter(|node| matches!(tree.field_slot(node.id), Some(FieldSlot::Field { .. })))
            .map(|node| node.id)
            .collect();
        for field in fields {
            assert_eq!(field_state(tree, field), (true, true));
            set_field_errors(tree, field, ["Required"])
                .unwrap()
                .unwrap();
            set_field_errors(tree, field, Vec::<String>::new())
                .unwrap()
                .unwrap();
            // Declared invalidity stays, only the messages are gone.
            assert_eq!(field_state(tree, field), (true, true));
        }
        for control in parts(tree, FieldSlot::Control) {
            assert!(control_invalid(tree, control));
        }
        assert!(label_invalid(tree));
        assert!(parts(tree, FieldSlot::Error).is_empty());
    }

    #[test]
    fn live_errors_cover_custom_controls_and_reject_non_fields() {
        let mut app = Mikui::new()
            .child(Field::new("Notify", Checkbox::new()))
            .child(Field::new(
                "Plan",
                RadioGroup::new().option("A").option("B"),
            ))
            .child(Field::new("Lang", Select::new().option("EN").option("FR")))
            .child(Field::new("Bio", Textarea::new("x").id("bio")));
        let tree = app.tree_mut();
        let fields: Vec<_> = tree
            .nodes()
            .filter(|node| matches!(tree.field_slot(node.id), Some(FieldSlot::Field { .. })))
            .map(|node| node.id)
            .collect();
        assert_eq!(fields.len(), 4);
        for field in fields {
            set_field_errors(tree, field, ["Pick one"])
                .unwrap()
                .unwrap();
        }
        for control in parts(tree, FieldSlot::Control) {
            assert!(control_invalid(tree, control));
        }
        assert_eq!(parts(tree, FieldSlot::Error).len(), 4);
        let control = parts(tree, FieldSlot::Control)[0];
        assert_eq!(
            set_field_errors(tree, control, ["x"]),
            Err(NotAField(control))
        );
        let root = tree.root();
        assert_eq!(set_field_errors(tree, root, ["x"]), Err(NotAField(root)));
    }

    #[test]
    fn labels_target_controls_and_only_distinct_nonempty_errors_are_lowered() {
        let app = Mikui::new().child(
            FieldGroup::new()
                .title("Account")
                .child(Field::new("Name", TextField::new("")).errors([" "]))
                .separator()
                .child(
                    Field::new("Email", TextField::new("a").id("billing-email"))
                        .description("For receipts")
                        .errors(["Missing @", "", "Missing @", "Missing domain"]),
                )
                .child(Field::new("Notify", Checkbox::new()).invalid(true)),
        );
        let tree = app.tree();
        let labels: Vec<_> = parts(tree, FieldSlot::Label)
            .into_iter()
            .map(|id| {
                let NodeKind::Text(text) = &tree.get(id).unwrap().kind else {
                    panic!()
                };
                text.for_id.as_deref().unwrap()
            })
            .collect();
        let controls = parts(tree, FieldSlot::Control);
        assert_eq!(labels.len(), 3);
        assert_ne!(labels[0], labels[2]);
        assert_eq!(labels[1], "billing-email");
        for (i, id) in controls.iter().enumerate() {
            match &tree.get(*id).unwrap().kind {
                NodeKind::TextField(input) => {
                    assert_eq!(input.id.as_deref(), Some(labels[i]));
                    assert_eq!(input.invalid, i == 1);
                }
                NodeKind::Custom { props, .. } => assert_eq!(props["id"], labels[i]),
                _ => panic!(),
            }
        }
        assert_eq!(parts(tree, FieldSlot::Title).len(), 1);
        assert_eq!(parts(tree, FieldSlot::Separator).len(), 1);
        assert_eq!(parts(tree, FieldSlot::Description).len(), 1);
        assert_eq!(parts(tree, FieldSlot::Error).len(), 1);
        assert_eq!(parts(tree, FieldSlot::ErrorList).len(), 1);
        let messages: Vec<_> = parts(tree, FieldSlot::Message)
            .into_iter()
            .map(|id| {
                let NodeKind::Text(text) = &tree.get(id).unwrap().kind else {
                    panic!()
                };
                text.content.as_str()
            })
            .collect();
        assert_eq!(messages, ["Missing @", "Missing domain"]);
    }

    #[test]
    fn generated_labels_are_tree_local_and_slots_do_not_survive_reuse() {
        use mikui_runtime::snapshot::TreeSnapshot;
        let build = || {
            Mikui::new()
                .child(Field::new("Notify", Checkbox::new()))
                .child(Field::new("Email", TextField::new("")))
        };
        let mut app = build();
        let tree = app.tree_mut();
        let snapshot = TreeSnapshot::of(tree).to_json();
        assert_eq!(snapshot, TreeSnapshot::of(build().tree()).to_json());
        assert!(!snapshot.contains("\"field\":"));
        let id = parts(tree, FieldSlot::Control)[0];
        let (failed, _) = tree.edit_nodes(|draft| {
            draft.remove_node(id).unwrap();
            Err::<(), _>(())
        });
        assert!(failed.is_err());
        assert_eq!(tree.field_slot(id), Some(FieldSlot::Control));
        tree.remove_node(id).unwrap();
        let reused = tree.push_view(tree.root(), "").unwrap();
        assert_eq!(id.index(), reused.index());
        assert_eq!(tree.field_slot(reused), None);
        assert_eq!(tree.field_slot(id), None);
    }

    #[test]
    fn live_state_changes_preserve_inherited_disablement_without_freezing_local_state() {
        use crate::components::{radio_group, select, textarea};
        let group = FieldGroup::new()
            .child(Field::new("Name", TextField::new("")))
            .child(Field::new("Notify", Checkbox::new()))
            .child(Field::new("Bio", Textarea::default()))
            .child(Field::new(
                "Language",
                Select::new().option("EN").option("FR"),
            ))
            .child(Field::new(
                "Mode",
                RadioGroup::new().option("A").option("B"),
            ));
        let mut app = Mikui::new()
            .child(FieldSet::new("Account", group).disabled(true))
            .child(Field::new("Local", TextField::new("").disabled(true)));
        let tree = app.tree_mut();
        let [name, notify, bio, language, mode, local] = parts(tree, FieldSlot::Control)[..] else {
            panic!()
        };
        assert!(tree.set_text_field_state(name, "Ada", 3, None, "Updated", false));
        assert!(!tree.set_text_field_state(name, "Ada", 3, None, "Updated", false));
        for id in [notify, bio, language, mode] {
            let NodeKind::Custom { mut props, .. } = tree.get(id).unwrap().kind.clone() else {
                panic!()
            };
            props["disabled"] = false.into();
            props["updated"] = true.into();
            assert!(tree.set_custom_props(id, &props));
            assert!(!tree.set_custom_props(id, &props));
        }
        let before = tree.nodes().cloned().collect::<Vec<_>>();
        for id in [name, notify, bio, language, mode] {
            let access = mikui_runtime::access_semantics(tree.get(id).unwrap());
            assert!(access.disabled && !access.focusable && access.actions.is_empty());
            assert!(!tree.focus_text_field(id));
        }
        assert!(checkbox::activate(tree, notify).is_none());
        assert!(!textarea::edit(tree, bio, |_| panic!()));
        select::open(tree, language);
        radio_group::select_next(tree, mode);
        assert_eq!(before, tree.nodes().cloned().collect::<Vec<_>>());
        assert!(tree.set_text_field_state(local, "", 0, None, "", false));
        assert!(mikui_runtime::access_semantics(tree.get(local).unwrap()).focusable);
    }

    #[test]
    fn disabled_set_cascades_and_control_flags_are_preserved() {
        let group = FieldGroup::new()
            .child(Field::new("User", TextField::new("").invalid(true)))
            .child(Field::new("Send", Checkbox::new().default_checked(true)));
        let mut app = Mikui::new().child(
            FieldGroup::new()
                .set(
                    FieldSet::new("Account", group)
                        .compact_legend(true)
                        .disabled(true),
                )
                .child(Field::new("Locked", TextField::new("").disabled(true))),
        );
        let tree = app.tree_mut();
        let ids = parts(tree, FieldSlot::Control);
        assert_eq!(ids.len(), 3);
        assert!(ids
            .iter()
            .all(|id| mikui_runtime::access_semantics(tree.get(*id).unwrap()).disabled));
        assert!(
            matches!(&tree.get(ids[0]).unwrap().kind, NodeKind::TextField(input) if input.invalid)
        );
        assert!(checkbox::activate(tree, ids[1]).is_none());
        assert!(
            matches!(&tree.get(ids[1]).unwrap().kind, NodeKind::Custom { props, .. } if props["checked"] == true)
        );
        assert_eq!(parts(tree, FieldSlot::Legend { compact: true }).len(), 1);
    }

    #[test]
    fn composed_controls_use_live_props_and_release_their_own_actions() {
        use crate::components::{radio_group, select, textarea};

        let calls = Rc::new(RefCell::new(Vec::new()));
        let language = calls.clone();
        let visibility = calls.clone();
        let mut app = Mikui::new().child(
            FieldGroup::new()
                .child(Field::new("Bio", Textarea::new("a").id("bio").rows(2)).invalid(true))
                .child(Field::new(
                    "Language",
                    Select::new()
                        .option("EN")
                        .option("FR")
                        .on_change(move |i| language.borrow_mut().push(("select", i))),
                ))
                .child(
                    Field::new(
                        "Visibility",
                        RadioGroup::new()
                            .option("Public")
                            .option("Private")
                            .selected(0)
                            .on_change(move |i| visibility.borrow_mut().push(("radio", i))),
                    )
                    .errors(["Choose one"]),
                ),
        );
        let tree = app.tree_mut();
        let [bio, select, radio] = parts(tree, FieldSlot::Control)[..] else {
            panic!()
        };
        let unrelated = tree.actions_mut().register_local(|_| {});
        assert!(textarea::edit(tree, bio, |state| state.insert_str("\nb")));
        assert!(select::open(tree, select).is_none());
        assert!(select::highlight_next(tree, select).is_none());
        let action = select::confirm(tree, select).unwrap();
        tree.actions().fire(action);
        let change = radio_group::select_next(tree, radio).unwrap();
        tree.actions().fire(change);
        assert!(radio_group::select(tree, radio, 1).is_none());
        assert_eq!(*calls.borrow(), [("select", 1), ("radio", 1)]);
        for (i, id) in [bio, select, radio].into_iter().enumerate() {
            let NodeKind::Custom { props, .. } = &tree.get(id).unwrap().kind else {
                panic!()
            };
            assert_eq!(props["invalid"], i != 1);
            let name = props["id"].as_str().unwrap();
            let caption = parts(tree, FieldSlot::Label)[i];
            let NodeKind::Text(label) = &tree.get(caption).unwrap().kind else {
                panic!()
            };
            assert_eq!(label.for_id.as_deref(), (id != radio).then_some(name));
            if id == bio {
                assert_eq!(name, "bio");
                assert_eq!(props["value"], "a\nb");
                assert_eq!(props["rows"], 2);
            } else {
                assert_eq!(props["selected"], 1);
            }
        }
        tree.remove_node(select);
        assert!(!tree.actions().contains(action));
        assert!(tree.actions().contains(change));
        tree.remove_node(tree.get(tree.root()).unwrap().children[0]);
        assert_eq!(Rc::strong_count(&calls), 1);
        assert!(!tree.actions().contains(change));
        assert!(tree.actions().contains(unrelated));
    }

    #[test]
    fn nested_disabled_sets_block_every_control_and_preserve_local_disablement() {
        use crate::components::{radio_group, select, textarea};
        let fields = FieldGroup::new()
            .child(Field::new("Bio", Textarea::default()))
            .child(Field::new(
                "Language",
                Select::new().option("EN").option("FR"),
            ))
            .child(Field::new("Visibility", RadioGroup::new().option("Public")));
        let nested = FieldGroup::new().set(FieldSet::new("Nested", fields));
        let mut app = Mikui::new()
            .child(FieldSet::new("Profile", nested).disabled(true))
            .child(Field::new(
                "Locked",
                Select::new().option("EN").disabled(true),
            ));
        let tree = app.tree_mut();
        let [bio, language, visibility, locked] = parts(tree, FieldSlot::Control)[..] else {
            panic!()
        };
        for id in [bio, language, visibility, locked] {
            let access = mikui_runtime::access_semantics(tree.get(id).unwrap());
            assert!(access.disabled && !access.focusable && access.actions.is_empty());
        }
        let before = tree.nodes().cloned().collect::<Vec<_>>();
        assert!(!textarea::edit(tree, bio, |_| panic!()));
        select::open(tree, language);
        radio_group::select_next(tree, visibility);
        assert_eq!(before, tree.nodes().cloned().collect::<Vec<_>>());
    }

    #[test]
    fn checkbox_owns_its_original_callback_until_removed() {
        let calls = Rc::new(RefCell::new(Vec::new()));
        let log = calls.clone();
        let mut app = Mikui::new().child(
            Field::new(
                "Send",
                Checkbox::new().on_change(move |checked| log.borrow_mut().push(checked)),
            )
            .orientation(FieldOrientation::Horizontal),
        );
        let tree = app.tree_mut();
        let unrelated = tree.actions_mut().register_local(|_| {});
        let id = parts(tree, FieldSlot::Control)[0];
        let actions = [(); 2].map(|_| {
            let action = checkbox::activate(tree, id).unwrap();
            tree.actions().fire(action);
            action
        });
        assert_eq!(*calls.borrow(), [true, false]);
        tree.remove_node(tree.get(tree.root()).unwrap().children[0]);
        assert_eq!(Rc::strong_count(&calls), 1);
        assert!(actions.iter().all(|&id| !tree.actions().contains(id)));
        assert!(tree.actions().contains(unrelated));
    }

    #[test]
    fn disabled_sets_propagate_to_additional_content_without_losing_values() {
        use crate::components::{RadioCards, RangeSlider, View};

        let app = Mikui::new()
            .child(
                FieldSet::new(
                    "Locked",
                    FieldGroup::new().group(
                        FieldGroup::new()
                            .content(Button::new("Submit").on_press(|| {}))
                            .content(RadioGroup::new().option("Monthly").option("Yearly"))
                            .content(
                                View::new().child(
                                    View::new()
                                        .child(Button::new("Nested submit").on_press(|| {}))
                                        .child(TextField::new("Remembered"))
                                        .child(RangeSlider::new("Budget", [20.0, 80.0]))
                                        .child(
                                            RadioCards::new("Compute")
                                                .option("Cluster", "Run on a cluster")
                                                .option("Local", "Run locally")
                                                .selected(1),
                                        ),
                                ),
                            ),
                    ),
                )
                .disabled(true),
            )
            .child(FieldSet::new(
                "Available",
                FieldGroup::new()
                    .content(View::new().child(Button::new("Submit separately")))
                    .content(Button::new("Disabled explicitly").disabled(true)),
            ));

        let tree = app.tree();
        let mut buttons = Vec::new();
        let mut inputs = Vec::new();
        let mut radio_groups = Vec::new();
        let mut sliders = Vec::new();
        let mut radios = Vec::new();
        for node in tree.nodes() {
            match &node.kind {
                NodeKind::Button(button) => buttons.push((button.label.as_str(), button.disabled)),
                NodeKind::TextField(input) => inputs.push((input.value.as_str(), input.disabled)),
                NodeKind::Custom { type_name, props } if type_name == "radio_group" => {
                    radio_groups.push(props["disabled"].as_bool().unwrap());
                }
                _ => {}
            }
            let Some(attributes) = tree.presentation::<ElementAttributes>(node.id) else {
                continue;
            };
            let get = |key| {
                attributes
                    .0
                    .iter()
                    .find(|(name, _)| *name == key)
                    .map(|(_, value)| value.as_str())
            };
            match get("role") {
                Some("slider") => sliders.push(get("aria-valuenow").unwrap()),
                Some("radio") => radios.push(get("aria-checked").unwrap()),
                _ => continue,
            }
            assert_eq!(get("aria-disabled"), Some("true"));
            assert_eq!(get("tabindex"), Some("-1"));
            assert!(ViewInput::owner(tree, node.id, false).is_none());
            assert!(!ViewInput::interactive(tree, node.id));
        }
        assert_eq!(
            buttons,
            [
                ("Submit", true),
                ("Nested submit", true),
                ("Submit separately", false),
                ("Disabled explicitly", true)
            ],
        );
        assert_eq!(inputs, [("Remembered", true)]);
        assert_eq!(sliders, ["20", "80"]);
        assert_eq!(radios, ["false", "true"]);
        assert_eq!(radio_groups, [true]);
    }

    #[test]
    fn registered_content_keeps_its_view_input_only_when_available() {
        use crate::components::view_input::ViewEvent;

        struct ActionView;
        impl Component for ActionView {}
        impl LowerToTree for ActionView {
            fn lower_to_tree(
                &mut self,
                tree: &mut AppTree,
                parent: NodeId,
                _: &LoweringRegistry,
            ) -> Result<NodeId, ClassParseError> {
                let root = tree.push_view(parent, "")?;
                let control = tree.push_view(root, "")?;
                tree.set_presentation(
                    control,
                    ElementAttributes(vec![("role", "button".into()), ("tabindex", "0".into())]),
                );
                tree.set_binding(
                    root,
                    ViewInput {
                        controls: vec![control],
                        interactive: vec![control],
                        focus: Some(control),
                        drag_surface: None,
                        swipe_surface: None,
                        outputs: vec![],
                        interval: None,
                        projected_width: None,
                        observe_children: root,
                        projected_children: vec![],
                        handle: |_, _, event, _| matches!(event, ViewEvent::Activate(_)),
                    },
                );
                tree.declare_ids::<crate::components::view_input::ViewInput>(root);
                Ok(root)
            }
        }

        for disabled in [false, true] {
            let mut app = Mikui::new().register::<ActionView>().child(
                FieldSet::new("Actions", FieldGroup::new().content(ActionView)).disabled(disabled),
            );
            let tree = app.tree_mut();
            let (root, control) = tree
                .nodes()
                .find_map(|node| Some((node.id, tree.binding::<ViewInput>(node.id)?.controls[0])))
                .unwrap();
            let attributes = &tree.presentation::<ElementAttributes>(control).unwrap().0;
            assert!(attributes.contains(&("tabindex", if disabled { "-1" } else { "0" }.into())));
            assert_eq!(ViewInput::interactive(tree, control), !disabled);
            assert_eq!(
                ViewInput::dispatch(tree, root, ViewEvent::Activate(control), 500.0),
                !disabled,
            );
        }
    }

    fn card_controls() -> [FieldControl; 3] {
        [
            Switch::new().label("Own").into(),
            Toggle::new().label("Own").into(),
            Checkbox::new().into(),
        ]
    }

    fn props(tree: &AppTree, id: NodeId) -> &serde_json::Value {
        match &tree.get(id).unwrap().kind {
            NodeKind::Custom { props, .. } => props,
            _ => panic!("expected a control"),
        }
    }

    fn label_nodes(tree: &AppTree) -> usize {
        tree.nodes()
            .filter(|node| {
                matches!(&node.kind, NodeKind::Text(text) if text.variant == TextVariant::Label)
            })
            .count()
    }

    #[test]
    fn a_choice_card_keeps_the_reference_order_and_one_label() {
        for control in card_controls() {
            let checkbox = matches!(control, FieldControl::Checkbox(_));
            let app = Mikui::new().child(
                Field::new("Title", control)
                    .description("Description")
                    .choice_card(),
            );
            let tree = app.tree();
            let field = only_field(tree);
            let part = |slot| field_part(tree, field, slot).unwrap();
            let (content, control) = (part(FieldSlot::Content), part(FieldSlot::Control));
            let (title, help) = (part(FieldSlot::Label), part(FieldSlot::Description));
            let order = if checkbox {
                [control, content]
            } else {
                [content, control]
            };
            assert_eq!(tree.get(field).unwrap().children, order);
            assert_eq!(tree.get(content).unwrap().children, [title, help]);
            assert_eq!(
                tree.get(field).unwrap().class.raw(),
                "flex items-start gap-2 field-option"
            );
            // The field is the DOM's label: the title is not a second one.
            assert_eq!(label_nodes(tree), 0);
            assert!(tree.get(title).unwrap().resolved.font_medium);
            if !checkbox {
                assert_eq!(props(tree, control)["label"], "");
                let semantics =
                    mikui_runtime::tree_access_semantics(tree, tree.get(control).unwrap());
                assert_eq!(semantics.name.as_deref(), Some("Title"));
            }
        }
    }

    #[test]
    fn a_switch_outside_a_card_keeps_its_label_and_takes_the_field_name() {
        let app =
            Mikui::new().child(Field::new("Title", Switch::new().label("Own")).description("d"));
        let tree = app.tree();
        let control = field_part(tree, only_field(tree), FieldSlot::Control).unwrap();
        assert_eq!(props(tree, control)["label"], "Own");
        let semantics = mikui_runtime::tree_access_semantics(tree, tree.get(control).unwrap());
        assert_eq!(semantics.name.as_deref(), Some("Title"));
        assert_eq!(label_nodes(tree), 1);
    }

    #[test]
    fn a_control_without_a_card_is_left_as_it_was() {
        let plain =
            Mikui::new().child(Field::new("B", Toggle::new().pressed(false)).description("d"));
        let card = Mikui::new().child(
            Field::new("B", Toggle::new().pressed(false))
                .description("d")
                .choice_card(),
        );
        for app in [&plain, &card] {
            let field = only_field(app.tree());
            assert!(!app
                .tree()
                .get(field)
                .unwrap()
                .class
                .raw()
                .contains("field-option"));
            assert!(app.tree().presentation::<ContentInsets>(field).is_none());
            assert_eq!(label_nodes(app.tree()), 1);
        }
    }

    #[test]
    fn a_choice_card_passes_its_flags_on_and_gives_the_switch_its_own_back() {
        for own in [false, true] {
            let mut app = Mikui::new().child(
                Field::new("Title", Switch::new().invalid(own))
                    .required(true)
                    .choice_card(),
            );
            let tree = app.tree_mut();
            let field = only_field(tree);
            let control = field_part(tree, field, FieldSlot::Control).unwrap();
            let title = field_part(tree, field, FieldSlot::Label).unwrap();
            let red = |tree: &AppTree| {
                tree.get(title)
                    .unwrap()
                    .class
                    .raw()
                    .contains("text-destructive")
            };
            assert_eq!(props(tree, control)["invalid"], own);
            assert!(matches!(
                tree.field_slot(field),
                Some(FieldSlot::Field { required: true, .. })
            ));
            set_field_errors(tree, field, ["Choose"]).unwrap();
            assert_eq!(props(tree, control)["invalid"], true);
            assert!(red(tree));
            set_field_errors(tree, field, Vec::<String>::new()).unwrap();
            assert_eq!(props(tree, control)["invalid"], own);
            assert_eq!(red(tree), own);
        }
        for (field, control) in [(true, false), (false, true), (true, true), (false, false)] {
            let app = Mikui::new().child(
                Field::new("Title", Switch::new().disabled(control))
                    .disabled(field)
                    .choice_card(),
            );
            let tree = app.tree();
            let id = field_part(tree, only_field(tree), FieldSlot::Control).unwrap();
            let title = field_part(tree, only_field(tree), FieldSlot::Label).unwrap();
            assert_eq!(props(tree, id)["disabled"], field || control);
            let faded = tree.get(title).unwrap().transform.opacity < 1.0;
            assert_eq!(faded, field || control);
        }
    }
}
