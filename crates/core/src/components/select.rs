use std::{cell::Cell, rc::Rc};

use mikui_runtime::reconcile::Facts;
use mikui_runtime::{ActionId, AppTree, ClassParseError, NodeId, NodeKind};
use mikui_style::{
    element::{LabelBox, Raised},
    native_select::native_select,
};
use serde_json::{json, Value};

use super::{Component, Identities, Identity, LowerToTree, LoweringRegistry};
use crate::headless::{
    select::{RowWindow, SelectSemantics, Typeahead},
    Select as HeadlessSelect,
};

mod list;
pub mod position;

pub use list::{
    anchor_option, built_value, hover, is_placeholder, list_item, list_items, list_panel,
    list_placement, list_state, list_touched, list_trigger, release_on_item, release_outside,
    resolve_list, set_list_metrics, set_list_state, set_list_touch, ListItem, ListMetrics,
    ListState,
};
pub(crate) use list::{project, shown, ListPanel};

/// The choice and the open list are the component's own; `selected` is a
/// start value.
const FACTS: Facts = Facts {
    own_props: &["selected", "open", "highlighted"],
    action_props: &["option_actions.*"],
    ..Facts::NONE
};

fn declare(
    tree: &mut AppTree,
    id: NodeId,
    [selected, highlighted]: [Value; 2],
    options: Identities,
) {
    let view = list::anchor_of(tree, id);
    list::keep_state(tree, id);
    tree.set_facts(id, &FACTS);
    tree.declare_own::<Raised>(id);
    tree.declare_own::<Typeahead>(id);
    tree.declare_own::<RowWindow>(id);
    tree.set_binding(id, options.clone());
    // Whether the comparison in progress closes an open list.
    let closing = Rc::new(Cell::new(false));
    let closed = Rc::clone(&closing);
    tree.set_before_compare(id, move |live, id, kind| {
        let gone = lost_choice(live, id, kind, &options);
        super::follow_item(live, id, kind, "selected", &options);
        super::follow_item(live, id, kind, "highlighted", &options);
        if let NodeKind::Custom { props, .. } = kind {
            if gone {
                // As in the reference, a choice that is gone falls back to the
                // view's start value.
                props["selected"] = selected.clone();
            }
        }
        super::keep_in_range(live, id, kind, ("selected", &selected), "options");
        super::keep_in_range(live, id, kind, ("highlighted", &highlighted), "options");
        // A list with nothing to choose could not be used.
        if let NodeKind::Custom { props, .. } = kind {
            if !can_choose(props) {
                props["open"] = json!(false);
            }
            closing.set(is_open(live, id) && props["open"] != true);
        }
    });
    // What an open list keeps outside its props survives a comparison.
    tree.set_after_run(id, move |live, id, ids| {
        if let Some(view) = &view {
            list::rebind(live, view, id, ids);
            list::project(live, id);
            list::sync(live, id);
        }
        // A new search, as after `close`.
        if closed.replace(false) {
            clear_typeahead(live, id);
        }
        if !is_open(live, id) {
            set_raised(live, id, false);
        }
    });
}

/// Whether the chosen option of a real Select is not among the view's options.
/// Options named by their place alone keep it while their number is the same.
fn lost_choice(live: &AppTree, id: NodeId, kind: &NodeKind, options: &Identities) -> bool {
    let (Some(old), Some(NodeKind::Custom { props, .. }), NodeKind::Custom { props: next, .. }) = (
        live.binding::<Identities>(id),
        live.get(id).map(|node| &node.kind),
        kind,
    ) else {
        return false;
    };
    let Some(item) = props["selected"]
        .as_u64()
        .and_then(|at| old.0.get(at as usize))
    else {
        return false;
    };
    let renamed = matches!(item, Identity::Label(_)) && old.0.len() == options.0.len();
    is_list(next) && !renamed && !options.0.contains(item)
}

#[doc(hidden)]
pub fn is_list_panel(tree: &AppTree, id: NodeId) -> bool {
    tree.binding::<ListPanel>(id).is_some()
}

/// Whether `props` are those of a real Select, which has a list of its own.
pub fn is_list(props: &Value) -> bool {
    props["kind"] == "list"
}

/// Whether `props` are those of a native Select, the browser's or system's menu.
pub fn is_native(props: &Value) -> bool {
    !is_list(props) && props["option_meta"].is_array()
}

fn is_open(tree: &AppTree, id: NodeId) -> bool {
    matches!(
        tree.get(id).map(|node| &node.kind),
        Some(NodeKind::Custom { props, .. }) if props["open"] == true
    )
}

fn can_choose(props: &Value) -> bool {
    props["disabled"] != true
        && rows(props).any(|row| {
            matches!(
                row,
                Row::Option {
                    disabled: false,
                    ..
                }
            )
        })
}

/// Whether `id` is an open list on which every choice is refused.
fn is_stuck_open(tree: &AppTree, id: NodeId) -> bool {
    matches!(
        tree.get(id).map(|node| &node.kind),
        Some(NodeKind::Custom { type_name, props })
            if type_name == "select" && props["open"] == true && !can_choose(props)
    )
}

/// A Select option. Labels can be translated independently of values.
pub struct SelectOption {
    value: String,
    label: String,
    disabled: bool,
    unselected: bool,
}

impl SelectOption {
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            disabled: false,
            unselected: false,
        }
    }

    /// A listed item without a value, such as "Select a fruit". Choosing it
    /// shows its label as a placeholder and is no choice: a form is sent
    /// nothing for the Select. Use [`new`](Self::new) with an empty value to
    /// send an empty one. On a native Select it is an ordinary option with an
    /// empty value.
    pub fn without_value(label: impl Into<String>) -> Self {
        Self {
            unselected: true,
            ..Self::new("", label)
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

struct OptionMeta {
    value: String,
    /// `value` is only the position, which says nothing about the option.
    positional: bool,
    disabled: bool,
    group: Option<String>,
    group_start: bool,
    unselected: bool,
    separator: bool,
}

type ValueHandler = Rc<dyn Fn(&str)>;

/// Single-choice control, of one of two kinds.
///
/// [`Select::new`] is a Select with a list of its own: a trigger and a panel of
/// items, groups and separators, placed and driven as the reference does it.
/// [`Select::native`] is the browser's or system's menu. Both keep the choice,
/// the highlight and the disclosure in the props of one `"select"` node, which
/// the functions of this module drive.
///
/// Use `new` where the Select must look and behave as the reference's on every
/// renderer that draws it (the console draws its own popup). In native windows
/// and on the web canvas its list opens and closes without motion. Use `native`
/// where the platform's own menu is wanted, such as the browser's picker on a
/// phone.
///
/// ```
/// use mikui_core::components::{Mikui, Select, SelectOption};
/// let app = Mikui::new().child(
///     Select::new()
///         .aria_label("Fruit")
///         .item(SelectOption::without_value("Select a fruit"))
///         .separator()
///         .group("Fruits", [SelectOption::new("apple", "Apple")]),
/// );
/// ```
pub struct Select {
    options: Vec<String>,
    metadata: Vec<OptionMeta>,
    semantics: SelectSemantics,
    native: bool,
    legacy_geometry: bool,
    label: Option<String>,
    name: Option<String>,
    placeholder: Option<String>,
    required: bool,
    small: bool,
    align_item: bool,
    /// The options that a separator comes before; the option count for one
    /// after the last.
    separators: Vec<usize>,
    selected: Option<usize>,
    disabled: bool,
    html_id: Option<String>,
    class: String,
    retired: mikui_runtime::tree::Retired,
    on_change: Option<Rc<dyn Fn(usize)>>,
    on_value_change: Option<ValueHandler>,
    origin: crate::origin::Origin,
}

impl Default for Select {
    #[cfg_attr(debug_assertions, track_caller)]
    fn default() -> Self {
        Self {
            options: Default::default(),
            metadata: Default::default(),
            semantics: Default::default(),
            native: Default::default(),
            legacy_geometry: Default::default(),
            label: Default::default(),
            name: Default::default(),
            placeholder: Default::default(),
            required: Default::default(),
            small: Default::default(),
            align_item: true,
            separators: Default::default(),
            selected: Default::default(),
            disabled: Default::default(),
            html_id: Default::default(),
            class: Default::default(),
            retired: Default::default(),
            on_change: Default::default(),
            on_value_change: Default::default(),
            origin: crate::origin::Origin::caller(),
        }
    }
}

impl Select {
    /// The real Select. Name it with a [`super::Field`], a [`super::Label`]
    /// or [`aria_label`](Self::aria_label).
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new() -> Self {
        Self::default()
    }

    /// The browser's or system's menu, with an accessible name.
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn native(label: impl Into<String>) -> Self {
        Self {
            native: true,
            label: Some(label.into()),
            ..Self::default()
        }
    }

    /// Legacy options retain their decimal index as the browser form value.
    pub fn option(mut self, label: impl Into<String>) -> Self {
        self.push_option(
            SelectOption::new(self.options.len().to_string(), label),
            None,
            false,
        );
        if let Some(meta) = self.metadata.last_mut() {
            meta.positional = true;
        }
        self
    }

    /// The accessible name of a Select without a Field or a Label.
    pub fn aria_label(mut self, name: impl Into<String>) -> Self {
        self.label = Some(name.into());
        self
    }

    /// A line between the items or groups before and after it. A native
    /// Select shows none.
    pub fn separator(mut self) -> Self {
        self.separators.push(self.options.len());
        self
    }

    /// Whether the open list lays the chosen item over the trigger when there
    /// is room, which is the default. A native Select ignores it.
    pub fn align_item_with_trigger(mut self, align: bool) -> Self {
        self.align_item = align;
        self
    }

    fn push_option(&mut self, option: SelectOption, group: Option<&str>, start: bool) {
        self.options.push(option.label);
        self.metadata.push(OptionMeta {
            value: option.value,
            positional: false,
            disabled: option.disabled,
            group: group.map(str::to_owned),
            group_start: start,
            unselected: option.unselected,
            separator: self.separators.contains(&(self.metadata.len())),
        });
    }

    pub fn item(mut self, option: SelectOption) -> Self {
        self.push_option(option, None, false);
        self
    }

    pub fn group(
        self,
        label: impl Into<String>,
        options: impl IntoIterator<Item = SelectOption>,
    ) -> Self {
        self.add_group(label.into(), options, false)
    }

    /// Add a group whose heading and options remain visible but unavailable.
    pub fn disabled_group(
        self,
        label: impl Into<String>,
        options: impl IntoIterator<Item = SelectOption>,
    ) -> Self {
        self.add_group(label.into(), options, true)
    }

    fn add_group(
        mut self,
        label: String,
        options: impl IntoIterator<Item = SelectOption>,
        disabled: bool,
    ) -> Self {
        for (i, mut option) in options.into_iter().enumerate() {
            let start = i == 0;
            if start && disabled {
                self.semantics.disabled_groups.push(self.options.len());
            }
            option.disabled |= disabled;
            self.push_option(option, Some(&label), start);
        }
        self
    }

    /// A disabled, empty-valued prompt until a real option is committed.
    pub fn placeholder(mut self, prompt: impl Into<String>) -> Self {
        self.placeholder = Some(prompt.into());
        self
    }

    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    pub fn required(mut self, required: bool) -> Self {
        self.required = required;
        self
    }

    /// Indicate a supplied validation error without disabling the control.
    pub fn invalid(mut self, invalid: bool) -> Self {
        self.semantics.invalid = invalid;
        self
    }

    pub fn small(mut self, small: bool) -> Self {
        self.small = small;
        self
    }

    /// Keep a composite's pre-existing trigger sizing and paint order.
    #[cfg(test)]
    pub(crate) fn legacy_geometry(mut self) -> Self {
        self.legacy_geometry = true;
        self
    }

    /// Receives the submitted value on the same commit as `on_change`.
    pub fn on_value_change(mut self, handler: impl Fn(&str) + 'static) -> Self {
        self.on_value_change = Some(Rc::new(handler));
        self
    }

    /// Override the construction-time selection. Validated once, at
    /// lowering time, against the *final* option count — see
    /// `SelectBuilder::build`'s own clamp.
    ///
    /// When a view runs again, the chosen option is found by its value, or by
    /// its label for [`option`](Self::option).
    pub fn selected(mut self, index: usize) -> Self {
        self.selected = Some(index);
        self
    }

    /// Stable DOM id for the select.
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.html_id = Some(id.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Allow a containing component to supply a preferred width without
    /// replacing any explicit width or unrelated utility on the field.
    pub(super) fn with_default_width(mut self, width: &str) -> Self {
        if !super::field::has_width_override(&self.class) {
            self.class = format!("{width} {}", self.class).trim_end().to_owned();
        }
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    /// Fires with the newly committed index once an open list's
    /// highlighted option is confirmed (Enter/Space/click) — never while
    /// merely browsing with the highlight, matching
    /// [`crate::headless::Select`]'s own "preview nothing until
    /// committed" contract.
    pub fn on_change<F>(mut self, handler: F) -> Self
    where
        F: Fn(usize) + 'static,
    {
        self.on_change = Some(Rc::new(handler));
        self
    }

    pub fn options(&self) -> &[String] {
        &self.options
    }
}

impl Component for Select {
    fn id(&self) -> Option<&str> {
        self.html_id.as_deref()
    }
}

impl LowerToTree for Select {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let tree = &mut *self.retired.scope(tree);
        let options = std::mem::take(&mut self.options);
        let metadata = std::mem::take(&mut self.metadata);
        let identities = Identities(
            (options.iter().zip(&metadata))
                .map(|(label, meta)| match meta.positional || meta.unselected {
                    true => Identity::Label(label.clone()),
                    false => Identity::Value(meta.value.clone()),
                })
                .collect(),
        );
        let enabled = |i: usize| !metadata[i].disabled;
        let first = (0..options.len()).find(|&i| enabled(i));
        let native = self.native;
        let selected = self
            .selected
            .map(|i| i.min(options.len().saturating_sub(1)))
            // The list shows a disabled option that was chosen for it, as the
            // reference does; the browser's menu keeps to the enabled ones.
            .filter(|&i| i < options.len() && (enabled(i) || !native))
            .or_else(|| match native {
                true => first.filter(|_| self.placeholder.is_none()),
                // With nothing chosen, the listed item without a value is the
                // choice, as in the reference.
                false => (0..options.len()).find(|&i| metadata[i].unselected && enabled(i)),
            });
        let presentation = (self.native && !self.legacy_geometry).then(|| {
            let recipe = native_select(self.small, self.semantics.invalid);
            let mut labels = options.clone();
            labels.extend(self.placeholder.iter().cloned());
            labels.extend(
                metadata
                    .iter()
                    .filter(|meta| meta.group_start)
                    .filter_map(|meta| meta.group.clone()),
            );
            let group_indent = if metadata.iter().any(|meta| meta.group_start) {
                recipe.group_indent
            } else {
                0.
            };
            let sizing = LabelBox {
                labels,
                font_size: recipe.font_size,
                line_height: recipe.line_height,
                inline_inset: recipe.padding_start
                    + recipe.padding_end
                    + 2. * recipe.border_width
                    + group_indent,
                height: recipe.height,
            };
            (recipe, sizing)
        });
        let mut props = json!({
            "options": options,
            "selected": selected,
            "open": false,
            "highlighted": selected.or(first),
            "disabled": self.disabled,
        });
        props["option_meta"] = Value::Array(
            metadata
                .iter()
                .map(|meta| {
                    let mut option = json!({
                        "value": meta.value, "disabled": meta.disabled,
                        "group": meta.group, "group_start": meta.group_start,
                    });
                    if meta.positional {
                        option["positional"] = json!(true);
                    }
                    if !native && meta.unselected {
                        option["unselected"] = json!(true);
                    }
                    if !native && meta.separator {
                        option["separator"] = json!(true);
                    }
                    option
                })
                .collect(),
        );
        props["default_selected"] = json!(selected);
        props["label"] = json!(self.label);
        props["placeholder"] = json!(self.placeholder);
        props["small"] = json!(self.small);
        if !native {
            props["kind"] = json!("list");
            props["align_item"] = json!(self.align_item);
            if self.separators.contains(&metadata.len()) {
                props["trailing_separator"] = json!(true);
            }
        }
        if let Some(name) = &self.name {
            props["name"] = json!(name);
        }
        if self.required {
            props["required"] = json!(true);
        }
        if let Some(id) = self.html_id.take() {
            props["id"] = id.into();
        }
        // Finish fallible construction before allocating callbacks. Ownership
        // follows the node, independent of subsequent changes to its props.
        let mut class = std::mem::take(&mut self.class);
        let root = match native {
            true => parent,
            false => {
                class = format!("{class} select-trigger").trim_start().to_owned();
                tree.push_view(parent, "")?
            }
        };
        let id = match tree.push_custom(root, "select", props, class) {
            Ok(id) => id,
            Err(error) => {
                if !native {
                    tree.remove_node(root);
                }
                return Err(error);
            }
        };
        if let Some((recipe, sizing)) = presentation {
            tree.set_presentation(id, recipe);
            tree.set_presentation(id, sizing);
            tree.set_presentation(id, Raised(false));
            tree.set_binding(id, Typeahead::default());
            tree.set_binding(id, RowWindow::default());
        }
        if self.semantics != SelectSemantics::default() {
            tree.set_presentation(id, std::mem::take(&mut self.semantics));
        }
        let on_change = super::take_handler(tree, &mut self.on_change);
        let on_value_change = super::take_handler(tree, &mut self.on_value_change);
        let actions: Vec<Option<ActionId>> = metadata
            .iter()
            .enumerate()
            .map(|(index, meta)| {
                if !enabled(index) || (on_change.is_none() && on_value_change.is_none()) {
                    return None;
                }
                let change = on_change.clone();
                let value_change = on_value_change.clone();
                let value = meta.value.clone();
                tree.register_node_action(id, move |ctx| {
                    if let Some(handler) = &change {
                        handler(index);
                    }
                    if let Some(handler) = &value_change {
                        handler(&value);
                    }
                    ctx.mark_dirty();
                })
            })
            .collect();

        let NodeKind::Custom { props, .. } = &mut tree.get_mut(id).unwrap().kind else {
            unreachable!()
        };
        props["option_actions"] = json!(actions);
        let given = ["selected", "highlighted"].map(|name| props[name].clone());
        if !native {
            tree.with_owned_actions(id, |tree| list::lower(tree, registry, root, id))?;
            tree.set_binding(root, super::field::FieldTarget(id));
            tree.declare_ids::<super::field::FieldTarget>(root);
        }
        declare(tree, id, given, identities);
        if !native {
            list::keep_built(tree, id);
        }
        Ok(if native { id } else { root })
    }
}

/// Change [`Select::align_item_with_trigger`] of a mounted Select. The choice
/// stays, and the next time the list opens it is placed accordingly. `None`
/// when `id` is not a live Select with a list of its own, otherwise whether
/// the value changed.
pub fn set_align_item_with_trigger(tree: &mut AppTree, id: NodeId, align: bool) -> Option<bool> {
    if !list_node(tree, id) {
        return None;
    }
    let NodeKind::Custom { props, .. } = &tree.get(id)?.kind else {
        return None;
    };
    let mut next = props.clone();
    next["align_item"] = json!(align);
    let changed = tree.set_custom_props(id, &next);
    list::project(tree, id);
    Some(changed)
}

/// Validation state supplied by the application.
pub fn is_invalid(tree: &AppTree, id: NodeId) -> bool {
    tree.presentation::<SelectSemantics>(id)
        .is_some_and(|semantics| semantics.invalid)
}

/// Whether a group identified by its first option is disabled.
pub fn is_group_disabled(tree: &AppTree, id: NodeId, first_index: usize) -> bool {
    tree.presentation::<SelectSemantics>(id)
        .is_some_and(|semantics| {
            semantics
                .disabled_groups
                .binary_search(&first_index)
                .is_ok()
        })
}

/// A presentation row. Only options have indices in the shared model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row<'a> {
    Group(&'a str),
    Option {
        index: usize,
        label: &'a str,
        disabled: bool,
    },
}

/// The common mapping between layout rows and committed option indices.
pub fn rows(props: &Value) -> impl Iterator<Item = Row<'_>> {
    props["options"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .flat_map(move |(index, label)| {
            let meta = &props["option_meta"][index];
            let heading = meta["group"]
                .as_str()
                .filter(|_| meta["group_start"] == true)
                .map(Row::Group);
            heading.into_iter().chain(std::iter::once(Row::Option {
                index,
                label: label.as_str().unwrap_or_default(),
                disabled: meta["disabled"] == true,
            }))
        })
}

/// Rows shown by a renderer with a bounded option panel. Native selects can
/// continue to expose all options through `rows`.
pub fn visible_rows(props: &Value) -> impl Iterator<Item = Row<'_>> {
    window_rows(props, usize::MAX, RowWindow::default())
}

fn row_range(props: &Value, capacity: usize, window: RowWindow) -> (f32, usize, usize) {
    let total = rows(props).count();
    let limit = (props["visible_rows"].as_u64().unwrap_or(total as u64) as usize).min(capacity);
    let offset = window.offset(total, limit, || {
        let highlighted = props["highlighted"]
            .as_u64()
            .map(|value| value as usize)
            .or_else(|| selected_index(props));
        rows(props)
            .position(|row| matches!(row, Row::Option { index, .. } if Some(index) == highlighted))
            .unwrap_or(0)
    });
    (offset, limit, total)
}

fn window_rows(props: &Value, capacity: usize, window: RowWindow) -> impl Iterator<Item = Row<'_>> {
    let (offset, limit, _) = row_range(props, capacity, window);
    rows(props).skip(offset.round() as usize).take(limit)
}

/// Paint and pointer selection must use the same visible group and option indices.
pub fn popup_rows<'a>(
    tree: &AppTree,
    id: NodeId,
    props: &'a Value,
    capacity: usize,
) -> impl Iterator<Item = Row<'a>> {
    window_rows(
        props,
        capacity,
        tree.binding::<RowWindow>(id).copied().unwrap_or_default(),
    )
}

/// Current fractional row offset of a scrollable window, in row units.
pub fn popup_offset(tree: &AppTree, id: NodeId, capacity: usize) -> Option<f32> {
    let NodeKind::Custom { props, .. } = &tree.get(id)?.kind else {
        return None;
    };
    if capacity == 0 || props["open"] != true || tree.inherits_disabled(id) {
        return None;
    }
    let (offset, limit, total) = row_range(props, capacity, *tree.binding::<RowWindow>(id)?);
    (limit > 0 && total > limit).then_some(offset)
}

/// Scroll without committing or changing the keyboard highlight.
pub fn scroll_popup(tree: &mut AppTree, id: NodeId, capacity: usize, offset: f32) {
    if !offset.is_finite() || popup_offset(tree, id, capacity).is_none() {
        return;
    }
    let Some(NodeKind::Custom { props, .. }) = tree.get(id).map(|node| &node.kind) else {
        return;
    };
    let total = rows(props).count();
    tree.set_binding(id, RowWindow::scrolled(offset, total, capacity));
}

pub fn selected_index(props: &Value) -> Option<usize> {
    props["selected"]
        .as_u64()
        .map(|i| i as usize)
        .or_else(|| props.get("selected").is_none().then_some(0))
}

pub fn trigger_label(props: &Value) -> &str {
    selected_index(props)
        .and_then(|i| props["options"][i].as_str())
        .or_else(|| props["placeholder"].as_str())
        .unwrap_or_default()
}

/// Resolve the current form value from the committed index, never the highlight.
pub fn selected_value(props: &Value) -> Option<&str> {
    props["option_meta"][selected_index(props)?]["value"].as_str()
}

/// Whether the native trigger supports keyboard prefix and boundary navigation.
pub fn supports_typeahead(tree: &AppTree, id: NodeId) -> bool {
    tree.binding::<Typeahead>(id).is_some() || tree.binding::<list::Search>(id).is_some()
}

/// Search with a character at a host-provided monotonic time. The outer
/// option means the key was consumed; an action requires a changed value.
/// Offer a character here before [`key_down`]: a space belongs to a running
/// search, and chooses the highlighted option only when this returns `None`.
pub fn typeahead(
    tree: &mut AppTree,
    id: NodeId,
    key: char,
    now_ms: f64,
) -> Option<Option<ActionId>> {
    if tree.inherits_disabled(id) {
        return None;
    }
    if list_node(tree, id) {
        return list::typeahead(tree, id, key, now_ms);
    }
    let mut state = tree.binding::<Typeahead>(id)?.clone();
    let action = dispatch(tree, id, |select| select.typeahead(&mut state, key, now_ms))?;
    tree.set_binding(id, state);
    Some(action)
}

/// Start a fresh prefix on the next key after the control loses focus.
pub fn clear_typeahead(tree: &mut AppTree, id: NodeId) {
    if tree.binding::<Typeahead>(id).is_some() {
        tree.set_binding(id, Typeahead::default());
    }
    if tree.binding::<list::Search>(id).is_some() {
        tree.set_binding(id, list::Search::default());
    }
}

fn list_node(tree: &AppTree, id: NodeId) -> bool {
    matches!(
        tree.get(id).map(|node| &node.kind),
        Some(NodeKind::Custom { type_name, props }) if type_name == "select" && is_list(props)
    )
}

fn activate_with(
    tree: &mut AppTree,
    id: NodeId,
    mutate: impl FnOnce(&mut HeadlessSelect),
) -> Option<ActionId> {
    clear_typeahead(tree, id);
    dispatch(tree, id, |select| {
        mutate(select);
        true
    })
    .flatten()
}

/// Reads `id`'s live `selected`/`open`/`highlighted`/`disabled`/
/// `options`/`option_actions` props, replays `mutate` against a
/// transient [`HeadlessSelect`] seeded with that *exact* live state (not
/// just `selected`, unlike `segmented_select`'s/`tabs`' own
/// `activate_with` — `Select` additionally persists `open`/`highlighted`
/// across calls, since unlike those two, browsing an open list's
/// highlight must survive from one key press to the next without
/// committing), writes the result back via [`AppTree::set_custom_props`]
/// unconditionally, and returns the matching `option_actions` entry only
/// when `confirm` actually committed a *changed* selection — mirroring
/// [`super::toggle::activate`]'s "always write back, the caller always
/// marks dirty regardless of the return value" contract.
///
/// Returns `None` for a non-select, disabled select, empty select or a
/// mutation that declines the input.
fn dispatch(
    tree: &mut AppTree,
    id: NodeId,
    mutate: impl FnOnce(&mut HeadlessSelect) -> bool,
) -> Option<Option<ActionId>> {
    let node = tree.get(id)?;
    let NodeKind::Custom { type_name, props } = &node.kind else {
        return None;
    };
    if type_name != "select" || props["disabled"] == true {
        return None;
    }
    let selected = selected_index(props);
    let mut builder = HeadlessSelect::builder()
        .trigger()
        .open(props["open"] == true);
    for row in rows(props) {
        if let Row::Option {
            label, disabled, ..
        } = row
        {
            builder = if disabled {
                builder.item_disabled(label)
            } else {
                builder.item(label)
            };
        }
    }
    if let Some(index) = selected {
        builder = builder.value(index);
    }
    if let Some(index) = props["highlighted"]
        .as_u64()
        .map(|i| i as usize)
        .or(selected)
    {
        builder = builder.highlighted(index);
    }
    let mut headless = builder.build();
    if headless.items().iter().all(|item| item.is_disabled()) || !mutate(&mut headless) {
        return None;
    }
    let new_selected = headless.value();

    // Clone the whole props bag and overwrite only the live fields —
    // not rebuilt from a fixed key list — mirroring `toggle::activate`'s
    // own fix so a node carrying backend-specific overrides doesn't lose
    // them on its first interaction.
    let mut new_props = props.clone();
    new_props["selected"] = json!(new_selected);
    new_props["open"] = json!(headless.is_open());
    new_props["highlighted"] = json!(headless.highlighted());
    tree.set_custom_props(id, &new_props);
    set_raised(tree, id, headless.is_open());

    if let Some(index) = new_selected.filter(|_| new_selected != selected) {
        super::calendar::change_caption(tree, id, index);
        return Some(serde_json::from_value(new_props["option_actions"][index].clone()).ok());
    }
    Some(None)
}

/// Restore a browser form's default without firing change callbacks.
pub fn reset(tree: &mut AppTree, id: NodeId) {
    let Some(NodeKind::Custom { type_name, props }) = tree.get(id).map(|node| &node.kind) else {
        return;
    };
    if type_name != "select" || props.get("default_selected").is_none() {
        return;
    }
    let built = list::built_choice(tree, id);
    let mut props = props.clone();
    props["selected"] = match built {
        Some(index) => json!(index),
        None => props["default_selected"].clone(),
    };
    props["highlighted"] = props["selected"].clone();
    props["open"] = json!(false);
    tree.set_custom_props(id, &props);
    set_raised(tree, id, false);
    clear_typeahead(tree, id);
    list::project(tree, id);
    list::sync(tree, id);
}

fn set_raised(tree: &mut AppTree, id: NodeId, raised: bool) {
    if tree.presentation::<Raised>(id).is_some() {
        tree.set_presentation(id, Raised(raised));
        tree.set_binding(id, RowWindow::default());
    }
}

/// Opens the list — the trigger-click/`ArrowDown`-while-closed entry
/// point.
pub fn open(tree: &mut AppTree, id: NodeId) -> Option<ActionId> {
    if list_node(tree, id) {
        list::open(tree, id);
        return None;
    }
    activate_with(tree, id, |headless| headless.open())
}

/// Closes the list without committing the highlight — the Escape entry
/// point.
pub fn close(tree: &mut AppTree, id: NodeId) -> Option<ActionId> {
    if list_node(tree, id) {
        list::close(tree, id);
        return None;
    }
    // A list that cannot be used refuses every change but this one.
    if is_stuck_open(tree, id) {
        clear_typeahead(tree, id);
        let NodeKind::Custom { props, .. } = &tree.get(id)?.kind else {
            return None;
        };
        let mut props = props.clone();
        props["open"] = json!(false);
        tree.set_custom_props(id, &props);
        set_raised(tree, id, false);
        return None;
    }
    activate_with(tree, id, |headless| headless.close())
}

/// What a press on the trigger does.
pub fn toggle(tree: &mut AppTree, id: NodeId) -> Option<ActionId> {
    if list_node(tree, id) {
        list::toggle(tree, id);
        return None;
    }
    activate_with(tree, id, |headless| headless.toggle())
}

/// Commits the live highlight into the selection and closes — the
/// Enter/Space-while-open entry point.
pub fn confirm(tree: &mut AppTree, id: NodeId) -> Option<ActionId> {
    if list_node(tree, id) {
        return list::confirm(tree, id);
    }
    activate_with(tree, id, |headless| headless.confirm())
}

/// Commits `index` directly — the click-an-option entry point, where
/// there is no separate highlight-then-confirm gesture to replay (works
/// whether the list is open or closed when the click lands).
pub fn select(tree: &mut AppTree, id: NodeId, index: usize) -> Option<ActionId> {
    if list_node(tree, id) {
        return list::select(tree, id, index);
    }
    activate_with(tree, id, |headless| headless.select(index))
}

/// Moves the highlight to the next option (opening a closed select
/// first, seeded at the current selection) — the `ArrowDown` entry
/// point.
pub fn highlight_next(tree: &mut AppTree, id: NodeId) -> Option<ActionId> {
    if list_node(tree, id) {
        return list::key(tree, id, "ArrowDown");
    }
    activate_with(tree, id, |headless| {
        if headless.is_open() {
            headless.highlight_next();
        } else {
            headless.open();
        }
    })
}

/// Moves the highlight to the previous option (opening a closed select
/// first) — the `ArrowUp` entry point (see [`highlight_next`]).
pub fn highlight_previous(tree: &mut AppTree, id: NodeId) -> Option<ActionId> {
    if list_node(tree, id) {
        return list::key(tree, id, "ArrowUp");
    }
    activate_with(tree, id, |headless| {
        if headless.is_open() {
            headless.highlight_previous();
        } else {
            headless.open();
        }
    })
}

/// Handle a trigger key through the same model on retained hosts.
pub fn key_down(tree: &mut AppTree, id: NodeId, key: &str) -> Option<ActionId> {
    use crate::headless::KeyboardInteractable;
    if list_node(tree, id) {
        return list::key(tree, id, key);
    }
    if key == "Escape" && is_stuck_open(tree, id) {
        return close(tree, id);
    }
    let native = supports_typeahead(tree, id);
    activate_with(tree, id, |select| {
        if native {
            select.native_key_down(key);
        } else {
            select.handle_key_down(key);
        }
    })
}

/// Console Left/Right cycling commits immediately, skipping disabled items.
fn cycle(tree: &mut AppTree, id: NodeId, forward: bool) -> Option<ActionId> {
    if list_node(tree, id) {
        return list::cycle(tree, id, forward);
    }
    activate_with(tree, id, |select| {
        select.close();
        select.open();
        if select.value().is_none() {
            if !forward {
                select.highlight_last();
            }
        } else if forward {
            select.highlight_next();
        } else {
            select.highlight_previous();
        }
        select.confirm();
    })
}

pub fn select_next(tree: &mut AppTree, id: NodeId) -> Option<ActionId> {
    cycle(tree, id, true)
}

pub fn select_previous(tree: &mut AppTree, id: NodeId) -> Option<ActionId> {
    cycle(tree, id, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Mikui;
    use std::cell::RefCell;

    fn props_of(tree: &AppTree, id: NodeId) -> serde_json::Value {
        let NodeKind::Custom { props, .. } = &tree.get(id).unwrap().kind else {
            panic!("expected a Custom node")
        };
        props.clone()
    }

    /// The trigger: a real Select lowers to a wrapper holding it and its list.
    fn first_select(tree: &AppTree) -> NodeId {
        tree.nodes()
            .find(|node| matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == "select"))
            .unwrap()
            .id
    }

    fn grouped() -> Select {
        Select::native("Language")
            .placeholder("Choose")
            .name("language")
            .required(true)
            .group(
                "Compiled",
                [
                    SelectOption::new("rs", "Rust"),
                    SelectOption::new("cpp", "C++").disabled(true),
                ],
            )
            .group("Other", [SelectOption::new("js", "JavaScript")])
            .item(SelectOption::new("other", "Other"))
    }

    #[test]
    fn native_select_typeahead_retains_prefix_and_defers_open_selection() {
        let mut app = Mikui::new()
            .child(
                Select::native("Status")
                    .item(SelectOption::new("", "Choose"))
                    .item(SelectOption::new("apple", "Apple"))
                    .item(SelectOption::new("blueberry", "Blueberry").disabled(true))
                    .item(SelectOption::new("banana", "Banana"))
                    .item(SelectOption::new("blackberry", "Blackberry"))
                    .on_change(|_| {}),
            )
            .child(
                Select::native("Calendar picker")
                    .legacy_geometry()
                    .option("May"),
            );
        let tree = app.tree_mut();
        let [id, compact] = tree.get(tree.root()).unwrap().children[..] else {
            panic!("expected two selects")
        };
        assert!(typeahead(tree, compact, 'm', 0.).is_none());
        assert!(typeahead(tree, id, 'B', 0.).unwrap().is_some());
        assert_eq!(selected_value(&props_of(tree, id)), Some("banana"));
        assert!(typeahead(tree, id, 'l', 40.).unwrap().is_some());
        assert_eq!(selected_value(&props_of(tree, id)), Some("blackberry"));
        assert!(key_down(tree, id, "Home").is_some());
        assert_eq!(selected_value(&props_of(tree, id)), Some(""));
        open(tree, id);
        assert_eq!(typeahead(tree, id, 'b', 60.), Some(None));
        assert_eq!(props_of(tree, id)["highlighted"], 3);
        assert_eq!(selected_value(&props_of(tree, id)), Some(""));
        assert_eq!(typeahead(tree, id, 'b', 90.), Some(None));
        assert_eq!(props_of(tree, id)["highlighted"], 4);
        assert!(confirm(tree, id).is_some());
        assert_eq!(selected_value(&props_of(tree, id)), Some("blackberry"));
        assert!(typeahead(tree, id, 'a', 120.).unwrap().is_some());
        assert_eq!(selected_value(&props_of(tree, id)), Some("apple"));
        open(tree, id);
        assert!(key_down(tree, id, "End").is_none());
        assert_eq!(props_of(tree, id)["highlighted"], 4);
        assert_eq!(selected_value(&props_of(tree, id)), Some("apple"));
        reset(tree, id);
        assert_eq!(selected_value(&props_of(tree, id)), Some(""));
        assert_eq!(props_of(tree, id)["open"], false);
    }

    #[test]
    fn the_alignment_of_a_mounted_select_changes_and_its_choice_stays() {
        let items = |select: Select| select.option("Apple").option("Banana").selected(1);
        let mut app = Mikui::new()
            .child(items(Select::new()))
            .child(items(Select::native("Fruit")));
        let tree = app.tree_mut();
        let id = first_select(tree);
        assert_eq!(props_of(tree, id)["align_item"], true);
        assert_eq!(set_align_item_with_trigger(tree, id, true), Some(false));
        assert_eq!(set_align_item_with_trigger(tree, id, false), Some(true));
        assert_eq!(props_of(tree, id)["align_item"], false);
        assert_eq!(selected_index(&props_of(tree, id)), Some(1));
        assert_eq!(set_align_item_with_trigger(tree, id, true), Some(true));
        assert_eq!(props_of(tree, id)["align_item"], true);

        let native = *tree.get(tree.root()).unwrap().children.last().unwrap();
        assert!(is_native(&props_of(tree, native)));
        let before = props_of(tree, native);
        assert_eq!(set_align_item_with_trigger(tree, native, false), None);
        assert_eq!(props_of(tree, native), before);
        assert_eq!(set_align_item_with_trigger(tree, tree.root(), false), None);
    }

    #[test]
    fn native_empty_value_and_disabled_group_preserve_option_indices() {
        let values = Rc::new(RefCell::new(Vec::new()));
        let changed = values.clone();
        let mut app = Mikui::new().child(
            Select::native("Department")
                .item(SelectOption::new("", "Select department"))
                .group("Team", [SelectOption::new("one", "First")])
                .disabled_group(
                    "Team",
                    [
                        SelectOption::new("two", "Second"),
                        SelectOption::new("three", "Third"),
                    ],
                )
                .group("Later", [SelectOption::new("four", "Fourth")])
                .on_value_change(move |value| changed.borrow_mut().push(value.to_owned())),
        );
        let tree = app.tree_mut();
        let id = tree.get(tree.root()).unwrap().children[0];
        assert_eq!(selected_value(&props_of(tree, id)), Some(""));
        assert!(!is_group_disabled(tree, id, 1));
        assert!(is_group_disabled(tree, id, 2));
        assert!(!is_group_disabled(tree, id, 4));
        assert!(select(tree, id, 2).is_none());
        assert!(select(tree, id, 3).is_none());
        assert_eq!(selected_value(&props_of(tree, id)), Some(""));
        for expected in [1, 4, 0] {
            let action = select_next(tree, id).unwrap();
            tree.actions().fire(action);
            assert_eq!(selected_index(&props_of(tree, id)), Some(expected));
        }
        assert_eq!(*values.borrow(), ["one", "four", ""]);
        assert_eq!(selected_value(&props_of(tree, id)), Some(""));
    }

    #[test]
    fn native_select_presents_intrinsic_size_validation_and_open_paint_order() {
        use mikui_style::element::ChoiceField;
        let mut app = Mikui::new()
            .child(
                Select::native("Department")
                    .invalid(true)
                    .placeholder("Select department")
                    .group("Engineering", [SelectOption::new("dev", "Developer")])
                    .small(true),
            )
            .child(
                Select::native("Calendar picker")
                    .small(true)
                    .legacy_geometry()
                    .option("May"),
            );
        let tree = app.tree_mut();
        let ids = tree.get(tree.root()).unwrap().children.clone();
        let [id, compact] = ids[..] else {
            panic!("expected both selects")
        };
        let recipe = *tree.presentation::<ChoiceField>(id).unwrap();
        assert_eq!(recipe.height, 28.);
        assert!(recipe.invalid_ring.is_some());
        assert!(is_invalid(tree, id));
        assert!(props_of(tree, id).get("invalid").is_none());
        let layout = tree.presentation::<LabelBox>(id).unwrap();
        assert_eq!(
            layout.labels,
            ["Developer", "Select department", "Engineering"]
        );
        assert_eq!(layout.inline_inset, 58.);
        assert_eq!(tree.presentation(id), Some(&Raised(false)));
        open(tree, id);
        assert_eq!(tree.presentation(id), Some(&Raised(true)));
        confirm(tree, id);
        assert_eq!(selected_value(&props_of(tree, id)), Some("dev"));
        assert_eq!(tree.presentation(id), Some(&Raised(false)));
        open(tree, id);
        close(tree, id);
        assert_eq!(tree.presentation(id), Some(&Raised(false)));
        open(tree, id);
        reset(tree, id);
        assert_eq!(trigger_label(&props_of(tree, id)), "Select department");
        assert_eq!(tree.presentation(id), Some(&Raised(false)));
        assert!(is_invalid(tree, id));
        assert!(tree.presentation::<ChoiceField>(compact).is_none());
        assert!(tree.presentation::<LabelBox>(compact).is_none());
        assert!(tree.presentation::<Raised>(compact).is_none());
        open(tree, compact);
        assert!(tree.presentation::<Raised>(compact).is_none());
    }

    #[test]
    fn removing_select_retires_only_its_original_option_actions() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let registry = LoweringRegistry::with_defaults();
        let external = tree.actions_mut().register_remote();
        let mut previous = Vec::new();
        for (mut control, enabled) in [
            (grouped().on_value_change(|_| {}), 3),
            (Select::new().option("A").option("B").on_change(|_| {}), 2),
        ] {
            let lowered = control.lower_to_tree(&mut tree, root, &registry).unwrap();
            let id = first_select(&tree);
            let mut props = props_of(&tree, id);
            let actions: Vec<Option<ActionId>> =
                serde_json::from_value(props["option_actions"].clone()).unwrap();
            let owned: Vec<_> = actions.into_iter().flatten().collect();
            assert_eq!(owned.len(), enabled);
            assert!(owned.iter().all(|&action| tree.actions().contains(action)));
            assert!(previous
                .iter()
                .all(|&action| !tree.actions().contains(action)));

            // A host can replace the props. Referencing an existing ID does
            // not transfer its ownership to the Select.
            props["option_actions"] = json!([external]);
            tree.set_custom_props(id, &props);
            tree.remove_node(lowered).unwrap();
            assert!(tree.actions().contains(external));
            assert!(owned.iter().all(|&action| !tree.actions().contains(action)));
            previous = owned;
        }
    }

    #[test]
    fn native_select_commits_original_index_and_value_once() {
        let indices = Rc::new(RefCell::new(Vec::new()));
        let values = Rc::new(RefCell::new(Vec::new()));
        let (i, v) = (indices.clone(), values.clone());
        let mut app = Mikui::new().child(
            grouped()
                .on_change(move |index| i.borrow_mut().push(index))
                .on_value_change(move |value| v.borrow_mut().push(value.to_owned())),
        );
        let tree = app.tree_mut();
        let id = tree.get(tree.root()).unwrap().children[0];
        let props = props_of(tree, id);
        assert!(props["selected"].is_null());
        assert_eq!(trigger_label(&props), "Choose");
        assert_eq!(rows(&props).count(), 6);
        assert!(props["option_actions"][1].is_null());

        open(tree, id);
        assert!(select(tree, id, 1).is_none());
        assert_eq!(props_of(tree, id)["open"], true);
        highlight_next(tree, id);
        assert_eq!(props_of(tree, id)["highlighted"], 2);
        key_down(tree, id, "Escape");
        assert_eq!(selected_value(&props_of(tree, id)), None);
        open(tree, id);
        assert_eq!(props_of(tree, id)["highlighted"], 0);
        highlight_next(tree, id);
        let action = confirm(tree, id).unwrap();
        assert!(values.borrow().is_empty());
        tree.fire_action(action);
        assert_eq!(selected_value(&props_of(tree, id)), Some("js"));
        assert_eq!(trigger_label(&props_of(tree, id)), "JavaScript");
        assert!(select(tree, id, 2).is_none());
        assert_eq!(*indices.borrow(), [2]);
        assert_eq!(*values.borrow(), ["js"]);
        reset(tree, id);
        assert_eq!(trigger_label(&props_of(tree, id)), "Choose");
        assert_eq!(values.borrow().len(), 1);
    }

    #[test]
    fn native_select_cycles_from_a_prompt_and_skips_disabled_items_both_ways() {
        let mut app = Mikui::new().child(grouped().selected(1));
        let tree = app.tree_mut();
        let id = tree.get(tree.root()).unwrap().children[0];
        assert_eq!(selected_value(&props_of(tree, id)), None);
        for (forward, expected) in [(true, "rs"), (true, "js"), (false, "rs"), (false, "other")] {
            if forward {
                select_next(tree, id);
            } else {
                select_previous(tree, id);
            }
            assert_eq!(selected_value(&props_of(tree, id)), Some(expected));
            assert_eq!(props_of(tree, id)["open"], false);
        }
    }

    #[test]
    fn native_select_disabled_defaults_never_commit() {
        let unavailable = || SelectOption::new("a", "A").disabled(true);
        let mut app = Mikui::new()
            .child(
                Select::native("One")
                    .item(unavailable())
                    .item(SelectOption::new("b", "B")),
            )
            .child(Select::native("None").item(unavailable()))
            .child(grouped().disabled(true));
        let tree = app.tree_mut();
        let ids = tree.get(tree.root()).unwrap().children.clone();
        assert_eq!(selected_value(&props_of(tree, ids[0])), Some("b"));
        for &id in &ids[1..] {
            let before = props_of(tree, id);
            open(tree, id);
            select(tree, id, 0);
            select_next(tree, id);
            assert_eq!(before, props_of(tree, id));
        }
    }

    #[test]
    fn select_lowers_to_a_custom_node_with_its_construction_time_state() {
        let app = Mikui::new().child(
            Select::new()
                .option("Light")
                .option("Dark")
                .option("System")
                .selected(1),
        );

        let id = first_select(app.tree());
        let props = props_of(app.tree(), id);
        assert_eq!(
            props["options"],
            serde_json::json!(["Light", "Dark", "System"])
        );
        assert_eq!(props["selected"], serde_json::json!(1));
        assert_eq!(props["highlighted"], serde_json::json!(1));
        assert_eq!(props["open"], serde_json::json!(false));
        assert_eq!(props["disabled"], serde_json::json!(false));
    }

    #[test]
    fn out_of_range_initial_selection_clamps_at_lowering_time() {
        let app = Mikui::new().child(Select::new().option("A").option("B").selected(99));
        let id = first_select(app.tree());
        assert_eq!(props_of(app.tree(), id)["selected"], serde_json::json!(1));
    }

    #[test]
    fn open_seeds_the_highlight_and_toggle_closes_again() {
        let mut app = Mikui::new().child(Select::new().option("A").option("B").selected(1));
        let id = first_select(app.tree());

        open(app.tree_mut(), id);
        let props = props_of(app.tree(), id);
        assert_eq!(props["open"], serde_json::json!(true));
        assert_eq!(props["highlighted"], serde_json::json!(1));

        toggle(app.tree_mut(), id);
        assert_eq!(props_of(app.tree(), id)["open"], serde_json::json!(false));
    }

    #[test]
    fn highlight_next_then_confirm_commits_and_fires_on_change_once() {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let seen_in = Rc::clone(&seen);
        let mut app = Mikui::new().child(
            Select::new()
                .option("A")
                .option("B")
                .option("C")
                .on_change(move |index| seen_in.borrow_mut().push(index)),
        );
        let id = first_select(app.tree());

        highlight_next(app.tree_mut(), id); // opens, seeded at 0
        highlight_next(app.tree_mut(), id); // 0 -> 1
        highlight_next(app.tree_mut(), id); // 1 -> 2
        let action = confirm(app.tree_mut(), id).expect("on_change registers an action");
        app.tree().actions().fire(action);

        let props = props_of(app.tree(), id);
        assert_eq!(props["selected"], serde_json::json!(2));
        assert_eq!(props["open"], serde_json::json!(false));
        assert_eq!(*seen.borrow(), vec![2]);
    }

    #[test]
    fn escape_equivalent_close_does_not_commit_the_highlight() {
        let mut app = Mikui::new().child(Select::new().option("A").option("B").selected(0));
        let id = first_select(app.tree());

        open(app.tree_mut(), id);
        highlight_next(app.tree_mut(), id);
        close(app.tree_mut(), id);

        let props = props_of(app.tree(), id);
        assert_eq!(props["open"], serde_json::json!(false));
        assert_eq!(
            props["selected"],
            serde_json::json!(0),
            "closing must not commit the highlight"
        );
    }

    #[test]
    fn select_an_index_directly_commits_it_in_one_step() {
        let mut app = Mikui::new().child(Select::new().option("A").option("B").option("C"));
        let id = first_select(app.tree());

        select(app.tree_mut(), id, 2);

        let props = props_of(app.tree(), id);
        assert_eq!(props["selected"], serde_json::json!(2));
        assert_eq!(props["open"], serde_json::json!(false));
    }

    #[test]
    fn select_next_and_previous_wrap_at_the_ends_without_ever_opening() {
        let mut app = Mikui::new().child(Select::new().option("A").option("B").option("C"));
        let id = first_select(app.tree());

        select_previous(app.tree_mut(), id); // wraps 0 -> 2
        assert_eq!(props_of(app.tree(), id)["selected"], serde_json::json!(2));
        assert_eq!(props_of(app.tree(), id)["open"], serde_json::json!(false));

        select_next(app.tree_mut(), id); // wraps 2 -> 0
        assert_eq!(props_of(app.tree(), id)["selected"], serde_json::json!(0));
        assert_eq!(props_of(app.tree(), id)["open"], serde_json::json!(false));
    }

    #[test]
    fn activate_on_a_disabled_select_is_a_no_op() {
        let mut app = Mikui::new().child(Select::new().option("A").option("B").disabled(true));
        let id = first_select(app.tree());
        assert!(open(app.tree_mut(), id).is_none());
        assert_eq!(props_of(app.tree(), id)["open"], serde_json::json!(false));
    }

    #[test]
    fn activate_on_a_non_select_node_is_a_no_op() {
        let mut app = Mikui::new().child(crate::components::View::new());
        let root = app.tree().get(app.tree().root()).unwrap();
        let id = root.children[0];
        assert!(open(app.tree_mut(), id).is_none());
    }

    #[test]
    fn activate_preserves_props_it_does_not_own() {
        let mut app = Mikui::new();
        let root = app.tree().root();
        let id = app
            .tree_mut()
            .push_custom(
                root,
                "select",
                json!({
                    "options": ["A", "B"], "selected": 0, "open": false,
                    "highlighted": 0, "x": 5.0,
                }),
                "",
            )
            .unwrap();

        open(app.tree_mut(), id);

        assert_eq!(
            props_of(app.tree(), id)["x"],
            serde_json::json!(5.0),
            "a prop this component doesn't own must survive a write-back"
        );
    }
}
