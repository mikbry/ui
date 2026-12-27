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
/// the editor's own. Else as [`edit_text`] with a selection.
pub fn select_range(
    tree: &mut AppTree,
    id: NodeId,
    location: usize,
    length: usize,
    unit: TextUnit,
) -> Result<TextAccessOutcome, TextAccessRefusal> {
    let editor = Editor::read(tree, id).ok_or(TextAccessRefusal::NotAnEditor)?;
    let text = tree.pending_text(id).map_or(editor.text, |(text, ..)| text);
    let range = location
        .checked_add(length)
        .and_then(|end| Some((unit.byte(&text, location)?, unit.byte(&text, end)?)));
    let (anchor, caret) = match range {
        // A disabled editor is refused as such.
        None if !editor.disabled => return Err(TextAccessRefusal::OutOfRange),
        range => range.unwrap_or_default(),
    };
    edit_text(tree, id, TextAccess::SetSelection { anchor, caret })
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

/// The state after `inserted` replaced the selection, or the whole text.
fn replaced(
    multiline: bool,
    (text, caret, anchor): (&str, usize, Option<usize>),
    inserted: &str,
    all: bool,
) -> (String, usize, Option<usize>) {
    macro_rules! replace {
        ($state:ty) => {{
            let mut state = <$state>::from_parts(text, caret, anchor);
            if all {
                state.select_all();
            }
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
        TextAccess::SetValue(text) | TextAccess::ReplaceSelection(text) => {
            let all = matches!(access, TextAccess::SetValue(_));
            let next = replaced(editor.multiline, state, text, all);
            if all && next.0 == before.0 {
                return Ok(TextAccessOutcome::Unchanged);
            }
            // A control with rules of its own, such as a one-time code.
            let taken = Cell::new(true);
            let input = EditorInput::Replace {
                range: all.then_some((0, before.0.len())),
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
