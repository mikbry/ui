//! The AT-SPI objects of one frame, translated from what
//! [`elements`](crate::app::retained_accessibility::elements) decided. Nothing
//! here talks to a bus, so it is tested on every platform; the bridge only
//! serves it.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use mikui_a11y::native::{NativeAction, NativeNodeId, NativeSnapshot};
use mikui_core::text_access::TextUnit;
use mikui_runtime::NodeId;

#[cfg(test)]
use super::retained_accessibility::Owner;
use super::retained_accessibility::{
    elements::{self, Announce, Choice, Control, EditorText, Heard, Notice, Request, Shown},
    text_ranges::{Document, Unit},
    writes::Write,
    Admissions, Inbox, Providers, Surface,
};
use super::WalkSnapshot;
#[cfg(test)]
use super::WgpuApp;

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

/// The role of an object: an index into the role table of `bridge.c`, which
/// has the same order.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(u32)]
pub(super) enum Role {
    Frame,
    Panel,
    Label,
    Button,
    ProgressBar,
    Menu,
    MenuBar,
    MenuItem,
    CheckMenuItem,
    RadioMenuItem,
    ListBox,
    ListItem,
    ComboBox,
    Dialog,
    Alert,
    ToolTip,
    Link,
    Landmark,
    Notification,
    StatusBar,
    Heading,
    Image,
    Entry,
    PasswordText,
    Slider,
    PageTab,
    PageTabList,
}

/// States and interfaces that only some objects have, as the bits `bridge.c`
/// names in the same order.
pub(super) mod flag {
    pub(in crate::app) const EXPANDABLE: u32 = 1 << 0;
    pub(in crate::app) const EXPANDED: u32 = 1 << 1;
    pub(in crate::app) const HAS_POPUP: u32 = 1 << 2;
    pub(in crate::app) const CHECKABLE: u32 = 1 << 3;
    pub(in crate::app) const CHECKED: u32 = 1 << 4;
    pub(in crate::app) const SELECTABLE: u32 = 1 << 5;
    pub(in crate::app) const SELECTED: u32 = 1 << 6;
    pub(in crate::app) const MODAL: u32 = 1 << 7;
    pub(in crate::app) const MULTISELECTABLE: u32 = 1 << 8;
    /// The Selection interface.
    pub(in crate::app) const LIST: u32 = 1 << 9;
    /// Its choices changed since the last presented frame.
    pub(in crate::app) const SELECTION_CHANGED: u32 = 1 << 10;
    pub(in crate::app) const EDITABLE: u32 = 1 << 11;
    pub(in crate::app) const READ_ONLY: u32 = 1 << 12;
    pub(in crate::app) const SINGLE_LINE: u32 = 1 << 13;
    pub(in crate::app) const MULTI_LINE: u32 = 1 << 14;
    pub(in crate::app) const SELECTABLE_TEXT: u32 = 1 << 15;
}

/// What SelectChild, or a deselecting method, does with a child.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub(super) enum Choose {
    #[default]
    Refuse,
    /// It is chosen already.
    Nothing,
    Press,
}

/// What the Text interface serves of an editor. Every offset is counted in
/// chars (Unicode code points), as AT-SPI counts.
#[derive(Clone, Default)]
pub(super) struct Text {
    /// The committed text as shown: bullets for a password.
    pub(super) shown: Arc<str>,
    /// The selected part, empty at the caret.
    pub(super) selection: (u32, u32),
    pub(super) caret: u32,
    /// Where the words and the paragraphs start. [`Told::apply`] fills them.
    pub(super) words: Arc<[u32]>,
    pub(super) paragraphs: Arc<[u32]>,
    /// Tells a new password from the last one.
    changes: u64,
    /// What this frame is to say: `deleted` chars at `at` were replaced by
    /// `inserted` ones.
    pub(super) at: u32,
    pub(super) deleted: u32,
    pub(super) inserted: u32,
    pub(super) selection_moved: bool,
    pub(super) caret_moved: bool,
}

/// No text of a window has more chars than the bus can count.
fn count(chars: usize) -> u32 {
    u32::try_from(chars).unwrap_or(u32::MAX)
}

impl Text {
    fn of(editor: &EditorText) -> Self {
        let chars = |to: usize| count(editor.text[..to].chars().count());
        Self {
            shown: editor.text.as_str().into(),
            selection: (chars(editor.selection.start), chars(editor.selection.end)),
            caret: chars(editor.caret),
            changes: editor.changes,
            ..Self::default()
        }
    }

    /// Where the units of `unit` start.
    fn starts(&self, unit: Unit) -> Arc<[u32]> {
        let (mut bytes, mut chars) = (0, 0);
        let starts = Document(&self.shown).starts(unit).into_iter();
        starts
            .map(|at| {
                chars += self.shown[bytes..at].chars().count();
                bytes = at;
                count(chars)
            })
            .collect()
    }

    /// Note what differs from `before`, the same object in the last frame: the
    /// smallest span that changed.
    fn compare(&mut self, before: &Self) {
        let selected = |text: &Self| text.selection.0 != text.selection.1;
        self.selection_moved =
            self.selection != before.selection && (selected(self) || selected(before));
        self.caret_moved = self.caret != before.caret;
        let (old, new) = (before.shown.chars().count(), self.shown.chars().count());
        let (kept_start, kept_end) = if self.shown != before.shown {
            let same = |(a, b): &(char, char)| a == b;
            let start = before.shown.chars().zip(self.shown.chars());
            let start = start.take_while(same).count();
            let end = before.shown.chars().rev().zip(self.shown.chars().rev());
            let end = end.take_while(same).count();
            (start, end.min(old.min(new) - start))
        } else if self.changes != before.changes {
            // Bullets for bullets: what changed in them is not known.
            (0, 0)
        } else {
            return;
        };
        self.at = count(kept_start);
        self.deleted = count(old - kept_start - kept_end);
        self.inserted = count(new - kept_start - kept_end);
    }
}

/// What a client's call asks for, as the bridge read it.
pub(super) enum Asked<'a> {
    Focus,
    Press,
    SetValue(&'a str),
    /// `length` counts bytes of `text`: InsertText in the EditableText.xml of
    /// at-spi2-core.
    Insert {
        position: i32,
        text: &'a str,
        length: i32,
    },
    Delete {
        start: i32,
        end: i32,
    },
    Select {
        start: i32,
        end: i32,
    },
    /// Select, where there is no selection. `selected` is what the frame shows.
    AddSelection {
        start: i32,
        end: i32,
        selected: bool,
    },
    /// Collapse the selection to the caret.
    RemoveSelection {
        selected: bool,
    },
}

/// The offsets stay as they were asked: they are of the text that the write
/// finds when it runs. -1 as an end is the end, and any other negative offset
/// is refused.
fn written(asked: &Asked<'_>) -> Option<Write> {
    let offset = |at: i32| usize::try_from(at).ok();
    let end = |at: i32| {
        if at == -1 {
            Some(usize::MAX)
        } else {
            offset(at)
        }
    };
    let replace = |start, end, text: &str| Write::ReplaceRange {
        start,
        end,
        text: text.to_owned(),
        unit: TextUnit::Chars,
    };
    Some(match *asked {
        Asked::Focus | Asked::Press => return None,
        Asked::SetValue(text) => Write::SetValue(text.to_owned()),
        Asked::Insert {
            position,
            text,
            length,
        } => {
            // A negative length is the whole text, as in GTK.
            let mut taken = offset(length).map_or(text.len(), |length| length.min(text.len()));
            // A character is not cut.
            while !text.is_char_boundary(taken) {
                taken -= 1;
            }
            let at = offset(position)?;
            replace(at, at, &text[..taken])
        }
        Asked::Delete { start, end: to } => replace(offset(start)?, end(to)?, ""),
        Asked::RemoveSelection { .. } => Write::RemoveSelection,
        Asked::Select { start, end: to } | Asked::AddSelection { start, end: to, .. } => {
            let (start, to) = (offset(start)?, end(to)?);
            let (location, length) = (start.min(to), start.abs_diff(to));
            let unit = TextUnit::Chars;
            if matches!(asked, Asked::Select { .. }) {
                Write::Select {
                    location,
                    length,
                    unit,
                }
            } else {
                Write::AddSelection {
                    location,
                    length,
                    unit,
                }
            }
        }
    })
}

/// Queue what a client asked of the object `id`, and say whether it was
/// queued. An action goes to `acting`, the frame that may be acted on, and a
/// write to `writing`, the last one published: a write is not refused between
/// a key and the next frame.
pub(super) fn admit(
    inbox: &mut Inbox,
    acting: Option<&Arc<Admissions>>,
    writing: Option<&Arc<Admissions>>,
    id: u64,
    asked: Asked<'_>,
) -> bool {
    let action = match asked {
        Asked::Focus => NativeAction::Focus,
        Asked::Press => NativeAction::Press,
        _ => {
            let (Some(generation), Some(write)) = (writing, written(&asked)) else {
                return false;
            };
            // The frame's own "no" holds while nothing asked of the editor
            // is still to show: else the write decides when it is made.
            let nothing_to_do = matches!(
                asked,
                Asked::AddSelection { selected: true, .. }
                    | Asked::RemoveSelection { selected: false }
            );
            if nothing_to_do && !inbox.awaits(generation, id) {
                return false;
            }
            // The caller asks for the frame that will make the write.
            return inbox.write(generation, id, write, || true).is_ok();
        }
    };
    acting.is_some_and(|generation| inbox.enqueue(generation, id, action))
}

/// The bridge takes both decisions in one number: SelectChild's in the low
/// bits, and the deselecting methods' [`DESELECT_SHIFT`] higher.
pub(super) const CHOOSE_MASK: u32 = 3;
pub(super) const DESELECT_SHIFT: u32 = 2;

pub(super) struct Node {
    /// The element of the snapshot this object is.
    pub(super) element: NativeNodeId,
    pub(super) id: u64,
    pub(super) parent: u64,
    pub(super) name: String,
    pub(super) description: String,
    pub(super) role: Role,
    pub(super) bounds: [i32; 4],
    pub(super) disabled: bool,
    pub(super) focusable: bool,
    pub(super) press: bool,
    pub(super) focused: bool,
    pub(super) live: bool,
    /// Window activation, distinct from keyboard focus inside the window.
    pub(super) active: bool,
    /// Bits of [`flag`].
    pub(super) flags: u32,
    /// The level of a heading, or 0.
    pub(super) level: u32,
    /// Of two objects under a point, the higher number is painted on top.
    pub(super) rank: u32,
    /// The text of a Combobox or the choice of a Select.
    pub(super) value: Option<String>,
    /// What an editor holds. It has the Text and EditableText interfaces.
    pub(super) text: Option<Text>,
    pub(super) controls: Option<u64>,
    pub(super) labelled_by: Option<u64>,
    pub(super) described_by: Vec<u64>,
    /// How a new text of this object is announced: 1 politely, 2 at once.
    politeness: u32,
    /// `politeness` when this frame is to announce it, or 0.
    pub(super) announce: u32,
    pub(super) choose: Choose,
    pub(super) deselect: Choose,
}

impl Node {
    /// `choose` and `deselect` as the bridge reads them.
    pub(super) fn choices(&self) -> u32 {
        (self.choose as u32 & CHOOSE_MASK) | (self.deselect as u32 & CHOOSE_MASK) << DESELECT_SHIFT
    }
}

fn role(control: Control) -> Role {
    match control {
        Control::Window => Role::Frame,
        Control::Text => Role::Label,
        Control::Heading(_) => Role::Heading,
        Control::Image => Role::Image,
        Control::Button => Role::Button,
        Control::Hyperlink => Role::Link,
        Control::ProgressBar => Role::ProgressBar,
        Control::Slider => Role::Slider,
        Control::Menu => Role::Menu,
        Control::MenuBar => Role::MenuBar,
        Control::MenuItem => Role::MenuItem,
        Control::CheckBoxItem => Role::CheckMenuItem,
        Control::RadioItem => Role::RadioMenuItem,
        Control::List => Role::ListBox,
        Control::ListItem => Role::ListItem,
        Control::TabList => Role::PageTabList,
        Control::Tab => Role::PageTab,
        Control::ComboBox => Role::ComboBox,
        Control::Edit => Role::Entry,
        Control::Dialog => Role::Dialog,
        // Core-AAM: an alert dialog is an alert, and an alert a notification.
        Control::AlertDialog => Role::Alert,
        Control::ToolTip => Role::ToolTip,
        Control::Alert => Role::Notification,
        Control::Status => Role::StatusBar,
        Control::Navigation => Role::Landmark,
        // AT-SPI has no role of its own for what a tab shows.
        Control::TabPanel | Control::Group | Control::Other => Role::Panel,
    }
}

pub(super) fn nodes(
    snapshot: &NativeSnapshot,
    walk: &WalkSnapshot,
    providers: &Providers,
    surface: Surface,
    title: &str,
    active: bool,
    live: Option<NodeId>,
) -> Vec<Node> {
    let details = &providers.details;
    let focused = elements::focused(snapshot, details);
    let id = |element: NativeNodeId| providers.ids[&element];
    snapshot
        .iter()
        .map(|node| {
            let element = elements::element(snapshot, details, node);
            let role = match &element.editor {
                Some(editor) if editor.password && element.control == Control::Edit => {
                    Role::PasswordText
                }
                _ => role(element.control),
            };
            let disabled = node.disabled;
            let mut flags = 0;
            let mut set = |on: bool, bit: u32| {
                if on {
                    flags |= bit;
                }
            };
            set(element.expanded.is_some(), flag::EXPANDABLE);
            set(element.expanded == Some(true), flag::EXPANDED);
            set(element.has_popup, flag::HAS_POPUP);
            // The mark of a radio row is whether it is chosen.
            let radio = element.control == Control::RadioItem;
            let checked = element.toggled.or(element.selected.filter(|_| radio));
            set(checked.is_some(), flag::CHECKABLE);
            set(checked == Some(true), flag::CHECKED);
            let tab = element.control == Control::Tab;
            let option = tab || element.control == Control::ListItem;
            set(option && !disabled, flag::SELECTABLE);
            set(option && element.selected == Some(true), flag::SELECTED);
            set(element.modal, flag::MODAL);
            set(element.selection.is_some(), flag::LIST);
            set(
                element.selection.is_some_and(|list| list.multiple),
                flag::MULTISELECTABLE,
            );
            let (mut choose, mut deselect) =
                details
                    .choices
                    .others(node.id)
                    .map_or_else(Default::default, |others| {
                        let multiple = node
                            .parent
                            .and_then(|list| snapshot.get(list)?.parent)
                            .and_then(|control| details.choices.control(control))
                            .is_some_and(|(multiple, _)| multiple);
                        let choice = Choice {
                            disabled,
                            press: element.press,
                            selected: element.selected == Some(true),
                            multiple,
                            others,
                        };
                        let decided = |request| match request {
                            Request::Nothing => Choose::Nothing,
                            Request::Press => Choose::Press,
                            Request::Refuse(_) => Choose::Refuse,
                        };
                        (
                            decided(elements::select_child(choice)),
                            decided(elements::remove_from_selection(choice)),
                        )
                    });
            if tab {
                // One tab of the list is always chosen by choosing another.
                let choice = Choice {
                    disabled,
                    press: element.press,
                    selected: element.selected == Some(true),
                    multiple: false,
                    others: true,
                };
                choose = match elements::select_child(choice) {
                    Request::Nothing => Choose::Nothing,
                    Request::Press => Choose::Press,
                    Request::Refuse(_) => Choose::Refuse,
                };
                deselect = Choose::Refuse;
            }
            if let Some(editor) = &element.editor {
                // On every editor, so that no interface comes or goes: these
                // states say what it takes.
                set(editor.writable && !disabled, flag::EDITABLE);
                set(!editor.writable && !disabled, flag::READ_ONLY);
                set(!editor.multiline, flag::SINGLE_LINE);
                set(editor.multiline, flag::MULTI_LINE);
                set(true, flag::SELECTABLE_TEXT);
            }
            let [left, top, right, bottom] = surface.node_bounds(walk, node);
            let x = left.floor() as i32;
            let y = top.floor() as i32;
            Node {
                element: node.id,
                id: id(node.id),
                parent: node.parent.map_or(0, id),
                name: if node.source.is_none() {
                    title.to_owned()
                } else {
                    node.name.clone().unwrap_or_default()
                },
                description: node.description.clone().unwrap_or_default(),
                role,
                bounds: [
                    x,
                    y,
                    (right.ceil() as i32).saturating_sub(x),
                    (bottom.ceil() as i32).saturating_sub(y),
                ],
                disabled,
                focusable: node.actions.contains(&NativeAction::Focus),
                press: element.press,
                focused: active && node.id == focused,
                // A part shares its owner's source and is never the live Text.
                live: matches!(role, Role::Label | Role::Heading)
                    && node.source == live
                    && snapshot.part(node.id).is_none(),
                active: active && role == Role::Frame,
                flags,
                level: match element.control {
                    Control::Heading(level) => level.into(),
                    _ => 0,
                },
                rank: details.paint.get(&node.id).copied().unwrap_or(0),
                value: element.value,
                text: element.editor.as_ref().map(Text::of),
                controls: element.controls.map(id),
                labelled_by: element.labelled_by.map(id),
                described_by: element.described_by.into_iter().map(id).collect(),
                politeness: match element.announce {
                    Announce::Off => 0,
                    Announce::Polite => 1,
                    Announce::Assertive => 2,
                },
                announce: 0,
                choose,
                deselect,
            }
        })
        .collect()
}

/// What the clients of one window were told, by presented frames.
#[derive(Default)]
pub(super) struct Told {
    heard: Heard<NativeNodeId>,
    /// The editors of that frame, by the ID of their object.
    texts: HashMap<u64, Text>,
    /// Whether a frame of the window was presented before this one.
    started: bool,
}

impl Told {
    /// Mark on `nodes`, those of a frame that was presented, what it has to
    /// announce, where a choice changed and what changed in a text. `shown` is
    /// [`elements::shown`] of the same frame.
    pub(super) fn apply(&mut self, nodes: &mut [Node], shown: Vec<Shown<NativeNodeId>>) {
        let present: HashSet<_> = nodes.iter().map(|node| node.element).collect();
        let notices = self
            .heard
            .update(shown, |id| present.contains(&id), NativeNodeId::WINDOW);
        for notice in notices {
            let found = |element| nodes.iter().position(|node| node.element == element);
            match notice {
                // Nothing is announced as new when the window is.
                Notice::Announced(element) if self.started => {
                    if let Some(at) = found(element) {
                        nodes[at].announce = nodes[at].politeness;
                    }
                }
                // Told on the list that holds the row.
                Notice::Selected(row) | Notice::Added(row) | Notice::Removed(row) => {
                    let mut holder = found(row).map(|at| nodes[at].parent);
                    // A group may stand between the row and its list.
                    while let Some(at) = nodes.iter().position(|node| Some(node.id) == holder) {
                        if nodes[at].flags & flag::LIST != 0 {
                            nodes[at].flags |= flag::SELECTION_CHANGED;
                            break;
                        }
                        holder = Some(nodes[at].parent);
                    }
                }
                // On its list while one is published, else on the control.
                Notice::Chose(control) => {
                    let Some(at) = found(control) else { continue };
                    let list = nodes[at].controls;
                    let at = nodes
                        .iter()
                        .position(|node| Some(node.id) == list)
                        .unwrap_or(at);
                    nodes[at].flags |= flag::SELECTION_CHANGED;
                }
                // A new or gone menu or tooltip is told by the tree itself.
                _ => {}
            }
        }
        self.started = true;
        let mut texts = HashMap::new();
        for node in nodes {
            let Some(text) = &mut node.text else { continue };
            // A new object has nothing to compare with.
            let before = self.texts.get(&node.id);
            match before {
                // Words are only looked for again in a new text.
                Some(before) if before.shown == text.shown => {
                    text.words = before.words.clone();
                    text.paragraphs = before.paragraphs.clone();
                }
                _ => {
                    text.words = text.starts(Unit::Word);
                    text.paragraphs = text.starts(Unit::Paragraph);
                }
            }
            if let Some(before) = before {
                text.compare(before);
            }
            texts.insert(node.id, text.clone());
        }
        self.texts = texts;
    }
}
