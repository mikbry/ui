//! What Windows says of each published element, and what a request on one of
//! its patterns does (#1339). This is decided here, from the
//! [`NativeSnapshot`], so it is tested on every platform: the UIA mapping
//! translates it and the provider only serves it.

use std::collections::{HashMap, HashSet};

use mikui_a11y::native::{NativeAction, NativeNode, NativeNodeId, NativeSnapshot};
use mikui_a11y::{AccessTarget, AccessTree};
use mikui_core::components::{combobox, select};
use mikui_runtime::{view_geometry::ElementAttributes, AccessRole, AppTree, NodeKind};

use crate::app::overlay_accessibility::{paint_order, PartKind};
use crate::app::{WalkSnapshot, WgpuApp};

/// What the snapshot does not carry, read from the same frame.
#[derive(Default)]
pub(in crate::app) struct Details {
    /// The text a Select trigger shows as its choice.
    chosen: HashMap<NativeNodeId, String>,
    /// Triggers whose press opens and never closes.
    stays_open: HashSet<NativeNodeId>,
    /// Lists that can hold more than one choice.
    multiple: HashSet<NativeNodeId>,
    /// Of two elements under a point, the higher number is painted on top.
    pub(in crate::app) paint: HashMap<NativeNodeId, u32>,
}

impl Details {
    /// `order` is [`order`] of the frame `snapshot` was made from.
    pub(super) fn of(
        tree: &AppTree,
        snapshot: &NativeSnapshot,
        order: &HashMap<AccessTarget, u32>,
    ) -> Self {
        let mut details = Self::default();
        for node in snapshot.iter() {
            let Some(source) = node.source else { continue };
            let part = snapshot.part(node.id);
            let target = part.map_or(AccessTarget::Node(source), AccessTarget::Part);
            if let Some(&at) = order.get(&target) {
                details.paint.insert(node.id, at);
            }
            // The trigger of a Drawer that is not modal leaves it open.
            let opens_only = part.is_none()
                && tree
                    .presentation::<ElementAttributes>(source)
                    .is_some_and(|attributes| {
                        attributes
                            .0
                            .iter()
                            .any(|(key, value)| *key == "data-slot" && value == "drawer-trigger")
                    });
            if opens_only {
                details.stays_open.insert(node.id);
            }
            let kind = tree.get(source).map(|node| &node.kind);
            match (node.role, part.and_then(PartKind::of), kind) {
                (AccessRole::ComboBox, None, Some(NodeKind::Custom { type_name, props }))
                    if type_name == "select" =>
                {
                    let label = select::trigger_label(props).to_owned();
                    details.chosen.insert(node.id, label);
                }
                // The list of a Combobox belongs to its editor.
                (_, Some(PartKind::ListBox), Some(NodeKind::TextField(_))) => {
                    let owner = tree.get(source).and_then(|editor| tree.get(editor.parent?));
                    if owner.is_some_and(|owner| {
                        matches!(&owner.kind, NodeKind::Custom { type_name, props }
                            if type_name == combobox::TYPE_NAME && props["multiple"] == true)
                    }) {
                        details.multiple.insert(node.id);
                    }
                }
                _ => {}
            }
        }
        details
    }
}

/// Where each element of a frame was painted. Computed once when the frame is
/// published, never while a client asks.
pub(super) fn order(
    app: &WgpuApp,
    walk: &WalkSnapshot,
    access: &AccessTree,
) -> HashMap<AccessTarget, u32> {
    paint_order(app, walk, access)
}

/// The control an element is, which is its UIA control type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum Control {
    Window,
    Text,
    Heading(u8),
    Image,
    Button,
    Hyperlink,
    ProgressBar,
    Group,
    Menu,
    MenuBar,
    MenuItem,
    CheckBoxItem,
    RadioItem,
    List,
    ListItem,
    ComboBox,
    Dialog,
    AlertDialog,
    ToolTip,
    Alert,
    Status,
    Navigation,
    /// Nothing these hosts have a control for.
    Other,
}

pub(in crate::app) fn control(role: AccessRole) -> Control {
    match role {
        AccessRole::Window => Control::Window,
        AccessRole::StaticText => Control::Text,
        AccessRole::Heading(level) => Control::Heading(level),
        AccessRole::Image => Control::Image,
        // Page controls with no pattern of their own here yet.
        AccessRole::Button
        | AccessRole::ToggleButton(_)
        | AccessRole::Radio(_)
        | AccessRole::Checkbox(_) => Control::Button,
        AccessRole::Link => Control::Hyperlink,
        AccessRole::ProgressBar => Control::ProgressBar,
        AccessRole::Generic | AccessRole::ScrollView | AccessRole::Group => Control::Group,
        AccessRole::Menu => Control::Menu,
        AccessRole::MenuBar => Control::MenuBar,
        AccessRole::MenuItem => Control::MenuItem,
        AccessRole::MenuItemCheckbox(_) => Control::CheckBoxItem,
        AccessRole::MenuItemRadio(_) => Control::RadioItem,
        AccessRole::ListBox => Control::List,
        AccessRole::ListBoxOption(_) => Control::ListItem,
        AccessRole::ComboBox => Control::ComboBox,
        AccessRole::Dialog => Control::Dialog,
        AccessRole::AlertDialog => Control::AlertDialog,
        AccessRole::Tooltip => Control::ToolTip,
        AccessRole::Alert => Control::Alert,
        AccessRole::Status => Control::Status,
        AccessRole::Navigation => Control::Navigation,
        _ => Control::Other,
    }
}

/// How a change of an element is announced.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::app) enum Announce {
    #[default]
    Off,
    Polite,
    Assertive,
}

/// What a list says about its choices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) struct Selection {
    pub(in crate::app) multiple: bool,
    /// A choice is made and the control has no way to leave it empty.
    pub(in crate::app) required: bool,
}

/// What one element is and holds, beside its name, bounds and actions.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::app) struct Element {
    pub(in crate::app) control: Control,
    /// Whether it has a press route.
    pub(in crate::app) press: bool,
    /// Whether it is open, where it says.
    pub(in crate::app) expanded: Option<bool>,
    /// A press does not close it: a submenu row, or a trigger that only opens.
    pub(in crate::app) stays_open: bool,
    /// The mark of a checkbox row.
    pub(in crate::app) toggled: Option<bool>,
    /// Whether an option or a radio row is chosen, not merely highlighted.
    pub(in crate::app) selected: Option<bool>,
    pub(in crate::app) selection: Option<Selection>,
    /// Read only: nothing on these hosts changes the text of an editor.
    pub(in crate::app) value: Option<String>,
    pub(in crate::app) controls: Option<NativeNodeId>,
    pub(in crate::app) described_by: Vec<NativeNodeId>,
    pub(in crate::app) labelled_by: Option<NativeNodeId>,
    /// The highlighted option of the focused Combobox editor.
    pub(in crate::app) active: Option<NativeNodeId>,
    pub(in crate::app) announce: Announce,
}

pub(in crate::app) fn element(
    snapshot: &NativeSnapshot,
    details: &Details,
    node: &NativeNode,
) -> Element {
    let id = node.id;
    let published = |id: &NativeNodeId| snapshot.get(*id).is_some();
    let control = control(node.role);
    let value = snapshot.value(id).map(str::to_owned);
    // A Combobox editor, the element with a value of its own, keeps the focus
    // while its list has a highlighted option.
    let active = snapshot
        .active(id)
        .filter(published)
        .filter(|_| control == Control::ComboBox && value.is_some() && snapshot.focus == id);
    let in_menu = node
        .parent
        .and_then(|parent| snapshot.get(parent))
        .is_some_and(|parent| parent.role == AccessRole::Menu);
    let stays_open = details.stays_open.contains(&id) || in_menu && snapshot.expanded(id).is_some();
    let value = value.or_else(|| details.chosen.get(&id).cloned());
    let fields = snapshot.field_relations(id);
    let mut described_by: Vec<_> = snapshot.described_by(id).into_iter().collect();
    for &other in fields.iter().flat_map(|field| &field.described_by) {
        if !described_by.contains(&other) {
            described_by.push(other);
        }
    }
    described_by.retain(published);
    let selection = (control == Control::List).then(|| {
        let multiple = details.multiple.contains(&id);
        let chosen = node.children.iter().any(|&child| {
            snapshot
                .get(child)
                .is_some_and(|child| child.role == AccessRole::ListBoxOption(true))
        });
        Selection {
            multiple,
            required: chosen && !multiple,
        }
    });
    Element {
        control,
        press: node.actions.contains(&NativeAction::Press),
        expanded: snapshot.expanded(id),
        stays_open,
        toggled: match node.role {
            AccessRole::MenuItemCheckbox(checked) => Some(checked),
            _ => None,
        },
        selected: match node.role {
            AccessRole::ListBoxOption(chosen) | AccessRole::MenuItemRadio(chosen) => Some(chosen),
            _ => None,
        },
        selection,
        value: value.filter(|_| control == Control::ComboBox),
        controls: snapshot.controls(id).filter(published),
        described_by,
        labelled_by: fields.and_then(|field| field.labelled_by).filter(published),
        active,
        announce: match control {
            Control::Alert => Announce::Assertive,
            Control::Status => Announce::Polite,
            _ => Announce::Off,
        },
    }
}

/// What a request on a pattern does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum Request {
    /// It already holds: succeed and run nothing.
    Nothing,
    Press,
    Refuse(Refusal),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum Refusal {
    NotEnabled,
    /// The element has no way to do this at all.
    NotSupported,
    /// The control cannot do this from the state it is in.
    Invalid,
}

fn run(disabled: bool, press: bool, needed: bool) -> Request {
    if disabled {
        Request::Refuse(Refusal::NotEnabled)
    } else if !needed {
        Request::Nothing
    } else if press {
        Request::Press
    } else {
        Request::Refuse(Refusal::NotSupported)
    }
}

/// Expand (`want`) or Collapse an element that says whether it is `open`. One
/// with no press route refuses both, and one whose press does not close it
/// refuses to Collapse while open.
pub(in crate::app) fn expand(
    disabled: bool,
    press: bool,
    open: bool,
    stays_open: bool,
    want: bool,
) -> Request {
    match run(disabled, press, open != want) {
        Request::Nothing if !press => Request::Refuse(Refusal::NotSupported),
        Request::Press if !want && stays_open => Request::Refuse(Refusal::Invalid),
        request => request,
    }
}

/// Toggle a checkbox row.
pub(in crate::app) fn toggle(disabled: bool, press: bool) -> Request {
    run(disabled, press, true)
}

/// The state of an option or radio row and of those beside it.
#[derive(Clone, Copy, Debug)]
pub(in crate::app) struct Choice {
    pub(in crate::app) disabled: bool,
    pub(in crate::app) press: bool,
    pub(in crate::app) selected: bool,
    /// Whether the list can hold several choices.
    pub(in crate::app) multiple: bool,
    /// Whether another one beside it is chosen. The group of a radio row is
    /// not known, so for one this is any other radio row of its menu.
    pub(in crate::app) others: bool,
}

/// Choose this one alone. A list of several cannot drop the others at once.
pub(in crate::app) fn select_only(choice: Choice) -> Request {
    if !choice.disabled && choice.multiple && choice.others {
        return Request::Refuse(Refusal::Invalid);
    }
    run(choice.disabled, choice.press, !choice.selected)
}

/// Choose this one beside what is chosen.
pub(in crate::app) fn add_to_selection(choice: Choice) -> Request {
    // Where one choice replaces another, adding cannot keep the other.
    let replaces = !choice.multiple && !choice.selected && choice.others;
    if !choice.disabled && replaces {
        return Request::Refuse(Refusal::Invalid);
    }
    run(choice.disabled, choice.press, !choice.selected)
}

/// Stop choosing this one.
pub(in crate::app) fn remove_from_selection(choice: Choice) -> Request {
    if !choice.disabled && choice.selected && !choice.multiple {
        return Request::Refuse(Refusal::Invalid);
    }
    run(choice.disabled, choice.press, choice.selected)
}

/// The topmost of the elements at `x`, `y`. `elements` are in reading order,
/// each with its bounds and paint rank: of equal rank the later one is on top.
pub(in crate::app) fn topmost<T>(
    elements: impl IntoIterator<Item = (T, [f64; 4], u32)>,
    x: f64,
    y: f64,
) -> Option<T> {
    elements
        .into_iter()
        .filter(|&(_, [x0, y0, x1, y1], _)| x >= x0 && x < x1 && y >= y0 && y < y1)
        .max_by_key(|&(.., rank)| rank)
        .map(|(element, ..)| element)
}

/// An element of a presented frame that events are raised about.
#[derive(Clone, Debug)]
pub(in crate::app) struct Shown<Id> {
    pub(in crate::app) id: Id,
    pub(in crate::app) control: Control,
    pub(in crate::app) name: Option<String>,
    pub(in crate::app) announce: Announce,
    pub(in crate::app) selected: bool,
    /// Whether it is one of a list that can hold several choices.
    pub(in crate::app) multiple: bool,
    /// Those that hold it, nearest first.
    pub(in crate::app) above: Vec<Id>,
}

/// What to raise for a frame, and on which element.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum Notice<Id> {
    MenuOpened(Id),
    MenuClosed(Id),
    ToolTipOpened(Id),
    ToolTipClosed(Id),
    /// A live region appeared or its text changed.
    Announced(Id),
    /// It became the choice.
    Selected(Id),
    /// It joined or left the choices of a list that holds several.
    Added(Id),
    Removed(Id),
}

/// What clients were told of the last presented frame. The empty tree that a
/// resize or a failed frame leaves is not one, so what comes back after it is
/// not told again.
#[derive(Debug)]
pub(in crate::app) struct Heard<Id>(Vec<Shown<Id>>);

impl<Id> Default for Heard<Id> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<Id: Copy + Eq + std::hash::Hash> Heard<Id> {
    /// The events for `now`, the elements of a presented frame in reading
    /// order. `present` says whether an element is in that frame at all.
    ///
    /// A closed menu or tooltip is gone, and UIA cannot ask a gone provider
    /// where it is, so no client's subscription would take its event. It goes
    /// to the nearest element that held it and is still there, or to `root`.
    pub(in crate::app) fn update(
        &mut self,
        now: Vec<Shown<Id>>,
        present: impl Fn(Id) -> bool,
        root: Id,
    ) -> Vec<Notice<Id>> {
        let before: HashMap<Id, &Shown<Id>> = self.0.iter().map(|old| (old.id, old)).collect();
        let after: HashSet<Id> = now.iter().map(|new| new.id).collect();
        let mut notices = Vec::new();
        for old in self.0.iter().filter(|old| !after.contains(&old.id)) {
            let sender = old.above.iter().copied().find(|&id| present(id));
            let sender = sender.unwrap_or(root);
            match old.control {
                Control::Menu => notices.push(Notice::MenuClosed(sender)),
                Control::ToolTip => notices.push(Notice::ToolTipClosed(sender)),
                _ => {}
            }
        }
        for new in &now {
            let old = before.get(&new.id);
            match new.control {
                Control::Menu if old.is_none() => notices.push(Notice::MenuOpened(new.id)),
                Control::ToolTip if old.is_none() => notices.push(Notice::ToolTipOpened(new.id)),
                _ => {}
            }
            if new.announce != Announce::Off
                && new.name.is_some()
                && old.is_none_or(|old| old.name != new.name || old.announce != new.announce)
            {
                notices.push(Notice::Announced(new.id));
            }
            let was = old.is_some_and(|old| old.selected);
            if new.selected && !was {
                notices.push(if new.multiple {
                    Notice::Added(new.id)
                } else {
                    Notice::Selected(new.id)
                });
            } else if was && !new.selected && new.multiple {
                notices.push(Notice::Removed(new.id));
            }
        }
        self.0 = now;
        notices
    }
}
