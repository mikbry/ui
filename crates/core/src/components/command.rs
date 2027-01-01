use super::view::set_visible;
use mikui_runtime::reconcile::Facts;
use std::rc::Rc;

use mikui_runtime::{
    ActionId, AppTree, ButtonVariant, ClassParseError, NodeId, NodeKind, StyleClass,
};
use serde_json::json;

use super::{Button, Component, LowerToTree, LoweringRegistry, Text};

/// A key [`apply_query_key`] applies to a focused `"command_query"` node.
/// Mirrors [`super::input_otp::InputOtpKey`]'s shape, widened for free
/// text: `Insert`/`Backspace`/`Delete` edit the query, `MoveLeft`/
/// `MoveRight`/`MoveHome`/`MoveEnd` (each carrying whether to extend the
/// selection, same as [`crate::headless::TextEditState`]'s own methods)
/// move the caret within it, `Up`/`Down` move the highlighted item
/// instead of the caret — a `Command` is a list first, a text field
/// second, unlike [`super::TextField`] where arrow keys only ever mean
/// caret movement.
#[derive(Debug, Clone, Copy)]
pub enum CommandKey {
    Insert(char),
    Backspace,
    Delete,
    MoveLeft(bool),
    MoveRight(bool),
    MoveHome(bool),
    MoveEnd(bool),
    SelectAll,
    Up,
    Down,
}

/// One selectable row, as given to [`Command::item`]. `value` is the
/// payload [`Command::on_select`] fires with (by index, not this struct —
/// same convention [`super::menu_list`]'s own items use); `label` is the
/// display text filtering matches against.
pub struct CommandItem {
    label: String,
    icon: Option<mikui_vector::Document>,
    shortcut: Option<String>,
    disabled: bool,
}

impl CommandItem {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            icon: None,
            shortcut: None,
            disabled: false,
        }
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    pub fn icon(mut self, icon: mikui_vector::Document) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn shortcut(mut self, shortcut: impl Into<String>) -> Self {
        self.shortcut = Some(shortcut.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

/// A titled section of a command list.
pub struct CommandGroup {
    heading: String,
    items: Vec<CommandItem>,
}

impl CommandGroup {
    pub fn new(heading: impl Into<String>) -> Self {
        Self {
            heading: heading.into(),
            items: Vec::new(),
        }
    }

    pub fn item(mut self, item: CommandItem) -> Self {
        self.items.push(item);
        self
    }
}

/// What is typed and highlighted is the component's own state.
const QUERY: Facts = Facts {
    own_props: &["query", "caret", "anchor", "highlighted"],
    node_props: &[
        "list",
        "empty",
        "groups.*.heading",
        "groups.*.separator",
        "groups.*.items.*",
    ],
    ..Facts::NONE
};

/// What shows in the list follows the query.
const ROW: Facts = Facts {
    own_classes: &["hidden"],
    ..Facts::NONE
};

/// Filter the list again by the live query, for rows the view has just given.
fn declare(tree: &mut AppTree, query: NodeId) {
    tree.set_facts(query, &QUERY);
    let list = list_for_query(tree, query).and_then(|list| tree.get(list));
    let rows: Vec<_> = list.map_or_else(Vec::new, |list| list.children.clone());
    for row in rows.into_iter().filter(|&row| row != query) {
        tree.set_facts(row, &ROW);
    }
    tree.set_after_run(query, |tree, query, _| {
        let Some(state) = read_query_state(tree, query) else {
            return;
        };
        refilter(tree, query, &state.query);
        // Fewer rows may show than the highlight counts.
        let visible = visible_button_ids(tree, query).len();
        if let Some(NodeKind::Custom { props, .. }) = tree.get(query).map(|node| &node.kind) {
            if props["highlighted"].as_u64() >= Some(visible.max(1) as u64) {
                let mut props = props.clone();
                props["highlighted"] = json!(0);
                tree.set_custom_props(query, &props);
            }
        }
    });
}

/// Cross-platform `Command` (#582) — shadcn's inline `command.tsx`
/// (`CommandDialog`, the popover-wrapped variant, is out of scope here;
/// #582's own text names the component, not a specific shell around it,
/// and the dialog shell would need #271/#652's not-yet-merged overlay
/// contract anyway).
///
/// ## Why this is one `Custom` leaf plus plain `Button`/`Text` siblings,
/// not a pure composition like [`super::Accordion`]
///
/// A live filter-as-you-type needs *some* per-keystroke notification —
/// [`super::TextField`] deliberately has none (see its own doc: actions
/// have no payload slot, so there's nothing to hang a changed-value
/// callback on). `Accordion`/`Collapsible` sidestep this by having the
/// *host* rebuild the whole subtree on every toggle — fine for a press,
/// but a per-keystroke rebuild recreates the query node under a fresh
/// `NodeId` every character, which drops focus and the caret (`mikui-
/// web`'s DOM-mode has no re-render loop at all to even do this with —
/// see `mikui_web::high_level::Mikui::run`'s own doc). So the query box
/// is its own `"command_query"` `Custom` leaf (`type_name`, like
/// [`super::InputOtp`]'s own), and [`apply_query_key`]/[`set_query`] filter the
/// item `Button`/empty-state `Text` *siblings in place*, by toggling the
/// shared `hidden` style class (`mikui_runtime::AppTree::set_class`) —
/// the same utility `hidden sm:block` already uses, so `mikui-layout`/
/// `mikui-graphics`'s existing flow/paint/hit-test exclusion and `mikui-
/// console`'s own `walk_children` (#582 review: it didn't honor `hidden`
/// at all before this) already make a filtered-out row invisible
/// everywhere with no new per-backend visibility plumbing.
///
/// ## Scope decisions
///
/// No fuzzy scoring (cmdk's own `command-score` weighting) — a plain
/// case-insensitive substring match against each item's `label`. No
/// visual highlight ring on the currently-highlighted row — `Up`/`Down`
/// still move it and `Enter` still activates the right one, but nothing
/// paints which one that is differently from the rest; a highlight cue
/// is a follow-up, visual-only addition. Selection resets to the first
/// visible item whenever the query changes.
pub struct Command {
    items: Vec<CommandItem>,
    groups: Vec<CommandGroup>,
    nova: bool,
    placeholder: String,
    empty_message: String,
    class: String,
    retired: mikui_runtime::tree::Retired,
    disabled: bool,
    on_select: Option<Rc<dyn Fn(usize)>>,
    origin: crate::origin::Origin,
}

impl Command {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new() -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            items: Vec::new(),
            groups: Vec::new(),
            nova: false,
            placeholder: String::new(),
            empty_message: "No results found.".to_string(),
            class: String::new(),
            retired: Default::default(),
            disabled: false,
            on_select: None,
        }
    }

    pub fn item(mut self, label: impl Into<String>) -> Self {
        self.items.push(CommandItem::new(label));
        self
    }

    pub fn nova(mut self) -> Self {
        self.nova = true;
        self
    }

    pub fn group(mut self, group: CommandGroup) -> Self {
        self.groups.push(group);
        self.nova = true;
        self
    }

    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    pub fn empty_message(mut self, empty_message: impl Into<String>) -> Self {
        self.empty_message = empty_message.into();
        self
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Fires with the *original* construction-order index of the
    /// activated item (click, or `Enter`/confirm on the highlighted row)
    /// — never the filtered position, which changes as the query does.
    pub fn on_select<F>(mut self, handler: F) -> Self
    where
        F: Fn(usize) + 'static,
    {
        self.on_select = Some(Rc::new(handler));
        self
    }
}

impl Default for Command {
    #[cfg_attr(debug_assertions, track_caller)]
    fn default() -> Self {
        Self::new()
    }
}

impl Component for Command {}

/// Bind an editor to the list of options in the same scope.
#[derive(PartialEq)]
pub struct ListboxScope;

fn part(tree: &mut AppTree, id: NodeId, slot: &str, attributes: &[(&'static str, &str)]) {
    let mut attrs = vec![("data-slot", slot.to_owned())];
    attrs.extend(
        attributes
            .iter()
            .map(|&(key, value)| (key, value.to_owned())),
    );
    tree.set_presentation(id, mikui_runtime::view_geometry::ElementAttributes(attrs));
}

impl LowerToTree for Command {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let tree = &mut *self.retired.scope(tree);
        let class = std::mem::take(&mut self.class);
        let items = std::mem::take(&mut self.items);
        let placeholder = std::mem::take(&mut self.placeholder);
        let empty_message = std::mem::take(&mut self.empty_message);
        let disabled = self.disabled;
        let on_select = super::take_handler(tree, &mut self.on_select);
        let groups = std::mem::take(&mut self.groups);
        let nova = self.nova;
        let has_items = !items.is_empty() || groups.iter().any(|group| !group.items.is_empty());

        let class = if nova {
            format!("command-panel flex flex-col w-full {class}")
        } else {
            class
        };
        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        let wrapper_id = tree.push_view_unchecked(parent, style);

        let mut props = json!({
            "query": "",
            "caret": 0,
            "anchor": serde_json::Value::Null,
            "highlighted": 0,
            "placeholder": placeholder,
            "disabled": disabled,
            "nova": nova,
        });
        let query_id =
            tree.push_custom(wrapper_id, "command_query", props.clone(), "command-query")?;
        let list = if nova {
            let id =
                tree.push_scroll_area(wrapper_id, "command-list flex flex-col p-1 max-h-72")?;
            tree.set_binding(wrapper_id, ListboxScope);
            part(tree, wrapper_id, "command-panel", &[]);
            part(
                tree,
                id,
                "command-list",
                &[("role", "listbox"), ("tabindex", "-1")],
            );
            tree.set_presentation(id, mikui_runtime::view_geometry::Frameless);
            id
        } else {
            wrapper_id
        };
        let mut index = 0;
        let mut append = |item: CommandItem, tree: &mut AppTree| {
            let mut button = Button::new(item.label)
                .variant(ButtonVariant::Ghost)
                .disabled(item.disabled || (nova && disabled));
            if nova {
                button = button
                    .class("command-option w-full justify-start font-normal")
                    .size(super::ButtonSize::Default);
                if let Some(icon) = item.icon {
                    button = button.icon(super::ButtonIconPosition::Start, icon);
                }
                if let Some(shortcut) = item.shortcut {
                    button = button.end_text(shortcut);
                }
            }
            if let Some(on_select) = on_select.clone() {
                let item_index = index;
                button = button.on_press(move || on_select(item_index));
            }
            index += 1;
            let id = registry.lower_boxed(Box::new(button), tree, list)?;
            if nova {
                part(
                    tree,
                    id,
                    "command-item",
                    &[
                        ("role", "option"),
                        ("tabindex", "-1"),
                        ("aria-selected", "false"),
                    ],
                );
            }
            Ok::<_, ClassParseError>(id)
        };
        for item in items {
            append(item, tree)?;
        }
        let mut parts = Vec::new();
        for group in groups {
            let separator = if parts.is_empty() {
                None
            } else {
                let separator = tree.push_view(list, "command-separator h-0")?;
                if nova {
                    part(tree, separator, "command-separator", &[]);
                }
                Some(separator)
            };
            let heading =
                registry.lower_boxed(
                    Box::new(Text::new(group.heading).class(
                        "command-heading text-xs font-medium text-muted-foreground px-2 py-1",
                    )),
                    tree,
                    list,
                )?;
            if nova {
                part(tree, heading, "command-heading", &[]);
            }
            let group_items = group
                .items
                .into_iter()
                .map(|item| append(item, tree))
                .collect::<Result<Vec<_>, _>>()?;
            parts.push(json!({"heading": heading, "separator": separator, "items": group_items}));
        }

        let empty_class = match (nova, has_items) {
            (false, true) => "hidden",
            (false, false) => "",
            (true, true) => "command-empty text-center text-sm py-6 hidden",
            (true, false) => "command-empty text-center text-sm py-6",
        };
        let empty = registry.lower_boxed(
            Box::new(Text::new(empty_message).class(empty_class)),
            tree,
            list,
        )?;
        if nova {
            part(tree, empty, "command-empty", &[]);
            props["list"] = json!(list);
            props["groups"] = json!(parts);
            props["empty"] = json!(empty);
            tree.set_custom_props(query_id, &props);
            refilter(tree, query_id, "");
        }
        declare(tree, query_id);

        Ok(wrapper_id)
    }
}

fn command_matches(label: &str, query: &str) -> bool {
    query.is_empty() || label.to_lowercase().contains(&query.to_lowercase())
}

/// Walk `leaf_id`'s parent (the `Command`'s own `View` wrapper)'s other
/// children, hiding every item `Button` whose label doesn't match `query`
/// and showing the trailing empty-state `Text` iff none matched — the
/// in-place filter [`Command`]'s own doc comment describes. No-op if
/// `leaf_id` has no parent (never true for a tree this module built).
pub fn list_for_query(tree: &AppTree, query: NodeId) -> Option<NodeId> {
    let node = tree.get(query)?;
    if let NodeKind::Custom { props, .. } = &node.kind {
        if let Some(list) = props
            .get("list")
            .and_then(|value| serde_json::from_value(value.clone()).ok())
        {
            return Some(list);
        }
    }
    node.parent
}

fn refilter(tree: &mut AppTree, leaf_id: NodeId, query: &str) {
    let Some(list) = list_for_query(tree, leaf_id) else {
        return;
    };
    let Some(children) = tree.get(list).map(|node| node.children.clone()) else {
        return;
    };
    let rich = tree.get(leaf_id).and_then(|node| match &node.kind {
        NodeKind::Custom { props, .. } if props["nova"] == true => Some(props.clone()),
        _ => None,
    });
    let mut any_visible = false;
    let mut empty = rich
        .as_ref()
        .and_then(|p| serde_json::from_value(p["empty"].clone()).ok());
    for id in children {
        let Some(node) = tree.get(id) else { continue };
        match &node.kind {
            NodeKind::Button(button) => {
                let matches = command_matches(&button.label, query);
                any_visible |= matches;
                set_visible(tree, id, matches);
            }
            NodeKind::Text(_) if rich.is_none() => empty = Some(id),
            _ => {}
        }
    }
    if let Some(empty) = empty {
        set_visible(tree, empty, !any_visible);
    }
    if let Some(groups) = rich.as_ref().and_then(|props| props["groups"].as_array()) {
        let mut had_group = false;
        for group in groups {
            let members: Vec<NodeId> =
                serde_json::from_value(group["items"].clone()).unwrap_or_default();
            let visible = members
                .iter()
                .any(|&id| tree.get(id).is_some_and(|node| !node.resolved.hidden));
            if let Ok(heading) = serde_json::from_value(group["heading"].clone()) {
                set_visible(tree, heading, visible);
            }
            if let Ok(separator) = serde_json::from_value(group["separator"].clone()) {
                set_visible(tree, separator, had_group && visible);
            }
            had_group |= visible;
        }
    }
}

/// Visible rows that can receive an active command selection.
fn visible_button_ids(tree: &AppTree, leaf_id: NodeId) -> Vec<NodeId> {
    list_for_query(tree, leaf_id)
        .and_then(|list| tree.get(list))
        .into_iter()
        .flat_map(|node| node.children.iter().copied())
        .filter(|&id| {
            tree.get(id).is_some_and(|node| {
                !node.resolved.hidden
                    && matches!(&node.kind, NodeKind::Button(button) if !button.disabled)
            })
        })
        .collect()
}

struct QueryState {
    query: String,
    caret: usize,
    anchor: Option<usize>,
    disabled: bool,
}

fn read_query_state(tree: &AppTree, id: NodeId) -> Option<QueryState> {
    let node = tree.get(id)?;
    let NodeKind::Custom { type_name, props } = &node.kind else {
        return None;
    };
    if type_name != "command_query" {
        return None;
    }
    Some(QueryState {
        query: props
            .get("query")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        caret: props.get("caret").and_then(|v| v.as_u64()).unwrap_or(0) as usize,
        anchor: props
            .get("anchor")
            .and_then(|v| v.as_u64())
            .map(|v| v as usize),
        disabled: props
            .get("disabled")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
    })
}

fn write_query_state(
    tree: &mut AppTree,
    id: NodeId,
    query: &str,
    caret: usize,
    anchor: Option<usize>,
) {
    let Some(node) = tree.get(id) else {
        return;
    };
    let NodeKind::Custom { props, .. } = &node.kind else {
        return;
    };
    let mut new_props = props.clone();
    new_props["query"] = json!(query);
    new_props["caret"] = json!(caret);
    new_props["anchor"] = match anchor {
        Some(a) => json!(a),
        None => serde_json::Value::Null,
    };
    new_props["highlighted"] = json!(0);
    tree.set_custom_props(id, &new_props);
    refilter(tree, id, query);
}

/// Web entry point: a native `<input>`'s `oninput` already resolved
/// typing/backspace/paste/IME into one final string — there's no single
/// keystroke left to replay (see [`super::input_otp::replace_value`]'s
/// identical reasoning). Always resets the caret to the string's end and
/// clears any selection; `mikui-web` never reads this leaf's own `caret`/
/// `anchor` props back (the real `<input>`'s native caret is what's on
/// screen), but every backend's props stay the same shape regardless.
/// Returns whether anything changed (the query itself, or which rows are
/// visible).
pub fn set_query(tree: &mut AppTree, id: NodeId, raw_query: &str) -> bool {
    let Some(state) = read_query_state(tree, id) else {
        return false;
    };
    if state.disabled || state.query == raw_query {
        return false;
    }
    let caret = raw_query.len();
    write_query_state(tree, id, raw_query, caret, None);
    true
}

/// Native keystroke entry point (`mikui-graphics`/`mikui-console`): edits the
/// query text via [`crate::headless::TextEditState`] (the same caret/
/// selection engine [`super::TextField`]'s own backend-side key-apply
/// functions use) for every text-editing key, or moves the highlighted
/// item for `Up`/`Down`. `None` means `id` isn't (or is no longer) a
/// `"command_query"` node; `Some(_)` carries whether anything changed.
pub fn apply_query_key(tree: &mut AppTree, id: NodeId, key: CommandKey) -> Option<bool> {
    let state = read_query_state(tree, id)?;
    if state.disabled {
        return Some(false);
    }

    if matches!(key, CommandKey::Up | CommandKey::Down) {
        let delta = if matches!(key, CommandKey::Up) { -1 } else { 1 };
        return Some(move_highlight(tree, id, delta));
    }

    let mut edit =
        crate::headless::TextEditState::from_parts(state.query.clone(), state.caret, state.anchor);
    match key {
        CommandKey::Insert(ch) => edit.insert_char(ch),
        CommandKey::Backspace => edit.backspace(),
        CommandKey::Delete => edit.delete(),
        CommandKey::MoveLeft(extend) => edit.move_left(extend),
        CommandKey::MoveRight(extend) => edit.move_right(extend),
        CommandKey::MoveHome(extend) => edit.move_home(extend),
        CommandKey::MoveEnd(extend) => edit.move_end(extend),
        CommandKey::SelectAll => edit.select_all(),
        CommandKey::Up | CommandKey::Down => unreachable!("handled above"),
    }

    let changed =
        edit.text() != state.query || edit.caret() != state.caret || edit.anchor() != state.anchor;
    if changed {
        write_query_state(tree, id, edit.text(), edit.caret(), edit.anchor());
    }
    Some(changed)
}

/// Move the highlighted item by `delta` (`-1`/`+1`), wrapping, among the
/// currently-visible rows. No-op (returns `false`) when none are visible.
pub fn move_highlight(tree: &mut AppTree, id: NodeId, delta: i32) -> bool {
    let Some(node) = tree.get(id) else {
        return false;
    };
    let NodeKind::Custom { type_name, props } = &node.kind else {
        return false;
    };
    if type_name != "command_query" {
        return false;
    }
    let visible = visible_button_ids(tree, id);
    if visible.is_empty() {
        return false;
    }
    let current = props
        .get("highlighted")
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as i32;
    let len = visible.len() as i32;
    let next = (current + delta).rem_euclid(len);
    if next == current {
        return false;
    }
    let mut new_props = props.clone();
    new_props["highlighted"] = json!(next);
    tree.set_custom_props(id, &new_props)
}

/// Fire the currently-highlighted visible item's `on_press`, if any.
/// `None` means `id` isn't a `"command_query"` node; `Some(None)` means
/// it is, but there's nothing visible to confirm (an empty filter result,
/// or a highlighted index stale against a just-changed visible count);
/// `Some(Some(action))` is the action the caller must fire.
pub fn confirm_highlighted(tree: &AppTree, id: NodeId) -> Option<Option<ActionId>> {
    let node = tree.get(id)?;
    let NodeKind::Custom { type_name, props } = &node.kind else {
        return None;
    };
    if type_name != "command_query" {
        return None;
    }
    let highlighted = props
        .get("highlighted")
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as usize;
    let visible = visible_button_ids(tree, id);
    let Some(&target) = visible.get(highlighted) else {
        return Some(None);
    };
    let Some(target_node) = tree.get(target) else {
        return Some(None);
    };
    let NodeKind::Button(b) = &target_node.kind else {
        return Some(None);
    };
    Some(b.on_press)
}

/// The `NodeId` of the `Button` a `Command`'s, a [`super::ContextMenu`]'s,
/// or a [`super::AlertDialog`]'s own `highlighted` index currently names,
/// if any — the read-only counterpart to each component's own
/// `move_highlight`/`confirm_highlighted`, for a renderer that needs to
/// paint the highlight itself (rather than just act on it) without
/// re-deriving any one component's own item-resolution logic on its own.
/// One function dispatching on `type_name` rather than three near-
/// identical copies, so `mikui-graphics`'s tree walker,
/// `mikui-console`'s `is_command_highlighted`-style
/// check, and `mikui-web`'s highlight-class sync each have exactly one
/// call site to make per backend, not one per component. `None` for
/// anything that isn't a `"command_query"`/`"context_menu_trigger"`/
/// `"alert_dialog_trigger"` node, for a `Command` with nothing currently
/// visible to highlight, or for a `ContextMenu`/`AlertDialog` that's
/// closed (or, for `ContextMenu` only, empty).
pub fn highlighted_button_id(tree: &AppTree, id: NodeId) -> Option<NodeId> {
    let node = tree.get(id)?;
    let NodeKind::Custom { type_name, props } = &node.kind else {
        return None;
    };
    match type_name.as_str() {
        "command_query" => {
            let highlighted = props
                .get("highlighted")
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as usize;
            visible_button_ids(tree, id).get(highlighted).copied()
        }
        "context_menu_trigger" => super::context_menu::highlighted_item_id(tree, id),
        // #672 round 2: `AlertDialog` joins this same shared dispatcher
        // for the same reason `ContextMenu` did — see this fn's own doc.
        "alert_dialog_trigger" => super::alert_dialog::highlighted_button_id(tree, id),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Mikui;

    fn query_id(app: &Mikui) -> NodeId {
        let wrapper = app.tree().get(app.tree().root()).unwrap().children[0];
        app.tree().get(wrapper).unwrap().children[0]
    }

    fn button_labels(app: &Mikui, visible_only: bool) -> Vec<String> {
        let wrapper = app.tree().get(app.tree().root()).unwrap().children[0];
        app.tree()
            .get(wrapper)
            .unwrap()
            .children
            .iter()
            .filter_map(|&id| {
                let node = app.tree().get(id).unwrap();
                let NodeKind::Button(b) = &node.kind else {
                    return None;
                };
                if visible_only && node.resolved.hidden {
                    None
                } else {
                    Some(b.label.clone())
                }
            })
            .collect()
    }

    #[test]
    fn lowers_a_query_leaf_a_button_per_item_and_a_hidden_empty_state() {
        let app = Mikui::new().child(Command::new().item("Apple").item("Banana").item("Cherry"));
        let wrapper = app.tree().get(app.tree().root()).unwrap().children[0];
        let wrapper_node = app.tree().get(wrapper).unwrap();
        // query leaf + 3 item buttons + empty-state text
        assert_eq!(wrapper_node.children.len(), 5);
        assert!(matches!(
            app.tree().get(wrapper_node.children[0]).unwrap().kind,
            NodeKind::Custom { ref type_name, .. } if type_name == "command_query"
        ));
        let empty_text = wrapper_node.children[4];
        assert!(app.tree().get(empty_text).unwrap().resolved.hidden);
    }

    #[test]
    fn an_empty_item_list_shows_the_empty_state_from_the_start() {
        let app = Mikui::new().child(Command::new().empty_message("Nothing here"));
        let wrapper = app.tree().get(app.tree().root()).unwrap().children[0];
        let wrapper_node = app.tree().get(wrapper).unwrap();
        let empty_text = wrapper_node.children[1];
        assert!(!app.tree().get(empty_text).unwrap().resolved.hidden);
    }

    #[test]
    fn set_query_hides_non_matching_items_and_shows_matching_ones() {
        let mut app =
            Mikui::new().child(Command::new().item("Apple").item("Banana").item("Cherry"));
        let id = query_id(&app);
        assert!(set_query(app.tree_mut(), id, "an"));
        assert_eq!(button_labels(&app, true), vec!["Banana"]);
    }

    #[test]
    fn set_query_is_case_insensitive() {
        let mut app = Mikui::new().child(Command::new().item("Apple"));
        let id = query_id(&app);
        assert!(set_query(app.tree_mut(), id, "APP"));
        assert_eq!(button_labels(&app, true), vec!["Apple"]);
    }

    #[test]
    fn set_query_matching_nothing_reveals_the_empty_state() {
        let mut app = Mikui::new().child(Command::new().item("Apple").item("Banana"));
        let id = query_id(&app);
        set_query(app.tree_mut(), id, "zzz");
        assert!(button_labels(&app, true).is_empty());
        let wrapper = app.tree().get(app.tree().root()).unwrap().children[0];
        let empty_text = *app.tree().get(wrapper).unwrap().children.last().unwrap();
        assert!(!app.tree().get(empty_text).unwrap().resolved.hidden);
    }

    #[test]
    fn set_query_with_the_same_value_is_a_no_op() {
        let mut app = Mikui::new().child(Command::new().item("Apple"));
        let id = query_id(&app);
        assert!(set_query(app.tree_mut(), id, "a"));
        assert!(!set_query(app.tree_mut(), id, "a"));
    }

    #[test]
    fn apply_key_insert_filters_as_it_types() {
        let mut app = Mikui::new().child(Command::new().item("Apple").item("Banana"));
        let id = query_id(&app);
        assert_eq!(
            apply_query_key(app.tree_mut(), id, CommandKey::Insert('b')),
            Some(true)
        );
        assert_eq!(button_labels(&app, true), vec!["Banana"]);
    }

    #[test]
    fn apply_key_backspace_on_an_empty_query_is_a_no_op() {
        let mut app = Mikui::new().child(Command::new().item("Apple"));
        let id = query_id(&app);
        assert_eq!(
            apply_query_key(app.tree_mut(), id, CommandKey::Backspace),
            Some(false)
        );
    }

    #[test]
    fn apply_key_on_a_non_command_query_node_returns_none() {
        let mut app = Mikui::new().child(crate::components::Text::new("x"));
        let text_id = app.tree().get(app.tree().root()).unwrap().children[0];
        assert_eq!(
            apply_query_key(app.tree_mut(), text_id, CommandKey::Insert('a')),
            None
        );
    }

    #[test]
    fn disabled_command_ignores_typing() {
        let mut app = Mikui::new().child(Command::new().item("Apple").disabled(true));
        let id = query_id(&app);
        assert_eq!(
            apply_query_key(app.tree_mut(), id, CommandKey::Insert('a')),
            Some(false)
        );
    }

    #[test]
    fn down_then_enter_activates_the_second_item() {
        use std::cell::RefCell;
        use std::rc::Rc;

        let picked = Rc::new(RefCell::new(None));
        let picked_in = Rc::clone(&picked);
        let mut app = Mikui::new().child(
            Command::new()
                .item("Apple")
                .item("Banana")
                .on_select(move |index| *picked_in.borrow_mut() = Some(index)),
        );
        let id = query_id(&app);
        move_highlight(app.tree_mut(), id, 1);
        let action = confirm_highlighted(app.tree(), id).flatten().unwrap();
        app.tree().actions().fire(action);
        assert_eq!(*picked.borrow(), Some(1));
    }

    #[test]
    fn enter_on_the_default_highlight_activates_the_first_item() {
        use std::cell::RefCell;
        use std::rc::Rc;

        let picked = Rc::new(RefCell::new(None));
        let picked_in = Rc::clone(&picked);
        let app = Mikui::new().child(
            Command::new()
                .item("Apple")
                .item("Banana")
                .on_select(move |index| *picked_in.borrow_mut() = Some(index)),
        );
        let id = query_id(&app);
        let action = confirm_highlighted(app.tree(), id).flatten().unwrap();
        app.tree().actions().fire(action);
        assert_eq!(*picked.borrow(), Some(0));
    }

    #[test]
    fn confirm_highlighted_against_an_empty_filtered_list_returns_some_none() {
        let mut app = Mikui::new().child(Command::new().item("Apple"));
        let id = query_id(&app);
        set_query(app.tree_mut(), id, "zzz");
        assert_eq!(confirm_highlighted(app.tree(), id), Some(None));
    }

    #[test]
    fn move_highlight_wraps_from_the_last_visible_item_to_the_first() {
        let mut app = Mikui::new().child(Command::new().item("Apple").item("Banana"));
        let id = query_id(&app);
        assert!(move_highlight(app.tree_mut(), id, 1));
        assert!(move_highlight(app.tree_mut(), id, 1));
        let props = {
            let node = app.tree().get(id).unwrap();
            let NodeKind::Custom { props, .. } = &node.kind else {
                panic!("expected Custom")
            };
            props.clone()
        };
        assert_eq!(props["highlighted"], json!(0));
    }

    #[test]
    fn highlighted_button_id_tracks_move_highlight_and_filtering() {
        let mut app = Mikui::new().child(Command::new().item("Apple").item("Banana"));
        let id = query_id(&app);
        let visible = visible_button_ids(app.tree(), id);

        assert_eq!(highlighted_button_id(app.tree(), id), Some(visible[0]));

        move_highlight(app.tree_mut(), id, 1);
        assert_eq!(highlighted_button_id(app.tree(), id), Some(visible[1]));

        // Filtering down to nothing visible must not panic or point at a
        // stale `NodeId` from before the filter.
        set_query(app.tree_mut(), id, "zzz");
        assert_eq!(highlighted_button_id(app.tree(), id), None);
    }

    #[test]
    fn changing_the_query_resets_the_highlight() {
        let mut app = Mikui::new().child(Command::new().item("Apple").item("Banana"));
        let id = query_id(&app);
        move_highlight(app.tree_mut(), id, 1);
        set_query(app.tree_mut(), id, "a");
        let props = {
            let node = app.tree().get(id).unwrap();
            let NodeKind::Custom { props, .. } = &node.kind else {
                panic!("expected Custom")
            };
            props.clone()
        };
        assert_eq!(props["highlighted"], json!(0));
    }

    #[test]
    fn clicking_an_item_fires_on_select_with_its_original_index() {
        use std::cell::RefCell;
        use std::rc::Rc;

        let picked = Rc::new(RefCell::new(None));
        let picked_in = Rc::clone(&picked);
        let app = Mikui::new().child(
            Command::new()
                .item("Apple")
                .item("Banana")
                .on_select(move |index| *picked_in.borrow_mut() = Some(index)),
        );
        let wrapper = app.tree().get(app.tree().root()).unwrap().children[0];
        let banana = app.tree().get(wrapper).unwrap().children[2];
        let NodeKind::Button(b) = &app.tree().get(banana).unwrap().kind else {
            panic!("expected a Button")
        };
        app.tree().actions().fire(b.on_press.unwrap());
        assert_eq!(*picked.borrow(), Some(1));
    }
}
