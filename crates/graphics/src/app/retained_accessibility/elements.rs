//! What Windows and Linux say of each published element, what a request on it
//! does and what is told of a new frame (#1339). This is decided here, from
//! the [`NativeSnapshot`], so it is tested on every platform: the UIA and
//! AT-SPI mappings translate it, and the provider and the bridge serve it.

use std::collections::{HashMap, HashSet};

use mikui_a11y::native::{NativeAction, NativeNode, NativeNodeId, NativeSnapshot};
use mikui_a11y::{AccessTarget, AccessTree};
use mikui_core::components::{combobox, overlay, select};
use mikui_core::headless::NavigationTarget;
use mikui_core::text_access::editor_state;
use mikui_runtime::{view_geometry::ElementAttributes, AccessRole, AppTree, NodeKind};

use crate::app::overlay_accessibility::{modal_root, paint_order, PartKind};
use crate::app::{WalkSnapshot, WgpuApp};

mod editor;
pub(in crate::app) use editor::EditorText;

/// One committed choice of a Select or a Combobox, or the option that a row
/// is. There is no `==`: within one frame a row is an option by its index
/// ([`Key::same_row`]), and across frames a choice is the same by the value of
/// its option ([`Key::same_choice`]).
#[derive(Clone, Debug)]
pub(in crate::app) struct Key {
    pub(in crate::app) index: usize,
    pub(in crate::app) label: String,
    /// The value of the option, where it has one that no other option of its
    /// Select has. A Combobox option has none, so there the index and the
    /// label have to do.
    value: Option<String>,
}

impl Key {
    /// Whether both, of one frame, are the same option.
    fn same_row(&self, other: &Self) -> bool {
        self.index == other.index
    }

    /// Whether a choice of one frame is that of another: by value, so that
    /// options that are reordered or translated are no new choice. Where
    /// either has no value of its own, by index and label.
    fn same_choice(&self, other: &Self) -> bool {
        match (&self.value, &other.value) {
            (Some(value), Some(other)) => value == other,
            _ => self.index == other.index && self.label == other.label,
        }
    }
}

/// The value of each option of a Select that has one of its own. One that only
/// says the place of its option names no option.
fn own_values(props: &serde_json::Value) -> Vec<Option<String>> {
    let meta = props["option_meta"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    let given = |option: &serde_json::Value| option["positional"] != true;
    let mut count = HashMap::<&str, usize>::new();
    let values = meta.iter().filter(|&option| given(option));
    for value in values.filter_map(|option| option["value"].as_str()) {
        *count.entry(value).or_default() += 1;
    }
    meta.iter()
        .map(|option| {
            let value = option["value"].as_str().filter(|_| given(option))?;
            (count[value] == 1).then(|| value.to_owned())
        })
        .collect()
}

/// What each Select and Combobox has chosen, as its component holds it, and
/// which option each row is. A chosen row may have no element, as one that is
/// filtered or scrolled out of view.
#[derive(Clone, Debug)]
pub(in crate::app) struct Choices<Id> {
    /// Whether the control can hold several choices, and those it holds.
    controls: HashMap<Id, (bool, Vec<Key>)>,
    /// The control of each published row, and the option the row is.
    rows: HashMap<Id, (Id, Key)>,
}

impl<Id> Default for Choices<Id> {
    fn default() -> Self {
        Self {
            controls: HashMap::new(),
            rows: HashMap::new(),
        }
    }
}

impl<Id: Copy + Eq + std::hash::Hash> Choices<Id> {
    pub(in crate::app) fn control(&self, id: Id) -> Option<(bool, &[Key])> {
        let (multiple, chosen) = self.controls.get(&id)?;
        Some((*multiple, chosen))
    }

    pub(in crate::app) fn row(&self, id: Id) -> Option<&(Id, Key)> {
        self.rows.get(&id)
    }

    /// Whether another option of the row's control is chosen. `None` for what
    /// is not such a row.
    pub(in crate::app) fn others(&self, row: Id) -> Option<bool> {
        let (control, key) = self.rows.get(&row)?;
        let (_, chosen) = self.control(*control)?;
        Some(chosen.iter().any(|other| !other.same_row(key)))
    }

    /// The same under the IDs a host gives the elements.
    #[cfg(all(target_os = "windows", feature = "windows-accessibility"))]
    pub(in crate::app) fn under<T: Copy + Eq + std::hash::Hash>(
        &self,
        id: impl Fn(Id) -> Option<T>,
    ) -> Choices<T> {
        Choices {
            controls: self
                .controls
                .iter()
                .filter_map(|(&from, chosen)| Some((id(from)?, chosen.clone())))
                .collect(),
            rows: self
                .rows
                .iter()
                .filter_map(|(&row, (control, key))| Some((id(row)?, (id(*control)?, key.clone()))))
                .collect(),
        }
    }
}

/// What the snapshot does not carry, read from the same frame.
#[derive(Default)]
pub(in crate::app) struct Details {
    /// The text a Select trigger shows as its choice.
    chosen: HashMap<NativeNodeId, String>,
    /// Triggers whose press opens and does not close.
    stays_open: HashSet<NativeNodeId>,
    /// Triggers whose press neither opens nor closes their panel.
    pub(in crate::app) press_apart: HashSet<NativeNodeId>,
    pub(in crate::app) choices: Choices<NativeNodeId>,
    /// The control of each list made of nodes, which does not hang from it.
    lists: HashMap<NativeNodeId, NativeNodeId>,
    /// Triggers that open a preview or navigation links, which is no popup:
    /// no menu, list or dialog.
    plain: HashSet<NativeNodeId>,
    /// The panel of the modal that the tree is scoped to.
    modal: HashSet<NativeNodeId>,
    /// Of two elements under a point, the higher number is painted on top.
    pub(in crate::app) paint: HashMap<NativeNodeId, u32>,
    /// What each published text editor holds.
    pub(in crate::app) editors: HashMap<NativeNodeId, EditorText>,
}

/// The `data-slot` of the panel that the trigger `source` is bound to.
fn bound_slot(tree: &AppTree, source: mikui_runtime::NodeId) -> Option<&str> {
    let root = overlay::is_trigger(tree, source)
        .then(|| tree.get(source)?.parent)
        .flatten()?;
    let (_, panel) = overlay::parts(tree, root).filter(|&(trigger, _)| trigger == source)?;
    tree.presentation::<ElementAttributes>(panel)?
        .0
        .iter()
        .find_map(|(key, value)| (*key == "data-slot").then_some(value.as_str()))
}

/// Whether what this trigger opens is a preview or navigation links, as the
/// components declare no popup for those.
fn opens_no_popup(tree: &AppTree, source: mikui_runtime::NodeId) -> bool {
    matches!(tree.get(source).map(|node| &node.kind),
        Some(NodeKind::Custom { type_name, .. })
            if type_name == "hover_card_trigger" || type_name == "navigation_control")
        || matches!(
            bound_slot(tree, source),
            Some("hover-card-content" | "navigation-menu-content")
        )
}

/// Whether a press on this trigger leaves its preview as it is: only a hover
/// or focus opens and closes a Hover Card without `open_on_press`, and a press
/// runs the button's own handler.
fn press_is_apart(tree: &AppTree, source: mikui_runtime::NodeId) -> bool {
    bound_slot(tree, source) == Some("hover-card-content") && !overlay::opens_on_press(tree, source)
}

/// The triggers of a mounted Navigation Menu whose panel only a hover opened:
/// a press keeps it open instead of closing it. Asked of a copy of the model,
/// so the answer is the one the press would give.
fn previews(app: &WgpuApp, tree: &AppTree) -> HashSet<mikui_runtime::NodeId> {
    app.navigation_menus
        .iter()
        .filter(|menu| menu.is_live(tree))
        .filter_map(|menu| {
            let open = menu.model.open_group()?;
            let trigger = NavigationTarget::Item(open);
            let mut pressed = menu.model.clone();
            pressed.press(trigger);
            (pressed.open_group() == Some(open))
                .then(|| menu.node(trigger))
                .flatten()
        })
        .collect()
}

/// What a control holds: whether it can hold several choices, those it holds,
/// and the value of each option that has one of its own.
struct Committed {
    multiple: bool,
    chosen: Vec<Key>,
    values: Vec<Option<String>>,
}

/// What a Select or a Combobox has chosen, by the node that is its control.
fn committed(tree: &AppTree, source: mikui_runtime::NodeId) -> Option<Committed> {
    match &tree.get(source)?.kind {
        NodeKind::Custom { type_name, props } if type_name == "select" => {
            let values = own_values(props);
            let chosen = select::selected_index(props).and_then(|index| {
                Some(Key {
                    index,
                    label: props["options"].get(index)?.as_str()?.to_owned(),
                    value: values.get(index).cloned().flatten(),
                })
            });
            Some(Committed {
                multiple: false,
                chosen: chosen.into_iter().collect(),
                values,
            })
        }
        // The control of a Combobox is its editor.
        NodeKind::TextField(_) => match &tree.get(tree.get(source)?.parent?)?.kind {
            NodeKind::Custom { type_name, props } if type_name == combobox::TYPE_NAME => {
                let state = combobox::Snapshot::from_props(props)?;
                let multiple = state.appearance.multiple;
                // Read by index, not by a search of every option.
                let mut chosen = if multiple {
                    state.values.clone()
                } else {
                    state.model.value().into_iter().collect()
                };
                // In the order of the options, each once, however they are held.
                chosen.sort_unstable();
                chosen.dedup();
                let items = state.model.items();
                let chosen = chosen
                    .into_iter()
                    .filter_map(|index| {
                        Some(Key {
                            index,
                            label: items.get(index)?.label().to_owned(),
                            value: None,
                        })
                    })
                    .collect();
                Some(Committed {
                    multiple,
                    chosen,
                    values: Vec::new(),
                })
            }
            _ => None,
        },
        _ => None,
    }
}

impl Details {
    /// `order` is [`order`] of the frame `snapshot` was made from.
    pub(super) fn of(
        app: &WgpuApp,
        tree: &AppTree,
        snapshot: &NativeSnapshot,
        order: &HashMap<AccessTarget, u32>,
    ) -> Self {
        let mut details = Self::default();
        let previews = previews(app, tree);
        let modal = modal_root(app, tree);
        // A control comes before its list, so its rows find it here.
        let mut controls = HashMap::<_, (NativeNodeId, Vec<Option<String>>)>::new();
        for node in snapshot.iter() {
            let Some(source) = node.source else { continue };
            let part = snapshot.part(node.id);
            let target = part.map_or(AccessTarget::Node(source), AccessTarget::Part);
            if let Some(&at) = order.get(&target) {
                details.paint.insert(node.id, at);
            }
            if let Some(PartKind::ListOption(index)) = part.and_then(PartKind::of) {
                if let Some((control, values)) = controls.get(&source) {
                    let key = Key {
                        index,
                        label: node.name.clone().unwrap_or_default(),
                        value: values.get(index).cloned().flatten(),
                    };
                    details.choices.rows.insert(node.id, (*control, key));
                }
            }
            if part.is_some() {
                continue;
            }
            if let Some(state) = editor_state(tree, source) {
                let text = EditorText::new(tree, source, state);
                details.editors.insert(node.id, text);
            }
            // The list of a Select and its items are nodes of their own.
            if matches!(
                node.role,
                AccessRole::ListBox | AccessRole::ListBoxOption(_)
            ) {
                let found = select::list_trigger(tree, source)
                    .and_then(|trigger| Some((trigger, controls.get(&trigger)?)));
                if let Some((trigger, (control, values))) = found {
                    if node.role == AccessRole::ListBox {
                        details.lists.insert(node.id, *control);
                    } else if let Some(index) = select::list_items(tree, trigger)
                        .iter()
                        .position(|&(item, _)| item == source)
                    {
                        let key = Key {
                            index,
                            label: node.name.clone().unwrap_or_default(),
                            value: values.get(index).cloned().flatten(),
                        };
                        details.choices.rows.insert(node.id, (*control, key));
                    }
                }
            }
            if modal == Some(source)
                && matches!(node.role, AccessRole::Dialog | AccessRole::AlertDialog)
            {
                details.modal.insert(node.id);
            }
            // The trigger of a Drawer that is not modal leaves it open.
            let drawer = tree
                .presentation::<ElementAttributes>(source)
                .is_some_and(|attributes| {
                    attributes
                        .0
                        .iter()
                        .any(|(key, value)| *key == "data-slot" && value == "drawer-trigger")
                });
            // A press pins the component menu's panel that hover opened.
            let hovered = overlay::passive_preview(tree, source)
                && overlay::expanded(tree, source)
                && overlay::routed(tree, source);
            if drawer || hovered || previews.contains(&source) {
                details.stays_open.insert(node.id);
            }
            if opens_no_popup(tree, source) {
                details.plain.insert(node.id);
            }
            if press_is_apart(tree, source) {
                details.press_apart.insert(node.id);
            }
            if node.role != AccessRole::ComboBox {
                continue;
            }
            if let Some(held) = committed(tree, source) {
                controls.insert(source, (node.id, held.values));
                let chosen = (held.multiple, held.chosen);
                details.choices.controls.insert(node.id, chosen);
            }
            if let Some(NodeKind::Custom { type_name, props }) =
                tree.get(source).map(|node| &node.kind)
            {
                if type_name == "select" {
                    let label = select::trigger_label(props).to_owned();
                    details.chosen.insert(node.id, label);
                }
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
    /// A Slider's thumb, whose value these hosts read and do not set.
    Slider,
    Group,
    Menu,
    MenuBar,
    MenuItem,
    CheckBoxItem,
    RadioItem,
    List,
    ListItem,
    TabList,
    Tab,
    TabPanel,
    ComboBox,
    /// A text editor that is no Combobox's.
    Edit,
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
        AccessRole::Slider => Control::Slider,
        AccessRole::Generic | AccessRole::ScrollView | AccessRole::Group => Control::Group,
        AccessRole::Menu => Control::Menu,
        AccessRole::MenuBar => Control::MenuBar,
        AccessRole::MenuItem => Control::MenuItem,
        AccessRole::MenuItemCheckbox(_) => Control::CheckBoxItem,
        AccessRole::MenuItemRadio(_) => Control::RadioItem,
        AccessRole::ListBox => Control::List,
        AccessRole::ListBoxOption(_) => Control::ListItem,
        AccessRole::TabList => Control::TabList,
        AccessRole::Tab(_) => Control::Tab,
        AccessRole::TabPanel => Control::TabPanel,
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
    /// A press does not close it: a submenu row, a trigger that only opens, or
    /// one whose panel is a preview that a press keeps.
    #[cfg_attr(
        not(any(test, all(target_os = "windows", feature = "windows-accessibility"))),
        allow(dead_code)
    )]
    pub(in crate::app) stays_open: bool,
    /// A press neither opens nor closes it, so it can do neither on request.
    /// The press, where there is one, is the button's own.
    #[cfg_attr(
        not(any(test, all(target_os = "windows", feature = "windows-accessibility"))),
        allow(dead_code)
    )]
    pub(in crate::app) press_apart: bool,
    /// What it expands is a menu, a list or a dialog.
    #[cfg_attr(
        not(any(test, all(target_os = "linux", feature = "linux-accessibility"))),
        allow(dead_code)
    )]
    pub(in crate::app) has_popup: bool,
    /// A dialog with the page behind it left out of the tree.
    #[cfg_attr(
        not(any(test, all(target_os = "linux", feature = "linux-accessibility"))),
        allow(dead_code)
    )]
    pub(in crate::app) modal: bool,
    /// The mark of a checkbox row.
    pub(in crate::app) toggled: Option<bool>,
    /// Whether an option or a radio row is chosen, not merely highlighted.
    pub(in crate::app) selected: Option<bool>,
    pub(in crate::app) selection: Option<Selection>,
    /// The value of a combo box, which its pattern only reads.
    pub(in crate::app) value: Option<String>,
    /// The text of an editor, a Combobox's included.
    pub(in crate::app) editor: Option<EditorText>,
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
    let editor = details.editors.get(&id);
    let control = match control(node.role) {
        // A named table has to stay in the platform's tree to be read.
        Control::Other if node.role == AccessRole::Table && node.name.is_some() => Control::Group,
        control if editor.is_none() || control == Control::ComboBox => control,
        _ => Control::Edit,
    };
    // What an input method composes is no part of an editor's value.
    let value = snapshot
        .value(id)
        .map(|value| editor.map_or(value, |editor| &editor.text).to_owned());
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
    let tabs = (control == Control::TabList).then(|| {
        let chosen = node.children.iter().any(|&tab| {
            snapshot
                .get(tab)
                .is_some_and(|tab| tab.role == AccessRole::Tab(true))
        });
        Selection {
            multiple: false,
            required: chosen,
        }
    });
    // A list hangs from its control, which holds the choice.
    let selection = (control == Control::List).then(|| {
        let holder = details.lists.get(&node.id).copied().or(node.parent);
        let held = holder.and_then(|id| details.choices.control(id));
        let (multiple, chosen) = held.unwrap_or_default();
        Selection {
            multiple,
            required: !chosen.is_empty() && !multiple,
        }
    });
    Element {
        control,
        press: node.actions.contains(&NativeAction::Press),
        expanded: snapshot.expanded(id),
        has_popup: snapshot.expanded(id).is_some() && !details.plain.contains(&id),
        stays_open,
        press_apart: details.press_apart.contains(&id),
        modal: details.modal.contains(&id),
        toggled: match node.role {
            AccessRole::MenuItemCheckbox(checked) => Some(checked),
            _ => None,
        },
        selected: match node.role {
            AccessRole::ListBoxOption(chosen)
            | AccessRole::MenuItemRadio(chosen)
            | AccessRole::Tab(chosen) => Some(chosen),
            _ => None,
        },
        selection: selection.or(tabs),
        value: value.filter(|_| matches!(control, Control::ComboBox | Control::Slider)),
        editor: editor.cloned(),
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
#[cfg(any(test, all(target_os = "windows", feature = "windows-accessibility")))]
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
#[cfg(any(test, all(target_os = "windows", feature = "windows-accessibility")))]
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
    /// Whether another one is chosen: of a list, as its component holds it,
    /// published or not. The group of a radio row is not known, so for one this
    /// is any other radio row of its menu.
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
#[cfg(any(
    test,
    all(target_os = "windows", feature = "windows-accessibility"),
    all(target_os = "linux", feature = "linux-accessibility")
))]
pub(in crate::app) fn remove_from_selection(choice: Choice) -> Request {
    if !choice.disabled && choice.selected && !choice.multiple {
        return Request::Refuse(Refusal::Invalid);
    }
    run(choice.disabled, choice.press, choice.selected)
}

/// Choose a row of a list, as AT-SPI's SelectChild asks: beside the others
/// where the list holds several, and otherwise in place of them.
#[cfg(any(test, all(target_os = "linux", feature = "linux-accessibility")))]
pub(in crate::app) fn select_child(choice: Choice) -> Request {
    if choice.multiple {
        add_to_selection(choice)
    } else {
        select_only(choice)
    }
}

/// The element a screen reader is told has the focus: the highlighted option
/// of the Combobox editor that keeps the keyboard, and otherwise the
/// snapshot's.
#[cfg(any(test, all(target_os = "linux", feature = "linux-accessibility")))]
pub(in crate::app) fn focused(snapshot: &NativeSnapshot, details: &Details) -> NativeNodeId {
    snapshot
        .get(snapshot.focus)
        .and_then(|node| element(snapshot, details, node).active)
        .unwrap_or(snapshot.focus)
}

/// The topmost of the elements at `x`, `y`. `elements` are in reading order,
/// each with its bounds and paint rank: of equal rank the later one is on top.
#[cfg(any(test, all(target_os = "windows", feature = "windows-accessibility")))]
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
    /// Whether a radio row is chosen.
    pub(in crate::app) selected: bool,
    /// Whether this control can hold several choices.
    pub(in crate::app) multiple: bool,
    /// What this Select or Combobox has chosen.
    pub(in crate::app) choice: Option<Vec<Key>>,
    /// The control of this option row, and the option it is.
    pub(in crate::app) of: Option<(Id, Key)>,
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
    /// The choice of this control changed and no row of it says so.
    Chose(Id),
}

/// What `shown` of an element is, from what was chosen.
#[cfg(any(test, all(target_os = "linux", feature = "linux-accessibility")))]
fn shown_choice<Id: Copy + Eq + std::hash::Hash>(shown: &mut Shown<Id>, choices: &Choices<Id>) {
    if let Some((multiple, chosen)) = choices.control(shown.id) {
        shown.multiple = multiple;
        shown.choice = Some(chosen.to_vec());
    }
    shown.of = choices.row(shown.id).cloned();
}

/// What events compare of each element of a snapshot, in reading order.
#[cfg(any(test, all(target_os = "linux", feature = "linux-accessibility")))]
pub(in crate::app) fn shown(
    snapshot: &NativeSnapshot,
    details: &Details,
) -> Vec<Shown<NativeNodeId>> {
    let mut shown = Vec::new();
    let mut pending: Vec<_> = vec![NativeNodeId::WINDOW];
    while let Some(id) = pending.pop() {
        let Some(node) = snapshot.get(id) else {
            continue;
        };
        pending.extend(node.children.iter().rev());
        let said = element(snapshot, details, node);
        let mut one = Shown {
            id,
            control: said.control,
            name: node.name.clone(),
            announce: said.announce,
            selected: matches!(said.control, Control::RadioItem | Control::Tab)
                && said.selected == Some(true),
            multiple: false,
            choice: None,
            of: None,
            above: std::iter::successors(node.parent, |&id| snapshot.get(id)?.parent).collect(),
        };
        shown_choice(&mut one, &details.choices);
        shown.push(one);
    }
    shown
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
            // A menu or a list that opens with its choice tells none.
            if matches!(new.control, Control::RadioItem | Control::Tab)
                && new.selected
                && old.is_some_and(|old| !old.selected)
            {
                notices.push(Notice::Selected(new.id));
            }
            let last = old.and_then(|old| old.choice.as_ref());
            let (Some(before), Some(after)) = (last, new.choice.as_ref()) else {
                continue;
            };
            // The row of this frame for a choice.
            let row = |is: &dyn Fn(&Key) -> bool| {
                now.iter()
                    .find(|row| {
                        row.of
                            .as_ref()
                            .is_some_and(|(control, key)| *control == new.id && is(key))
                    })
                    .map(|row| row.id)
            };
            let held =
                |choices: &[Key], key: &Key| choices.iter().any(|other| other.same_choice(key));
            let mut told = Vec::new();
            for key in after.iter().filter(|key| !held(before, key)) {
                told.push(match row(&|other| other.same_row(key)) {
                    Some(row) if new.multiple => Notice::Added(row),
                    Some(row) => Notice::Selected(row),
                    None => Notice::Chose(new.id),
                });
            }
            let cleared = new.multiple || after.is_empty();
            for key in before.iter().filter(|key| !held(after, key)) {
                if cleared {
                    // A choice of the last frame: found by what it is now.
                    told.push(match row(&|other| other.same_choice(key)) {
                        Some(row) if new.multiple => Notice::Removed(row),
                        _ => Notice::Chose(new.id),
                    });
                }
            }
            told.dedup();
            notices.extend(told);
        }
        self.0 = now;
        notices
    }
}
