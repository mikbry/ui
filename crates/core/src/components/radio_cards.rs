//! Single-selection fields with a label, description and optional badge.
//! Like RadioGroup, the group exposes a single tab stop and wrapping arrow navigation.
use super::{
    view_input::{ViewEvent, ViewInput, ViewResponse},
    Badge, BadgeVariant, Component, LowerToTree, LoweringRegistry,
};
use crate::headless::{traits::KeyboardInteractable, RadioGroup};
use mikui_runtime::{
    view_geometry::{ElementAttributes, ViewGeometry},
    AppTree, ClassParseError, NodeId, TextVariant,
};
use mikui_style::choice::choice;
use std::rc::Rc;

struct OptionLabel {
    title: String,
    description: String,
    badge: Option<String>,
}

pub struct RadioCards {
    options: Vec<OptionLabel>,
    selected: usize,
    name: String,
    on_change: Option<Rc<dyn Fn(usize)>>,
    disabled: bool,
    origin: crate::origin::Origin,
}

impl Default for RadioCards {
    #[cfg_attr(debug_assertions, track_caller)]
    fn default() -> Self {
        Self {
            options: Default::default(),
            selected: Default::default(),
            name: Default::default(),
            on_change: Default::default(),
            disabled: Default::default(),
            origin: crate::origin::Origin::caller(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Item {
    control: NodeId,
    mark: NodeId,
    label: String,
    index: usize,
}

#[derive(Clone, Debug, PartialEq)]
struct Items(Vec<Item>);
impl mikui_runtime::reconcile::RemapIds for Items {
    fn remap_ids(&self, ids: &mikui_runtime::reconcile::Ids) -> Self {
        let item = |item: &Item| Item {
            control: ids.node(item.control),
            mark: ids.node(item.mark),
            ..item.clone()
        };
        Self(self.0.iter().map(item).collect())
    }
}
#[derive(Clone)]
struct Change(Rc<dyn Fn(usize)>);
impl PartialEq for Change {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl RadioCards {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Default::default()
        }
    }
    pub fn option(mut self, label: impl Into<String>, description: impl Into<String>) -> Self {
        self.options.push(OptionLabel {
            title: label.into(),
            description: description.into(),
            badge: None,
        });
        self
    }
    /// Attach supporting text to the last option.
    pub fn badge(mut self, label: impl Into<String>) -> Self {
        if let Some(item) = self.options.last_mut() {
            item.badge = Some(label.into());
        }
        self
    }
    pub fn selected(mut self, index: usize) -> Self {
        self.selected = index;
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    pub fn on_change(mut self, callback: impl Fn(usize) + 'static) -> Self {
        self.on_change = Some(Rc::new(callback));
        self
    }
}
impl Component for RadioCards {}
impl LowerToTree for RadioCards {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let style = choice(false);
        let root = tree.push_view(parent, style.group)?;
        let disabled = self.disabled || tree.inherits_disabled(root);
        tree.set_presentation(
            root,
            ElementAttributes(vec![
                ("role", "radiogroup".into()),
                ("aria-label", self.name.clone()),
                ("aria-disabled", disabled.to_string()),
            ]),
        );
        let mut items = Vec::new();
        for (index, option) in self.options.iter().enumerate() {
            let control = tree.push_view(root, style.row)?;
            let labels = tree.push_view(control, style.labels)?;
            tree.set_presentation(
                labels,
                ViewGeometry {
                    fill: true,
                    ..Default::default()
                },
            );
            let heading = tree.push_view(labels, style.heading)?;
            tree.push_text(heading, &option.title, TextVariant::Body, style.title)?;
            if let Some(badge) = &option.badge {
                Badge::new(badge)
                    .variant(BadgeVariant::Secondary)
                    .lower_to_tree(tree, heading, registry)?;
            }
            tree.push_text(
                labels,
                &option.description,
                TextVariant::Body,
                style.description,
            )?;
            let mark = tree.push_view(control, style.indicator)?;
            tree.set_presentation(
                mark,
                ElementAttributes(vec![("aria-hidden", "true".into())]),
            );
            items.push(Item {
                control,
                mark,
                label: format!("{} {}", option.title, option.description),
                index,
            });
        }
        let controls = items.iter().map(|item| item.control).collect::<Vec<_>>();
        let outputs = items
            .iter()
            .flat_map(|item| [item.control, item.mark])
            .collect();
        let selected = controls.get(self.selected).or(controls.first()).copied();
        project(tree, &items, selected, disabled);
        if disabled {
            return Ok(root);
        }
        tree.set_binding(root, Items(items));
        tree.declare_ids::<Items>(root);
        if let Some(handler) = self.on_change.clone() {
            tree.set_binding(root, Change(handler));
            tree.set_binding(root, ViewResponse::default());
        }
        tree.set_binding(
            root,
            ViewInput {
                interactive: controls.clone(),
                controls,
                focus: selected,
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
        Ok(root)
    }
}

fn project(tree: &mut AppTree, items: &[Item], selected: Option<NodeId>, disabled: bool) {
    for item in items {
        let checked = selected == Some(item.control);
        let style = choice(checked);
        tree.set_presentation(item.control, style.card);
        tree.set_presentation(item.mark, style.mark);
        tree.set_presentation(
            item.control,
            ElementAttributes(vec![
                ("role", "radio".into()),
                ("aria-label", item.label.clone()),
                ("aria-checked", checked.to_string()),
                ("aria-disabled", disabled.to_string()),
                (
                    "tabindex",
                    if checked && !disabled { "0" } else { "-1" }.into(),
                ),
            ]),
        );
    }
}

fn input(tree: &mut AppTree, root: NodeId, event: ViewEvent<'_>, _: f32) -> bool {
    let Some(mut binding) = tree.binding::<ViewInput>(root).cloned() else {
        return false;
    };
    let Some(mut items) = tree.binding::<Items>(root).cloned() else {
        return false;
    };
    items.0.retain(|item| tree.get(item.control).is_some());
    if items.0.is_empty() {
        return false;
    }
    let current = items
        .0
        .iter()
        .position(|item| Some(item.control) == binding.focus)
        .unwrap_or_default();
    let mut model = RadioGroup::builder()
        .option_count(items.0.len())
        .selected(current)
        .build();
    match event {
        ViewEvent::Activate(id) | ViewEvent::Key(id, " " | "Enter") => {
            let Some(index) = items.0.iter().position(|item| item.control == id) else {
                return false;
            };
            model.select(index);
        }
        ViewEvent::Key(
            id,
            key @ ("ArrowDown" | "ArrowRight" | "ArrowUp" | "ArrowLeft" | "Home" | "End"),
        ) if Some(id) == binding.focus => match key {
            "Home" | "End" => model.handle_key_down(key),
            _ => {
                model.key_from(current, key, tree.direction(root));
            }
        },
        ViewEvent::Resize => {}
        _ => return false,
    }
    let item = &items.0[model.selected().unwrap_or_default()];
    if binding.focus != Some(item.control) {
        binding.focus = Some(item.control);
        project(tree, &items.0, binding.focus, false);
        tree.set_binding(root, binding);
        if !matches!(event, ViewEvent::Resize) {
            if let (Some(Change(handler)), Some(response)) = (
                tree.binding::<Change>(root).cloned(),
                tree.binding::<ViewResponse>(root),
            ) {
                let index = item.index;
                response.notify(move || handler(index));
            }
        }
    }
    true
}
