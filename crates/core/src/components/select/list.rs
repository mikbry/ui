//! The real Select: a list of tree nodes in an anchored panel, projected from
//! the trigger's props, and the reference's rules for its keys and pointer.

use mikui_runtime::reconcile::{Facts, Ids, RemapIds};
use mikui_runtime::view_geometry::{ElementAttributes, Frameless, InlinePadding, ViewGeometry};
use mikui_runtime::FieldSlot;
use mikui_runtime::{ActionId, AppTree, ClassParseError, Direction, NodeId, NodeKind, TextVariant};
use mikui_style::element::LabelBox;
use mikui_style::measured::shadcn_nova::{select_list, select_trigger};
use serde_json::{json, Value};

use super::position::{place_list, ListInput, ListPlacement};
use super::{is_list, rows, selected_index, trigger_label, Row};
use crate::components::overlay::{self, AnchorSpec, Bounds, CloseOnFocusExit, Input};
use crate::components::{Icon, IconLabel, LowerToTree, LoweringRegistry};

/// How long after the last character a search starts over.
const SEARCH_RESET_MS: f64 = 750.;
/// A release over an item chooses it this long after the list opened.
const RELEASE_DELAY_MS: f64 = 400.;
/// A release over an item that is not chosen also does after this much travel.
const DRAG_DISTANCE: f32 = 8.;
/// A release this close to the trigger is still on it.
const RELEASE_MARGIN: f32 = 2.;

/// The nodes of an open list, kept on the trigger.
#[derive(Clone, PartialEq)]
pub(super) struct ListParts {
    panel: NodeId,
    /// One control and check mark for each option.
    rows: Vec<(NodeId, NodeId)>,
}

impl RemapIds for ListParts {
    fn remap_ids(&self, ids: &Ids) -> Self {
        Self {
            panel: ids.node(self.panel),
            rows: self
                .rows
                .iter()
                .map(|&(control, mark)| (ids.node(control), ids.node(mark)))
                .collect(),
        }
    }
}

/// Marks a panel as the list of the Select `trigger`.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct ListPanel(pub NodeId);

impl RemapIds for ListPanel {
    fn remap_ids(&self, ids: &Ids) -> Self {
        Self(ids.node(self.0))
    }
}

/// What a renderer measured of an open list, for [`list_placement`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ListMetrics {
    /// The value shown in the trigger.
    pub value: Option<Bounds>,
    /// The text of [`anchor_option`], relative to the start of the content.
    pub text: Option<Bounds>,
    pub content_height: f32,
    /// A list opened by touch is not aligned with its item.
    pub touch: bool,
}

/// The typed text of a running search.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Search {
    typed: String,
    /// The option the search started from, then the last one found.
    from: Option<usize>,
    found: Option<usize>,
    last_ms: f64,
}

/// Whether the panel or a check mark shows is the list's own state.
const SHOWN: Facts = Facts {
    own_classes: &["hidden"],
    ..Facts::NONE
};

fn props(tree: &AppTree, id: NodeId) -> Option<&Value> {
    match &tree.get(id)?.kind {
        NodeKind::Custom { type_name, props } if type_name == "select" => Some(props),
        _ => None,
    }
}

fn index_of(value: &Value) -> Option<usize> {
    value.as_u64().map(|at| at as usize)
}

fn count(props: &Value) -> usize {
    props["options"].as_array().map_or(0, Vec::len)
}

fn enabled(props: &Value, index: usize) -> bool {
    index < count(props) && props["option_meta"][index]["disabled"] != true
}

fn first_enabled(props: &Value) -> Option<usize> {
    (0..count(props)).find(|&at| enabled(props, at))
}

fn last_enabled(props: &Value) -> Option<usize> {
    (0..count(props)).rfind(|&at| enabled(props, at))
}

/// Whether the trigger shows the prompt or a listed item without a value.
pub fn is_placeholder(props: &Value) -> bool {
    selected_index(props).is_none_or(|at| props["option_meta"][at]["unselected"] == true)
}

/// The option whose text an open list lays over the trigger's value.
pub fn anchor_option(props: &Value) -> Option<usize> {
    selected_index(props).or((count(props) > 0).then_some(0))
}

fn flag(tree: &AppTree, id: NodeId, name: &str) -> bool {
    props(tree, id).is_some_and(|props| props[name] == true)
}

fn usable(tree: &AppTree, id: NodeId) -> bool {
    props(tree, id).is_some_and(super::can_choose) && !tree.inherits_disabled(id)
}

/// The wrapper of the trigger and its list, unless the renderer draws the
/// options itself.
fn root_of(tree: &AppTree, id: NodeId) -> Option<NodeId> {
    let root = tree.get(id)?.parent?;
    overlay::parts(tree, root)
        .is_some_and(|(trigger, _)| trigger == id)
        .then_some(root)
}

/// Make the overlay stack agree with the `open` prop.
pub(super) fn sync(tree: &mut AppTree, id: NodeId) {
    let Some(root) = root_of(tree, id) else {
        return;
    };
    let open = flag(tree, id, "open") && !tree.inherits_disabled(id);
    if open {
        if !overlay::show_anchor(tree, root) {
            write(tree, id, &[("open", json!(false))]);
        }
    } else {
        overlay::close_anchor(tree, root);
        if flag(tree, id, "open") {
            write(tree, id, &[("open", json!(false))]);
        }
    }
}

/// The overlay stack showed or hid the list.
pub(crate) fn shown(tree: &mut AppTree, id: NodeId, visible: bool) {
    let Some(props) = props(tree, id) else { return };
    if (props["open"] == true) == visible {
        return;
    }
    let highlighted = if visible {
        index_of(&props["selected"]).or_else(|| first_enabled(props))
    } else {
        index_of(&props["selected"])
    };
    tree.set_binding(id, Search::default());
    write(
        tree,
        id,
        &[
            ("open", json!(visible)),
            ("highlighted", json!(highlighted)),
        ],
    );
}

/// Change props and bring the nodes up to date.
fn write(tree: &mut AppTree, id: NodeId, changes: &[(&str, Value)]) {
    let Some(mut next) = props(tree, id).cloned() else {
        return;
    };
    for (name, value) in changes {
        next[*name] = value.clone();
    }
    tree.set_custom_props(id, &next);
    project(tree, id);
}

/// Write the choice, the disclosure and the highlight, show or hide the list,
/// and return the action of a choice that changed.
fn commit(
    tree: &mut AppTree,
    id: NodeId,
    selected: Option<usize>,
    open: bool,
    highlighted: Option<usize>,
) -> Option<ActionId> {
    let props = props(tree, id)?;
    let changed = selected.filter(|_| selected != index_of(&props["selected"]));
    let action = changed.and_then(|at| {
        serde_json::from_value::<ActionId>(props["option_actions"][at].clone()).ok()
    });
    if (props["open"] == true) != open {
        tree.set_binding(id, Search::default());
    }
    write(
        tree,
        id,
        &[
            ("selected", json!(selected)),
            ("open", json!(open)),
            ("highlighted", json!(highlighted)),
        ],
    );
    sync(tree, id);
    action
}

fn choice(tree: &AppTree, id: NodeId) -> (Option<usize>, bool, Option<usize>) {
    props(tree, id).map_or((None, false, None), |props| {
        (
            index_of(&props["selected"]),
            props["open"] == true,
            index_of(&props["highlighted"]),
        )
    })
}

/// Open with the chosen item highlighted, else the one `fallback` names.
fn open_at(tree: &mut AppTree, id: NodeId, fallback: fn(&Value) -> Option<usize>) {
    let (selected, open, _) = choice(tree, id);
    if open || !usable(tree, id) {
        return;
    }
    let highlighted = selected.or_else(|| props(tree, id).and_then(fallback));
    commit(tree, id, selected, true, highlighted);
}

pub(super) fn open(tree: &mut AppTree, id: NodeId) {
    open_at(tree, id, first_enabled);
}

pub(super) fn close(tree: &mut AppTree, id: NodeId) {
    let (selected, open, _) = choice(tree, id);
    if open {
        commit(tree, id, selected, false, selected);
    }
}

/// A press on the trigger. A list aligned with its item highlights the first
/// one while there is no choice.
pub(super) fn toggle(tree: &mut AppTree, id: NodeId) {
    if flag(tree, id, "open") {
        // A list that cannot be used accepts `close` alone.
        if usable(tree, id) {
            close(tree, id);
        }
    } else {
        open_at(tree, id, |props| {
            (props["align_item"] == true && count(props) > 0).then_some(0)
        });
    }
}

/// Choose an item and close, from the list or from code.
pub(super) fn select(tree: &mut AppTree, id: NodeId, index: usize) -> Option<ActionId> {
    let props = props(tree, id)?;
    let index = index.min(count(props).saturating_sub(1));
    if !usable(tree, id) || !enabled(props, index) {
        return None;
    }
    tree.set_binding(id, Search::default());
    commit(tree, id, Some(index), false, Some(index))
}

pub(super) fn confirm(tree: &mut AppTree, id: NodeId) -> Option<ActionId> {
    let (_, open, highlighted) = choice(tree, id);
    select(tree, id, highlighted.filter(|_| open)?)
}

/// Choose the next enabled item from a closed or open list, around the ends.
pub(super) fn cycle(tree: &mut AppTree, id: NodeId, forward: bool) -> Option<ActionId> {
    let props = props(tree, id)?;
    let total = count(props);
    let next = match index_of(&props["selected"]) {
        None if forward => first_enabled(props),
        None => last_enabled(props),
        Some(at) => (1..=total)
            .map(|step| (at + if forward { step } else { total - step }) % total)
            .find(|&next| enabled(props, next)),
    };
    select(tree, id, next?)
}

pub(super) fn key(tree: &mut AppTree, id: NodeId, key: &str) -> Option<ActionId> {
    let (selected, open, highlighted) = choice(tree, id);
    if !open {
        match key {
            "Enter" | " " | "ArrowDown" => open_at(tree, id, first_enabled),
            "ArrowUp" => open_at(tree, id, last_enabled),
            _ => {}
        }
        return None;
    }
    if matches!(key, "Escape" | "Tab") {
        close(tree, id);
        return None;
    }
    let last = count(props(tree, id)?).checked_sub(1)?;
    // Arrows stop on disabled items too, and do not go around the ends.
    let next = match key {
        "Enter" | " " => return confirm(tree, id),
        "ArrowDown" => highlighted.map_or(0, |at| (at + 1).min(last)),
        "ArrowUp" => highlighted.map_or(last, |at| at.saturating_sub(1)),
        "Home" => 0,
        "End" => last,
        _ => return None,
    };
    commit(tree, id, selected, true, Some(next))
}

/// Search the labels. A closed list chooses what it finds, an open one
/// highlights it. `None` leaves the key to the caller.
pub(super) fn typeahead(
    tree: &mut AppTree,
    id: NodeId,
    character: char,
    now_ms: f64,
) -> Option<Option<ActionId>> {
    if character.is_control() || !now_ms.is_finite() || !usable(tree, id) {
        return None;
    }
    let mut search = tree.binding::<Search>(id)?.clone();
    if !search.typed.is_empty() && !(0. ..SEARCH_RESET_MS).contains(&(now_ms - search.last_ms)) {
        search.typed.clear();
        search.from = search.found;
    }
    if search.typed.is_empty() && character.is_whitespace() {
        return None;
    }
    let (selected, open, highlighted) = choice(tree, id);
    let props = props(tree, id)?;
    let labels: Vec<String> = rows(props)
        .filter_map(|row| match row {
            Row::Option { label, .. } => Some(label.to_lowercase()),
            Row::Group(_) => None,
        })
        .collect();
    if search.typed.is_empty() {
        search.from = selected.or(highlighted.filter(|_| open));
    }
    let character: String = character.to_lowercase().collect();
    // One key again and again cycles, unless a label starts with a double.
    let cycles = labels.iter().enumerate().all(|(at, label)| {
        let mut letters = label.chars();
        !enabled(props, at) || letters.next() != letters.next() || label.is_empty()
    });
    if cycles && search.typed == character {
        search.typed.clear();
        search.from = search.found;
    }
    search.typed.push_str(&character);
    search.last_ms = now_ms;
    let start = search.from.map_or(0, |at| at + 1);
    let found = (0..labels.len())
        .map(|offset| (start + offset) % labels.len())
        .find(|&at| enabled(props, at) && labels[at].starts_with(&search.typed));
    match found {
        Some(at) => search.found = Some(at),
        None if character != " " => search.typed.clear(),
        None => {}
    }
    let mut action = None;
    if let Some(at) = found {
        if open {
            commit(tree, id, selected, true, Some(at));
        } else {
            action = commit(tree, id, Some(at), false, Some(at));
        }
    }
    tree.set_binding(id, search);
    Some(action)
}

/// Highlight the item under the pointer. `None`, or a disabled item, which the
/// pointer does not reach, clears the highlight.
pub fn hover(tree: &mut AppTree, id: NodeId, index: Option<usize>) {
    let (selected, open, _) = choice(tree, id);
    if !open || !is_list_node(tree, id) {
        return;
    }
    let index = index.filter(|&at| props(tree, id).is_some_and(|props| enabled(props, at)));
    commit(tree, id, selected, true, index);
}

/// The button was released over an item without having been pressed on it:
/// the press on the trigger was dragged here. `held_ms` is the time since the
/// list opened and `travel` the vertical movement over this item.
pub fn release_on_item(
    tree: &mut AppTree,
    id: NodeId,
    index: usize,
    held_ms: f64,
    travel: f32,
) -> Option<ActionId> {
    let (selected, open, _) = choice(tree, id);
    let patient = held_ms >= RELEASE_DELAY_MS;
    let dragged = selected != Some(index) && travel.abs() >= DRAG_DISTANCE;
    if !open || !is_list_node(tree, id) || !(patient || dragged) {
        return None;
    }
    select(tree, id, index)
}

/// The button that opened the list was released outside the trigger and the
/// list: close it unless it was released just beside the trigger.
pub fn release_outside(tree: &mut AppTree, id: NodeId, point: (f32, f32), trigger: Bounds) {
    let (x, y) = point;
    let near = x >= trigger.x - RELEASE_MARGIN
        && x <= trigger.x + trigger.width + RELEASE_MARGIN
        && y >= trigger.y - RELEASE_MARGIN
        && y <= trigger.y + trigger.height + RELEASE_MARGIN;
    if !near && is_list_node(tree, id) {
        close(tree, id);
    }
}

fn is_list_node(tree: &AppTree, id: NodeId) -> bool {
    props(tree, id).is_some_and(is_list)
}

/// Keep what a renderer measured of the open list of the Select `id`.
pub fn set_list_metrics(tree: &mut AppTree, id: NodeId, metrics: ListMetrics) {
    tree.set_binding(id, metrics);
}

/// Where the list in `panel` goes, with its scroll offset and the origin of
/// its opening animation. [`overlay::place`] takes its rectangle from here.
pub fn list_placement(
    tree: &AppTree,
    panel: NodeId,
    viewport: Bounds,
    trigger: Bounds,
) -> Option<ListPlacement> {
    let id = tree.binding::<ListPanel>(panel)?.0;
    let props = props(tree, id)?;
    let metrics = tree.binding::<ListMetrics>(id).copied().unwrap_or_default();
    Some(place_list(&ListInput {
        viewport,
        trigger,
        value: metrics.value,
        text: metrics.text,
        width: trigger.width.max(select_list::PANEL_MIN_WIDTH),
        content_height: metrics.content_height,
        rtl: tree.direction(id) == Direction::Rtl,
        align_item: props["align_item"] == true && !metrics.touch,
    }))
}

/// A Field keeps `required` to itself; its control's props do not have it.
fn in_required_field(tree: &AppTree, id: NodeId) -> bool {
    let above = |id: &NodeId| tree.get(*id).and_then(|node| node.parent);
    std::iter::successors(Some(id), above)
        .find_map(|id| match tree.field_slot(id) {
            Some(FieldSlot::Field { required, .. }) => Some(required),
            _ => None,
        })
        .unwrap_or(false)
}

/// Bring the trigger's and the list's nodes up to date with the props.
pub(crate) fn project(tree: &mut AppTree, id: NodeId) {
    let Some(parts) = tree.binding::<ListParts>(id).cloned() else {
        return;
    };
    let Some(props) = props(tree, id).cloned() else {
        return;
    };
    let open = props["open"] == true;
    let selected = index_of(&props["selected"]);
    let highlighted = index_of(&props["highlighted"]).filter(|_| open);
    let rtl = tree.direction(id) == Direction::Rtl;
    let list_id = format!("mikui-select-{}-{}", id.index(), id.generation());
    let size = if props["small"] == true {
        select_trigger::Size::Sm
    } else {
        select_trigger::Size::Default
    };

    let mut trigger = vec![
        ("role", "combobox".into()),
        ("data-slot", "select-trigger".into()),
        (
            "data-size",
            if props["small"] == true {
                "sm"
            } else {
                "default"
            }
            .into(),
        ),
        ("aria-haspopup", "listbox".into()),
        ("aria-expanded", open.to_string()),
    ];
    if open {
        trigger.push(("aria-controls", list_id.clone()));
    }
    if is_placeholder(&props) {
        trigger.push(("data-placeholder", "".into()));
    }
    if let Some(label) = props["label"].as_str() {
        trigger.push(("aria-label", label.into()));
    }
    if props["invalid"] == true || super::is_invalid(tree, id) {
        trigger.push(("aria-invalid", "true".into()));
    }
    if props["required"] == true || in_required_field(tree, id) {
        trigger.push(("aria-required", "true".into()));
    }
    tree.set_presentation(id, ElementAttributes(trigger));

    let padding = select_trigger::root_padding(rtl);
    tree.set_presentation(
        id,
        LabelBox {
            labels: vec![trigger_label(&props).to_owned()],
            // The trigger's text and icon sizes are not in its measured
            // module; the list's items and check mark have the same ones.
            font_size: select_list::ITEM_FONT_SIZE,
            line_height: select_trigger::ROOT_LINE_HEIGHT,
            inline_inset: padding.left
                + padding.right
                + 2. * select_trigger::ROOT_BORDER_WIDTH
                + select_trigger::ROOT_GAP
                + select_list::ITEM_CHECK_WIDTH,
            height: select_trigger::root_height(size),
        },
    );

    let mut listbox = vec![
        ("role", "listbox".into()),
        ("id", list_id),
        ("data-slot", "select-content".into()),
        ("tabindex", "-1".into()),
        ("dir", if rtl { "rtl" } else { "ltr" }.into()),
        (
            "data-align-trigger",
            (props["align_item"] == true).to_string(),
        ),
    ];
    if let Some(label) = props["label"].as_str() {
        listbox.push(("aria-label", label.into()));
    }
    tree.set_presentation(parts.panel, ElementAttributes(listbox));

    let mut focus = parts.panel;
    for (index, (&(control, mark), row)) in parts
        .rows
        .iter()
        .zip(rows(&props).filter(|row| matches!(row, Row::Option { .. })))
        .enumerate()
    {
        let Row::Option {
            label, disabled, ..
        } = row
        else {
            continue;
        };
        let disabled = disabled || props["disabled"] == true;
        let current = highlighted == Some(index);
        if current {
            focus = control;
        }
        let mut attributes = vec![
            ("role", "option".into()),
            ("data-slot", "select-item".into()),
            ("aria-label", label.to_owned()),
            ("aria-selected", (selected == Some(index)).to_string()),
            ("aria-disabled", disabled.to_string()),
            ("tabindex", if current { "0" } else { "-1" }.into()),
        ];
        if current {
            attributes.push(("data-highlighted", "".into()));
        }
        if disabled {
            attributes.push(("data-disabled", "".into()));
        }
        tree.set_presentation(control, ElementAttributes(attributes));
        crate::components::view::set_visible(tree, mark, selected == Some(index));
    }
    overlay::set_anchor_focus(tree, parts.panel, Some(focus));
}

fn route(
    tree: &mut AppTree,
    root: NodeId,
    target: NodeId,
    event: Input<'_>,
    _viewport: Bounds,
    actions: &mut Vec<ActionId>,
) -> Option<NodeId> {
    let (trigger, panel) = overlay::parts(tree, root)?;
    let parts = tree.binding::<ListParts>(trigger)?;
    let index = parts
        .rows
        .iter()
        .position(|&(control, _)| control == target);
    match event {
        Input::Activate if target == trigger => toggle(tree, trigger),
        Input::Activate => actions.extend(select(tree, trigger, index?)),
        Input::Hover if target == trigger => return None,
        Input::Hover => hover(tree, trigger, index),
        Input::Key(pressed) => actions.extend(key(tree, trigger, pressed)),
    }
    if flag(tree, trigger, "open") {
        tree.binding::<AnchorSpec>(panel)?.focus
    } else {
        Some(trigger)
    }
}

fn pixels(value: f32) -> u32 {
    value.round() as u32
}

/// The list's nodes below `root`, one set for the props of `id`.
pub(super) fn lower(
    tree: &mut AppTree,
    registry: &LoweringRegistry,
    root: NodeId,
    id: NodeId,
) -> Result<(), ClassParseError> {
    let Some(props) = props(tree, id).cloned() else {
        return Ok(());
    };
    let panel = tree.push_view(root, "hidden select-content")?;
    let viewport = tree.push_scroll_area(panel, "select-viewport")?;
    tree.set_presentation(viewport, Frameless);
    let mut body = viewport;
    let mut rows_at = Vec::new();
    for index in 0..count(&props) {
        let meta = &props["option_meta"][index];
        if meta["separator"] == true {
            separator(tree, viewport)?;
        }
        if meta["group_start"] == true {
            let heading = meta["group"].as_str().unwrap_or_default();
            body = tree.push_view(viewport, "select-group")?;
            tree.set_presentation(
                body,
                ViewGeometry {
                    full_width: true,
                    padding: Some(pixels(select_list::GROUP_PADDING.top)),
                    ..Default::default()
                },
            );
            let mut group = vec![
                ("role", "group".into()),
                ("data-slot", "select-group".into()),
            ];
            if !heading.is_empty() {
                group.push(("aria-label", heading.into()));
            }
            tree.set_presentation(body, ElementAttributes(group));
            // A group without a name has no heading.
            if !heading.is_empty() {
                let label = tree.push_view(body, "select-label")?;
                tree.set_presentation(
                    label,
                    ViewGeometry {
                        full_width: true,
                        padding: Some(pixels(select_list::HEADING_PADDING.top)),
                        padding_inline: Some(pixels(select_list::HEADING_PADDING.left)),
                        ..Default::default()
                    },
                );
                tree.set_presentation(
                    label,
                    ElementAttributes(vec![("data-slot", "select-label".into())]),
                );
                tree.push_text(label, heading, TextVariant::Body, "")?;
            }
        } else if meta["group"].is_null() {
            body = viewport;
        }

        let control = tree.push_view(body, "flex items-center select-item")?;
        let padding = select_list::item_padding(false);
        tree.set_presentation(
            control,
            ViewGeometry {
                full_width: true,
                padding: Some(pixels(padding.top)),
                gap: Some(pixels(select_list::ITEM_GAP)),
                ..Default::default()
            },
        );
        tree.set_presentation(
            control,
            InlinePadding {
                start: pixels(padding.left),
                end: pixels(padding.right),
            },
        );
        let text = tree.push_view(control, "select-item-text")?;
        tree.set_presentation(
            text,
            ViewGeometry {
                fill: true,
                gap: Some(pixels(select_list::ITEM_TEXT_GAP)),
                ..Default::default()
            },
        );
        let label = props["options"][index].as_str().unwrap_or_default();
        tree.push_text(text, label, TextVariant::Body, "")?;
        let mark = tree.push_view(control, "select-item-check")?;
        tree.set_presentation(
            mark,
            ElementAttributes(vec![
                ("aria-hidden", "true".into()),
                ("data-slot", "select-item-indicator".into()),
            ]),
        );
        Icon::from_document(
            crate::components::icon::glyph::check_document(),
            IconLabel::Decorative,
        )
        .size(pixels(select_list::ITEM_CHECK_WIDTH))
        .lower_to_tree(tree, mark, registry)?;
        overlay::bind_route(tree, control, root, route);
        rows_at.push((control, mark));
    }
    if props["trailing_separator"] == true {
        separator(tree, viewport)?;
    }

    let mut outputs = vec![id];
    outputs.extend(rows_at.iter().map(|&(control, _)| control));
    let spec = AnchorSpec {
        placement: None,
        nested: false,
        end: false,
        rtl: tree.direction(root) == Direction::Rtl,
        width: f32::INFINITY,
        height: f32::INFINITY,
        gap: 0.,
        inset: 0.,
        radius: match select_list::PANEL_RADIUS {
            mikui_style::element::Radius::Px(radius) => radius,
            _ => 0.,
        },
        outputs,
        focus: None,
    };
    overlay::bind_anchor(tree, root, id, panel, spec);
    tree.set_presentation(panel, mikui_style::element::AnchorIntrinsicHeight);
    tree.set_presentation(panel, CloseOnFocusExit);
    tree.set_binding(panel, ListPanel(id));
    tree.declare_ids::<ListPanel>(panel);
    overlay::bind_route(tree, id, root, route);
    overlay::bind_route(tree, panel, root, route);
    tree.set_binding(
        id,
        ListParts {
            panel,
            rows: rows_at,
        },
    );
    tree.declare_ids::<ListParts>(id);
    tree.set_binding(id, Search::default());
    project(tree, id);
    Ok(())
}

fn separator(tree: &mut AppTree, parent: NodeId) -> Result<(), ClassParseError> {
    let line = tree.push_view(parent, "select-separator")?;
    tree.set_presentation(
        line,
        ViewGeometry {
            full_width: true,
            height: Some(pixels(select_list::SEPARATOR_HEIGHT)),
            ..Default::default()
        },
    );
    tree.set_presentation(
        line,
        ElementAttributes(vec![
            ("role", "separator".into()),
            ("aria-hidden", "true".into()),
            ("data-slot", "select-separator".into()),
        ]),
    );
    Ok(())
}

/// Declare what a comparison keeps of a freshly lowered list, and merge the two
/// afterwards: the node states are the list's own and follow the live props.
pub(super) fn keep_state(tree: &mut AppTree, id: NodeId) {
    let Some(parts) = tree.binding::<ListParts>(id).cloned() else {
        return;
    };
    if tree.binding::<AnchorSpec>(parts.panel).is_none() {
        return;
    }
    tree.declare_own::<ElementAttributes>(id);
    tree.declare_own::<LabelBox>(id);
    tree.declare_own::<Search>(id);
    tree.declare_own::<ListMetrics>(id);
    tree.declare_own::<AnchorSpec>(parts.panel);
    tree.declare_own::<ElementAttributes>(parts.panel);
    tree.set_facts(parts.panel, &SHOWN);
    for &(control, mark) in &parts.rows {
        tree.declare_own::<ElementAttributes>(control);
        tree.set_facts(mark, &SHOWN);
    }
}

/// Take the view's anchor, with the live tree's ids.
pub(super) fn rebind(live: &mut AppTree, view: &AnchorSpec, id: NodeId, ids: &Ids) {
    let Some(parts) = live.binding::<ListParts>(id).cloned() else {
        return;
    };
    let mut spec = view.remap_ids(ids);
    // `project` writes the focus; keeping it here makes an equal run no change.
    spec.focus = live
        .binding::<AnchorSpec>(parts.panel)
        .and_then(|spec| spec.focus);
    live.set_binding(parts.panel, spec);
}

/// The anchor a view lowered for `id`, before the comparison.
pub(super) fn anchor_of(tree: &AppTree, id: NodeId) -> Option<AnchorSpec> {
    let parts = tree.binding::<ListParts>(id)?;
    tree.binding::<AnchorSpec>(parts.panel).cloned()
}
