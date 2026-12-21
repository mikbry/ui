//! Form composition over ordinary Views, Labels and controls. Only controls
//! with an accessible label target on all three backends are accepted.

pub use mikui_runtime::FieldOrientation;
use mikui_runtime::{AppTree, ClassParseError, FieldSlot, NodeId, NodeKind, TextVariant};

use super::{
    Checkbox, Component, Label, LowerToTree, LoweringRegistry, RadioGroup, Select, Separator,
    TextField, Textarea,
};

/// A supported control with its original state and callbacks. The renderer
/// associates a caption with the control, never with a radio option.
pub enum FieldControl {
    Input(TextField),
    Checkbox(Checkbox),
    Textarea(Textarea),
    Select(Select),
    RadioGroup(RadioGroup),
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

/// A labelled input with optional supporting text and validation messages.
/// A supplied control ID is preserved. Omit it for an automatic association.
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
    description: String,
    errors: Vec<String>,
    invalid: bool,
    required: bool,
    disabled: bool,
    checkbox_card: bool,
    label_classes: String,
}

impl Field {
    pub fn new(label: impl Into<String>, control: impl Into<FieldControl>) -> Self {
        Self {
            label: label.into(),
            control: control.into(),
            orientation: FieldOrientation::default(),
            description: String::new(),
            errors: Vec::new(),
            invalid: false,
            required: false,
            disabled: false,
            checkbox_card: false,
            label_classes: String::new(),
        }
    }

    pub fn orientation(mut self, orientation: FieldOrientation) -> Self {
        self.orientation = orientation;
        self
    }

    pub fn label_class(mut self, class: impl Into<String>) -> Self {
        self.label_classes = class.into();
        self
    }

    /// Make the whole field label a padded, clickable option. Applies to a checkbox.
    pub fn checkbox_card(mut self) -> Self {
        self.checkbox_card = true;
        self
    }

    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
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

fn label_class(invalid: bool) -> &'static str {
    if invalid {
        "text-sm font-medium text-destructive"
    } else {
        "text-sm font-medium text-foreground"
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
        view(tree, error, "flex flex-col gap-1", FieldSlot::ErrorList)?
    } else {
        error
    };
    for message in errors {
        let text = tree.push_text(
            messages,
            message.clone(),
            TextVariant::Body,
            "text-sm text-destructive",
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
        let grouped = matches!(self.control, FieldControl::RadioGroup(_));
        let leading = matches!(self.control, FieldControl::Checkbox(_))
            && self.orientation != FieldOrientation::Vertical;
        let checkbox_card =
            self.checkbox_card && matches!(&self.control, FieldControl::Checkbox(_));
        let control: &mut dyn LowerToTree = match &mut self.control {
            FieldControl::Input(c) => c,
            FieldControl::Checkbox(c) => c,
            FieldControl::Textarea(c) => c,
            FieldControl::Select(c) => c,
            FieldControl::RadioGroup(c) => c,
        };
        let orientation = self.orientation;
        let class = match orientation {
            FieldOrientation::Vertical => "flex flex-col gap-3",
            FieldOrientation::Horizontal | FieldOrientation::Responsive => "flex gap-3",
        };
        let field = if checkbox_card {
            tree.push_view(parent, format!("{class} field-option p-2"))?
        } else {
            tree.push_view(parent, class)?
        };
        let supplied = control.id().filter(|s| !s.trim().is_empty());
        let automatic_id = supplied.is_none();
        let id = supplied
            .map(str::to_owned)
            .unwrap_or_else(|| field_id(field));
        // A horizontal checkbox leads its caption. Other controls follow
        // their label, with supporting text below the control.
        let mut label = Label::new(std::mem::take(&mut self.label));
        if !grouped && !checkbox_card {
            label = label.for_id(&id);
        }
        let content_class = if orientation == FieldOrientation::Vertical {
            "flex flex-col gap-2"
        } else {
            "flex flex-col flex-1 gap-2"
        };
        let (content, caption, target) = if leading {
            let target = control.lower_to_tree(tree, field, registry)?;
            let content = view(tree, field, content_class, FieldSlot::Content)?;
            (
                content,
                label.lower_to_tree(tree, content, registry)?,
                target,
            )
        } else {
            let caption = label.lower_to_tree(tree, field, registry)?;
            let content = view(tree, field, content_class, FieldSlot::Content)?;
            (
                content,
                caption,
                control.lower_to_tree(tree, content, registry)?,
            )
        };

        // Store effective flags on the leaf and the inherited constraint on the wrapper.
        // Selection, editing and callback ownership stay with that leaf.
        let mut disabled = self.disabled;
        // The control's own flag is caller state: clearing messages restores it.
        let mut declared_invalid = self.invalid;
        let messages = !self.errors.is_empty();
        let invalid;
        match &mut tree.get_mut(target).expect("just lowered").kind {
            NodeKind::TextField(input) => {
                input.id = Some(id);
                input.disabled |= disabled;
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
            }
            _ => unreachable!("Field controls lower to a single input or custom leaf"),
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
                required: self.required,
            },
        );
        mark(tree, caption, FieldSlot::Label);
        let class = format!("{} {}", label_class(invalid), self.label_classes);
        tree.set_class(caption, class.trim_end())?;
        if disabled {
            tree.set_opacity(caption, 0.5);
        }
        if !self.description.trim().is_empty() {
            let help = tree.push_text(
                content,
                std::mem::take(&mut self.description),
                TextVariant::Body,
                "text-sm text-muted-foreground",
            )?;
            mark(tree, help, FieldSlot::Description);
        }
        if !self.errors.is_empty() {
            let error = view(tree, content, "flex flex-col gap-1", FieldSlot::Error)?;
            lower_messages(tree, error, &self.errors)?;
        }
        Ok(field)
    }
}

/// A vertical collection. Separators and titles never enter focus order.
#[derive(Default)]
pub struct FieldGroup {
    items: Vec<GroupItem>,
    class: String,
    retired: mikui_runtime::tree::Retired,
}

enum GroupItem {
    Field(Box<Field>),
    Set(FieldSet),
    Title(String),
    Separator,
}

impl FieldGroup {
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

    pub fn set(mut self, set: FieldSet) -> Self {
        self.items.push(GroupItem::Set(set));
        self
    }

    /// A non-label heading, distinct from a control's clickable caption.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.items.push(GroupItem::Title(title.into()));
        self
    }

    pub fn separator(mut self) -> Self {
        self.items.push(GroupItem::Separator);
        self
    }

    fn lower(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
        disabled: bool,
    ) -> Result<NodeId, ClassParseError> {
        let gap = if self
            .class
            .split_whitespace()
            .any(|token| token.starts_with("gap-"))
        {
            ""
        } else {
            "gap-7"
        };
        let class = format!("flex flex-col {gap} {}", self.class);
        let group = view(tree, parent, class.trim_end(), FieldSlot::Group)?;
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
                GroupItem::Title(title) => {
                    let node = tree.push_text(
                        group,
                        std::mem::take(title),
                        TextVariant::Body,
                        "font-medium text-sm",
                    )?;
                    mark(tree, node, FieldSlot::Title);
                    if disabled {
                        tree.set_opacity(node, 0.5);
                    }
                }
                GroupItem::Separator => {
                    let node = Separator::new().lower_to_tree(tree, group, registry)?;
                    mark(tree, node, FieldSlot::Separator);
                }
            }
        }
        self.items.clear();
        Ok(group)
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
        self.lower(tree, parent, registry, false)
    }
}

/// A group named by a legend. Disabled state cascades through nested sets.
pub struct FieldSet {
    legend: String,
    description: String,
    group: FieldGroup,
    disabled: bool,
    compact: bool,
}

impl FieldSet {
    pub fn new(legend: impl Into<String>, group: FieldGroup) -> Self {
        Self {
            legend: legend.into(),
            description: String::new(),
            group,
            disabled: false,
            compact: false,
        }
    }

    pub fn description(mut self, text: impl Into<String>) -> Self {
        self.description = text.into();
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
        let set = view(
            tree,
            parent,
            "flex flex-col gap-3",
            FieldSlot::Set {
                disabled: self.disabled,
            },
        )?;
        let class = if self.compact {
            "font-medium text-sm"
        } else {
            "font-medium"
        };
        let legend = tree.push_text(
            set,
            std::mem::take(&mut self.legend),
            TextVariant::Body,
            class,
        )?;
        mark(
            tree,
            legend,
            FieldSlot::Legend {
                compact: self.compact,
            },
        );
        if !self.description.is_empty() {
            let description = tree.push_text(
                set,
                std::mem::take(&mut self.description),
                TextVariant::Body,
                "text-sm text-muted-foreground",
            )?;
            mark(tree, description, FieldSlot::Description);
        }
        self.group.lower(tree, set, registry, self.disabled)?;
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
/// elsewhere. The control, label, Field and Content nodes always survive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldValidationUpdate {
    pub field: NodeId,
    pub content: NodeId,
    pub control: NodeId,
    pub label: NodeId,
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
    let (Some(content), Some(control), Some(label)) = parts else {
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
        _ => None,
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
        const CLASS: &str = "flex flex-col gap-1";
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
                let error = view(tree, content, CLASS, FieldSlot::Error).expect("static class");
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
            tree.set_custom_props(control, &next);
        }
        _ => {}
    }
    tree.set_class(label, label_class(invalid))
        .expect("static class");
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
            .child(Field::new("Send", Checkbox::new().checked(true)));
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
}
