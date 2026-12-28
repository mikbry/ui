//! Writes into editors by assistive technology and automation.
//!
//! [`edit_text`] is the one entry point, so that every platform gives the same
//! rules. Such a write is the user's edit: the control's own limits apply, and
//! one changed text is reported once. During a composition it is held, as
//! [`AppTree::hold_user_text`] says. Nothing here prints or returns a text, so
//! a password stays where it is.

use std::cell::Cell;
use std::ops::Range;

use mikui_runtime::{AppTree, NodeId, NodeKind, TextFieldKind};

use crate::components::textarea;
use crate::components::view_input::{EditorInput, EditorProjection};
use crate::headless::text_edit::whole_clusters;
use crate::headless::{TextEditState, TextareaEditState};

/// What a tool asks of an editor. Offsets are bytes, and are clamped to char
/// boundaries of the text. `Debug` never shows a text.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TextAccess<'a> {
    /// Replace the whole text.
    SetValue(&'a str),
    /// Select from `anchor` to `caret`.
    SetSelection { anchor: usize, caret: usize },
    /// Type over the selection, or insert at the caret.
    ReplaceSelection(&'a str),
    /// Replace from `start` to `end`, as one write, and leave the caret after
    /// `text`. An empty range that takes no text changes nothing.
    ReplaceRange {
        start: usize,
        end: usize,
        text: &'a str,
    },
}

impl std::fmt::Debug for TextAccess<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SetValue(_) => f.debug_tuple("SetValue").finish_non_exhaustive(),
            Self::SetSelection { anchor, caret } => f
                .debug_struct("SetSelection")
                .field("anchor", anchor)
                .field("caret", caret)
                .finish(),
            Self::ReplaceSelection(_) => f.debug_tuple("ReplaceSelection").finish_non_exhaustive(),
            Self::ReplaceRange { start, end, .. } => f
                .debug_struct("ReplaceRange")
                .field("start", start)
                .field("end", end)
                .finish_non_exhaustive(),
        }
    }
}

/// What a write did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAccessOutcome {
    /// The editor's text or selection changed.
    Changed,
    /// It already was so.
    Unchanged,
    /// The editor composes; the write waits for the end.
    Held,
}

/// Why a write was not made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TextAccessRefusal {
    #[error("the node is not a text editor")]
    NotAnEditor,
    #[error("the editor is disabled")]
    Disabled,
    #[error("the editor is read-only")]
    ReadOnly,
    /// The field's own filter or length limit took nothing.
    #[error("the editor does not accept this text")]
    Rejected,
    /// The range does not fit the text, or ends inside a character.
    #[error("the range is not in the text")]
    OutOfRange,
}

/// The unit that a platform counts text in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextUnit {
    /// Code units of UTF-16.
    Utf16,
    /// Unicode scalar values.
    Chars,
}

impl TextUnit {
    fn of(self, ch: char) -> usize {
        match self {
            Self::Utf16 => ch.len_utf16(),
            Self::Chars => 1,
        }
    }

    /// The byte at which `units` of `text` end. `None` inside a character or
    /// past the end.
    fn byte(self, text: &str, units: usize) -> Option<usize> {
        let mut counted = 0;
        for (byte, ch) in text.char_indices() {
            if counted >= units {
                return (counted == units).then_some(byte);
            }
            counted += self.of(ch);
        }
        (counted == units).then_some(text.len())
    }

    /// As [`Self::byte`], but what is past the end is the end.
    fn byte_or_end(self, text: &str, units: usize) -> Option<usize> {
        let len: usize = text.chars().map(|ch| self.of(ch)).sum();
        if units > len {
            Some(text.len())
        } else {
            self.byte(text, units)
        }
    }
}

/// The text of an editor as assistive technology may see it. It has no
/// `Debug`, so that no text is printed.
#[derive(Clone, PartialEq, Eq)]
pub enum ShownText {
    Text(String),
    /// A password shows only its length, in chars.
    Password {
        characters: usize,
    },
}

/// What a platform publishes of an editor.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct EditorState {
    pub multiline: bool,
    pub disabled: bool,
    pub read_only: bool,
    /// The committed text: what is composing is not part of it.
    pub value: ShownText,
    /// The selected part, empty at the caret. In bytes of the text, and in
    /// chars for a password.
    pub selection: Range<usize>,
    /// The end of the selection that moves, counted as the selection is.
    pub caret: usize,
}

/// The state of the `TextField` or textarea `id`. `None` for anything else.
pub fn editor_state(tree: &AppTree, id: NodeId) -> Option<EditorState> {
    let editor = Editor::read(tree, id)?;
    let (text, caret, anchor) = match tree.text_composition_start(id) {
        Some((text, caret, anchor)) => (text.to_owned(), caret, anchor),
        None => (editor.text, editor.caret, editor.anchor),
    };
    // A view can give offsets past the end or inside a character.
    let (text, caret, anchor) = clamped(editor.multiline, (&text, caret, anchor));
    let anchor = anchor.unwrap_or(caret);
    let selection = caret.min(anchor)..caret.max(anchor);
    let (value, selection, caret) = if editor.password {
        let chars = |to: usize| text[..to].chars().count();
        let selection = chars(selection.start)..chars(selection.end);
        let characters = text.chars().count();
        let caret = chars(caret);
        (ShownText::Password { characters }, selection, caret)
    } else {
        (ShownText::Text(text), selection, caret)
    };
    Some(EditorState {
        multiline: editor.multiline,
        disabled: editor.disabled,
        read_only: editor.read_only,
        value,
        selection,
        caret,
    })
}

/// Select `length` units from `location`, as a platform counts them, in the
/// text that a write would change: what is pending during a composition, else
/// the editor's own. An end inside a cluster moves to its boundary, outward
/// for a range and back for a caret. A count in chars stops at the end of the
/// text; one in UTF-16 that does not fit is refused. A password counts its
/// bullets, one a char, whatever the unit. Else as [`edit_text`] with a
/// selection.
pub fn select_range(
    tree: &mut AppTree,
    id: NodeId,
    location: usize,
    length: usize,
    unit: TextUnit,
) -> Result<TextAccessOutcome, TextAccessRefusal> {
    let editor = Editor::read(tree, id).ok_or(TextAccessRefusal::NotAnEditor)?;
    let clamp = unit == TextUnit::Chars;
    let end = if clamp {
        Some(location.saturating_add(length))
    } else {
        location.checked_add(length)
    };
    let range = end.and_then(|end| editor.bytes(tree, id, (location, end), unit, clamp));
    let (anchor, caret) = match range {
        // A disabled editor is refused as such.
        None if !editor.disabled => return Err(TextAccessRefusal::OutOfRange),
        range => range.unwrap_or_default(),
    };
    edit_text(tree, id, TextAccess::SetSelection { anchor, caret })
}

/// Select from `anchor` to `caret`, in bytes, moved to clusters as by
/// [`select_range`]: for a selection that a tool makes. [`edit_text`] keeps the
/// offsets it is given, as a caret that typing left inside a cluster must stay.
pub fn select_clusters(
    tree: &mut AppTree,
    id: NodeId,
    anchor: usize,
    caret: usize,
) -> Result<TextAccessOutcome, TextAccessRefusal> {
    let editor = Editor::read(tree, id).ok_or(TextAccessRefusal::NotAnEditor)?;
    let text = tree.pending_text(id).map_or(editor.text, |(text, ..)| text);
    // On char boundaries, and in the text.
    let (_, to, from) = clamped(editor.multiline, (&text, caret, Some(anchor)));
    let (from, to) = (from.unwrap_or(to), to);
    let (start, end) = if editor.password {
        (from.min(to), from.max(to))
    } else {
        clusters(&text, (from.min(to), from.max(to)))
    };
    let (anchor, caret) = if from <= to {
        (start, end)
    } else {
        (end, start)
    };
    edit_text(tree, id, TextAccess::SetSelection { anchor, caret })
}

/// [`select_range`] where nothing is selected, as an editor has one selection:
/// else nothing changes.
pub fn add_selection(
    tree: &mut AppTree,
    id: NodeId,
    location: usize,
    length: usize,
    unit: TextUnit,
) -> Result<TextAccessOutcome, TextAccessRefusal> {
    let (caret, anchor) = pending_selection(tree, id)?;
    if caret != anchor {
        return Ok(TextAccessOutcome::Unchanged);
    }
    select_range(tree, id, location, length, unit)
}

/// Collapse the selection to the caret. Without one, nothing changes.
pub fn remove_selection(
    tree: &mut AppTree,
    id: NodeId,
) -> Result<TextAccessOutcome, TextAccessRefusal> {
    let (caret, anchor) = pending_selection(tree, id)?;
    if caret == anchor {
        return Ok(TextAccessOutcome::Unchanged);
    }
    let access = TextAccess::SetSelection {
        anchor: caret,
        caret,
    };
    edit_text(tree, id, access)
}

/// Caret and anchor, in bytes, of the text that a write would change.
fn pending_selection(tree: &AppTree, id: NodeId) -> Result<(usize, usize), TextAccessRefusal> {
    let editor = Editor::read(tree, id).ok_or(TextAccessRefusal::NotAnEditor)?;
    let (text, caret, anchor) =
        tree.pending_text(id)
            .unwrap_or((editor.text, editor.caret, editor.anchor));
    let (_, caret, anchor) = clamped(editor.multiline, (&text, caret, anchor));
    Ok((caret, anchor.unwrap_or(caret)))
}

/// Replace from `start` to `end` with `text`, counted and moved to clusters as
/// by [`select_range`]. Ends past the text are its end, and ends given the
/// other way round are swapped. The range is of the text that the editor holds
/// now, so call this when the write is made, not when it is asked for.
///
/// During a composition the range is of the pending text and the write is
/// held: a composition that commits a change drops it, and any other end shows
/// and reports it, as for every held write.
pub fn replace_range(
    tree: &mut AppTree,
    id: NodeId,
    start: usize,
    end: usize,
    text: &str,
    unit: TextUnit,
) -> Result<TextAccessOutcome, TextAccessRefusal> {
    let editor = Editor::read(tree, id).ok_or(TextAccessRefusal::NotAnEditor)?;
    let range = editor.bytes(tree, id, (start.min(end), start.max(end)), unit, true);
    let (start, end) = match range {
        // A disabled or read-only editor is refused as such.
        None if !editor.disabled && !editor.read_only => return Err(TextAccessRefusal::OutOfRange),
        range => range.unwrap_or_default(),
    };
    edit_text(tree, id, TextAccess::ReplaceRange { start, end, text })
}

/// The whole clusters of `text` that `start..end` touches. A caret stays one,
/// at the start of its cluster.
fn clusters(text: &str, (start, end): (usize, usize)) -> (usize, usize) {
    let whole = whole_clusters(text, (start, end));
    if start == end {
        (whole.0, whole.0)
    } else {
        whole
    }
}

/// What a `TextField` or textarea shows and allows.
pub(crate) struct Editor {
    pub multiline: bool,
    pub disabled: bool,
    pub read_only: bool,
    password: bool,
    text: String,
    caret: usize,
    anchor: Option<usize>,
}

impl Editor {
    /// The bytes of `start..end`, which are in order, in the text that a write
    /// would change. `clamp` takes what is past the end for the end.
    fn bytes(
        &self,
        tree: &AppTree,
        id: NodeId,
        (start, end): (usize, usize),
        unit: TextUnit,
        clamp: bool,
    ) -> Option<(usize, usize)> {
        let pending = tree.pending_text(id);
        let text = pending.as_ref().map_or(&self.text, |(text, ..)| text);
        let unit = if self.password { TextUnit::Chars } else { unit };
        let byte = |units| {
            if clamp {
                unit.byte_or_end(text, units)
            } else {
                unit.byte(text, units)
            }
        };
        let (from, to) = (byte(start)?, byte(end)?);
        // Each char of a password is a bullet of its own.
        if self.password {
            return Some((from, to));
        }
        Some(clusters(text, (from, to)))
    }

    /// `None` for anything else, a file input too: a platform picker owns it.
    pub(crate) fn read(tree: &AppTree, id: NodeId) -> Option<Self> {
        let node = tree.get(id)?;
        let password = matches!(
            &node.kind,
            NodeKind::TextField(field) if field.kind == TextFieldKind::Password
        );
        let (multiline, disabled, text, caret, anchor) = match &node.kind {
            NodeKind::TextField(field) if field.kind != TextFieldKind::File => (
                false,
                field.disabled,
                field.value.clone(),
                field.caret,
                field.anchor,
            ),
            NodeKind::Custom { type_name, props } if type_name == "textarea" => {
                let offset = |key: &str| props[key].as_u64().map(|at| at as usize);
                (
                    true,
                    props["disabled"] == true,
                    props["value"].as_str().unwrap_or("").to_owned(),
                    offset("caret").unwrap_or(0),
                    offset("anchor"),
                )
            }
            _ => return None,
        };
        Some(Self {
            multiline,
            disabled: disabled || tree.inherits_disabled(id),
            read_only: node
                .class
                .raw()
                .split_whitespace()
                .any(|token| token == "readonly"),
            password,
            text,
            caret,
            anchor,
        })
    }
}

/// The user's write of a whole editor state.
pub(crate) fn write(
    tree: &mut AppTree,
    id: NodeId,
    multiline: bool,
    (text, caret, anchor): (&str, usize, Option<usize>),
) {
    if multiline {
        textarea::edit(tree, id, |state| {
            *state = TextareaEditState::from_parts(text, caret, anchor);
        });
    } else {
        tree.edit_text_field(id, text, caret, anchor);
    }
}

/// `state` with its offsets on char boundaries of its text.
fn clamped(
    multiline: bool,
    (text, caret, anchor): (&str, usize, Option<usize>),
) -> (String, usize, Option<usize>) {
    macro_rules! clamp {
        ($state:ty) => {{
            let state = <$state>::from_parts(text, caret, anchor);
            (state.text().to_owned(), state.caret(), state.anchor())
        }};
    }
    if multiline {
        clamp!(TextareaEditState)
    } else {
        clamp!(TextEditState)
    }
}

/// The state after `inserted` replaced the selection.
fn replaced(
    multiline: bool,
    (text, caret, anchor): (&str, usize, Option<usize>),
    inserted: &str,
) -> (String, usize, Option<usize>) {
    macro_rules! replace {
        ($state:ty) => {{
            let mut state = <$state>::from_parts(text, caret, anchor);
            state.insert_str(inserted);
            (state.text().to_owned(), state.caret(), state.anchor())
        }};
    }
    if multiline {
        replace!(TextareaEditState)
    } else {
        replace!(TextEditState)
    }
}

/// Make `access` on the `TextField` or textarea `id`, as the user's edit.
///
/// Fire what [`AppTree::take_action_report`] returns afterwards, and sync the
/// views, as after a key.
pub fn edit_text(
    tree: &mut AppTree,
    id: NodeId,
    access: TextAccess<'_>,
) -> Result<TextAccessOutcome, TextAccessRefusal> {
    let editor = Editor::read(tree, id).ok_or(TextAccessRefusal::NotAnEditor)?;
    if editor.disabled {
        return Err(TextAccessRefusal::Disabled);
    }
    if editor.read_only && !matches!(access, TextAccess::SetSelection { .. }) {
        return Err(TextAccessRefusal::ReadOnly);
    }
    let composing = tree.is_composing(id);
    let before = tree
        .pending_text(id)
        .unwrap_or((editor.text, editor.caret, editor.anchor));
    let made = if composing {
        TextAccessOutcome::Held
    } else {
        TextAccessOutcome::Changed
    };
    let state = (before.0.as_str(), before.1, before.2);
    let next = match access {
        TextAccess::SetSelection { anchor, caret } => {
            // Only the offsets change; the text stays as it is.
            let (_, caret, anchor) = clamped(editor.multiline, (&before.0, caret, Some(anchor)));
            (before.0.clone(), caret, anchor)
        }
        TextAccess::SetValue(text)
        | TextAccess::ReplaceSelection(text)
        | TextAccess::ReplaceRange { text, .. } => {
            // What the text takes the place of; `None` for the selection.
            let range = match access {
                TextAccess::SetValue(_) => Some((0, before.0.len())),
                TextAccess::ReplaceRange { start, end, .. } => {
                    let (_, end, start) = clamped(editor.multiline, (&before.0, end, Some(start)));
                    Some((start.unwrap_or(end), end))
                }
                _ => None,
            };
            let from = match range {
                Some((anchor, caret)) => (state.0, caret, Some(anchor)),
                None => state,
            };
            let next = replaced(editor.multiline, from, text);
            // The same value moves no caret, nor does nothing put nowhere.
            let nothing = match access {
                TextAccess::SetValue(_) => true,
                _ => range.is_some_and(|(start, end)| start == end),
            };
            if nothing && next.0 == before.0 {
                return Ok(TextAccessOutcome::Unchanged);
            }
            // A control with rules of its own, such as a one-time code.
            let taken = Cell::new(true);
            let input = EditorInput::Replace {
                range,
                text,
                taken: &taken,
            };
            if EditorProjection::edit(tree, id, input) {
                if !taken.get() {
                    return Err(TextAccessRefusal::Rejected);
                }
                let now = tree.pending_text(id).or_else(|| {
                    Editor::read(tree, id).map(|now| (now.text, now.caret, now.anchor))
                });
                return Ok(match now {
                    Some(now) if now == before => TextAccessOutcome::Unchanged,
                    _ => made,
                });
            }
            next
        }
    };
    if next == before {
        return Ok(TextAccessOutcome::Unchanged);
    }
    let next = (next.0.as_str(), next.1, next.2);
    if composing {
        tree.hold_user_text(id, next.0, next.1, next.2);
    } else {
        write(tree, id, editor.multiline, next);
    }
    Ok(made)
}
