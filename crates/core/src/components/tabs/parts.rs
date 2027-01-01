//! The elements of `Tabs`, their state and their input.
//!
//! The wrapper keeps what the view gave ([`Config`]) and what a user did
//! ([`State`]). [`project`] writes the attributes from both.

use std::rc::Rc;

use mikui_runtime::{
    reconcile::{Facts, Ids, RemapIds},
    view_geometry::{
        ContentInsets, DisabledScope, ElementAttributes, FillFrom, InlinePadding, ViewGeometry,
    },
    ActionId, AppTree, ClassParseError, Direction, IconLabel, NodeId, RuntimeCtx, TextVariant,
};
use mikui_style::measured::shadcn_nova::{
    tabs as measured, tabs_icon, tabs_trigger as trigger_measured,
};

use super::{Orientation, TabItem, Variant};
use crate::components::{
    find_item,
    view_input::{RepeatPolicy, TabStopOnly, TabindexFocus, ViewEvent, ViewInput, ViewResponse},
    ButtonIconPosition, Icon, Identities, Identity, LoweringRegistry,
};
use crate::headless::{TabOutcome, TabSelection};

/// What the view gave.
#[derive(Clone, PartialEq)]
pub(super) struct Config {
    pub labels: Vec<String>,
    pub disabled_tabs: Vec<bool>,
    pub disabled: bool,
    pub value: Option<usize>,
    pub decided: bool,
    pub activate_on_focus: bool,
    pub variant: Variant,
    pub orientation: Orientation,
}

impl Config {
    /// The model with what a user left. It does not know of a disabled group,
    /// so that its tab stop stays for when the group is enabled again.
    fn model(&self, selected: Option<usize>, stop: Option<usize>) -> TabSelection {
        let mut model = TabSelection::new(&self.disabled_tabs, self.value, self.decided)
            .with_activate_on_focus(self.activate_on_focus);
        model.resume(selected, stop);
        model
    }
}

/// The selected tab and the tab stop, as places in the list that the
/// wrapper's [`Identities`] name.
#[derive(Clone, Copy, PartialEq)]
struct State {
    selected: Option<usize>,
    stop: Option<usize>,
}

impl From<&TabSelection> for State {
    fn from(model: &TabSelection) -> Self {
        Self {
            selected: model.selected(),
            stop: model.tab_stop(),
        }
    }
}

#[derive(Clone, PartialEq)]
struct Parts {
    list: NodeId,
    triggers: Vec<NodeId>,
    panels: Vec<Option<NodeId>>,
    /// The handler of each tab.
    actions: Vec<Option<ActionId>>,
}

impl RemapIds for Parts {
    fn remap_ids(&self, ids: &Ids) -> Self {
        Self {
            list: ids.node(self.list),
            triggers: self.triggers.iter().map(|&id| ids.node(id)).collect(),
            panels: self
                .panels
                .iter()
                .map(|panel| panel.map(|id| ids.node(id)))
                .collect(),
            actions: self
                .actions
                .iter()
                .map(|action| action.map(|id| ids.action(id)))
                .collect(),
        }
    }
}

const PANEL: Facts = Facts {
    own_classes: &["hidden"],
    ..Facts::NONE
};

fn panel_class(shown: bool) -> &'static str {
    // `text-sm` is the measured size and line of a panel.
    if shown {
        "text-sm"
    } else {
        "text-sm hidden"
    }
}

fn px(value: f32) -> u32 {
    value as u32
}

/// The root's gap is a class, so that a class of the caller can replace it.
fn wrapper_class(orientation: Orientation, class: &str) -> String {
    let direction = match orientation {
        Orientation::Horizontal => "flex flex-col",
        Orientation::Vertical => "flex",
    };
    // A spacing step of the class scale is 4px.
    format!("{direction} gap-{} {class}", measured::ROOT_GAP / 4.)
        .trim_end()
        .to_owned()
}

fn list_geometry(tree: &mut AppTree, list: NodeId, config: &Config) {
    let padding = measured::LIST_PADDING;
    tree.set_presentation(
        list,
        ViewGeometry {
            height: measured::list_height(config.orientation).map(px),
            gap: Some(px(measured::list_gap(config.variant))),
            padding: Some(px(padding.top)),
            padding_inline: Some(px(padding.left)),
            ..Default::default()
        },
    );
}

fn trigger_geometry(
    tree: &mut AppTree,
    trigger: NodeId,
    orientation: Orientation,
    icon: trigger_measured::Icon,
) {
    // The padding by logical side is the same in both directions.
    let padding = trigger_measured::root_padding(false, icon);
    let border = trigger_measured::ROOT_BORDER_WIDTH;
    // The reference's `calc(100% - 1px)` of the list's inner height. No
    // constant names that pixel; the border's width is as much.
    let height = measured::list_height(orientation).map(|list| {
        let inner = list - measured::LIST_PADDING.top - measured::LIST_PADDING.bottom;
        px(inner - trigger_measured::ROOT_BORDER_WIDTH)
    });
    tree.set_presentation(
        trigger,
        ViewGeometry {
            height,
            gap: Some(px(trigger_measured::ROOT_GAP)),
            padding: Some(px(padding.top)),
            ..Default::default()
        },
    );
    tree.set_presentation(
        trigger,
        InlinePadding {
            start: px(padding.left),
            end: px(padding.right),
        },
    );
    // The layout knows no border; a DOM element gets its own from its paint.
    tree.set_presentation(
        trigger,
        ContentInsets {
            inline: border,
            top: border,
            bottom: border,
        },
    );
}

pub(super) fn mount(
    tree: &mut AppTree,
    parent: NodeId,
    registry: &LoweringRegistry,
    config: Config,
    class: &str,
    tabs: &mut Vec<TabItem>,
    on_change: Option<Rc<dyn Fn(usize)>>,
) -> Result<NodeId, ClassParseError> {
    let orientation = config.orientation;
    let horizontal = orientation == Orientation::Horizontal;
    let class = wrapper_class(orientation, class);
    let wrapper = tree.push_view(parent, class)?;
    let list = tree.push_view(
        wrapper,
        if horizontal {
            // `w-max`: a narrow window does not shrink it.
            "flex items-center shrink-0 w-max"
        } else {
            "flex flex-col shrink-0 h-auto"
        },
    )?;
    list_geometry(tree, list, &config);
    if config.disabled {
        tree.set_presentation(list, DisabledScope);
    }

    let mut triggers = Vec::with_capacity(tabs.len());
    let mut actions = Vec::with_capacity(tabs.len());
    let mut identities = Vec::with_capacity(tabs.len());
    let mut keys = Vec::with_capacity(tabs.len());
    for (index, tab) in tabs.iter_mut().enumerate() {
        let trigger = tree.push_view(
            list,
            if horizontal {
                "flex items-center justify-center shrink-0"
            } else {
                "flex items-center shrink-0"
            },
        )?;
        let key = tab.content.as_deref().and_then(crate::views::place_key);
        identities.push(match &key {
            Some(key) => Identity::Key(key.clone()),
            None => Identity::Label(tab.label.clone()),
        });
        if let Some(key) = &key {
            tree.set_key(trigger, key.clone());
        }
        keys.push(key);

        let icon = tab.icon.take();
        let kind = match &icon {
            None => trigger_measured::Icon::None,
            Some((None, _)) => trigger_measured::Icon::Plain,
            Some((Some(ButtonIconPosition::Start), _)) => trigger_measured::Icon::InlineStart,
            Some((Some(ButtonIconPosition::End), _)) => trigger_measured::Icon::InlineEnd,
        };
        trigger_geometry(tree, trigger, orientation, kind);
        let mut icon = icon.map(|(position, document)| {
            let icon = Icon::from_document(document, IconLabel::Decorative)
                .size(px(tabs_icon::ROOT_WIDTH));
            (position, icon)
        });
        let mut push_icon = |tree: &mut AppTree, at_end: bool| {
            let Some((position, icon)) = &mut icon else {
                return Ok(());
            };
            if (*position == Some(ButtonIconPosition::End)) != at_end {
                return Ok(());
            }
            let node = registry.lower(icon, tree, trigger)?;
            if let Some(position) = position {
                let side = match position {
                    ButtonIconPosition::Start => "inline-start",
                    ButtonIconPosition::End => "inline-end",
                };
                tree.set_presentation(node, ElementAttributes(vec![("data-icon", side.into())]));
            }
            Ok::<_, ClassParseError>(())
        };
        push_icon(tree, false)?;
        // The measured size, line and weight of a trigger.
        tree.push_text(
            trigger,
            &tab.label,
            TextVariant::Body,
            "text-sm font-medium",
        )?;
        push_icon(tree, true)?;

        let action = on_change.as_ref().map(|handler| {
            let handler = Rc::clone(handler);
            let action = tree.actions_mut().register_local(move |ctx| {
                handler(index);
                ctx.mark_dirty();
            });
            tree.own_actions(trigger, [action]);
            tree.set_action_purpose(action, "tabs-select");
            action
        });
        actions.push(action);
        triggers.push(trigger);
    }

    let model = TabSelection::new(&config.disabled_tabs, config.value, config.decided);
    let mut panels = Vec::with_capacity(tabs.len());
    for (index, (tab, key)) in tabs.iter_mut().zip(keys).enumerate() {
        let Some(content) = &mut tab.content else {
            panels.push(None);
            continue;
        };
        let panel = tree.push_view(wrapper, panel_class(model.selected() == Some(index)))?;
        tree.set_facts(panel, &PANEL);
        // Takes the rest. The DOM has no part in this.
        tree.set_presentation(panel, FillFrom(0.));
        tree.set_presentation(panel, TabStopOnly);
        // Before the content, whose states are found by the path to it.
        if let Some(key) = key {
            tree.set_key(panel, key);
        }
        registry.lower(content.as_mut(), tree, panel)?;
        panels.push(Some(panel));
    }
    tree.retire(std::mem::take(tabs));

    let identities = Identities(identities);
    let parts = Parts {
        list,
        triggers,
        panels,
        actions,
    };
    tree.set_binding(wrapper, State::from(&model));
    tree.declare_own::<State>(wrapper);
    tree.set_binding(wrapper, identities.clone());
    tree.declare_own::<Identities>(wrapper);
    tree.set_binding(wrapper, config);
    tree.set_binding(wrapper, parts.clone());
    tree.declare_ids::<Parts>(wrapper);
    tree.set_binding(wrapper, ViewResponse::default());
    tree.declare_own::<ViewResponse>(wrapper);
    tree.set_binding(wrapper, RepeatPolicy(consumes_repeat));
    tree.set_presentation(wrapper, TabindexFocus);
    let mut input = ViewInput::group(wrapper, parts.triggers.clone(), handle);
    input.outputs = outputs(&parts);
    tree.set_binding(wrapper, input);
    tree.declare_ids::<ViewInput>(wrapper);
    tree.declare_own::<ViewInput>(wrapper);

    project(tree, wrapper);
    focus_stop(tree, wrapper);
    for id in std::iter::once(wrapper)
        .chain([list])
        .chain(parts.triggers.iter().copied())
        .chain(parts.panels.iter().flatten().copied())
    {
        tree.declare_own::<ElementAttributes>(id);
    }
    for id in std::iter::once(list).chain(parts.triggers.iter().copied()) {
        tree.declare_own::<TabsElement>(id);
    }
    tree.set_after_run(wrapper, move |tree, wrapper, _| {
        keep_across_runs(tree, wrapper, &identities);
    });
    Ok(wrapper)
}

fn outputs(parts: &Parts) -> Vec<NodeId> {
    std::iter::once(parts.list)
        .chain(parts.triggers.iter().copied())
        .chain(parts.panels.iter().flatten().copied())
        .collect()
}

/// The view ran again, and `identities` are the tabs it gave. Take what the
/// user left to where those tabs are now.
fn keep_across_runs(tree: &mut AppTree, wrapper: NodeId, identities: &Identities) {
    let (Some(config), Some(&state), Some(held), Some(parts)) = (
        tree.binding::<Config>(wrapper),
        tree.binding::<State>(wrapper),
        tree.binding::<Identities>(wrapper),
        tree.binding::<Parts>(wrapper),
    ) else {
        return;
    };
    // A tab that is gone leaves its place, at most the last one.
    let follow = |at: usize| {
        find_item(held, at, identities).or_else(|| {
            let count = config.disabled_tabs.len();
            if at < count {
                Some(at)
            } else {
                let last = count.checked_sub(1)?;
                (!config.disabled_tabs[last]).then_some(last)
            }
        })
    };
    let before = state.selected.and_then(follow);
    let mut stop = state.stop.and_then(follow);
    let given = config.model(before, stop).selected();
    // A selection that the application changed takes the tab stop with it.
    if config.decided && given != before {
        stop = given.filter(|&at| !config.disabled_tabs[at]).or(stop);
    }
    let state = State::from(&config.model(before, stop));
    let parts = parts.clone();
    tree.set_binding(wrapper, state);
    tree.set_binding(wrapper, identities.clone());
    if let Some(mut input) = tree.binding::<ViewInput>(wrapper).cloned() {
        input.controls = parts.triggers.clone();
        input.interactive = parts.triggers.clone();
        input.outputs = outputs(&parts);
        tree.set_binding(wrapper, input);
    }
    project(tree, wrapper);
    focus_stop(tree, wrapper);
}

fn disabled(tree: &AppTree, wrapper: NodeId, config: &Config) -> bool {
    config.disabled || tree.inherits_disabled(wrapper)
}

/// Make the tab stop the group's focus, so that a move that the model asked for
/// does not come back as a [`ViewEvent::Focus`].
fn focus_stop(tree: &mut AppTree, wrapper: NodeId) {
    let (Some(state), Some(parts), Some(mut input)) = (
        tree.binding::<State>(wrapper),
        tree.binding::<Parts>(wrapper),
        tree.binding::<ViewInput>(wrapper).cloned(),
    ) else {
        return;
    };
    input.focus = state.stop.and_then(|at| parts.triggers.get(at).copied());
    tree.set_binding(wrapper, input);
}

fn element_id(part: &str, node: NodeId) -> String {
    format!("mikui-tabs-{part}-{}-{}", node.index(), node.generation())
}

/// Write the attributes and the shown panel from the config and the state.
/// The [`TabsElement`]s revise the list and triggers, which a host may keep.
fn project(tree: &mut AppTree, wrapper: NodeId) {
    let (Some(config), Some(&state), Some(parts)) = (
        tree.binding::<Config>(wrapper).cloned(),
        tree.binding::<State>(wrapper),
        tree.binding::<Parts>(wrapper).cloned(),
    ) else {
        return;
    };
    let group_disabled = disabled(tree, wrapper, &config);
    let orientation = match config.orientation {
        Orientation::Horizontal => "horizontal",
        Orientation::Vertical => "vertical",
    };
    let variant = match config.variant {
        Variant::Default => "default",
        Variant::Line => "line",
    };
    tree.set_presentation(
        wrapper,
        ElementAttributes(vec![
            ("data-slot", "tabs".into()),
            ("data-orientation", orientation.into()),
        ]),
    );
    tree.set_presentation(
        parts.list,
        ElementAttributes(vec![
            ("role", "tablist".into()),
            ("data-slot", "tabs-list".into()),
            ("data-variant", variant.into()),
            ("data-orientation", orientation.into()),
        ]),
    );
    let element = |part, selected, disabled| TabsElement {
        part,
        variant: config.variant,
        orientation: config.orientation,
        selected,
        disabled,
    };
    tree.set_presentation(parts.list, element(TabsPart::List, false, group_disabled));
    let stop = state.stop.filter(|_| !group_disabled);
    for (index, (&trigger, &panel)) in parts.triggers.iter().zip(&parts.panels).enumerate() {
        let selected = state.selected == Some(index);
        let mut list = vec![
            ("role", "tab".into()),
            ("data-slot", "tabs-trigger".into()),
            ("data-orientation", orientation.into()),
            ("aria-selected", selected.to_string()),
            (
                "tabindex",
                if stop == Some(index) { "0" } else { "-1" }.into(),
            ),
            ("id", element_id("trigger", trigger)),
        ];
        if selected {
            list.push(("data-active", String::new()));
            if let Some(panel) = panel {
                list.push(("aria-controls", element_id("panel", panel)));
            }
        }
        let disabled = group_disabled || config.disabled_tabs[index];
        list.push(("aria-disabled", disabled.to_string()));
        if disabled {
            list.push(("data-disabled", String::new()));
        }
        tree.set_presentation(trigger, ElementAttributes(list));
        tree.set_presentation(trigger, element(TabsPart::Trigger, selected, disabled));
        let Some(panel) = panel else { continue };
        tree.set_presentation(
            panel,
            ElementAttributes(vec![
                ("role", "tabpanel".into()),
                ("data-slot", "tabs-content".into()),
                ("tabindex", "0".into()),
                ("id", element_id("panel", panel)),
                ("aria-labelledby", element_id("trigger", trigger)),
            ]),
        );
        // The class is valid, so this cannot fail.
        let _ = tree.set_class(panel, panel_class(selected));
    }
}

/// Which element of a `Tabs` a node is, for a host that draws them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabsPart {
    Root,
    List,
    Trigger,
    Panel,
}

pub fn part(tree: &AppTree, id: NodeId) -> Option<TabsPart> {
    if tree.binding::<Parts>(id).is_some() {
        return Some(TabsPart::Root);
    }
    let parent = tree.get(id)?.parent?;
    if let Some(parts) = tree.binding::<Parts>(parent) {
        if parts.list == id {
            return Some(TabsPart::List);
        }
        return parts.panels.contains(&Some(id)).then_some(TabsPart::Panel);
    }
    let parts = tree.binding::<Parts>(tree.get(parent)?.parent?)?;
    parts.triggers.contains(&id).then_some(TabsPart::Trigger)
}

/// The wrapper of the `Tabs` that `id` is, or whose list or trigger it is.
pub fn root_of(tree: &AppTree, id: NodeId) -> Option<NodeId> {
    match part(tree, id)? {
        TabsPart::Root => Some(id),
        TabsPart::List => tree.get(id)?.parent,
        TabsPart::Trigger => tree.get(tree.get(id)?.parent?)?.parent,
        TabsPart::Panel => None,
    }
}

/// What a host needs to draw a list or a trigger.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TabsElement {
    pub part: TabsPart,
    pub variant: Variant,
    pub orientation: Orientation,
    /// Of a trigger.
    pub selected: bool,
    /// By itself or with its group.
    pub disabled: bool,
}

/// The [`TabsElement`] of a list or trigger.
pub fn element(tree: &AppTree, id: NodeId) -> Option<TabsElement> {
    tree.presentation::<TabsElement>(id).copied()
}

/// What a `Tabs` in a tree holds now.
#[derive(Clone, Debug, PartialEq)]
pub struct TabsReading {
    pub labels: Vec<String>,
    /// Which tabs are disabled by themselves.
    pub disabled_tabs: Vec<bool>,
    /// Whether the whole group is.
    pub disabled: bool,
    pub selected: Option<usize>,
    /// The one tab that Tab reaches; none in a disabled group.
    pub tab_stop: Option<usize>,
    pub variant: Variant,
    pub orientation: Orientation,
    pub list: NodeId,
    pub triggers: Vec<NodeId>,
    /// One for each tab; none for a tab without content.
    pub panels: Vec<Option<NodeId>>,
}

/// Read a `Tabs` by its wrapper, its list or one of its triggers.
pub fn read(tree: &AppTree, id: NodeId) -> Option<TabsReading> {
    let wrapper = root_of(tree, id)?;
    let config = tree.binding::<Config>(wrapper)?;
    let state = tree.binding::<State>(wrapper)?;
    let parts = tree.binding::<Parts>(wrapper)?;
    let disabled = disabled(tree, wrapper, config);
    Some(TabsReading {
        labels: config.labels.clone(),
        disabled_tabs: config.disabled_tabs.clone(),
        disabled,
        selected: state.selected,
        tab_stop: state.stop.filter(|_| !disabled),
        variant: config.variant,
        orientation: config.orientation,
        list: parts.list,
        triggers: parts.triggers.clone(),
        panels: parts.panels.clone(),
    })
}

/// Keep what the model did and write the elements.
fn commit(tree: &mut AppTree, wrapper: NodeId, model: &TabSelection) {
    tree.set_binding(wrapper, State::from(model));
    project(tree, wrapper);
    focus_stop(tree, wrapper);
}

/// A direct choice, with no focus apart from the selection. A disabled group is
/// left as it is, and so is everything when the application decides.
fn choose(
    tree: &mut AppTree,
    id: NodeId,
    choice: impl FnOnce(&mut TabSelection) -> TabOutcome,
) -> Option<ActionId> {
    let wrapper = root_of(tree, id)?;
    let config = tree.binding::<Config>(wrapper)?;
    if disabled(tree, wrapper, config) {
        return None;
    }
    let state = tree.binding::<State>(wrapper)?;
    let mut model = config.model(state.selected, state.stop);
    let decided = config.decided;
    let outcome = choice(&mut model);
    let action = outcome
        .select
        .and_then(|at| tree.binding::<Parts>(wrapper)?.actions.get(at).copied()?);
    if outcome.taken && !decided {
        commit(tree, wrapper, &model);
    }
    action
}

/// Select the tab `index`, as a click does. Returns the action to fire when the
/// selection changed, or is wanted in a decided one. A disabled tab, and one
/// that there is not, are left alone.
pub fn select(tree: &mut AppTree, id: NodeId, index: usize) -> Option<ActionId> {
    choose(tree, id, |model| model.activate(index))
}

/// Select the next enabled tab, **wrapping** past the last to the first.
pub fn select_next(tree: &mut AppTree, id: NodeId) -> Option<ActionId> {
    choose(tree, id, TabSelection::select_next)
}

/// Select the previous enabled tab, wrapping past the first to the last.
pub fn select_previous(tree: &mut AppTree, id: NodeId) -> Option<ActionId> {
    choose(tree, id, TabSelection::select_previous)
}

/// Select the first enabled tab.
pub fn select_first(tree: &mut AppTree, id: NodeId) -> Option<ActionId> {
    choose(tree, id, TabSelection::select_first)
}

/// Select the last enabled tab.
pub fn select_last(tree: &mut AppTree, id: NodeId) -> Option<ActionId> {
    choose(tree, id, TabSelection::select_last)
}

/// A held Enter or Space does nothing more; held arrows go on.
fn consumes_repeat(tree: &AppTree, wrapper: NodeId, target: NodeId, key: &str) -> bool {
    matches!(key, "Enter" | " ")
        && tree
            .binding::<Parts>(wrapper)
            .is_some_and(|parts| parts.triggers.contains(&target))
}

fn handle(tree: &mut AppTree, wrapper: NodeId, event: ViewEvent<'_>, _: f32) -> bool {
    let (Some(config), Some(&state), Some(parts)) = (
        tree.binding::<Config>(wrapper),
        tree.binding::<State>(wrapper),
        tree.binding::<Parts>(wrapper),
    ) else {
        return false;
    };
    if disabled(tree, wrapper, config) {
        return false;
    }
    let at = |id| parts.triggers.iter().position(|&trigger| trigger == id);
    let (outcome, model) = match event {
        ViewEvent::Activate(id) | ViewEvent::Focus(id) => {
            let Some(index) = at(id) else { return false };
            let mut model = config.model(state.selected, state.stop);
            let outcome = if matches!(event, ViewEvent::Focus(_)) {
                model.focus(index)
            } else {
                model.activate(index)
            };
            (outcome, model)
        }
        ViewEvent::Key(id, key) => {
            let Some(index) = at(id) else { return false };
            // Taken, or the host would offer the plain name next.
            if matches!(
                key,
                "Shift+ArrowLeft"
                    | "Shift+ArrowRight"
                    | "Shift+ArrowUp"
                    | "Shift+ArrowDown"
                    | "Shift+Home"
                    | "Shift+End"
            ) {
                return true;
            }
            // Counted from the trigger that received it.
            let mut model = config.model(state.selected, Some(index));
            let rtl = tree.direction(parts.list) == Direction::Rtl;
            (model.key(key, rtl), model)
        }
        ViewEvent::SecondaryPress(id) => {
            let Some(index) = at(id) else { return false };
            let model = config.model(state.selected, Some(index));
            commit(tree, wrapper, &model);
            return true;
        }
        _ => return false,
    };
    if !outcome.taken {
        return false;
    }
    let action = outcome
        .select
        .and_then(|at| parts.actions.get(at).copied()?)
        .and_then(|action| tree.actions().get(action).cloned());
    commit(tree, wrapper, &model);
    if let (Some(action), Some(response)) = (action, tree.binding::<ViewResponse>(wrapper)) {
        response.notify(move || (action.borrow_mut())(&mut RuntimeCtx::default()));
    }
    true
}
