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
    disabled: bool,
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
            disabled: false,
        }
    }

    pub fn orientation(mut self, orientation: FieldOrientation) -> Self {
        self.orientation = orientation;
        self
    }

    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }

    /// Nonblank, distinct messages in source order. Errors imply invalidity.
    pub fn errors(mut self, errors: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.errors.clear();
        for message in errors {
            let message = message.into();
            if !message.trim().is_empty() && !self.errors.contains(&message) {
                self.errors.push(message);
            }
        }
        self
    }

    /// Mark invalid even without an error message.
    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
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
        let field = tree.push_view(parent, class)?;
        let supplied = control.id().filter(|s| !s.trim().is_empty());
        let automatic_id = supplied.is_none();
        let id = supplied
            .map(str::to_owned)
            .unwrap_or_else(|| field_id(field));
        // A horizontal checkbox leads its caption. Other controls follow
        // their label, with supporting text below the control.
        let mut label = Label::new(std::mem::take(&mut self.label));
        if !grouped {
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
        let mut invalid = self.invalid || !self.errors.is_empty();
        match &mut tree.get_mut(target).expect("just lowered").kind {
            NodeKind::TextField(input) => {
                input.id = Some(id);
                input.disabled |= disabled;
                input.invalid |= invalid;
                disabled = input.disabled;
                invalid = input.invalid;
            }
            NodeKind::Custom { props, .. } => {
                disabled |= props["disabled"] == true;
                invalid |= props["invalid"] == true;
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
            },
        );
        mark(tree, caption, FieldSlot::Label);
        tree.set_class(
            caption,
            if invalid {
                "text-sm font-medium text-destructive"
            } else {
                "text-sm font-medium text-foreground"
            },
        )?;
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
            // Give the list its own binding so the alert and each list item
            // have the same direct children in the tree and in the DOM.
            let messages = if self.errors.len() > 1 {
                view(tree, error, "flex flex-col gap-1", FieldSlot::ErrorList)?
            } else {
                error
            };
            for message in self.errors.drain(..) {
                let text = tree.push_text(
                    messages,
                    message,
                    TextVariant::Body,
                    "text-sm text-destructive",
                )?;
                mark(tree, text, FieldSlot::Message);
            }
        }
        Ok(field)
    }
}

/// A vertical collection. Separators and titles never enter focus order.
#[derive(Default)]
pub struct FieldGroup {
    items: Vec<GroupItem>,
    retired: mikui_runtime::tree::Retired,
}

enum GroupItem {
    Field(Field),
    Set(FieldSet),
    Title(String),
    Separator,
}

impl FieldGroup {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn child(mut self, field: Field) -> Self {
        self.items.push(GroupItem::Field(field));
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
        let group = view(tree, parent, "flex flex-col gap-7", FieldSlot::Group)?;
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
    group: FieldGroup,
    disabled: bool,
    compact: bool,
}

impl FieldSet {
    pub fn new(legend: impl Into<String>, group: FieldGroup) -> Self {
        Self {
            legend: legend.into(),
            group,
            disabled: false,
            compact: false,
        }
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
        self.group.lower(tree, set, registry, self.disabled)?;
        Ok(set)
    }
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
