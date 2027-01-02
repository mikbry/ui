//! Backend-neutral accessibility semantics for [`crate::tree::Node`] (#68).
//!
//! This module is the "runtime/core API that exposes a way for built-in
//! and custom components to provide role/name/action metadata" the
//! issue's acceptance criteria call for. It owns the *vocabulary*
//! ([`AccessRole`], [`AccessAction`]) and the *derivation rule* per
//! [`crate::tree::NodeKind`] ([`access_semantics`]) — both backend-neutral,
//! same posture as [`crate::props::ButtonVariant`]/[`crate::props::TextVariant`].
//!
//! `mikui-runtime` has no layout engine (`mikui-layout` depends on *this*
//! crate, not the other way around — see that crate's ADR 0014), so this
//! module says nothing about bounds, visibility, or focus *order*: it only
//! answers "what is this node, semantically" for a node that a layout pass
//! has already decided is part of the tree. The `mikui-a11y` crate pairs
//! this module's output with `mikui-layout::LayoutResult` to produce the
//! actual accessibility tree (bounds, omission of hidden/overlay
//! subtrees, and focus traversal order) — see
//! `docs/architecture/0016-backend-neutral-accessibility-tree.md`.
//!
//! ## Custom components
//!
//! A [`NodeKind::Custom`] node carries an opaque `type_name` + JSON `props`
//! payload (the registry extension slot every binding already uses). This
//! module reserves one JSON key on that payload, `"a11y"`, for a component
//! author to describe its own semantics without `mikui-runtime` needing to
//! know the component's type:
//!
//! ```json
//! {
//!   "a11y": {
//!     "role": "button",
//!     "name": "Mute",
//!     "focusable": true,
//!     "actions": ["press"]
//!   }
//! }
//! ```
//!
//! The shared checkbox, textarea, select and radio group use live props for role, state and
//! actions. For other custom components an absent/malformed hint falls back
//! to [`AccessRole::Generic`], no name, not focusable, no actions — the
//! same "still participates, reserves no special treatment" posture
//! [`crate::tree::NodeKind::Custom`]'s own docs describe for layout sizing.
//! This convention works identically from Rust, C, and Python: all three
//! already hand `Custom` nodes their `props` as JSON (`mikui_c`/`mikui_py`
//! pass a JSON string across the FFI boundary; Rust callers build a
//! [`serde_json::Value`] directly), so no new binding surface is needed.

use serde::{Deserialize, Serialize};

use crate::props::TableCellKind;
use crate::tree::{IconLabel, Node, NodeKind};

/// Semantic role of an `AccessNode` (`mikui-a11y`'s own node type, which
/// cannot be linked from here — this crate has no dependency on it) — the
/// backend-neutral equivalent of an ARIA role / `AccessKit::Role`.
/// `#[non_exhaustive]`
/// so a future role can be added without a breaking change, same posture as
/// [`crate::props::ButtonVariant`].
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccessRole {
    /// The synthetic top-level container a real window/viewport maps to.
    Window,
    /// A layout-only container with no semantic meaning of its own —
    /// `View`, and the fallback for an unrecognized `Custom` node. Mirrors
    /// ARIA's own `role="generic"`.
    Generic,
    /// A themed grouping of related content — `Card`.
    Group,
    /// A scrollable viewport — `ScrollArea`.
    ScrollView,
    /// Non-interactive text — `Text`.
    StaticText,
    /// A pressable control — `Button`.
    Button,
    /// A navigation landmark containing links and disclosure controls.
    Navigation,
    /// A link to an application destination.
    Link,
    /// A single-line editable text input — `TextField`.
    TextField,
    /// Non-text visual content — `Image`.
    Image,
    /// A tabular container — `Table` (#274). Mirrors ARIA's `role="table"`.
    Table,
    /// A grouping of rows within a `Table` — `TableSection` (#274), whether
    /// header/body/footer. Mirrors ARIA's `role="rowgroup"`
    /// (`<thead>`/`<tbody>`/`<tfoot>`); the three `TableSectionKind`s don't
    /// get distinct roles because ARIA's table model doesn't either.
    RowGroup,
    /// One row within a `Table` — `TableRow` (#274). Mirrors ARIA's
    /// `role="row"`.
    Row,
    /// A column-header cell within a `TableRow` —
    /// `TableCell { kind: TableCellKind::ColumnHeader }` (#274), shadcn's
    /// `TableHead`/`<th scope="col">`. Mirrors ARIA's
    /// `role="columnheader"`.
    ColumnHeader,
    /// A row-header cell within a `TableRow` —
    /// `TableCell { kind: TableCellKind::RowHeader }` (#274; review round
    /// 2), a leading identifying-label cell like `<th scope="row">`.
    /// Mirrors ARIA's `role="rowheader"`.
    RowHeader,
    /// A data cell within a `TableRow` —
    /// `TableCell { kind: TableCellKind::Data }` (#274), shadcn's
    /// `TableCell`/`<td>`. Mirrors ARIA's `role="cell"`.
    Cell,
    /// A checkable control and its displayed value. Keep new variants at
    /// the end to preserve the indices used by positional serializers.
    Checkbox(AccessChecked),
    /// Non-interactive progress toward completion of a task.
    ProgressBar,
    /// A named, passive update such as an indeterminate loading indicator.
    Status,
    /// Non-interactive heading with its one-based document outline level.
    Heading(u8),
    /// An adjustable single-value numeric range.
    Slider,
    /// Pressed state of a standalone or multiple-selection toggle.
    ToggleButton(bool),
    /// Checked state of a single-selection toggle group item.
    Radio(bool),
    /// A select trigger with a single choice.
    ComboBox,
    /// One keyboard stop for mutually exclusive choices.
    RadioGroup,
    /// A multiline editable text control.
    Textarea,
    /// A popup list of commands.
    Menu,
    /// A persistent row of menu triggers.
    MenuBar,
    /// A command, or a trigger that opens a further menu.
    MenuItem,
    /// A command with an independent checked value.
    MenuItemCheckbox(bool),
    /// One checked choice among a group of commands.
    MenuItemRadio(bool),
    /// A popup list of choices.
    ListBox,
    /// One choice in a [Self::ListBox], with its selected value.
    ListBoxOption(bool),
    /// A row of tabs.
    TabList,
    /// One tab of a [Self::TabList], with its selected value.
    Tab(bool),
    /// What a [Self::Tab] shows.
    TabPanel,
    /// A floating description of a control.
    Tooltip,
    /// A window of its own above the page.
    Dialog,
    /// A [Self::Dialog] that asks for an answer.
    AlertDialog,
    /// An update that asks to be noticed at once.
    Alert,
}

/// An action a backend can invoke against an `AccessNode` (see
/// [`AccessRole`]'s doc comment on why that type can't be linked from
/// here) — the backend-neutral equivalent of an `AccessKit::Action`.
/// `#[non_exhaustive]`: the issue scopes today's set to `press`, naming
/// future `toggle`/`select` actions explicitly as later additions, not
/// omissions.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccessAction {
    /// Activate the node, including toggling an enabled checkbox.
    Press,
}

/// Displayed checkbox state. Mixed takes precedence over the stored boolean.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccessChecked {
    Unchecked,
    Checked,
    Mixed,
}

/// The accessibility-relevant facts [`access_semantics`] derives from a
/// node's kind and presentation slot: role, accessible name/description, disabled state,
/// and whether it participates in focus traversal + what it can do once
/// focused. Deliberately carries no `NodeId`, bounds, or tree position —
/// see this module's own docs for why those live one layer up, in
/// `mikui-a11y`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccessSemantics {
    pub role: AccessRole,
    pub name: Option<String>,
    pub description: Option<String>,
    pub disabled: bool,
    pub focusable: bool,
    pub actions: Vec<AccessAction>,
}

impl Default for AccessRole {
    /// [`AccessRole::Generic`] — the same "no special treatment" fallback
    /// an unrecognized `Custom` node gets.
    fn default() -> Self {
        Self::Generic
    }
}

/// JSON shape of a `Custom` node's reserved `"a11y"` props key — see this
/// module's docs. Every field defaults, so a partial object (e.g. just
/// `{"name": "Mute"}`) only overrides what it mentions.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct CustomAccessHint {
    role: Option<AccessRole>,
    name: Option<String>,
    description: Option<String>,
    disabled: bool,
    focusable: bool,
    actions: Vec<AccessAction>,
}

/// Read an explicit, nonempty name from the generic element attributes.
pub fn explicit_accessible_name(tree: &crate::AppTree, id: crate::NodeId) -> Option<&str> {
    let attributes = tree.presentation::<crate::view_geometry::ElementAttributes>(id)?;
    attributes.0.iter().find_map(|(attribute, value)| {
        (*attribute == "aria-label" && !value.trim().is_empty()).then_some(value.as_str())
    })
}

/// Include accessibility presentation stored alongside a tree allocation.
pub fn tree_access_semantics(tree: &crate::AppTree, node: &Node) -> AccessSemantics {
    let mut semantics = match tree.field_slot(node.id) {
        Some(crate::FieldSlot::Set { disabled } | crate::FieldSlot::Field { disabled, .. }) => {
            AccessSemantics {
                role: AccessRole::Group,
                disabled,
                ..Default::default()
            }
        }
        _ if matches!(node.kind, NodeKind::View(_) | NodeKind::Custom { .. }) => {
            let mut view = tree
                .presentation::<AccessSemantics>(node.id)
                .cloned()
                .unwrap_or_else(|| access_semantics(node));
            let disabled =
                matches!(&node.kind, NodeKind::Custom { props, .. } if props["disabled"] == true);
            if (disabled || tree.inherits_disabled(node.id)) && view.focusable {
                view.disabled = true;
                view.focusable = false;
                view.actions.clear();
            }
            view
        }
        _ => access_semantics(node),
    };
    if let Some(label) = tree.presentation::<crate::view_geometry::ScrollAreaLabel>(node.id) {
        semantics.name = Some(label.0.clone());
    }
    if matches!(node.kind, NodeKind::Table(_)) {
        let shown = |id| tree.get(id).is_some_and(|node| !node.resolved.hidden);
        semantics.name = table_caption_name(tree, node.id, shown);
    }
    if semantics.role != AccessRole::Generic {
        if let Some(name) = explicit_accessible_name(tree, node.id) {
            semantics.name = Some(name.to_owned());
        }
    }
    semantics
}

/// The text of a table's caption, which names the table. `shown` says which
/// nodes are not hidden.
pub fn table_caption_name(
    tree: &crate::AppTree,
    table: crate::NodeId,
    shown: impl Fn(crate::NodeId) -> bool,
) -> Option<String> {
    let caption = tree.get(table)?.children.iter().copied().find(|&id| {
        tree.get(id)
            .is_some_and(|node| matches!(node.kind, NodeKind::TableCaption(_)))
    })?;
    let mut words = Vec::new();
    collect_words(tree, caption, &shown, &mut words);
    (!words.is_empty()).then(|| words.join(" "))
}

fn collect_words(
    tree: &crate::AppTree,
    id: crate::NodeId,
    shown: &impl Fn(crate::NodeId) -> bool,
    words: &mut Vec<String>,
) {
    let Some(node) = tree.get(id).filter(|_| shown(id)) else {
        return;
    };
    let semantics = tree_access_semantics(tree, node);
    let Some(semantics) = declared_access_semantics(tree, node, semantics) else {
        return;
    };
    let mut add = |text: &str| words.extend(text.split_whitespace().map(str::to_owned));
    if let Some(name) = explicit_accessible_name(tree, id) {
        add(name);
    } else if matches!(
        semantics.role,
        AccessRole::StaticText
            | AccessRole::Heading(_)
            | AccessRole::Button
            | AccessRole::Link
            | AccessRole::Image
    ) {
        add(semantics.name.as_deref().unwrap_or_default());
    } else {
        for &child in &node.children {
            collect_words(tree, child, shown, words);
        }
    }
}

/// Apply the accessibility attributes a component declares on its element:
/// menu, tooltip and dialog roles with their name, disabled and checked state,
/// and the level of a text declared as a heading.
/// Returns `None` for an element whose subtree is left out (`aria-hidden`).
///
/// For an accessibility tree only. The DOM and terminal renderers read the
/// attributes themselves and use [tree_access_semantics].
pub fn declared_access_semantics(
    tree: &crate::AppTree,
    node: &Node,
    mut semantics: AccessSemantics,
) -> Option<AccessSemantics> {
    let Some(attributes) = tree.presentation::<crate::view_geometry::ElementAttributes>(node.id)
    else {
        return Some(semantics);
    };
    let attribute = |name: &str| {
        attributes
            .0
            .iter()
            .find_map(|(key, value)| (*key == name).then_some(value.as_str()))
    };
    let is = |name: &str| attribute(name).is_some_and(|value| value.eq_ignore_ascii_case("true"));
    if is("aria-hidden") {
        return None;
    }
    let role = match attribute("role") {
        Some("menu") => AccessRole::Menu,
        Some("menubar") => AccessRole::MenuBar,
        Some("menuitem") => AccessRole::MenuItem,
        Some("menuitemcheckbox") => AccessRole::MenuItemCheckbox(is("aria-checked")),
        Some("menuitemradio") => AccessRole::MenuItemRadio(is("aria-checked")),
        Some("tooltip") => AccessRole::Tooltip,
        Some("listbox") => AccessRole::ListBox,
        Some("option") => AccessRole::ListBoxOption(is("aria-selected")),
        Some("tablist") => AccessRole::TabList,
        Some("tab") => AccessRole::Tab(is("aria-selected")),
        Some("tabpanel") => AccessRole::TabPanel,
        // Only a Select's: other groups keep the role hosts publish for them.
        Some("group") if attribute("data-slot") == Some("select-group") => AccessRole::Group,
        Some("dialog") => AccessRole::Dialog,
        Some("alertdialog") => AccessRole::AlertDialog,
        Some("heading") if matches!(node.kind, NodeKind::Text(_)) => {
            AccessRole::Heading(heading_level(attribute("aria-level")))
        }
        // Only on a component's own element: a text or view declared as an
        // alert keeps the role hosts already publish for it.
        Some("alert") if matches!(node.kind, NodeKind::Custom { .. }) => AccessRole::Alert,
        _ => return Some(semantics),
    };
    semantics.role = role;
    if let Some(name) = explicit_accessible_name(tree, node.id) {
        semantics.name = Some(name.to_owned());
    }
    semantics.disabled |= is("aria-disabled") || tree.inherits_disabled(node.id);
    let item = matches!(
        role,
        AccessRole::MenuItem
            | AccessRole::MenuItemCheckbox(_)
            | AccessRole::MenuItemRadio(_)
            | AccessRole::ListBoxOption(_)
            | AccessRole::Tab(_)
    );
    semantics.actions = if item && !semantics.disabled {
        vec![AccessAction::Press]
    } else {
        Vec::new()
    };
    match role {
        AccessRole::Tab(_) => {
            // A disabled tab is still reached by the arrows; one of a disabled
            // group is not.
            semantics.focusable =
                attribute("tabindex").is_some() && !tree.inherits_disabled(node.id);
            if semantics.name.is_none() {
                semantics.name = text_within(tree, node);
            }
        }
        AccessRole::TabPanel => {
            // The shown panel is a stop of the Tab key.
            semantics.focusable = attribute("tabindex").is_some() && !semantics.disabled;
            if semantics.name.is_none() {
                semantics.name = attribute("aria-labelledby").and_then(|id| name_of(tree, id));
            }
        }
        _ => semantics.focusable &= !semantics.disabled,
    }
    Some(semantics)
}

/// The text of an element's content, in order.
fn text_within(tree: &crate::AppTree, node: &Node) -> Option<String> {
    let mut words = Vec::new();
    let mut pending: Vec<_> = node.children.iter().rev().copied().collect();
    while let Some(node) = pending.pop().and_then(|id| tree.get(id)) {
        if let NodeKind::Text(text) = &node.kind {
            words.extend(non_empty(&text.content));
        }
        pending.extend(node.children.iter().rev().copied());
    }
    non_empty(&words.join(" "))
}

/// The name of the element with this `id`.
fn name_of(tree: &crate::AppTree, id: &str) -> Option<String> {
    let found = tree.nodes().find(|node| {
        tree.presentation::<crate::view_geometry::ElementAttributes>(node.id)
            .is_some_and(|all| all.0.iter().any(|(key, value)| *key == "id" && value == id))
    })?;
    explicit_accessible_name(tree, found.id)
        .map(str::to_owned)
        .or_else(|| text_within(tree, found))
}

/// A declared `aria-level`. There is no level 0: without a positive whole
/// number a heading is at level 2.
fn heading_level(declared: Option<&str>) -> u8 {
    let digits = declared.filter(|level| level.bytes().all(|byte| byte.is_ascii_digit()));
    let level = digits.and_then(|level| match level.parse::<u8>() {
        Ok(level) => Some(level),
        // Digits that do not fit are still a level, above every other.
        Err(_) => (!level.is_empty()).then_some(u8::MAX),
    });
    level.filter(|&level| level > 0).unwrap_or(2)
}

/// Derive a node's accessibility semantics from its kind and presentation slot (#68).
/// This is the one place every backend/adapter should read role/name/
/// action metadata from — never re-deriving a button's role from its
/// `NodeKind` tag independently.
pub fn access_semantics(node: &Node) -> AccessSemantics {
    if matches!(
        node.class.conversation(),
        Some(crate::conversation::ConversationSlot::MarkerIcon)
    ) {
        return AccessSemantics::default();
    }
    match &node.kind {
        NodeKind::Root => AccessSemantics {
            role: AccessRole::Window,
            ..Default::default()
        },
        NodeKind::View(props) => AccessSemantics {
            role: if props.button_group.is_some() {
                AccessRole::Group
            } else {
                AccessRole::Generic
            },
            name: props.button_group.as_deref().and_then(non_empty),
            ..Default::default()
        },
        NodeKind::Card(_) => AccessSemantics {
            role: AccessRole::Group,
            ..Default::default()
        },
        NodeKind::ScrollArea(_) => AccessSemantics {
            role: AccessRole::ScrollView,
            // #390/#495: both the `mikui-graphics` and `mikui-web` backends
            // already make a non-empty `ScrollArea` itself a Tab stop,
            // positioned *before* its own children (the `<div
            // tabindex="0">`-style scroll-container convention) —
            // `WgpuApp::focus_order`'s own `is_focusable` arm is exactly
            // `!node.children.is_empty()`. An empty `ScrollArea` (no
            // children at all) is skipped there, same as a disabled
            // `Button`/`TextField`. Mirroring that rule here keeps this
            // crate's derived focus order from omitting a keyboard target
            // the existing backends already expose.
            focusable: !node.children.is_empty(),
            ..Default::default()
        },
        NodeKind::Text(text) => AccessSemantics {
            role: text
                .variant
                .heading_level()
                .map_or(AccessRole::StaticText, AccessRole::Heading),
            name: non_empty(&text.content),
            ..Default::default()
        },
        NodeKind::Button(button) => {
            let is_link = button.details.as_ref().is_some_and(|d| d.href.is_some());
            // Browser links navigate via their href. Only command buttons
            // expose a runtime Press action backed by an on_press handler.
            let focusable = !button.disabled && (is_link || button.on_press.is_some());
            AccessSemantics {
                role: if is_link {
                    AccessRole::Link
                } else {
                    AccessRole::Button
                },
                name: button
                    .details
                    .as_ref()
                    .and_then(|d| d.accessible_name.as_deref().and_then(non_empty))
                    .or_else(|| non_empty(&button.label)),
                disabled: button.disabled,
                focusable,
                actions: if focusable && !is_link {
                    vec![AccessAction::Press]
                } else {
                    Vec::new()
                },
                ..Default::default()
            }
        }
        NodeKind::TextField(field) => AccessSemantics {
            role: AccessRole::TextField,
            // This node-local fallback is superseded by matching labels
            // in mikui-a11y's layout-aware pass. Deliberately *not* derived
            // from `field.value`: an accessible name identifies the
            // control, independent of what the user has typed into it —
            // using the live value would rename "Email" to
            // "alice@example.com" the moment someone fills it in (W3C
            // ARIA naming guidance:
            // <https://www.w3.org/WAI/ARIA/apg/practices/names-and-descriptions/#naming-with-child-content>).
            name: non_empty(&field.placeholder),
            disabled: field.disabled,
            focusable: !field.disabled,
            ..Default::default()
        },
        NodeKind::Image(img) => AccessSemantics {
            role: AccessRole::Image,
            name: img.alt.as_deref().and_then(non_empty),
            ..Default::default()
        },
        // A decorative icon is dropped from the accessibility tree by
        // `mikui-a11y` and the platform bridges before this is read; the
        // role here is the fallback for a caller that asks anyway.
        NodeKind::Icon(icon) => match &icon.label {
            IconLabel::Named(name) => AccessSemantics {
                role: AccessRole::Image,
                name: non_empty(name),
                ..Default::default()
            },
            IconLabel::Decorative => AccessSemantics::default(),
        },
        NodeKind::Table(_) => AccessSemantics {
            role: AccessRole::Table,
            ..Default::default()
        },
        // The caption's text is its table's name.
        NodeKind::TableCaption(_) => AccessSemantics::default(),
        NodeKind::TableSection(_) => AccessSemantics {
            role: AccessRole::RowGroup,
            ..Default::default()
        },
        NodeKind::TableRow(_) => AccessSemantics {
            role: AccessRole::Row,
            ..Default::default()
        },
        NodeKind::TableCell(cell) => AccessSemantics {
            role: match cell.kind {
                TableCellKind::Data => AccessRole::Cell,
                TableCellKind::ColumnHeader => AccessRole::ColumnHeader,
                TableCellKind::RowHeader => AccessRole::RowHeader,
            },
            ..Default::default()
        },
        NodeKind::Custom { type_name, props } if type_name == "toggle_group" => AccessSemantics {
            role: AccessRole::Group,
            name: props["label"].as_str().and_then(non_empty),
            disabled: props["disabled"] == true,
            ..Default::default()
        },
        NodeKind::Custom { type_name, props }
            if type_name == "toggle_button" && props.is_object() =>
        {
            let disabled = props["disabled"] == true;
            let pressed = props["pressed"] == true;
            AccessSemantics {
                role: if props["radio"] == true {
                    AccessRole::Radio(pressed)
                } else {
                    AccessRole::ToggleButton(pressed)
                },
                name: props["aria_label"]
                    .as_str()
                    .and_then(non_empty)
                    .or_else(|| props["label"].as_str().and_then(non_empty)),
                disabled,
                focusable: !disabled,
                actions: if disabled {
                    Vec::new()
                } else {
                    vec![AccessAction::Press]
                },
                ..Default::default()
            }
        }
        NodeKind::Custom { type_name, props } if type_name == "checkbox" && props.is_object() => {
            let disabled = props["disabled"] == true;
            let checked = if props["indeterminate"] == true {
                AccessChecked::Mixed
            } else if props["checked"] == true {
                AccessChecked::Checked
            } else {
                AccessChecked::Unchecked
            };
            // Activation writes back even without an on_change callback.
            AccessSemantics {
                role: AccessRole::Checkbox(checked),
                disabled,
                focusable: !disabled,
                actions: if disabled {
                    Vec::new()
                } else {
                    vec![AccessAction::Press]
                },
                ..custom_access_semantics(props)
            }
        }
        NodeKind::Custom { type_name, props } if type_name == "slider" && props.is_object() => {
            let disabled = props["disabled"] == true;
            AccessSemantics {
                role: AccessRole::Slider,
                disabled,
                focusable: !disabled,
                // Adjusting a value is never a Press action.
                actions: Vec::new(),
                ..custom_access_semantics(props)
            }
        }
        NodeKind::Custom { type_name, props }
            if matches!(type_name.as_str(), "select" | "radio_group" | "textarea")
                && props.is_object()
                && !custom_has_explicit_access_hint(props) =>
        {
            let disabled = props["disabled"] == true;
            let (role, name) = match type_name.as_str() {
                "select" => (AccessRole::ComboBox, None),
                "radio_group" => (AccessRole::RadioGroup, None),
                _ => (
                    AccessRole::Textarea,
                    props["placeholder"].as_str().and_then(non_empty),
                ),
            };
            AccessSemantics {
                role,
                name,
                disabled,
                focusable: !disabled,
                ..Default::default()
            }
        }
        NodeKind::Custom { props, .. } => custom_access_semantics(props),
    }
}

fn custom_access_semantics(props: &serde_json::Value) -> AccessSemantics {
    let hint: CustomAccessHint = props
        .get("a11y")
        .and_then(|value| serde_json::from_value(value.clone()).ok())
        .unwrap_or_default();
    AccessSemantics {
        role: hint.role.unwrap_or_default(),
        name: hint.name,
        description: hint.description,
        disabled: hint.disabled,
        focusable: hint.focusable,
        actions: hint.actions,
    }
}

/// Does a [`NodeKind::Custom`] node's `props` carry an explicit `"a11y"`
/// hint? A `CustomWebRenderable` (or any other adapter) that supplies one
/// is opting into [`access_semantics`] deriving its ARIA attributes for
/// it; one that doesn't is managing its own role/attributes directly
/// (e.g. a hand-written `role="dialog"`), and a generic apply-attributes
/// pass must leave those alone rather than overwriting them with the
/// `Generic`-role default `custom_access_semantics` falls back to when no
/// hint is present (#605 review).
pub fn custom_has_explicit_access_hint(props: &serde_json::Value) -> bool {
    props.get("a11y").is_some()
}

/// `Some(s)` unless `s` is empty — an empty label/content is not a
/// meaningful accessible name.
fn non_empty(s: &str) -> Option<String> {
    if s.is_empty() {
        None
    } else {
        Some(s.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::props::{ButtonVariant, TextVariant};
    use crate::tree::AppTree;
    use crate::view_geometry::ElementAttributes;

    #[test]
    fn a_scroll_area_is_named_by_its_label_only() {
        use crate::view_geometry::ScrollAreaLabel;
        let mut tree = AppTree::new();
        let area = tree.push_scroll_area(tree.root(), "").unwrap();
        let semantics = |tree: &AppTree| tree_access_semantics(tree, tree.get(area).unwrap());
        assert_eq!(semantics(&tree).role, AccessRole::ScrollView);
        assert_eq!(semantics(&tree).name, None);
        tree.set_presentation(area, ScrollAreaLabel("Notes".into()));
        assert_eq!(semantics(&tree).role, AccessRole::ScrollView);
        assert_eq!(semantics(&tree).name.as_deref(), Some("Notes"));
    }

    #[test]
    fn a_declared_alert_role_is_kept_on_a_component_element() {
        let mut tree = AppTree::new();
        let custom = tree
            .push_custom(tree.root(), "notice", serde_json::json!({}), "")
            .unwrap();
        let view = tree.push_view(tree.root(), "flex").unwrap();
        for (id, role) in [(custom, AccessRole::Alert), (view, AccessRole::Generic)] {
            tree.set_presentation(id, ElementAttributes(vec![("role", "alert".into())]));
            let node = tree.get(id).unwrap();
            let declared = declared_access_semantics(&tree, node, access_semantics(node));
            assert_eq!(declared.unwrap().role, role);
        }
    }

    #[test]
    fn a_declared_heading_has_a_level_above_zero() {
        for (declared, level) in [
            (None, 2),
            (Some("0"), 2),
            (Some("-1"), 2),
            (Some(""), 2),
            (Some("two"), 2),
            (Some("3"), 3),
            (Some("7"), 7),
            (Some("300"), u8::MAX),
        ] {
            let mut tree = AppTree::new();
            let text = tree
                .push_text(tree.root(), "Title", TextVariant::Body, "")
                .unwrap();
            let mut attributes = vec![("role", "heading".into())];
            attributes.extend(declared.map(|level| ("aria-level", level.into())));
            tree.set_presentation(text, ElementAttributes(attributes));
            let node = tree.get(text).unwrap();
            let semantics = declared_access_semantics(&tree, node, access_semantics(node));
            assert_eq!(
                semantics.unwrap().role,
                AccessRole::Heading(level),
                "{declared:?}"
            );
        }
    }

    #[test]
    fn view_is_generic_and_carries_no_name() {
        let mut tree = AppTree::new();
        let view = tree.push_view(tree.root(), "flex").unwrap();
        let semantics = access_semantics(tree.get(view).unwrap());
        assert_eq!(semantics.role, AccessRole::Generic);
        assert_eq!(semantics.name, None);
        assert!(!semantics.focusable);
        assert!(semantics.actions.is_empty());
    }

    #[test]
    fn text_is_static_text_named_by_its_content() {
        let mut tree = AppTree::new();
        let text = tree
            .push_text(tree.root(), "hello", TextVariant::Body, "")
            .unwrap();
        let semantics = access_semantics(tree.get(text).unwrap());
        assert_eq!(semantics.role, AccessRole::StaticText);
        assert_eq!(semantics.name, Some("hello".to_string()));
        assert!(!semantics.focusable);
    }

    #[test]
    fn enabled_button_is_focusable_named_and_has_a_press_action() {
        let mut tree = AppTree::new();
        let action = tree.actions_mut().register_local(|ctx| ctx.mark_dirty());
        let button = tree
            .push_button(
                tree.root(),
                "Save",
                ButtonVariant::Primary,
                "",
                Some(action),
            )
            .unwrap();
        let semantics = access_semantics(tree.get(button).unwrap());
        assert_eq!(semantics.role, AccessRole::Button);
        assert_eq!(semantics.name, Some("Save".to_string()));
        assert!(!semantics.disabled);
        assert!(semantics.focusable);
        assert_eq!(semantics.actions, vec![AccessAction::Press]);
    }

    #[test]
    fn styled_link_uses_its_href_for_focusability_and_has_no_press_action() {
        let mut tree = AppTree::new();
        let action = tree.actions_mut().register_local(|ctx| ctx.mark_dirty());
        let root = tree.root();
        for (disabled, on_press) in [(false, None), (false, Some(action)), (true, Some(action))] {
            let id = tree
                .push_button_with_disabled(
                    root,
                    "Login",
                    ButtonVariant::Secondary,
                    "",
                    on_press,
                    disabled,
                )
                .unwrap();
            let node = tree.get_mut(id).unwrap();
            let NodeKind::Button(button) = &mut node.kind else {
                unreachable!()
            };
            button.details = Some(Box::new(crate::ButtonDetails {
                href: Some("#".into()),
                accessible_name: Some("Sign in".into()),
                ..Default::default()
            }));
            let semantics = access_semantics(node);
            assert_eq!(semantics.role, AccessRole::Link);
            assert_eq!(semantics.name.as_deref(), Some("Sign in"));
            assert_eq!(semantics.disabled, disabled);
            assert_eq!(semantics.focusable, !disabled);
            assert!(semantics.actions.is_empty());
        }
    }

    #[test]
    fn disabled_button_is_not_focusable_and_has_no_press_action() {
        let mut tree = AppTree::new();
        let action = tree.actions_mut().register_local(|ctx| ctx.mark_dirty());
        let button = tree
            .push_button_with_disabled(
                tree.root(),
                "Save",
                ButtonVariant::Primary,
                "",
                Some(action),
                true,
            )
            .unwrap();
        let semantics = access_semantics(tree.get(button).unwrap());
        assert_eq!(semantics.role, AccessRole::Button);
        assert!(semantics.disabled);
        assert!(
            !semantics.focusable,
            "disabled must override a present handler"
        );
        assert!(semantics.actions.is_empty());
    }

    #[test]
    fn enabled_button_with_no_handler_is_not_focusable_and_has_no_press_action() {
        // Regression: a button with no `on_press` has nothing a Press
        // action could fire — `AppTree`'s own `interact::press` rejects it
        // (`InteractError::NoAction`), and both `mikui-graphics`'s and
        // `mikui-web`'s canvas backend's `is_focusable` require
        // `!disabled && on_press.is_some()` before giving it keyboard
        // focus. `access_semantics` must agree, or the accessibility tree
        // advertises a phantom focus stop with an action that never fires.
        let mut tree = AppTree::new();
        let button = tree
            .push_button(tree.root(), "Save", ButtonVariant::Primary, "", None)
            .unwrap();
        let semantics = access_semantics(tree.get(button).unwrap());
        assert!(!semantics.disabled, "the button itself is not disabled");
        assert!(!semantics.focusable);
        assert!(semantics.actions.is_empty());
    }

    #[test]
    fn non_empty_scroll_area_is_focusable_but_an_empty_one_is_not() {
        // Regression: both `mikui-graphics` (#390) and `mikui-web` (#495)
        // already make a non-empty `ScrollArea` itself a Tab stop —
        // `access_semantics` must agree, or the accessibility tree's
        // derived focus order omits an existing keyboard target.
        let mut tree = AppTree::new();
        let root = tree.root();
        let non_empty = tree.push_scroll_area(root, "").unwrap();
        tree.push_button(non_empty, "Inside", ButtonVariant::Primary, "", None)
            .unwrap();
        let empty = tree.push_scroll_area(root, "").unwrap();

        let non_empty_semantics = access_semantics(tree.get(non_empty).unwrap());
        assert_eq!(non_empty_semantics.role, AccessRole::ScrollView);
        assert!(non_empty_semantics.focusable);

        let empty_semantics = access_semantics(tree.get(empty).unwrap());
        assert_eq!(empty_semantics.role, AccessRole::ScrollView);
        assert!(!empty_semantics.focusable);
    }

    #[test]
    fn text_field_is_named_by_its_placeholder_when_value_is_empty() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let field = tree
            .push_text_field(root, "", "Email", "", false, false, None)
            .unwrap();
        let semantics = access_semantics(tree.get(field).unwrap());
        assert_eq!(semantics.role, AccessRole::TextField);
        assert_eq!(semantics.name, Some("Email".to_string()));
        assert!(semantics.focusable);
    }

    #[test]
    fn text_field_name_stays_its_placeholder_once_a_value_is_typed() {
        // Regression: an accessible name must identify the *control*, not
        // echo whatever the user has typed into it — a field named
        // "Email" must not be renamed "alice@example.com" the moment it's
        // filled in (W3C ARIA naming guidance).
        let mut tree = AppTree::new();
        let root = tree.root();
        let field = tree
            .push_text_field(root, "", "Email", "", false, false, None)
            .unwrap();
        assert!(tree.set_text_field_value(field, "alice@example.com", 17, None));
        let semantics = access_semantics(tree.get(field).unwrap());
        assert_eq!(semantics.name, Some("Email".to_string()));
    }

    #[test]
    fn role_wire_format_preserves_existing_indices_and_payloads() {
        use serde::de::value::{Error, MapAccessDeserializer, MapDeserializer, U32Deserializer};
        use serde_json::json;
        use AccessRole::*;
        for (index, (role, name)) in [
            (Window, "window"),
            (Generic, "generic"),
            (Group, "group"),
            (ScrollView, "scroll_view"),
            (StaticText, "static_text"),
            (Button, "button"),
            (Navigation, "navigation"),
            (Link, "link"),
            (TextField, "text_field"),
            (Image, "image"),
            (Table, "table"),
            (RowGroup, "row_group"),
            (Row, "row"),
            (ColumnHeader, "column_header"),
            (RowHeader, "row_header"),
            (Cell, "cell"),
        ]
        .into_iter()
        .enumerate()
        {
            // Binary formats may identify unit variants by their original index.
            let variant = U32Deserializer::<Error>::new(index as u32);
            assert_eq!(AccessRole::deserialize(variant).unwrap(), role);
            assert_eq!(serde_json::to_value(role).unwrap(), name);
            assert_eq!(
                serde_json::from_value::<AccessRole>(json!(name)).unwrap(),
                role
            );
        }
        for (state, name) in [
            (AccessChecked::Unchecked, "unchecked"),
            (AccessChecked::Checked, "checked"),
            (AccessChecked::Mixed, "mixed"),
        ] {
            let wire = json!({"checkbox": name});
            assert_eq!(serde_json::to_value(Checkbox(state)).unwrap(), wire);
            assert_eq!(
                serde_json::from_value::<AccessRole>(wire).unwrap(),
                Checkbox(state)
            );
        }
        for state in [false, true] {
            for (role, wire) in [
                (ToggleButton(state), json!({"toggle_button": state})),
                (Radio(state), json!({"radio": state})),
            ] {
                assert_eq!(serde_json::to_value(role).unwrap(), wire);
                assert_eq!(serde_json::from_value::<AccessRole>(wire).unwrap(), role);
            }
        }
        // Checkbox (16), Heading (19), ToggleButton (21), Radio (22) carry payloads.
        for (index, role, name) in [
            (17, ProgressBar, "progress_bar"),
            (18, Status, "status"),
            (20, Slider, "slider"),
            (23, ComboBox, "combo_box"),
            (24, RadioGroup, "radio_group"),
            (25, Textarea, "textarea"),
        ] {
            let variant = U32Deserializer::<Error>::new(index);
            assert_eq!(AccessRole::deserialize(variant).unwrap(), role);
            assert_eq!(serde_json::to_value(role).unwrap(), name);
            assert_eq!(
                serde_json::from_value::<AccessRole>(json!(name)).unwrap(),
                role
            );
        }
        let heading = MapDeserializer::<_, Error>::new([(19_u32, 4_u8)].into_iter());
        assert_eq!(
            AccessRole::deserialize(MapAccessDeserializer::new(heading)).unwrap(),
            Heading(4)
        );
        let wire = json!({"heading": 4});
        assert_eq!(serde_json::to_value(Heading(4)).unwrap(), wire);
        assert_eq!(
            serde_json::from_value::<AccessRole>(wire).unwrap(),
            Heading(4)
        );
    }

    #[test]
    fn checkbox_state_and_actions_follow_live_props_even_with_a_hint() {
        let mut tree = AppTree::new();
        for (checked, mixed, expected) in [
            (false, false, AccessChecked::Unchecked),
            (true, false, AccessChecked::Checked),
            (false, true, AccessChecked::Mixed),
            (true, true, AccessChecked::Mixed),
        ] {
            for disabled in [false, true] {
                let props = serde_json::json!({
                    "checked": checked, "indeterminate": mixed, "disabled": disabled,
                    "a11y": {"name": "Alerts", "role": "button", "disabled": !disabled,
                             "focusable": true, "actions": ["press"]}
                });
                let id = tree
                    .push_custom(tree.root(), "checkbox", props, "")
                    .unwrap();
                let semantics = access_semantics(tree.get(id).unwrap());
                assert_eq!(semantics.role, AccessRole::Checkbox(expected));
                assert_eq!(semantics.name.as_deref(), Some("Alerts"));
                assert_eq!(semantics.disabled, disabled);
                assert_eq!(semantics.focusable, !disabled);
                assert_eq!(semantics.actions.contains(&AccessAction::Press), !disabled);
            }
        }
    }

    #[test]
    fn custom_node_reads_the_reserved_a11y_props_key() {
        let mut tree = AppTree::new();
        let props = serde_json::json!({
            "a11y": {
                "role": "button",
                "name": "Mute",
                "focusable": true,
                "actions": ["press"]
            }
        });
        let custom = tree
            .push_custom(tree.root(), "mute_toggle", props, "")
            .unwrap();
        let semantics = access_semantics(tree.get(custom).unwrap());
        assert_eq!(semantics.role, AccessRole::Button);
        assert_eq!(semantics.name, Some("Mute".to_string()));
        assert!(semantics.focusable);
        assert_eq!(semantics.actions, vec![AccessAction::Press]);
    }

    #[test]
    fn table_structure_gets_table_semantic_roles() {
        use crate::props::{TableCellKind, TableSectionKind};

        let mut tree = AppTree::new();
        let root = tree.root();
        let table = tree.push_table(root, "").unwrap();
        let header = tree
            .push_table_section(table, TableSectionKind::Header, "")
            .unwrap();
        let row = tree.push_table_row(header, "").unwrap();
        let header_cell = tree
            .push_table_cell(row, TableCellKind::ColumnHeader, "")
            .unwrap();
        let data_cell = tree.push_table_cell(row, TableCellKind::Data, "").unwrap();
        // Review round 2: a row header (`<th scope="row">`) is a real third
        // case, not a `ColumnHeader` in disguise — the original `bool`
        // could never represent it even though this cell's own doc comment
        // always claimed the use case was supported.
        let row_header_cell = tree
            .push_table_cell(row, TableCellKind::RowHeader, "")
            .unwrap();

        assert_eq!(
            access_semantics(tree.get(table).unwrap()).role,
            AccessRole::Table
        );
        assert_eq!(
            access_semantics(tree.get(header).unwrap()).role,
            AccessRole::RowGroup
        );
        assert_eq!(
            access_semantics(tree.get(row).unwrap()).role,
            AccessRole::Row
        );
        assert_eq!(
            access_semantics(tree.get(header_cell).unwrap()).role,
            AccessRole::ColumnHeader
        );
        assert_eq!(
            access_semantics(tree.get(data_cell).unwrap()).role,
            AccessRole::Cell
        );
        assert_eq!(
            access_semantics(tree.get(row_header_cell).unwrap()).role,
            AccessRole::RowHeader
        );
    }

    #[test]
    fn custom_node_with_no_a11y_key_falls_back_to_generic() {
        let mut tree = AppTree::new();
        let custom = tree
            .push_custom(tree.root(), "test_widget", serde_json::json!({}), "")
            .unwrap();
        let semantics = access_semantics(tree.get(custom).unwrap());
        assert_eq!(semantics.role, AccessRole::Generic);
        assert_eq!(semantics.name, None);
        assert!(!semantics.focusable);
    }
}
