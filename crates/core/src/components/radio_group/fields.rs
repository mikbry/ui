//! Radio fields lower to ordinary elements. The headless group owns selection and Tab entry.
use super::{HeadlessRadioGroup as Model, RadioGroup};
use crate::components::{
    view::set_visible,
    view_input::{
        InlineElement, ObserveVisibility, Passive, PreservePointerFocus, ViewEvent, ViewInput,
        ViewResponse,
    },
    Component, LowerToTree, LoweringRegistry,
};
use mikui_runtime::{
    view_geometry::{ElementAttributes, ViewGeometry},
    AppTree, ClassParseError, NodeId, TextVariant,
};
use mikui_style::{element::Paragraph, radio_group as style};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

#[derive(Default)]
pub struct RadioItem {
    value: String,
    label: String,
    id: Option<String>,
    description: Option<String>,
    disabled: bool,
    invalid: bool,
}
impl RadioItem {
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            ..Default::default()
        }
    }
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.id = Some(id.into());
        self
    }
    pub fn description(mut self, value: impl Into<String>) -> Self {
        self.description = Some(value.into());
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }
}
type Change = Rc<dyn Fn(&str)>;
pub struct RadioFields {
    name: String,
    description: Option<String>,
    items: Vec<RadioItem>,
    selected: Option<String>,
    disabled: bool,
    required: bool,
    invalid: bool,
    cards: bool,
    simple: bool,
    on_change: Option<Change>,
    origin: crate::origin::Origin,
}

impl Default for RadioFields {
    #[cfg_attr(debug_assertions, track_caller)]
    fn default() -> Self {
        Self {
            name: Default::default(),
            description: Default::default(),
            items: Default::default(),
            selected: Default::default(),
            disabled: Default::default(),
            required: Default::default(),
            invalid: Default::default(),
            cards: Default::default(),
            simple: Default::default(),
            on_change: Default::default(),
            origin: crate::origin::Origin::caller(),
        }
    }
}
impl RadioGroup {
    /// A named group of value-bearing fields using the same single-selection model.
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn fields(name: impl Into<String>) -> RadioFields {
        RadioFields {
            name: name.into(),
            ..Default::default()
        }
    }
}
impl RadioFields {
    /// Values are the identity of a choice. The first item for a given value wins.
    pub fn item(mut self, item: RadioItem) -> Self {
        if !self
            .items
            .iter()
            .any(|existing| existing.value == item.value)
        {
            self.items.push(item);
        }
        self
    }
    pub fn default_value(mut self, value: impl Into<String>) -> Self {
        self.selected = Some(value.into());
        self
    }
    /// Display the group name as a legend with supporting copy.
    pub fn fieldset(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }
    pub fn choice_cards(mut self, cards: bool) -> Self {
        self.cards = cards;
        self
    }
    /// Use a standalone label for each choice instead of field content.
    pub fn simple_labels(mut self, simple: bool) -> Self {
        self.simple = simple;
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    pub fn required(mut self, required: bool) -> Self {
        self.required = required;
        self
    }
    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }
    pub fn on_change(mut self, callback: impl Fn(&str) + 'static) -> Self {
        self.on_change = Some(Rc::new(callback));
        self
    }
}
struct Part {
    control: NodeId,
    indicator: NodeId,
    dot: NodeId,
    item: RadioItem,
}
struct Group {
    on_change: Option<Change>,
    model: Model,
    parts: Vec<Part>,
    indices: HashMap<NodeId, usize>,
    cards: bool,
}
#[derive(Clone)]
struct Binding(Rc<RefCell<Group>>);
impl PartialEq for Binding {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}
type Result<T> = std::result::Result<T, ClassParseError>;
fn text(
    tree: &mut AppTree,
    parent: NodeId,
    copy: &str,
    slot: &str,
    class: &str,
    paragraph: Paragraph,
) -> Result<()> {
    let node = tree.push_text(parent, copy, TextVariant::Body, class)?;
    tree.set_presentation(node, InlineElement::Span);
    tree.set_presentation(node, paragraph);
    tree.set_presentation(node, ElementAttributes(vec![("data-slot", slot.into())]));
    Ok(())
}
fn indicator(tree: &mut AppTree, row: NodeId) -> Result<(NodeId, NodeId)> {
    let mark = tree.push_view(row, style::INDICATOR)?;
    tree.set_presentation(
        mark,
        ElementAttributes(vec![
            ("data-slot", "radio-group-indicator".into()),
            ("aria-hidden", "true".into()),
        ]),
    );
    let dot = tree.push_view(mark, style::MARK)?;
    tree.set_presentation(dot, style::DOT);
    Ok((mark, dot))
}
impl RadioFields {
    fn lower_item(&self, tree: &mut AppTree, root: NodeId, item: RadioItem) -> Result<Part> {
        let described = item.description.is_some();
        let simple = self.simple && !described && !self.cards;
        let class = if simple {
            style::SIMPLE
        } else if described {
            style::DESCRIBED
        } else {
            style::ROW
        };
        let control = tree.push_view(root, class)?;
        if self.cards {
            tree.set_presentation(
                control,
                ViewGeometry {
                    padding: Some(style::CARD_PADDING),
                    full_width: true,
                    ..Default::default()
                },
            );
        }
        let leading = (!self.cards)
            .then(|| indicator(tree, control))
            .transpose()?;
        let labels = tree.push_view(control, style::LABELS)?;
        if self.cards || described {
            tree.set_presentation(
                labels,
                ViewGeometry {
                    fill: self.cards,
                    gap: Some(style::DESCRIPTION_GAP),
                    ..Default::default()
                },
            );
        }
        text(
            tree,
            labels,
            &item.label,
            "radio-group-label",
            style::label(
                simple,
                described || self.cards,
                self.invalid || item.invalid,
            ),
            style::label_rhythm(simple, self.cards),
        )?;
        if let Some(copy) = &item.description {
            text(
                tree,
                labels,
                copy,
                "radio-group-description",
                style::DESCRIPTION,
                style::BODY,
            )?;
        }
        let (indicator, dot) = match leading {
            Some(pair) => pair,
            None => indicator(tree, control)?,
        };
        Ok(Part {
            control,
            indicator,
            dot,
            item,
        })
    }
}
impl Component for RadioFields {}
impl LowerToTree for RadioFields {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        _registry: &LoweringRegistry,
    ) -> Result<NodeId> {
        let _origin = self.origin.enter();
        let outer = if let Some(copy) = &self.description {
            let outer = tree.push_view(parent, style::FIELDSET)?;
            tree.set_presentation(
                outer,
                ViewGeometry {
                    full_width: true,
                    max_width: Some(style::FIELDSET_WIDTH),
                    ..Default::default()
                },
            );
            let header = tree.push_view(outer, style::CAPTION)?;
            tree.set_presentation(
                header,
                ViewGeometry {
                    gap: Some(style::CAPTION_GAP),
                    ..Default::default()
                },
            );
            text(
                tree,
                header,
                &self.name,
                "radio-group-legend",
                style::TITLE,
                style::LEGEND,
            )?;
            text(
                tree,
                header,
                copy,
                "radio-group-description",
                style::DESCRIPTION,
                style::BODY,
            )?;
            Some(outer)
        } else {
            None
        };
        let root = tree.push_view(outer.unwrap_or(parent), style::STACK)?;
        if self.cards || outer.is_some() {
            tree.set_presentation(
                root,
                ViewGeometry {
                    full_width: true,
                    max_width: self.cards.then_some(style::CARD_WIDTH),
                    ..Default::default()
                },
            );
        }
        let mut builder = Model::builder()
            .option_count(self.items.len())
            .disabled(self.disabled || tree.inherits_disabled(root))
            .required(self.required)
            .invalid(self.invalid)
            .disabled_options(
                self.items
                    .iter()
                    .enumerate()
                    .filter_map(|(i, item)| item.disabled.then_some(i)),
            )
            .invalid_options(
                self.items
                    .iter()
                    .enumerate()
                    .filter_map(|(i, item)| item.invalid.then_some(i)),
            );
        if let Some(i) = self
            .items
            .iter()
            .position(|item| Some(&item.value) == self.selected.as_ref())
        {
            builder = builder.selected(i);
        }
        let model = builder.build();
        tree.set_presentation(
            root,
            model.group_semantics(Some(&self.name), self.description.as_deref()),
        );
        let mut attrs = vec![
            ("data-slot", "radio-group".into()),
            ("role", "radiogroup".into()),
            ("aria-label", self.name.clone()),
            ("aria-disabled", model.is_disabled().to_string()),
            ("aria-required", model.is_required().to_string()),
            ("aria-invalid", model.is_invalid().to_string()),
        ];
        if let Some(copy) = &self.description {
            attrs.push(("aria-description", copy.clone()));
        }
        tree.set_presentation(root, ElementAttributes(attrs));
        let parts = std::mem::take(&mut self.items)
            .into_iter()
            .map(|item| self.lower_item(tree, root, item))
            .collect::<Result<Vec<_>>>()?;
        let indices = parts
            .iter()
            .enumerate()
            .map(|(i, part)| (part.control, i))
            .collect();
        let group = Group {
            on_change: self.on_change.clone(),
            model,
            parts,
            indices,
            cards: self.cards,
        };
        let interactive = group
            .parts
            .iter()
            .enumerate()
            .filter_map(|(i, p)| (!group.model.option_disabled(i)).then_some(p.control))
            .collect::<Vec<_>>();
        let outputs = group
            .parts
            .iter()
            .flat_map(|p| [p.control, p.indicator, p.dot])
            .collect();
        let focus = group.project(tree);
        if !interactive.is_empty() {
            tree.set_binding(root, ViewResponse::default());
            tree.set_binding(root, ObserveVisibility::default());
            tree.set_binding(root, Binding(Rc::new(RefCell::new(group))));
            tree.set_binding(
                root,
                ViewInput {
                    controls: interactive.clone(),
                    interactive,
                    focus,
                    outputs,
                    interval: None,
                    drag_surface: None,
                    swipe_surface: None,
                    observe_children: root,
                    projected_width: None,
                    projected_children: vec![],
                    handle: input,
                },
            );
            tree.declare_ids::<crate::components::view_input::ViewInput>(root);
        }
        Ok(outer.unwrap_or(root))
    }
}

impl Group {
    fn sync_order(&mut self, tree: &AppTree, root: NodeId, width: f32) -> bool {
        let order = tree
            .get(root)
            .into_iter()
            .flat_map(|node| &node.children)
            .filter_map(|id| {
                let index = self.indices.get(id)?;
                (!tree.is_hidden_at_viewport(*id, width)).then_some(*index)
            })
            .collect();
        self.model.set_live_order(order)
    }

    fn project(&self, tree: &mut AppTree) -> Option<NodeId> {
        let tab = self.model.tab_stop();
        for (i, p) in self.parts.iter().enumerate() {
            if tree.get(p.control).is_none() {
                continue;
            }
            let item = &p.item;
            let checked = self.model.selected() == Some(i);
            let invalid = self.model.option_invalid(i);
            let semantics =
                self.model
                    .option_semantics(i, &item.label, item.description.as_deref());
            let mut attrs = vec![
                ("data-slot", "radio-group-item".into()),
                ("role", "radio".into()),
                ("data-value", item.value.clone()),
                ("aria-label", item.label.clone()),
                ("aria-checked", checked.to_string()),
                ("aria-disabled", semantics.disabled.to_string()),
                ("aria-invalid", invalid.to_string()),
            ];
            if !semantics.disabled {
                attrs.push(("tabindex", if tab == Some(i) { "0" } else { "-1" }.into()));
            }
            if let Some(id) = &item.id {
                attrs.push(("id", id.clone()));
            }
            if let Some(copy) = &item.description {
                attrs.push(("aria-description", copy.clone()));
            }
            if invalid {
                attrs.push(("data-invalid", "true".into()));
            }
            if checked {
                attrs.push(("data-checked", String::new()));
            }
            if semantics.disabled {
                tree.set_presentation(p.control, style::disabled());
                tree.set_presentation(p.control, PreservePointerFocus);
                tree.set_presentation(p.control, Passive);
            }
            if self.cards {
                tree.set_presentation(p.control, style::card(checked));
            }
            tree.set_presentation(p.control, semantics);
            tree.set_presentation(p.control, ElementAttributes(attrs));
            tree.set_presentation(p.indicator, style::indicator(checked, invalid));
            if invalid {
                tree.set_presentation(p.indicator, style::ERROR);
            }
            set_visible(tree, p.dot, checked);
        }
        tab.map(|i| self.parts[i].control)
    }
}
fn input(tree: &mut AppTree, root: NodeId, event: ViewEvent<'_>, width: f32) -> bool {
    let Some(binding) = tree.binding::<Binding>(root).cloned() else {
        return false;
    };
    let mut group = binding.0.borrow_mut();
    let order_changed = group.sync_order(tree, root, width);
    let previous = group.model.selected();
    let handled = match event {
        ViewEvent::Activate(id) | ViewEvent::Key(id, _) => group
            .indices
            .get(&id)
            .copied()
            .is_some_and(|i| match event {
                ViewEvent::Activate(_) if group.model.option_available(i) => {
                    group.model.try_select(i);
                    true
                }
                ViewEvent::Key(_, key) => {
                    group.model.key_from(i, key, tree.direction(root)).is_some()
                }
                _ => false,
            }),
        ViewEvent::Resize => true,
        _ => false,
    };
    let selected = group.model.selected();
    let changed = previous != selected;
    if order_changed || changed {
        let Some(mut input) = tree.binding::<ViewInput>(root).cloned() else {
            return false;
        };
        if order_changed {
            input.interactive = group
                .parts
                .iter()
                .enumerate()
                .filter_map(|(i, part)| group.model.option_available(i).then_some(part.control))
                .collect();
            input.controls.retain(|id| tree.get(*id).is_some());
            input.outputs.retain(|id| tree.get(*id).is_some());
        }
        input.focus = group.project(tree);
        tree.set_binding(root, input);
        if let (Some(i), Some(callback), Some(response)) = (
            selected.filter(|_| changed),
            group.on_change.clone(),
            tree.binding::<ViewResponse>(root),
        ) {
            let value = group.parts[i].item.value.clone();
            response.notify(move || callback(&value));
        }
    }
    handled
}
